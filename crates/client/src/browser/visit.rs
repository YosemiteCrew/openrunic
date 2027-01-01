//! Following links and sending forms without leaving the page.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use wasm_bindgen::prelude::*;
use web_sys::{
    AbortController, AbortSignal, Document, Event, HtmlAnchorElement, HtmlElement, HtmlFormElement,
    MouseEvent, Response, ScrollRestoration, Url,
};

use super::asking::{UNASKED, ask, entries, files, read_page, written};
use super::change::change;
use super::dialogs::{self, Place};
use super::fields::{Change, Fields, Sent, empty, is_written, sent};
use super::live::{self, saving};
use super::marks::{Busy, Slow, is_busy};
use super::page::{
    announce, around, attempt, begin, children, document, first, focused, is, load_again, named,
    part, says, set, window,
};
use super::{Arrival, connection, lists, presence, stream};
use crate::navigation::{Address, Fate, History, Reason, takes_form, takes_link, with_query};

/// How long an answer that nobody waits for may take, in milliseconds.
const PATIENCE: u32 = 30_000;

/// The place on every page that says what has happened.
const MESSAGES: &str = "messages";

/// A page that is asked for.
pub struct Visit {
    /// Tells it from every other one. A later one has a higher number.
    pub number: u32,
    pub address: String,
    pub reason: Reason,
    /// What a form that changes something sends.
    pub body: Option<JsValue>,
    pub form: Option<HtmlFormElement>,
    /// What was in the fields of the form.
    pub sent: Sent,
    /// What was pressed.
    pub pressed: Option<HtmlElement>,
    /// The one element of the answer that is wanted, if it is not the whole page.
    pub into: String,
}

impl Visit {
    pub fn to(address: String, reason: Reason) -> Self {
        let number = STATE.with(|state| {
            state.count.set(state.count.get().wrapping_add(1));
            state.count.get()
        });
        Self {
            number,
            address,
            reason,
            body: None,
            form: None,
            sent: Sent::new(),
            pressed: None,
            into: String::new(),
        }
    }

    /// Whether the server may have changed something although nobody heard from it. Looking over
    /// half a form changes nothing, and neither does a question.
    fn is_change(&self) -> bool {
        let is_question = |form: &HtmlFormElement| form.has_attribute("data-stream");
        self.body.is_some()
            && self.reason != Reason::Checking
            && !self.form.as_ref().is_some_and(is_question)
    }
}

/// What came back.
pub enum Answer {
    /// One of our pages.
    Page(Arrived),
    /// Something for the browser, such as a file.
    NoPage,
    /// No answer, or one that did not come from our server.
    Nothing,
}

/// A page that came back.
pub struct Arrived {
    address: String,
    is_redirected: bool,
    status: u16,
    pub page: Document,
}

impl Arrived {
    /// Whether what was sent is done. The server leads to another page then. A page in answer to the form itself is
    /// about what was sent: a mistake, or a question that comes before anything is done. Only a form that saves
    /// itself is answered with its own page when all of it is saved.
    fn is_done(&self, visit: &Visit) -> bool {
        let saves = || visit.form.as_ref().is_some_and(saving::saves);
        self.status < 400 && (self.is_redirected || saves())
    }
}

impl Answer {
    /// The status, if this is a page of ours.
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Page(page) => Some(page.status),
            _ => None,
        }
    }
}

/// A page on its way. When this is dropped, its answer is not looked at any more.
pub struct UnderWay {
    number: u32,
    address: String,
    /// Calls the request off. One that changes something has none: nobody would know how far the
    /// server has got with it.
    stop: Option<AbortController>,
    _busy: Option<Busy>,
    slow: Option<Slow>,
}

impl UnderWay {
    pub fn new(visit: &Visit, busy: Option<Busy>, slow: Option<Slow>) -> Self {
        let stop = (!visit.is_change()).then(AbortController::new);
        Self {
            number: visit.number,
            address: visit.address.clone(),
            stop: stop.and_then(attempt),
            _busy: busy,
            slow,
        }
    }

