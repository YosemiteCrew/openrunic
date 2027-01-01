//! Forms that answer while somebody types.

pub mod saving;

use std::cell::RefCell;

use wasm_bindgen::JsCast;
use web_sys::{Document, HtmlElement, HtmlFormElement};

use super::asking::{UNASKED, ask, entries};
use super::connection;
use super::fields::{self, Field};
use super::marks::{Slow, is_busy};
use super::page::{Timer, all, begin, document, is, says};
use super::visit::{self, Answer, Sending, UnderWay, Visit, has_come};
use crate::navigation::Reason;

/// How long after the last key a form asks, in milliseconds.
const PAUSE: f64 = 200.0;

/// What nobody can write into now. An answer about it could take away the dialog in front of it.
const OUT_OF_REACH: &str = "[inert], [inert] *, dialog:not([open]) *";

/// A form that answers while somebody types.
struct Live {
    form: HtmlFormElement,
    /// The names of the fields somebody has been in and left since the page came.
    left: Vec<String>,
    waiting: Option<Timer>,
    under_way: Option<UnderWay>,
    /// Whether somebody has typed something that the page on the screen is no answer to.
    is_behind: bool,
    /// Whether the last answer to a form that saves itself did not say that it is saved.
    is_in_trouble: bool,
    /// A change that waits for the one before it. Two at once could reach the server in the wrong
    /// order.
    next: Option<Visit>,
}

impl Live {
    fn new(form: &HtmlFormElement) -> Self {
        Self {
            form: form.clone(),
            left: Vec::new(),
            waiting: None,
            under_way: None,
            is_behind: false,
            is_in_trouble: false,
            next: None,
        }
    }

    /// Whether an answer about it is still to come.
    fn is_on_its_way(&self) -> bool {
        self.waiting.is_some() || self.under_way.is_some() || is_busy(&self.form)
    }
}

thread_local! {
    static LIVE: RefCell<Vec<Live>> = const { RefCell::new(Vec::new()) };
}

/// Looks at all of them. One that has gone with its page is forgotten when nothing of it is on its way
/// any more, so that nobody sends what is in it a second time.
fn look<T>(at: impl FnOnce(&mut Vec<Live>) -> T) -> T {
    LIVE.with_borrow_mut(|every| {
        every.retain(|live| {
            live.form.is_connected() || live.under_way.is_some() || live.next.is_some()
        });
        at(every)
    })
}

fn with<T>(form: &HtmlFormElement, act: impl FnOnce(&mut Live) -> T) -> T {
    look(|every| {
        let known = every.iter().position(|live| live.form == *form);
        let mut live = match known {
            Some(place) => every.swap_remove(place),
            None => Live::new(form),
        };
        let result = act(&mut live);
        every.push(live);
        result
    })
}

fn forms(which: impl Fn(&Live) -> bool) -> Vec<HtmlFormElement> {
    look(|every| {
        let which = every.iter().filter(|live| which(live));
        which.map(|live| live.form.clone()).collect()
    })
}

/// The form a field belongs to, if it answers while somebody types.
pub fn form_of(field: &Field) -> Option<HtmlFormElement> {
    field.form().filter(|form| form.has_attribute("data-live"))
}

/// Whether a form is looked over at an address of its own.
pub fn is_looked_over(form: &HtmlFormElement) -> bool {
    !says(form, "data-live").is_empty()
}

/// Whether nothing of what was typed counts until the form itself is sent. A form that asks the address
/// it is sent to gets the page for it instead, such as a list that is searched.
pub fn is_only_looked_at(form: &HtmlFormElement) -> bool {
    is_looked_over(form) && says(form, "data-live") != says(form, "action")
}

/// Why a form is sent while somebody types.
fn reason(form: &HtmlFormElement) -> Reason {
    if is_looked_over(form) {
        Reason::Checking
    } else if says(form, "method").eq_ignore_ascii_case("post") {
        Reason::Switched
    } else {
        Reason::Typing
    }
}

/// Whether the server keeps what this form sends while somebody types.
fn is_kept(form: &HtmlFormElement) -> bool {
    reason(form) == Reason::Switched
}

/// Whether somebody has typed something in this form that it has no answer to yet.
pub fn is_behind(form: &HtmlFormElement) -> bool {
    forms(|live| live.is_behind).contains(form)
}

