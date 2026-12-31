//! Somebody who uses an app with a browser and without our program in it.

use std::mem::take;
use std::panic::Location;

use axum::body::{Body, to_bytes};
use axum::http::header::{
    ACCEPT_LANGUAGE, CONTENT_TYPE, COOKIE, HOST, LOCATION, ORIGIN, REFERER, SET_COOKIE,
};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, Request, Response, StatusCode};
use ego_tree::NodeId;
use form_urlencoded::Serializer;
use reqwest::Url;
use tower::ServiceExt;

use super::document::{Document, Node, attribute, has, plain, tag};
use super::fail;
use super::jar::Jar;
use super::role::{Named, Role};
use super::server::Server;

/// Where an app stands for a visitor: behind a proxy that speaks https.
const HERE: &str = "https://openrunic.example.org/";

/// More redirects than any browser follows.
const PATIENCE: usize = 20;

/// Somebody with a browser of their own: its cookies, the page that is open, and what was typed into it.
///
/// It does what a browser does **without** our program, so a test that passes also says that the page works before
/// the program is there. What only the program does is tested in a real browser, by `crates/browser-tests`.
/// It has a wide screen, where the navigation is always there.
pub struct Visitor {
    server: Server,
    jar: Jar,
    page: Document,
    here: Url,
    status: StatusCode,
    headers: HeaderMap,
    /// The last thing that was no page: a file.
    file: Option<Vec<u8>>,
    /// Where a link or an answer led that is not on this server.
    elsewhere: Option<Url>,
    /// The names of the fields that they have left since the page was made.
    left: Vec<String>,
    /// What must never arrive in a browser.
    tokens: Vec<String>,
    languages: &'static str,
    /// Whether an answer that can come bit by bit does.
    takes_pieces: bool,
    /// The words after which they stop the next one.
    stops_at: Option<String>,
}

/// Something on a page.
#[derive(Clone, Copy)]
pub struct Element<'a> {
    page: &'a Document,
    node: Node<'a>,
}

type At = &'static Location<'static>;

/// Which elements of a page can be meant at all.
type MayBe<'a> = &'a dyn Fn(&Document, Node) -> bool;

impl Visitor {
    pub(super) fn new(server: Server) -> Self {
        let here = match Url::parse(HERE) {
            Ok(here) => here,
            Err(error) => fail(Location::caller(), error),
        };
        Self {
            server,
            jar: Jar::default(),
            page: Document::read(""),
            here,
            status: StatusCode::OK,
            headers: HeaderMap::new(),
            file: None,
            elsewhere: None,
            left: Vec::new(),
            tokens: Vec::new(),
            languages: "en",
            takes_pieces: false,
            stops_at: None,
        }
    }