    pub fn signal(&self) -> Option<AbortSignal> {
        self.stop.as_ref().map(AbortController::signal)
    }

    pub fn call_off(self) {
        if let Some(stop) = &self.stop {
            stop.abort();
        }
    }
}

/// Says that an answer has come, and whether it is still the one that is wanted.
pub fn has_come(under_way: &mut Option<UnderWay>, visit: &Visit) -> Option<UnderWay> {
    under_way.take_if(|under_way| under_way.number == visit.number)
}

/// One entry of the browser's history, as long as this document lives. Nothing of the page itself
/// is kept: after somebody has signed out, going back must not show a record.
#[derive(Default)]
struct Entry {
    address: String,
    scrolled: f64,
}

#[derive(Default)]
struct State {
    /// How many pages were asked for.
    count: Cell<u32>,
    /// The number of the last one that somebody has asked for.
    last: Cell<u32>,
    /// The page somebody waits for. There is only ever one: the last one asked for.
    awaited: RefCell<Option<UnderWay>>,
    /// What may have changed something and is still on its way after somebody has gone on to
    /// something else.
    left: RefCell<Vec<UnderWay>>,
    /// The pages that came after changes which somebody did not wait for. What they say has not been said yet.
    late: RefCell<Vec<Document>>,
    /// The address of the page that is shown, without a place on it, and its entry.
    shown: RefCell<String>,
    shown_entry: Cell<u32>,
    entries: RefCell<HashMap<u32, Entry>>,
    /// The entry the browser is at. While a page before is still on its way it is not the one that is shown.
    entry: Cell<u32>,
    is_going_back: Cell<bool>,
    /// The server has other files than this page was made with, so the browser has to load the
    /// next one.
    is_outdated: Cell<bool>,
    /// This page came in answer to a form that is not done, and asking for its address brings another one. What somebody
    /// has put together on it is nowhere else.
    is_only_here: Cell<bool>,
}

thread_local! {
    static STATE: State = State::default();
}

fn shown() -> String {
    STATE.with(|state| state.shown.borrow().clone())
}

/// Whether something that somebody has asked for is on its way.
pub fn is_under_way() -> bool {
    STATE.with(|state| state.awaited.borrow().is_some()) || live::is_under_way()
}

/// Somebody asks for this, and with it the server hears that they are there.
pub fn somebody_asks(visit: &Visit) {
    STATE.with(|state| state.last.set(visit.number));
    presence::told();
}

/// The number of the last page that somebody has asked for.
pub fn last() -> u32 {
    STATE.with(|state| state.last.get())
}

/// Whether the server has other files than this page was made with.
fn is_outdated() -> bool {
    STATE.with(|state| state.is_outdated.get())
}

/// Takes over from the page the browser has loaded.
pub fn start() {
    let history = attempt(window().history());
    // A page that was loaded again in the middle of its history goes on counting there.
    let entry = history.and_then(|history| history.state().ok()?.as_f64());
    STATE.with(|state| state.entry.set(entry.unwrap_or_default() as u32));
    remember_scrolling(ScrollRestoration::Manual);
    arrive_at(&address_bar(), History::Replace);
}

/// The browser is about to leave. It knows how to come back to a place on a page.
pub fn leave(event: &Event) {
    saving::hand_over();
    remember_scrolling(ScrollRestoration::Auto);
    if let Some(body) = document().body().filter(|_| is_kept(event)) {
        // It keeps the page, and whoever comes back may not be allowed to see it any more.
        body.replace_children_with_node(&js_sys::Array::new());
    }
}

/// The browser is back, or has just come.
pub fn come_back(event: &Event) {
    if is_kept(event) {
        load_again();
    }
    remember_scrolling(ScrollRestoration::Manual);
}

fn is_kept(event: &Event) -> bool {
    part(event, "persisted").is_some_and(|kept| kept.is_truthy())
}