/// Whether one of these forms waits for an answer.
pub fn is_under_way() -> bool {
    !forms(|live| live.under_way.is_some()).is_empty()
}

/// Somebody typed or picked something in a form that answers while they do.
pub fn answer_while_typing(form: &HtmlFormElement, is_picked: bool) {
    let pause = if is_picked { 0.0 } else { PAUSE };
    let sending = form.clone();
    let timer = Timer::after(pause, move || send(&sending, true));
    with(form, |live| {
        live.waiting = timer;
        live.is_behind = true;
    });
    saving::watch(form);
}

/// The program begins on a page that somebody may be using already. What they have typed or picked is asked,
/// because the page is no answer to it. What the server would keep is not sent: a browser also puts back what was
/// in a field when somebody was here before.
pub fn take_over() {
    for form in all(&document(), "form[data-live]") {
        let form: HtmlFormElement = form.unchecked_into();
        if !is_kept(&form) && fields::is_written(&fields::sent(&form)) {
            with(&form, |live| live.is_behind = true);
        }
    }
    catch_up(true);
}

/// Something that somebody has typed still stands in these forms, and the rest of the page has come
/// anew. What was found when they were looked over has gone with the page before.
pub fn fall_behind(forms: Vec<HtmlFormElement>) {
    for form in forms.iter().filter(|form| is_only_looked_at(form)) {
        with(form, |live| live.is_behind = true);
    }
}

/// Somebody left a field of a form that is looked over while they fill it in.
pub fn leave_field(form: &HtmlFormElement, field: &Field) {
    let name = says(field, "name");
    let has_to_ask = with(form, |live| {
        if !name.is_empty() && !live.left.contains(&name) {
            live.left.push(name);
            live.is_behind = true;
            return true;
        }
        live.waiting.is_some()
    });
    if has_to_ask {
        send(form, true);
    }
}

/// Somebody goes on to something else. A question whose answer would only be looked at is over, and so
/// is everything about `sent`, a form that is being sent as a whole.
pub fn finish(sent: Option<&HtmlFormElement>) {
    let over = look(|every| {
        let mut over = Vec::new();
        for live in every {
            let is_sent = sent == Some(&live.form);
            if is_sent || !is_kept(&live.form) {
                live.waiting = None;
                live.next = None;
                live.is_behind &= !is_sent;
                over.extend(live.under_way.take());
            }
        }
        over
    });
    over.into_iter().for_each(UnderWay::call_off);
}

/// Another page is about to come. Nobody has been in its fields yet.
pub fn start_again() {
    save(|live| live.is_behind);
    let left = look(|every| {
        let left = every.iter_mut().filter_map(|live| {
            live.left.clear();
            live.waiting = None;
            live.under_way.take()
        });
        left.collect::<Vec<_>>()
    });
    left.into_iter().for_each(visit::leave_behind);
}

/// Sends at once what the server does not have yet of these forms, unless it is on its way already.
fn save(which: impl Fn(&Live) -> bool) {
    let has_to_go = |live: &Live| {
        let is_open = live.is_behind || live.is_in_trouble;
        let has_gone = live.waiting.is_none() && live.is_on_its_way();
        is_open && !has_gone && is_kept(&live.form)
    };
    for form in forms(|live| has_to_go(live) && which(live)) {
        send(&form, true);
    }
}

/// Asks again for every form that has no answer yet to what somebody has typed, because it could not
/// be asked before or nobody answered. `is_asked` says whether they typed it just now. Otherwise the
/// server is back, and what it said before may not be true any more.
pub fn catch_up(is_asked: bool) {
    let is_open = |live: &Live| live.is_behind || (live.is_in_trouble && !is_asked);
    for form in forms(|live| is_open(live) && !live.is_on_its_way()) {
        if !is(&form, OUT_OF_REACH) {
            send(&form, is_asked);
        }
    }
}

/// Asks what a form asks while somebody types, or sends what it sends at once.
fn send(form: &HtmlFormElement, is_asked: bool) {
    let left = with(form, |live| {
        live.waiting = None;
        live.left.clone()
    });
    // The answer to the whole form comes first, and then `catch_up` asks this.
    if !is_busy(form)
        && let Some(visit) = question(form, left)
    {
        start(form, visit, is_asked);
    }
}