    pub(super) fn arrives_with<'a>(&mut self, cookies: impl Iterator<Item = &'a str>, token: &str) {
        let now = self.server.now();
        for cookie in cookies {
            if let Err(why) = self.jar.take(cookie, true, now) {
                fail(Location::caller(), why);
            }
        }
        self.tokens.push(token.to_owned());
    }

    /// Reads these languages from now on, as the browser says it: `es-MX, es;q=0.9`.
    pub fn reads(&mut self, languages: &'static str) {
        self.languages = languages;
    }

    /// Reaches the server at another address from now on: `http://localhost:3000`, without a proxy.
    ///
    /// # Panics
    ///
    /// When it is no address.
    #[track_caller]
    pub fn arrives_at(&mut self, address: &str) {
        match Url::parse(address) {
            Ok(here) => self.here = here,
            Err(error) => fail(Location::caller(), format!("{address}: {error}")),
        }
    }

    /// Has the program in the browser from now on, as far as an answer that comes bit by bit is concerned: it is asked
    /// for like that, and its pieces are put onto the page. Everything else is as it is without the program.
    pub fn takes_pieces(&mut self) {
        self.takes_pieces = true;
    }

    /// Stops the next answer that comes bit by bit as soon as this stands on the page.
    pub fn stops_at(&mut self, text: &str) {
        self.takes_pieces();
        self.stops_at = Some(text.to_owned());
    }

    // Going somewhere.

    /// Types an address into the browser.
    #[track_caller]
    pub fn open(&mut self, address: &str) -> impl Future<Output = ()> {
        let at = Location::caller();
        let address = address.to_owned();
        async move {
            let to = self.resolve(at, &address);
            self.go(at, Sent::typed(to)).await;
        }
    }

    /// Loads the page once more.
    #[track_caller]
    pub fn reload(&mut self) -> impl Future<Output = ()> {
        let at = Location::caller();
        async move {
            let to = self.here.clone();
            self.go(at, Sent::typed(to)).await;
        }
    }

    /// Presses a button, a link, a tab or an option.
    #[track_caller]
    pub fn press<'a>(&'a mut self, what: impl Into<Named<'a>>) -> impl Future<Output = ()> {
        let at = Location::caller();
        let what = what.into();
        async move {
            let node = self.only(at, what, &|page, node| page.is_pressable(node));
            self.press_it(at, node).await;
        }
    }

    /// Presses a button a second time before the answer to the first one is there.
    ///
    /// A browser alone sends the form twice then, and shows the second answer. So the server has both, and nothing may
    /// be recorded twice.
    #[track_caller]
    pub fn press_twice<'a>(&'a mut self, what: impl Into<Named<'a>>) -> impl Future<Output = ()> {
        let at = Location::caller();
        let what = what.into();
        async move {
            let node = self.only(at, what, &|page, node| page.is_pressable(node));
            let (page, here) = (self.page.clone(), self.here.clone());
            self.press_it(at, node).await;
            (self.page, self.here) = (page, here);
            self.press_it(at, node).await;
        }
    }

    /// Presses Enter in a field: the form is sent as if its first button had been pressed.
    #[track_caller]
    pub fn press_enter<'a>(&'a mut self, field: impl Into<Named<'a>>) -> impl Future<Output = ()> {
        let at = Location::caller();
        let field = field.into();
        async move {
            let node = self.only(at, field, &|page, node| page.is_typed_into(node));
            let form = self.page.node(node).and_then(|node| self.page.form(node));
            let Some(form) = form else {
                fail(at, format!("{field} belongs to no form"));
            };
            let first = self.page.fields(form).find(|field| self.page.sends(*field));
            if let Some(first) = first {
                if self.page.disabled(first).is_some() {
                    fail(
                        at,
                        format!("the first button of the form of {field} is disabled"),
                    );
                }
            } else if self
                .page
                .fields(form)
                .filter(|field| self.page.is_typed_into(*field))
                .count()
                > 1
            {
                fail(
                    at,
                    format!("the form of {field} has several fields and no button that sends it"),
                );
            }
            let (form, first) = (form.id(), first.map(|first| first.id()));
            self.submit(at, form, first).await;
        }
    }

    /// Leaves a field of a form that is looked over while somebody fills it in.
    ///
    /// It is the one thing here that the program does and not the browser: it sends the form to the address in its
    /// `data-live`, with the names of the fields that somebody has left. The answer is a whole page, and this shows
    /// all of it. The address stays.
    #[track_caller]
    pub fn leave<'a>(&'a mut self, field: impl Into<Named<'a>>) -> impl Future<Output = ()> {
        let at = Location::caller();
        let field = field.into();
        async move {
            let node = self.only(at, field, &|page, node| page.is_control(node));
            let Some(node) = self.page.node(node) else {
                return;
            };
            let form = self.page.form(node);
            let live = form
                .and_then(|form| attribute(form, "data-live"))
                .filter(|live| !live.is_empty());
            let (Some(form), Some(live)) = (form, live) else {
                fail(
                    at,
                    format!("nobody looks over the form of {field} while somebody fills it in"),
                );
            };
            let to = self.resolve(at, live);
            let mut entries = self.page.entries(form, None);
            self.left.extend(attribute(node, "name").map(str::to_owned));
            entries.extend(
                self.left
                    .iter()
                    .map(|name| ("left".to_owned(), name.clone())),
            );
            let body = Some(written(&entries));
            let sent = Sent {
                method: Method::POST,
                body,
                ..Sent::from(&self.here, to)
            };
            let (here, left) = (self.here.clone(), take(&mut self.left));
            self.go(at, sent).await;
            (self.here, self.left) = (here, left);
        }
    }

    // Filling in.

    /// Types something into a field, in place of what was there.
    #[track_caller]
    pub fn fill<'a>(&mut self, field: impl Into<Named<'a>>, text: &str) {
        let (at, field) = (Location::caller(), field.into());
        let node = self.usable(at, field, &|page, node| page.is_typed_into(node));
        if let Some(found) = self.page.node(node) {
            if has(found, "readonly") {
                fail(at, format!("{field} can only be read"));
            }
            let most = attribute(found, "maxlength").and_then(|most| most.parse().ok());
            if most.is_some_and(|most: usize| text.encode_utf16().count() > most) {
                fail(at, format!("{field} takes fewer letters than that"));
            }
        }
        self.page.write(node, text.to_owned());
        let kept = self.page.node(node).map(|node| self.page.value(node));
        if kept.as_deref() != Some(text) {
            fail(
                at,
                format!("{field} does not take “{text}”: a browser keeps {kept:?}"),
            );
        }
    }

    /// Chooses one of several: in a list, or among the radio buttons of a group.
    #[track_caller]
    pub fn choose<'a>(&mut self, question: impl Into<Named<'a>>, answer: &str) {
        let (at, question) = (Location::caller(), question.into());
        let is_choice = |page: &Document, node: Node| {
            let radio = |node: &Node| page.role(*node) == Some(Role::Radio);
            tag(node) == "select"
                || (tag(node) != "form"
                    && page
                        .role(node)
                        .is_some_and(|role| matches!(role, Role::Group | Role::RadioGroup))
                    && self.page.elements().any(|inside| {
                        radio(&inside) && inside.ancestors().any(|around| around.id() == node.id())
                    }))
        };
        let choice = self.usable(at, question, &is_choice);
        let Some(choice) = self.page.node(choice) else {
            return;
        };
        let options: Vec<_> = if tag(choice) == "select" {
            self.page.options(choice).collect()
        } else {
            let inside = choice.descendants();
            inside
                .filter(|node| self.page.role(*node) == Some(Role::Radio))
                .collect()
        };
        let called = options
            .iter()
            .filter(|option| self.page.name(**option) == plain(answer));
        let called: Vec<_> = called.map(ego_tree::NodeRef::id).collect();
        let [chosen] = called.as_slice() else {
            let names: Vec<_> = options
                .iter()
                .map(|option| self.page.name(*option))
                .collect();
            fail(
                at,
                format!(
                    "{question} has {} times “{answer}” among {names:?}",
                    called.len()
                ),
            );
        };
        self.switch_on(at, *chosen);
    }

    /// Ticks a box, switches something on, or chooses a radio button.
    #[track_caller]
    pub fn tick<'a>(&mut self, field: impl Into<Named<'a>>) {
        let (at, field) = (Location::caller(), field.into());
        let node = self.usable(at, field, &|page, node| {
            matches!(
                page.role(node),
                Some(Role::Checkbox | Role::Radio | Role::Switch)
            )
        });
        if self
            .page
            .node(node)
            .is_some_and(|node| self.page.is_on(node))
        {
            fail(at, format!("{field} is ticked already"));
        }
        self.switch_on(at, node);
    }

    /// Takes the tick out of a box, or switches something off.
    #[track_caller]
    pub fn untick<'a>(&mut self, field: impl Into<Named<'a>>) {
        let (at, field) = (Location::caller(), field.into());
        let node = self.usable(at, field, &|page, node| {
            matches!(page.role(node), Some(Role::Checkbox | Role::Switch))
        });
        if !self
            .page
            .node(node)
            .is_some_and(|node| self.page.is_on(node))
        {
            fail(at, format!("{field} is not ticked"));
        }
        self.page.switch(node, false);
    }

    /// Switches one on, and off what cannot be on at the same time.
    fn switch_on(&mut self, at: At, node: NodeId) {
        let Some(chosen) = self.page.node(node) else {
            return;
        };
        if let Some(why) = self.page.disabled(chosen) {
            fail(at, format!("“{}” is {why}", self.page.name(chosen)));
        }
        let others: Vec<_> = if tag(chosen) == "option" {
            let select = chosen.ancestors().find(|around| tag(*around) == "select");
            let single = select.filter(|select| !has(*select, "multiple"));
            single
                .into_iter()
                .flat_map(|select| self.page.options(select))
                .map(|node| node.id())
                .collect()
        } else if self.page.role(chosen) == Some(Role::Radio) {
            let form = self.page.form(chosen).map(|form| form.id());
            let is_other = |other: &Node| {
                self.page.role(*other) == Some(Role::Radio)
                    && attribute(*other, "name") == attribute(chosen, "name")
                    && self.page.form(*other).map(|form| form.id()) == form
            };
            self.page
                .elements()
                .filter(is_other)
                .map(|other| other.id())
                .collect()
        } else {
            Vec::new()
        };
        for other in others {
            self.page.switch(other, false);
        }
        self.page.switch(node, true);
    }

    // Looking.

    /// The address of the page that is open, without the name of the server.
    #[must_use]
    pub fn address(&self) -> &str {
        let address = self.here.as_str();
        address
            .get(self.here.origin().ascii_serialization().len()..)
            .unwrap_or(address)
    }

    /// The status with which it came, or the file that came after it.
    #[must_use]
    pub fn status(&self) -> u16 {
        self.status.as_u16()
    }

    /// A header with which it came, or the file that came after it.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name)?.to_str().ok()
    }

    /// The file that the last link led to, when it was none that a browser shows.
    #[must_use]
    pub fn file(&self) -> Option<&[u8]> {
        self.file.as_deref()
    }

    /// The address on another server that the last link or answer led to. The visitor does not go there.
    #[must_use]
    pub fn elsewhere(&self) -> Option<&str> {
        self.elsewhere.as_ref().map(Url::as_str)
    }

    /// What the tab of the browser says.
    #[must_use]
    pub fn tab(&self) -> String {
        let title = self.page.elements().find(|node| tag(*node) == "title");
        let title = title.and_then(|title| title.first_child());
        let title = title.and_then(|title| title.value().as_text().map(|text| plain(text)));
        title.unwrap_or_default()
    }

    /// Everything there is to read, in one line.
    #[must_use]
    pub fn text(&self) -> String {
        self.page
            .elements()
            .find(|node| tag(*node) == "body")
            .map(|body| self.page.text(body))
            .unwrap_or_default()
    }

    /// Reads this somewhere on the page.
    #[track_caller]
    pub fn sees(&self, text: &str) {
        if !self.text().contains(&plain(text)) {
            fail(
                Location::caller(),
                format!("“{text}” is not {}", self.on_the_page()),
            );
        }
    }

    /// Does not read this anywhere on the page.
    #[track_caller]
    pub fn does_not_see(&self, text: &str) {
        if self.text().contains(&plain(text)) {
            fail(
                Location::caller(),
                format!("“{text}” is {}", self.on_the_page()),
            );
        }
    }

    /// The one thing on the page that is called so, or the only one of its kind.
    ///
    /// # Panics
    ///
    /// When it is not there, or there more than once.
    #[track_caller]
    pub fn find<'a>(&self, what: impl Into<Named<'a>>) -> Element<'_> {
        let (at, what) = (Location::caller(), what.into());
        let node = self.only(at, what, &|page, node| {
            what.role.is_some() || page.is_control(node)
        });
        match self.page.node(node) {
            Some(node) => Element {
                page: &self.page,
                node,
            },
            None => fail(at, "the page is gone"),
        }
    }

    /// Nothing on the page is called so.
    #[track_caller]
    pub fn finds_no<'a>(&self, what: impl Into<Named<'a>>) {
        let (at, what) = (Location::caller(), what.into());
        let found = self.called(at, what, &|page, node| {
            what.role.is_some() || page.is_control(node)
        });
        if !found.is_empty() {
            fail(at, format!("there is a {what} {}", self.on_the_page()));
        }
    }

    /// Everything of a kind, in the order of the page.
    #[must_use]
    pub fn all(&self, role: Role) -> Vec<Element<'_>> {
        let is_one = |node: &Node| self.page.role(*node) == Some(role) && self.page.is_there(*node);
        let found = self.page.elements().filter(is_one);
        found
            .map(|node| Element {
                page: &self.page,
                node,
            })
            .collect()
    }

    /// What has the cursor when the page arrives.
    #[must_use]
    pub fn focus(&self) -> Option<Element<'_>> {
        let is_it =
            |node: &Node| has(*node, "autofocus") && self.page.out_of_reach(*node).is_none();
        let node = self.page.elements().find(is_it)?;
        Some(Element {
            page: &self.page,
            node,
        })
    }

    fn on_the_page(&self) -> String {
        format!(
            "on the page {} ({}), which says:\n{}",
            self.address(),
            self.status(),
            self.text()
        )
    }

    /// Everything within reach that `what` can mean.
    fn called(&self, at: At, what: Named, may_be: MayBe) -> Vec<Node<'_>> {
        let around = what.within.map(|(role, name)| {
            let outer = Named {
                role: Some(role),
                name: Some(name),
                within: None,
            };
            self.only(at, outer, &|_, _| true)
        });
        self.page
            .elements()
            .filter(|node| {
                what.role
                    .is_none_or(|role| self.page.role(*node) == Some(role))
            })
            .filter(|node| may_be(&self.page, *node))
            .filter(|node| {
                let in_it = |id| node.ancestors().any(|around| around.id() == id);
                around.is_none_or(in_it)
            })
            .filter(|node| what.name.is_none_or(|name| self.is_called(*node, name)))
            .filter(|node| self.page.is_there(*node))
            .collect()
    }

    fn is_called(&self, node: Node, name: &str) -> bool {
        let name = plain(name);
        if self.page.name(node) == name {
            return true;
        }
        self.page.role(node) == Some(Role::Row)
            && node.descendants().any(|cell| {
                let is_cell = matches!(self.page.role(cell), Some(Role::Cell | Role::RowHeader));
                is_cell && self.page.text(cell) == name
            })
    }

    /// The one that `what` means.
    fn only(&self, at: At, what: Named, may_be: MayBe) -> NodeId {
        let mut found = self.called(at, what, may_be);
        // Above a form with mistakes stands a link to each of the fields, which is called like the field and means it.
        let ids = |node: &Node| attribute(*node, "id").map(|id| format!("#{id}"));
        let fields: Vec<_> = found
            .iter()
            .filter(|node| !has(**node, "href"))
            .filter_map(ids)
            .collect();
        found.retain(|node| {
            attribute(*node, "href").is_none_or(|to| fields.iter().all(|field| field != to))
        });
        if let [node] = found.as_slice() {
            return node.id();
        }
        // Two links that lead to the same place are as good as one.
        if let Some((first, others)) = found.split_first() {
            let to = attribute(*first, "href");
            if to.is_some() && others.iter().all(|other| attribute(*other, "href") == to) {
                return first.id();
            }
            let count = found.len();
            let around: Vec<_> = found
                .iter()
                .map(|node| {
                    let around = node
                        .parent()
                        .map(|around| self.page.text(around))
                        .unwrap_or_default();
                    format!("in “{around}”")
                })
                .collect();
            fail(
                at,
                format!(
                    "there are {count} of {what}: {}. Say which with a `Role` or `within`",
                    around.join(", ")
                ),
            );
        }
        let all: Vec<_> = self
            .page
            .elements()
            .filter(|node| {
                what.role
                    .is_none_or(|role| self.page.role(*node) == Some(role))
            })
            .filter(|node| may_be(&self.page, *node))
            .collect();
        let hidden = all
            .iter()
            .find(|node| what.name.is_none_or(|name| self.is_called(**node, name)));
        if let Some(why) = hidden.and_then(|node| self.page.out_of_reach(*node)) {
            fail(at, format!("{what} is {why}, {}", self.on_the_page()));
        }
        let within_reach = all.into_iter().filter(|node| self.page.is_there(*node));
        let names: Vec<_> = within_reach
            .map(|node| format!("“{}”", self.page.name(node)))
            .collect();
        let others = if names.is_empty() {
            String::new()
        } else {
            format!(", only {},", names.join(", "))
        };
        fail(
            at,
            format!("there is no {what}{others} {}", self.on_the_page()),
        );
    }

    /// The same, when it can be used.
    fn usable(&self, at: At, what: Named, may_be: MayBe) -> NodeId {
        let node = self.only(at, what, may_be);
        if let Some(why) = self
            .page
            .node(node)
            .and_then(|node| self.page.disabled(node))
        {
            fail(at, format!("{what} is {why}"));
        }
        node
    }

    // What the browser does.

    async fn press_it(&mut self, at: At, id: NodeId) {
        let Some(node) = self.page.node(id) else {
            return;
        };
        let name = self.page.name(node);
        if let Some(why) = self.page.disabled(node) {
            fail(at, format!("“{name}” is {why}"));
        }
        if let Some(href) = attribute(node, "href") {
            let to = self.resolve(at, href);
            let mut place = to.clone();
            place.set_fragment(None);
            let mut here = self.here.clone();
            here.set_fragment(None);
            // To another place on the same page a browser only moves.
            if to.fragment().is_some() && place == here {
                self.here = to;
                return;
            }
            let sent = Sent::from(&self.here, to);
            return self.go(at, sent).await;
        }
        if tag(node) == "summary" {
            if let Some(details) = node.parent() {
                let (details, is_open) = (details.id(), self.page.is_open(details));
                self.page.open(details, !is_open);
            }
            return;
        }
        let does = |name: &str| {
            attribute(node, name)
                .unwrap_or_default()
                .to_ascii_lowercase()
        };
        let (target, does) = match (
            attribute(node, "popovertarget"),
            attribute(node, "commandfor"),
        ) {
            (Some(target), _) => (target, does("popovertargetaction")),
            (None, Some(target)) => (target, does("command")),
            (None, None) if self.page.sends(node) => {
                let Some(form) = self.page.form(node) else {
                    fail(
                        at,
                        format!("“{name}” would send a form, and belongs to none"),
                    );
                };
                let form = form.id();
                return self.submit(at, form, Some(id)).await;
            }
            (None, None) => fail(
                at,
                format!("nothing happens at “{name}” without the program in the browser"),
            ),
        };
        let Some(target) = self.page.by_id(target) else {
            fail(at, format!("“{name}” opens #{target}, which is not there"));
        };
        let is_open = self.page.out_of_reach(target).is_none();
        let opens = match does.as_str() {
            "show" | "show-modal" | "show-popover" => true,
            "hide" | "hide-popover" | "close" | "request-close" => false,
            _ => !is_open,
        };
        let target = target.id();
        self.page.open(target, opens);
    }

    /// Sends a form, by the button that was pressed.
    async fn submit(&mut self, at: At, form: NodeId, pressed: Option<NodeId>) {
        let Some(form) = self.page.node(form) else {
            return;
        };
        let pressed = pressed.and_then(|pressed| self.page.node(pressed));
        // The button can say something else than the form.
        let said = |own: &str, name: &str| {
            let by_button = pressed.and_then(|pressed| attribute(pressed, own));
            by_button
                .or_else(|| attribute(form, name))
                .unwrap_or_default()
                .to_owned()
        };
        let is_checked = !has(form, "novalidate")
            && !pressed.is_some_and(|pressed| has(pressed, "formnovalidate"));
        if let Some(why) = self.page.refusal(form).filter(|_| is_checked) {
            fail(
                at,
                format!("the browser does not send the form, because of {why}"),
            );
        }
        let kind = said("formenctype", "enctype");
        if !matches!(kind.as_str(), "" | "application/x-www-form-urlencoded") {
            fail(at, format!("this visitor cannot send a form as {kind}"));
        }
        let content = written(&self.page.entries(form, pressed));
        let takes_pieces = self.takes_pieces && has(form, "data-stream");
        let mut to = match said("formaction", "action") {
            none if none.is_empty() => self.here.clone(),
            action => self.resolve(at, &action),
        };
        match said("formmethod", "method").to_ascii_lowercase().as_str() {
            "post" => {
                let body = Some(content);
                let sent = Sent {
                    method: Method::POST,
                    body,
                    takes_pieces,
                    ..Sent::from(&self.here, to)
                };
                if takes_pieces {
                    let form = form.id();
                    self.page.empty(form);
                }
                self.go(at, sent).await;
            }
            "dialog" => {
                let dialog = form
                    .ancestors()
                    .find(|around| tag(*around) == "dialog")
                    .map(|node| node.id());
                if let Some(dialog) = dialog {
                    self.page.open(dialog, false);
                }
            }
            _ => {
                to.set_query(Some(&content));
                to.set_fragment(None);
                let sent = Sent::from(&self.here, to);
                self.go(at, sent).await;
            }
        }
    }

    fn resolve(&self, at: At, address: &str) -> Url {
        match self.here.join(address) {
            Ok(to) => to,
            Err(error) => fail(at, format!("“{address}” leads nowhere: {error}")),
        }
    }

    /// Sends a request and follows where the answers lead, until there is a page.
    async fn go(&mut self, at: At, mut sent: Sent) {
        self.elsewhere = None;
        self.file = None;
        for _ in 0..PATIENCE {
            if sent.to.origin() != self.here.origin() {
                self.elsewhere = Some(sent.to);
                return;
            }
            let answer = self.ask(at, &sent).await;
            let status = answer.status();
            let to = answer
                .headers()
                .get(LOCATION)
                .filter(|_| status.is_redirection());
            if let Some(to) = to {
                let to = String::from_utf8_lossy(to.as_bytes()).into_owned();
                let mut to = match sent.to.join(&to) {
                    Ok(to) => to,
                    Err(error) => fail(at, format!("{} leads to “{to}”: {error}", sent.to)),
                };
                if to.fragment().is_none() {
                    to.set_fragment(sent.to.fragment());
                }
                let keeps = matches!(
                    status,
                    StatusCode::TEMPORARY_REDIRECT | StatusCode::PERMANENT_REDIRECT
                );
                sent.to = to;
                if !keeps && sent.method == Method::POST {
                    sent.method = Method::GET;
                    sent.body = None;
                }
                continue;
            }
            // Nothing to show: the page stays.
            if status == StatusCode::NO_CONTENT {
                return;
            }
            let (parts, body) = answer.into_parts();
            self.status = status;
            self.headers = parts.headers;
            let kind = self.header("content-type").unwrap_or_default();
            // A browser puts a file into its folder, and the page stays.
            if !kind.starts_with("text/html") {
                self.file = Some(body);
                return;
            }
            let body = String::from_utf8_lossy(&body);
            if self.header("x-openrunic-stream").is_some() {
                let stops_at = self.stops_at.take();
                if let Err(why) = self.page.take(&body, stops_at.as_deref()) {
                    fail(at, why);
                }
            } else {
                self.page = Document::read(&body);
                self.left.clear();
                self.here = sent.to;
            }
            let problems = self.page.problems();
            if !problems.is_empty() {
                let problems = problems.join("\n  ");
                fail(
                    at,
                    format!(
                        "{} has something that no page may have:\n  {problems}",
                        self.address()
                    ),
                );
            }
            return;
        }
        fail(
            at,
            format!("there is no end to the redirects at {}", sent.to),
        );
    }

    async fn ask(&mut self, at: At, sent: &Sent) -> Response<Vec<u8>> {
        let mut address = sent.to.clone();
        address.set_fragment(None);
        let address = address.as_str();
        let path = address
            .get(sent.to.origin().ascii_serialization().len()..)
            .unwrap_or(address);
        let mut request = Request::builder()
            .method(sent.method.clone())
            .uri(path)
            .header("sec-fetch-dest", "document")
            .header("sec-fetch-mode", "navigate")
            .header("sec-fetch-user", "?1")
            .header(
                "sec-fetch-site",
                if sent.before.is_some() {
                    "same-origin"
                } else {
                    "none"
                },
            );
        if let Some(before) = &sent.before {
            request = request.header(REFERER, before.as_str());
        }
        if sent.takes_pieces {
            request = request.header("x-openrunic-stream", "1");
        }
        if sent.method == Method::POST {
            request = request
                .header(ORIGIN, self.here.origin().ascii_serialization())
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded");
        }
        match request.body(sent.body.clone().unwrap_or_default().into()) {
            Ok(request) => self.exchange(at, request).await,
            Err(error) => fail(at, format!("{path} cannot be asked for: {error}")),
        }
    }

    /// Sends any request at all from this browser, with its cookies, and keeps the cookies of the answer. The page
    /// that is open stays. It is for what no page of ours does: a forged form, a header that somebody made up.
    #[track_caller]
    pub fn send(
        &mut self,
        request: Request<impl Into<Body>>,
    ) -> impl Future<Output = Response<Vec<u8>>> {
        let at = Location::caller();
        let request = request.map(Into::into);
        async move { self.exchange(at, request).await }
    }

    async fn exchange(&mut self, at: At, mut request: Request<Body>) -> Response<Vec<u8>> {
        let is_https = self.here.scheme() == "https";
        let now = self.server.now();
        let headers = request.headers_mut();
        let host = self.here.host_str().unwrap_or_default();
        let host = match self.here.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_owned(),
        };
        let mut say = |name: HeaderName, value: &str| {
            if let (false, Ok(value)) = (headers.contains_key(&name), HeaderValue::from_str(value))
            {
                headers.insert(name, value);
            }
        };
        say(HOST, &host);
        say(ACCEPT_LANGUAGE, self.languages);
        if is_https {
            say(HeaderName::from_static("x-forwarded-proto"), "https");
        }
        if let Some(cookies) = self.jar.header(is_https, now) {
            say(COOKIE, &cookies);
        }
        let router = self.server.router.clone();
        let answer = match router.oneshot(request).await {
            Ok(answer) => answer,
            Err(never) => match never {},
        };
        let (parts, body) = answer.into_parts();
        let body = to_bytes(body, usize::MAX)
            .await
            .map(|body| body.to_vec())
            .unwrap_or_default();
        for cookie in parts.headers.get_all(SET_COOKIE) {
            let cookie = cookie.to_str().unwrap_or_default();
            if let Err(why) = self.jar.take(cookie, is_https, now) {
                fail(at, why);
            }
        }
        let said = format!("{:?} {}", parts.headers, String::from_utf8_lossy(&body));
        if self.tokens.iter().any(|token| said.contains(token)) {
            fail(at, "the token of whoever is signed in is in the answer");
        }
        Response::from_parts(parts, body)
    }

    /// The cookies that this browser has, by name and value.
    #[must_use]
    pub fn cookies(&self) -> Vec<(String, String)> {
        self.jar.all()
    }

    /// Puts a cookie into this browser, as somebody else on the same host or at the keyboard could.
    pub fn plant(&mut self, name: &str, value: &str) {
        self.jar.put(name, value);
    }
}