fn remember_scrolling(who: ScrollRestoration) {
    if let Some(history) = attempt(window().history()) {
        attempt(history.set_scroll_restoration(who));
    }
}

fn address_bar() -> String {
    attempt(window().location().href()).unwrap_or_default()
}

fn without_place(address: &str) -> String {
    address.split('#').next().unwrap_or_default().to_owned()
}

/// Has the browser load an address itself. When the time is over it is signing out, and whatever was
/// still on its way must not call that off.
fn leave_to(address: &str) {
    if !presence::is_over() {
        attempt(window().location().assign(address));
    }
}

/// Whether something is left to the browser: because the page says so, or because nothing is put on
/// this screen any more.
fn is_for_the_browser(element: &HtmlElement) -> bool {
    around(element, "[data-plain]").is_some() || presence::is_over()
}

/// A link was pressed. Says whether the program follows it.
pub fn follow(event: &MouseEvent, link: &HtmlElement) -> bool {
    let is_plain_press = event.button() == 0
        && !(event.ctrl_key() || event.meta_key() || event.shift_key() || event.alt_key());
    let Some(anchor) = link.dyn_ref::<HtmlAnchorElement>() else {
        return false;
    };
    let is_file = link.has_attribute("download");
    if !is_plain_press || is_file || is_for_the_browser(link) {
        return false;
    }
    saving::give_up(link);
    if is_outdated() {
        return false;
    }
    if let Some(menu) = around(link, "[popover]").filter(|menu| is(menu, ":popover-open")) {
        // The page is not loaded again, so nothing else would close it.
        attempt(menu.hide_popover());
    }
    let address = anchor.href();
    if !takes_link(&address_bar(), &address, &anchor.target()) {
        // It may lead to another place on this page, and going back leads here again.
        remember_scroll();
        return false;
    }
    let is_asked_for = STATE.with(|state| {
        let awaited = state.awaited.borrow();
        // A form can be on its way to the same address, and that is something else.
        let is_it = |awaited: &UnderWay| awaited.address == address && awaited.stop.is_some();
        awaited.as_ref().is_some_and(is_it)
    });
    if is_asked_for || link.has_attribute("data-close") && go_back_to(&address) {
        return true;
    }
    let reason = if is(link, "[role=tab]") {
        Reason::Tab
    } else {
        Reason::Followed
    };
    go(Visit {
        pressed: Some(link.clone()),
        into: says(link, "data-into"),
        ..Visit::to(address, reason)
    });
    true
}

/// Goes back if that leads to this address, so that closing a dialog does not leave an entry
/// behind that opens it again.
fn go_back_to(address: &str) -> bool {
    STATE.with(|state| {
        let previous = state.entry.get().wrapping_sub(1);
        let is_previous = state
            .entries
            .borrow()
            .get(&previous)
            .is_some_and(|entry| entry.address == without_place(address));
        if is_previous && !state.is_going_back.replace(true) {
            attempt(window().history()).and_then(|history| attempt(history.back()));
        }
        is_previous
    })
}

/// A form is about to be sent. Says whether the program sends it, or has a reason not to.
pub fn send(form: &HtmlFormElement, button: Option<HtmlElement>) -> bool {
    if is_for_the_browser(form) || button.as_ref().is_some_and(is_for_the_browser) {
        return false;
    }
    let Some(sending) = Sending::read(form, button.as_ref()) else {
        return false;
    };
    if is_busy(form) {
        return true;
    }
    if is_outdated() && !sending.is_post {
        // The next page brings the new files. A change is still sent from here, because the browser
        // would send it twice, and lose what is typed when no server is there.
        return false;
    }
    let Some(entries) = entries(form, button.as_ref(), &[]) else {
        return false;
    };
    if form.has_attribute("data-stream") {
        if !stream::is_blank(form)
            && let Some(body) = written(&entries)
        {
            stream::ask_for(form, button, sending.address, body.into());
        }
        return true;
    }
    let reason = if sending.is_post {
        Reason::Sent
    } else {
        Reason::Followed
    };
    let Some(visit) = sending.visit(form, entries, reason) else {
        return false;
    };
    go(Visit {
        pressed: button,
        ..visit
    });
    true
}