/// What such a form asks, and nothing for one that the server has made an ordinary form of in the
/// meantime: that one is only sent when somebody presses its button.
fn question(form: &HtmlFormElement, left: Vec<String>) -> Option<Visit> {
    let mut sending = Sending::read(form, None).filter(|_| form.has_attribute("data-live"))?;
    let reason = reason(form);
    let mut more = Vec::new();
    if reason == Reason::Checking {
        sending.address = visit::resolve(&says(form, "data-live"))?;
        more.extend(left.into_iter().map(|name| ("left", name)));
    }
    sending.visit(form, entries(form, None, &more)?, reason)
}

fn start(form: &HtmlFormElement, visit: Visit, is_asked: bool) {
    let is_change = visit.reason == Reason::Switched;
    let saves = saving::saves(form);
    let visit = with(form, |live| {
        // A change is never sent a second time by itself, unless it is a draft.
        live.is_behind &= !is_change || saves;
        if is_change && live.under_way.is_some() {
            live.next = Some(visit);
            return None;
        }
        Some(visit)
    });
    let Some(visit) = visit else { return };
    if is_asked && visit.reason == Reason::Typing && visit.into.is_empty() {
        // It leads to another page as a link does, and the last one counts.
        visit::call_off_page();
    }
    // Whoever switched something waits to see whether it is so now. Whoever writes a text does not.
    let under_way = UnderWay::new(&visit, None, (is_change && !saves).then(Slow::start));
    let signal = under_way.signal();
    // Only the last answer counts.
    let before = with(form, |live| live.under_way.replace(under_way));
    before.into_iter().for_each(UnderWay::call_off);
    if is_asked {
        visit::somebody_asks(&visit);
    }
    let header = (!is_asked).then_some(UNASKED);
    let form = form.clone();
    begin(async move {
        let answer = ask(&visit.address, visit.body.as_ref(), header, signal.as_ref()).await;
        let answer = visit::read(&visit, answer).await;
        take_in(&form, &visit, answer).await;
        saving::go_on();
    });
}

async fn take_in(form: &HtmlFormElement, visit: &Visit, answer: Answer) {
    let come = with(form, |live| has_come(&mut live.under_way, visit));
    if come.is_none() && !visit::was_left(visit) {
        return;
    }
    let is_wanted = come.is_some() && form.is_connected();
    drop(come);
    saving::hear(visit, &answer);
    let is_change = visit.reason == Reason::Switched;
    let saves = saving::saves(form);
    let status = answer.status();
    let (next, has_typed) = with(form, |live| (live.next.take(), live.waiting.is_some()));
    if let Some(next) = next {
        start(form, next, true);
    } else if !is_wanted {
        match answer {
            Answer::Page(late) if saves && saving::is_kept_anew(&late.page) => {
                visit::show(visit, &late);
            }
            _ if is_change && status.is_none_or(|status| status >= 400) => {
                connection::lost(true).await;
            }
            _ => {}
        }
    } else if has_typed && (saves || status == Some(401)) {
        // The page that has come may have no place for what was typed since.
        send(form, true);
    } else if status.is_none() && saves {
        // The form says itself that this may not be saved, and it is sent again.
        connection::lost(false).await;
    } else if status.is_none() && is_change {
        visit::take_in(visit, answer).await;
    } else {
        let fits = |page: &Document| fits(visit, form, page);
        if let Some(arrived) = visit::to_show(visit, answer, fits).await {
            visit::show(visit, &arrived);
        }
        if status.is_some_and(|status| status < 500) {
            with(form, |live| live.is_behind = live.waiting.is_some());
        }
    }
}

/// Whether what was asked for is in the answer: the form somebody is typing into, or the part of the
/// page it fills.
fn fits(visit: &Visit, form: &HtmlFormElement, page: &Document) -> bool {
    let is_it = |new: &HtmlElement| {
        let is_same = |attribute: &str| says(new, attribute) == says(form, attribute);
        is_same("id") && is_same("action")
    };
    match visit.into.as_str() {
        "" => all(page, "form").iter().any(is_it),
        part => visit::has_part(part, page),
    }
}