/// One request of a browser.
struct Sent {
    method: Method,
    to: Url,
    /// The page that it comes from. `None` when somebody typed the address.
    before: Option<Url>,
    body: Option<String>,
    /// Whether the answer may come bit by bit.
    takes_pieces: bool,
}

impl Sent {
    fn typed(to: Url) -> Self {
        Self {
            method: Method::GET,
            to,
            before: None,
            body: None,
            takes_pieces: false,
        }
    }

    fn from(page: &Url, to: Url) -> Self {
        let mut page = page.clone();
        page.set_fragment(None);
        Self {
            before: Some(page),
            ..Self::typed(to)
        }
    }
}

/// What a form sends, as the body of a request or behind the question mark.
fn written(entries: &[(String, String)]) -> String {
    let mut content = Serializer::new(String::new());
    for (name, value) in entries {
        content.append_pair(&with_line_ends(name), &with_line_ends(value));
    }
    content.finish()
}

/// Every end of a line as a browser sends it.
fn with_line_ends(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}

impl Element<'_> {
    /// What a screen reader calls it.
    #[must_use]
    pub fn name(&self) -> String {
        self.page.name(self.node)
    }

    /// What it says after that: the hint, or what is wrong.
    #[must_use]
    pub fn description(&self) -> String {
        self.page.description(self.node)
    }

    /// Everything there is to read in it.
    #[must_use]
    pub fn text(&self) -> String {
        self.page.text(self.node)
    }

    /// This can be read in it.
    #[track_caller]
    pub fn says(&self, text: &str) {
        let own = self.text();
        if !own.contains(&plain(text)) {
            fail(
                Location::caller(),
                format!("it does not say “{text}”, but “{own}”"),
            );
        }
    }

    /// What is in the field, as the form sends it.
    #[must_use]
    pub fn value(&self) -> String {
        self.page.value(self.node)
    }

    /// What is chosen in a list, by the label that somebody reads.
    #[must_use]
    pub fn chosen(&self) -> String {
        self.page.chosen(self.node)
    }

    /// Whether the box is ticked, the switch on, or the option chosen.
    #[must_use]
    pub fn is_on(&self) -> bool {
        self.page.is_on(self.node)
            || attribute(self.node, "aria-pressed") == Some("true")
            || attribute(self.node, "aria-selected") == Some("true")
    }

    /// Whether it is there and cannot be used.
    #[must_use]
    pub fn is_disabled(&self) -> bool {
        self.page.disabled(self.node).is_some()
    }

    /// What is wrong with the field, when something is.
    #[must_use]
    pub fn mistake(&self) -> Option<String> {
        let is_wrong = attribute(self.node, "aria-invalid") == Some("true");
        is_wrong.then(|| self.description())
    }

    /// An attribute, for what nobody sees and the program in the browser needs.
    #[must_use]
    pub fn attribute(&self, name: &str) -> Option<&str> {
        attribute(self.node, name)
    }

    /// Everything of a kind that stands in it.
    #[must_use]
    pub fn all(&self, role: Role) -> Vec<Self> {
        let is_one = |node: &Node| self.page.role(*node) == Some(role) && self.page.is_there(*node);
        let inside = self.node.descendants().skip(1).filter(is_one);
        inside
            .map(|node| Self {
                page: self.page,
                node,
            })
            .collect()
    }

    /// The rows of a table, each as the texts of its cells. The heading is not one of them.
    #[must_use]
    pub fn rows(&self) -> Vec<Vec<String>> {
        let rows = self.all(Role::Row).into_iter();
        let cells = rows.map(|row| {
            let cells = row
                .node
                .children()
                .filter(|cell| matches!(tag(*cell), "td" | "th"));
            cells
                .map(|cell| (tag(cell), self.page.text(cell)))
                .collect::<Vec<_>>()
        });
        cells
            .filter(|cells| cells.iter().any(|(tag, _)| *tag == "td"))
            .map(|cells| cells.into_iter().map(|(_, text)| text).collect())
            .collect()
    }
}