/// How a form is sent, by its own attributes or by those of the button that sends it.
///
/// They are read as attributes, because a field that is called `action` or `method` hides the
/// form's own.
pub struct Sending {
    pub address: String,
    pub is_post: bool,
    has_files: bool,
}

impl Sending {
    pub fn read(form: &HtmlFormElement, button: Option<&HtmlElement>) -> Option<Self> {
        let setting = |name: &str| {
            let of_button = button.and_then(|button| button.get_attribute(&format!("form{name}")));
            of_button.unwrap_or_else(|| says(form, name))
        };
        let method = setting("method");
        let address = resolve(&setting("action"))?;
        takes_form(&address_bar(), &address, &setting("target"), &method).then(|| Self {
            address,
            is_post: method.eq_ignore_ascii_case("post"),
            has_files: setting("enctype").eq_ignore_ascii_case("multipart/form-data"),
        })
    }

    pub fn visit(self, form: &HtmlFormElement, entries: JsValue, reason: Reason) -> Option<Visit> {
        let (address, body) = if !self.is_post {
            let query = String::from(written(&entries)?.to_string());
            (with_query(&self.address, &query), None)
        } else if self.has_files {
            (self.address, Some(entries))
        } else {
            (self.address, Some(written(&entries)?.into()))
        };
        Some(Visit {
            body,
            form: Some(form.clone()),
            sent: sent(form),
            into: says(form, "data-into"),
            ..Visit::to(address, reason)
        })
    }
}

/// The whole address for what an attribute says. An empty one is the page itself.
pub fn resolve(address: &str) -> Option<String> {
    let here = address_bar();
    if address.is_empty() {
        return Some(without_place(&here));
    }
    attempt(Url::new_with_base(address, &here)).map(|address| address.href())
}

/// Asks for a page that somebody waits for, as soon as nothing on this one would get lost with it.
fn go(visit: Visit) {
    call_off_page();
    saving::leave_for(visit);
}

/// Asks for a page in place of any other that is still on its way.
pub fn go_now(visit: Visit) {
    if visit.into.is_empty() {
        stream::leave();
    }
    put_aside();
    live::finish(visit.form.as_ref());
    somebody_asks(&visit);
    let form = visit.form.as_ref();
    let busy = form.map(|form| Busy::set(form, visit.pressed.as_ref(), visit.is_change()));
    let under_way = UnderWay::new(&visit, busy, Some(Slow::start()));
    let signal = under_way.signal();
    STATE.with(|state| state.awaited.replace(Some(under_way)));
    begin(async move {
        let answer = ask(&visit.address, visit.body.as_ref(), None, signal.as_ref()).await;
        let answer = read(&visit, answer).await;
        let come = STATE.with(|state| has_come(&mut state.awaited.borrow_mut(), &visit));
        if come.is_some() {
            drop(come);
            presence::catch_up();
            if visit.body.is_none() && !saving::is_ready_for(&visit) {
                // Somebody has gone on writing since, and that has to be saved first.
                saving::leave_for(visit);
                return;
            }
            saving::hear(&visit, &answer);
            take_in(&visit, answer).await;
        } else if was_left(&visit) {
            presence::catch_up();
            look_back(&visit, answer).await;
        } else {
            return;
        }
        say_what_came_late().await;
        live::catch_up(true);
        saving::go_on();
    });
}

/// Makes room for something else that somebody waits for.
fn put_aside() {
    call_off_page();
    if let Some(change) = STATE.with(|state| state.awaited.take()) {
        leave_behind(change);
    }
}

/// Nobody wants the page any more that is on its way, because somebody has asked for something else
/// since. A change goes on.
pub fn call_off_page() {
    let is_page = |under_way: &mut UnderWay| under_way.stop.is_some();
    let page = STATE.with(|state| state.awaited.borrow_mut().take_if(is_page));
    if let Some(page) = page {
        page.call_off();
    }
}

/// Somebody goes on to something else before this has its answer. Its form cannot be sent again until
/// that is there, and if nothing was saved they still have to hear of it.
pub fn leave_behind(mut under_way: UnderWay) {
    under_way.slow = None;
    STATE.with(|state| state.left.borrow_mut().push(under_way));
}

/// Says whether an answer that has come is one of those.
pub fn was_left(visit: &Visit) -> bool {
    let left = STATE.with(|state| {
        let mut left = state.left.borrow_mut();
        let place = left.iter().position(|left| left.number == visit.number);
        place.map(|place| left.swap_remove(place))
    });
    left.is_some()
}

/// Does what the answer to a change asks for after somebody has gone on to something else.
async fn look_back(visit: &Visit, answer: Answer) {
    let is_done = matches!(&answer, Answer::Page(page) if page.is_done(visit));
    let is_there = visit.form.as_ref().is_some_and(|form| form.is_connected());
    if is_there && !(is_done && is_awaited()) {
        // Whoever still has the form in front of them waits for this after all, and the next page
        // would take away what was refused, or the question that comes first.
        put_aside();
        take_in(visit, answer).await;
        return;
    }
    let status = answer.status();
    match answer {
        Answer::Page(arrived) if is_done => {
            // Until the next page is there nobody shall take it for unsent.
            empty(&visit.sent);
            STATE.with(|state| state.late.borrow_mut().push(arrived.page));
        }
        _ if status.is_some_and(|status| status < 500) => connection::left_open(),
        _ => {
            connection::lost(true).await;
        }
    }
}

/// Whether somebody waits for another page.
fn is_awaited() -> bool {
    STATE.with(|state| state.awaited.borrow().is_some())
}

/// Says on the page that somebody has gone on to what has become of the changes they did not wait for. It may have been
/// asked for before they were done, so the rest of it comes anew.
async fn say_what_came_late() {
    if is_awaited() {
        return;
    }
    let late = STATE.with(|state| state.late.take());
    for page in &late {
        if let (Some(here), Some(there)) = (named(&document(), MESSAGES), named(page, MESSAGES)) {
            // What is said there already is no older, so it stays.
            let more: js_sys::Array = children(&here)
                .iter()
                .filter_map(|said| attempt(page.import_node_with_deep(said, true)))
                .collect();
            attempt(there.append_with_node(&more));
        }
        super::prepare(page);
        show_part(MESSAGES, page, &Change::default(), None);
    }
    let main = first(&document(), "main[id]").filter(|_| !late.is_empty());
    if let Some(main) = main.filter(|_| !stream::is_arriving(|_| true)) {
        renew(&[main.id()]).await;
    }
}

/// Reads what came back.
pub async fn read(visit: &Visit, answer: Result<Response, JsValue>) -> Answer {
    let Ok(answer) = answer else {
        return Answer::Nothing;
    };
    match read_page(&answer).await {
        Ok(Some(page)) => {
            if files(&page) != files(&document()) {
                STATE.with(|state| state.is_outdated.set(true));
            }
            // An answer does not say which place on the page was asked for.
            let place = visit.address.split_once('#').map(|(_, place)| place);
            let address = match place.filter(|_| !answer.redirected()) {
                Some(place) => format!("{}#{place}", answer.url()),
                None => answer.url(),
            };
            Answer::Page(Arrived {
                address,
                is_redirected: answer.redirected(),
                status: answer.status(),
                page,
            })
        }
        Ok(None) if answer.status() < 500 => Answer::NoPage,
        _ => Answer::Nothing,
    }
}

/// Does what an answer asks for that somebody waited for.
pub async fn take_in(visit: &Visit, answer: Answer) {
    let is_only_asked = visit.body.is_none();
    let sent_by_browser = || {
        // It would show what it gets in the place of the page that alone has a text.
        if let Some(form) = visit.form.as_ref().filter(|form| !saving::has_kept(form)) {
            set(form, "data-plain", "");
        }
    };
    match answer {
        Answer::Page(page) => show(visit, &page),
        Answer::NoPage if is_only_asked => leave_to(&visit.address),
        Answer::NoPage => {
            // Whatever came, asking for it a second time would do the same thing twice. So the
            // browser sends the next press, and shows what it gets.
            sent_by_browser();
            connection::lost(visit.is_change()).await;
        }
        Answer::Nothing => {
            stay();
            // The page stays as it is, with everything that is typed.
            match connection::lost(visit.is_change()).await {
                // The server is there for the question how it is, and not for this one, or the
                // page has no place to say anything. The browser says what it gets, unless
                // somebody has asked for something else by now.
                None | Some(true) if is_only_asked && visit.into.is_empty() => {
                    if visit.number == last() {
                        leave_to(&visit.address);
                    }
                }
                None => sent_by_browser(),
                Some(_) => {}
            }
        }
    }
}

/// Takes in what came for a form that stands beside what somebody is doing, such as a question. A page is only shown
/// when nothing gets lost with the one that is there. What is no page is never left to the browser: it would show it
/// when somebody asks the next time, and they may have typed something by then.
pub async fn take_in_beside(visit: &Visit, answer: Answer) {
    let Answer::Page(arrived) = answer else {
        connection::lost(false).await;
        connection::come_into_view();
        return;
    };
    let written = Fields::note(&document(), &Change::default()).without(&visit.sent);
    let is_only_here = STATE.with(|state| state.is_only_here.get());
    if saving::is_in_the_way_of(visit) {
        // The form that is in the way has words of its own, and they are in the window.
        connection::held_back().await;
    } else if is_only_here || written.are_lost_in(&arrived.page) {
        connection::held_back().await;
        connection::come_into_view();
    } else {
        show(visit, &arrived);
    }
}

/// The page stays. Whoever went back or forward is at the other entry already, so the browser is led to the one of this
/// page again. Going back once more then leads where it should have led before.
pub fn stay() {
    let (shown, entry) = STATE.with(|state| (state.shown_entry.get(), state.entry.get()));
    if let Some(history) = attempt(window().history()).filter(|_| shown != entry) {
        STATE.with(|state| state.entry.set(shown));
        attempt(history.go_with_delta(shown.wrapping_sub(entry).cast_signed()));
    }
}

/// Puts a page on the screen, unless the time is over. Its address and its title can say as much about
/// somebody as the page does.
pub fn show(visit: &Visit, arrived: &Arrived) {
    if presence::is_over() {
        return;
    }
    let page = &arrived.page;
    let is_awaited = visit.reason.is_awaited();
    if is_awaited && visit.body.is_none() && is_outdated() {
        // After a change it would lose the message it carries, so then only the next page brings
        // the new files.
        leave_to(&arrived.address);
        return;
    }
    let is_kept = match &visit.form {
        Some(form) if visit.reason == Reason::Checking => !live::is_only_looked_at(form),
        _ => arrived.status < 400,
    };
    let change = Change {
        form: visit.form.as_ref(),
        // After that the server leads to another page. Whatever else comes back is about what was sent.
        is_done: arrived.is_redirected && is_kept && is_awaited,
        sent: &visit.sent,
        is_kept,
        is_awaited,
        is_another_page: false,
    };
    if is_awaited {
        connection::answered(visit.number);
    }
    let is_part = !visit.into.is_empty() && has_part(&visit.into, page);
    let is_checked = visit.reason == Reason::Checking;
    let is_open = if is_checked {
        // A form that is looked over at its own address gets a page that has what was typed as if the server had it, and
        // no address brings that page again.
        is_kept && !is_part && is_written(&visit.sent)
    } else {
        // What a form that saves itself has open is known without this, and it is over as soon as that is saved.
        let saves = visit.form.as_ref().is_some_and(saving::saves);
        visit.is_change() && !saves && !arrived.is_done(visit)
    };
    let is_the_same = is_part || is_checked;
    STATE.with(|state| {
        let is_only_here = is_open || is_the_same && state.is_only_here.get();
        state.is_only_here.set(is_only_here);
    });
    if is_part {
        super::prepare(page);
        show_part(&visit.into, page, &change, visit.pressed.as_ref());
        return;
    }
    if is_awaited {
        live::start_again();
    }
    let here = shown();
    let there = arrived.address.as_str();
    let is_another_page = visit.reason.starts_at_top(&here, there);
    let arrival = Arrival {
        takes_focus: visit.reason.takes_focus(),
        is_another_page,
        opener: focused().or_else(|| visit.pressed.clone()),
    };
    // Before anything else, because links on the new page are read against the new address.
    arrive_at(
        there,
        visit.reason.history(&here, there, arrived.is_redirected),
    );
    let title = page.title();
    let is_new_title = title != document().title();
    if is_new_title {
        document().set_title(&title);
    }
    if arrival.takes_focus && is_another_page {
        // Before something on the page gets the focus, which brings it into view.
        window().scroll_to_with_x_and_y(0.0, 0.0);
    }
    let change = Change {
        is_another_page,
        ..change
    };
    super::arrive(&arrival, page, &change);
    if !is_kept && visit.form.as_ref().is_some_and(saving::has_kept) {
        saving::hold();
    }
    if visit.reason == Reason::History {
        scroll_back();
    } else if arrival.takes_focus {
        let place = Address::read(there).and_then(|address| address.place);
        if let Some(place) = place.and_then(|place| named(&document(), place)) {
            super::lead(|| dialogs::go_to(&place));
        }
    }
    if is_awaited && is_new_title {
        announce(&title);
    }
}

/// Whether this page and the one that has arrived both have an element.
pub fn has_part(reference: &str, page: &Document) -> bool {
    named(&document(), reference).is_some() && named(page, reference).is_some()
}

/// Brings one element up to date with the page that has arrived.
fn show_part(reference: &str, page: &Document, why: &Change<'_>, pressed: Option<&HtmlElement>) {
    let (Some(old), Some(new)) = (named(&document(), reference), named(page, reference)) else {
        return;
    };
    if presence::is_over() {
        return;
    }
    // Another part of the page may be inside this one and needs the same elements once more.
    let Some(new) = attempt(new.clone_node_with_deep(true)) else {
        return;
    };
    let place = Place::note();
    let opener = focused().or_else(|| pressed.cloned());
    let arrival = Arrival {
        // What comes while somebody types was not opened by anybody.
        opener: opener.filter(|_| why.is_awaited),
        ..Arrival::default()
    };
    super::as_a_whole(|| {
        let fields = Fields::note(&old, why);
        dialogs::open_up();
        change(&old, new.unchecked_ref(), why);
        live::fall_behind(fields.settle(why));
        lists::forget_order(&old);
    });
    super::settle(&arrival, place);
}

/// Whether bringing a part of the page up to date would take away what somebody is writing there.
fn takes_away(reference: &str, page: &Document) -> bool {
    match (named(&document(), reference), named(page, reference)) {
        (Some(old), Some(new)) => Fields::note(&old, &Change::default()).are_lost_in(&new),
        _ => false,
    }
}

/// Asks for the page again although nobody has asked for it, and brings these parts of it up to
/// date.
pub async fn renew(parts: &[String]) {
    let visit = Visit::to(shown(), Reason::Unasked);
    let signal = AbortSignal::timeout_with_u32(PATIENCE);
    let answer = ask(&visit.address, None, Some(UNASKED), Some(&signal)).await;
    let answer = read(&visit, answer).await;
    // Whatever was asked for in the meantime is newer than this.
    if STATE.with(|state| state.count.get()) != visit.number || shown() != visit.address {
        return;
    }
    if let Some(arrived) = to_show(&visit, answer, |_| true).await {
        if parts.iter().all(|part| has_part(part, &arrived.page)) {
            super::prepare(&arrived.page);
            for part in parts {
                if !takes_away(part, &arrived.page) {
                    show_part(part, &arrived.page, &Change::default(), None);
                }
            }
        } else {
            show(&visit, &arrived);
        }
        live::catch_up(false);
    }
}

/// Looks at an answer nobody waited for, and gives back the page if it is to be shown. `fits` says
/// whether what was asked for is in it.
pub async fn to_show(
    visit: &Visit,
    answer: Answer,
    fits: impl Fn(&Document) -> bool,
) -> Option<Arrived> {
    let status = answer.status();
    if let Answer::Page(arrived) = answer {
        let there = &arrived.address;
        let fits = fits(&arrived.page);
        match visit
            .reason
            .fate(&visit.address, there, arrived.status, fits)
        {
            Fate::Shown => return Some(arrived),
            Fate::Followed => {
                leave_to(there);
                return None;
            }
            Fate::Dropped => {}
        }
    }
    if visit.reason == Reason::Unasked || status.is_some_and(|status| status < 500) {
        connection::check().await;
    } else {
        // Whoever typed something would take it for looked over.
        connection::lost(false).await;
    }
    None
}

/// Writes down which page is shown, and does with the address bar what the answer asks for.
fn arrive_at(address: &str, change: History) {
    let Some(history) = attempt(window().history()).filter(|_| change != History::Keep) else {
        return;
    };
    STATE.with(|state| {
        if change == History::Push {
            remember_scroll();
            state.entry.set(state.entry.get().wrapping_add(1));
            attempt(history.push_state_with_url(&state.entry.get().into(), "", Some(address)));
        } else {
            attempt(history.replace_state_with_url(&state.entry.get().into(), "", Some(address)));
        }
        let mut entries = state.entries.borrow_mut();
        let entry = entries.entry(state.entry.get()).or_default();
        if change == History::Push {
            // It takes the place of what was ahead when somebody had gone back.
            entry.scrolled = 0.0;
        }
        entry.address = without_place(address);
        state.shown.replace(entry.address.clone());
        state.shown_entry.set(state.entry.get());
    });
}

/// Writes down how far this page is scrolled, for when somebody comes back to it.
fn remember_scroll() {
    STATE.with(|state| {
        let mut entries = state.entries.borrow_mut();
        // Whoever goes back twice is at another entry while the page before it is still shown.
        let entry = entries.get_mut(&state.entry.get());
        let entry = entry.filter(|entry| entry.address == *state.shown.borrow());
        if let Some(entry) = entry {
            entry.scrolled = window().scroll_y().unwrap_or_default();
        }
    });
}

fn scroll_back() {
    let scrolled = STATE.with(|state| {
        let entries = state.entries.borrow();
        entries.get(&state.entry.get()).map(|entry| entry.scrolled)
    });
    window().scroll_to_with_x_and_y(0.0, scrolled.unwrap_or_default());
}

/// The browser has gone back or forward, or to another place on the page.
pub fn go_through_history() {
    let Some(history) = attempt(window().history()) else {
        return;
    };
    let entry = history.state().ok().and_then(|entry| entry.as_f64());
    let is_same_page = without_place(&address_bar()) == shown();
    STATE.with(|state| {
        state.is_going_back.set(false);
        if let Some(entry) = entry {
            remember_scroll();
            state.entry.set(entry as u32);
        }
    });
    if entry.is_none() {
        // The browser has added this entry itself, for another place on the page.
        STATE.with(|state| state.entry.set(state.entry.get().wrapping_add(1)));
        arrive_at(&address_bar(), History::Replace);
    } else if is_same_page {
        STATE.with(|state| state.shown_entry.set(state.entry.get()));
        scroll_back();
    } else {
        go(Visit::to(address_bar(), Reason::History));
    }
}
