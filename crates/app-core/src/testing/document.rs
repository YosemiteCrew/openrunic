//! A page the way a browser and a screen reader understand it.
//!
//! What something is called follows "Accessible Name and Description Computation 1.2", and what a form sends
//! follows the section "Form submission" of the HTML standard. Where a browser is lenient and somebody
//! would be left without a name or a label, this is not.

use std::collections::{HashMap, HashSet};
use std::iter;

use ego_tree::{NodeId, NodeMut, NodeRef};
use scraper::Html;
use scraper::node::{Element, Node as Content};

use super::role::Role;

/// Anything on the page: an element, or a text.
pub(super) type Node<'a> = NodeRef<'a, Content>;

/// A page, and what somebody has done to it since it arrived.
#[derive(Clone)]
pub(super) struct Document {
    html: Html,
    /// The elements in the order of the page. What stands in a `template` is not on the page.
    elements: Vec<NodeId>,
    /// The first element with each id, which is the one a browser finds.
    ids: HashMap<String, NodeId>,
    /// What covers the page while it is open, in the order of the page. Whether something can be reached is asked
    /// about every element, so the page is not searched for this each time.
    covers: Vec<NodeId>,
    /// What was typed into a field.
    typed: HashMap<NodeId, String>,
    /// Boxes, options and radio buttons that were switched on or off.
    switched: HashMap<NodeId, bool>,
    /// Dialogs, menus and details that were opened or closed.
    opened: HashMap<NodeId, bool>,
}

/// Elements that say nothing to anybody.
const SILENT: [&str; 8] = [
    "datalist", "head", "link", "meta", "noscript", "script", "style", "template",
];

/// Elements that stand in a line of text. Between two others there is a gap, between two of these there is none:
/// `<span>1</span><span>2</span>` reads "12".
const INLINE: [&str; 34] = [
    "a", "abbr", "b", "bdi", "bdo", "cite", "code", "data", "del", "dfn", "em", "i", "img",
    "input", "ins", "kbd", "label", "mark", "output", "path", "q", "s", "samp", "select", "small",
    "span", "strong", "sub", "sup", "svg", "time", "u", "var", "wbr",
];

pub(super) fn element<'a>(node: Node<'a>) -> Option<&'a Element> {
    node.value().as_element()
}

/// The name of the element, such as `button`.
pub(super) fn tag<'a>(node: Node<'a>) -> &'a str {
    element(node).map_or("", Element::name)
}

pub(super) fn attribute<'a>(node: Node<'a>, name: &str) -> Option<&'a str> {
    element(node)?.attr(name)
}

/// Whether an attribute that is there or not is there.
pub(super) fn has(node: Node, name: &str) -> bool {
    attribute(node, name).is_some()
}

/// The kind of an `input`, in small letters. One that nobody knows is a line of text.
fn kind(node: Node) -> String {
    let kind = attribute(node, "type")
        .unwrap_or("text")
        .to_ascii_lowercase();
    let known = [
        "button",
        "checkbox",
        "color",
        "date",
        "datetime-local",
        "email",
        "file",
        "hidden",
        "image",
        "month",
        "number",
        "password",
        "radio",
        "range",
        "reset",
        "search",
        "submit",
        "tel",
        "text",
        "time",
        "url",
        "week",
    ];
    if known.contains(&kind.as_str()) {
        kind
    } else {
        "text".to_owned()
    }
}

/// Whether it is a menu that a narrow screen folds away and a wide one always shows, which is what whoever
/// tests a page has: the navigation of the app, and the one of the public pages.
fn is_beside_the_page(node: Node) -> bool {
    node.descendants().any(|inside| tag(inside) == "nav")
}

/// The element and everything around it.
fn upwards(node: Node) -> impl Iterator<Item = Node> {
    iter::once(node).chain(node.ancestors())
}

/// White space as it is read: a gap is a gap, however wide.
pub(super) fn plain(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How a name is being put together at the moment.
#[derive(Clone, Copy, Default)]
struct Naming {
    /// Whether this is a part of the name of something else. Everything in it counts then.
    is_part: bool,
    /// Whether `aria-labelledby` led here. It is followed once and not from there to a third.
    is_labelling: bool,
    /// Whether hidden things count, because the label itself is hidden.
    counts_hidden: bool,
}

/// Puts a copy of everything in `from` behind what is in `into`.
fn copy(from: Node, into: &mut NodeMut<Content>) {
    for child in from.children() {
        copy(child, &mut into.append(child.value().clone()));
    }
}

impl Document {
    pub fn read(html: &str) -> Self {
        let mut page = Self {
            html: Html::parse_document(html),
            elements: Vec::new(),
            ids: HashMap::new(),
            covers: Vec::new(),
            typed: HashMap::new(),
            switched: HashMap::new(),
            opened: HashMap::new(),
        };
        page.look_around();
        page
    }

    /// Finds out what is on the page now.
    fn look_around(&mut self) {
        self.elements.clear();
        self.ids.clear();
        self.covers.clear();
        let mut waiting = vec![self.html.tree.root()];
        while let Some(node) = waiting.pop() {
            if element(node).is_some() {
                self.elements.push(node.id());
            }
            if tag(node) != "template" {
                let children: Vec<_> = node.children().collect();
                waiting.extend(children.into_iter().rev());
            }
        }
        for id in &self.elements {
            let node = self.html.tree.get(*id);
            if let Some(name) = node.and_then(|node| attribute(node, "id")) {
                self.ids.entry(name.to_owned()).or_insert(*id);
            }
            if node.is_some_and(|node| has(node, "data-modal")) {
                self.covers.push(*id);
            }
        }
    }

    /// Puts the pieces of an answer onto the page, one after the other, as the program in the browser does. With
    /// `stops_at` somebody stops it as soon as this stands on the page.
    pub fn take(&mut self, pieces: &str, stops_at: Option<&str>) -> Result<(), String> {
        let pieces = Html::parse_fragment(pieces);
        let pieces = pieces.tree.root().descendants();
        let mut if_stopped = Vec::new();
        for piece in pieces.filter(|node| has(*node, "data-into")) {
            match attribute(piece, "data-when") {
                None => self.put(piece)?,
                Some("stopped") => if_stopped.push(piece),
                Some(_) => {}
            }
            let is_enough = |text| plain(&self.words()).contains(text);
            if stops_at.is_some_and(is_enough) {
                return if_stopped.into_iter().try_for_each(|piece| self.put(piece));
            }
        }
        match stops_at {
            Some(text) => Err(format!("“{text}” never stood on the page")),
            None => Ok(()),
        }
    }

    /// Puts one piece where it belongs.
    fn put(&mut self, piece: Node) -> Result<(), String> {
        let into = attribute(piece, "data-into").unwrap_or_default();
        let target = into.strip_prefix('#').and_then(|id| self.ids.get(id));
        let Some(mut target) = target.and_then(|id| self.html.tree.get_mut(*id)) else {
            return Err(format!("the page has no {into} for a piece of the answer"));
        };
        let id = target.id();
        if attribute(piece, "data-how") == Some("replace") {
            while let Some(mut child) = target.first_child() {
                child.detach();
            }
        }
        copy(piece, &mut target);
        // What is to be kept is on the page a second time now, and the first one is the one with something in it.
        let kept: Vec<_> = self.html.tree.get(id).map_or_else(Vec::new, |target| {
            let keeps = |node: &Node| has(*node, "data-keep");
            let known = |node: Node| {
                let old = self.by_id(attribute(node, "id")?).filter(keeps)?;
                old.has_children().then(|| (node.id(), old.id()))
            };
            target
                .descendants()
                .filter(keeps)
                .filter_map(known)
                .collect()
        });
        for (new, old) in kept {
            if let Some(mut new) = self.html.tree.get_mut(new) {
                while let Some(mut child) = new.first_child() {
                    child.detach();
                }
                new.reparent_from_id_append(old);
            }
        }
        self.look_around();
        Ok(())
    }

    /// Everything that is written on the page.
    fn words(&self) -> String {
        let text = |node: Node| node.value().as_text().map(|text| text.to_string());
        let body = self.elements().find(|node| tag(*node) == "body");
        body.map_or_else(String::new, |body| {
            body.descendants().filter_map(text).collect()
        })
    }

    /// Empties the fields that somebody has filled in this form, as the program does when it has sent it.
    pub fn empty(&mut self, form: NodeId) {
        let fields: Vec<_> = self.typed.keys().copied().collect();
        for field in fields {
            let node = self.node(field);
            let form_of = node.and_then(|node| self.form(node)).map(|form| form.id());
            if form_of == Some(form) {
                self.typed.remove(&field);
            }
        }
    }

    /// Every element, in the order of the page.
    pub fn elements(&self) -> impl Iterator<Item = Node<'_>> {
        self.elements
            .iter()
            .filter_map(|id| self.html.tree.get(*id))
    }

    pub fn node(&self, id: NodeId) -> Option<Node<'_>> {
        self.html.tree.get(id)
    }

    pub fn by_id(&self, id: &str) -> Option<Node<'_>> {
        self.node(*self.ids.get(id)?)
    }

    /// The elements that an attribute with several ids names.
    fn referenced(&self, node: Node, name: &str) -> Vec<Node<'_>> {
        let ids = attribute(node, name).unwrap_or_default();
        ids.split_ascii_whitespace()
            .filter_map(|id| self.by_id(id))
            .collect()
    }

    // What there is for somebody to find.

    /// Whether this element by itself takes away what is in it.
    fn is_closed(&self, node: Node) -> bool {
        let opened = |unless: bool| self.opened.get(&node.id()).copied().unwrap_or(unless);
        has(node, "hidden")
            || attribute(node, "aria-hidden") == Some("true")
            || SILENT.contains(&tag(node))
            || (tag(node) == "input" && kind(node) == "hidden")
            || (tag(node) == "dialog" && !opened(has(node, "open")))
            || (has(node, "popover") && !opened(is_beside_the_page(node)))
    }

    /// Whether what is in a `details` is folded away. Its summary never is.
    fn is_folded(&self, node: Node) -> bool {
        node.ancestors()
            .filter(|around| tag(*around) == "details")
            .any(|details| {
                let is_open = self.opened.get(&details.id()).copied();
                let summary = details.children().find(|child| tag(*child) == "summary");
                let is_in_summary = summary
                    .is_some_and(|summary| upwards(node).any(|around| around.id() == summary.id()));
                !is_open.unwrap_or(has(details, "open")) && !is_in_summary
            })
    }

    /// The dialog that is open. Nothing beside it can be reached: the page behind it lies under a cover, and the
    /// program in the browser takes it out of the way of the keyboard and of a screen reader.
    pub fn dialog(&self) -> Option<Node<'_>> {
        let is_open = |node: &Node| {
            let was_opened = self.opened.get(&node.id()) == Some(&true);
            (tag(*node) == "dialog" || was_opened) && self.closed_by(*node).is_none()
        };
        let mut covers = self.covers.iter().filter_map(|id| self.node(*id));
        covers.rfind(is_open)
    }

    fn closed_by(&self, node: Node) -> Option<&'static str> {
        if upwards(node).any(|around| self.is_closed(around)) {
            Some("hidden")
        } else if upwards(node).any(|around| has(around, "inert")) {
            Some("inert")
        } else if self.is_folded(node) {
            Some("in a part that is folded away")
        } else {
            None
        }
    }

    /// Why nobody gets to it, if nobody does.
    pub fn out_of_reach(&self, node: Node) -> Option<&'static str> {
        let is_behind = |dialog: Node| {
            let is_in = upwards(node).any(|around| around.id() == dialog.id());
            let is_around = dialog.ancestors().any(|around| around.id() == node.id());
            !is_in && !is_around
        };
        self.closed_by(node).or_else(|| {
            let dialog = self.dialog()?;
            is_behind(dialog).then_some("behind the dialog that is open")
        })
    }

    /// Whether somebody finds it. A place for a message that has nothing in it says nothing: it only waits for one.
    pub fn is_there(&self, node: Node) -> bool {
        let is_place = matches!(self.role(node), Some(Role::Alert | Role::Status));
        let waits = is_place && self.text(node).is_empty();
        self.out_of_reach(node).is_none() && !waits
    }

    /// Why it cannot be used, although it is there.
    pub fn disabled(&self, node: Node) -> Option<&'static str> {
        let can_be = [
            "button", "fieldset", "input", "optgroup", "option", "select", "textarea",
        ];
        if attribute(node, "aria-disabled") == Some("true") {
            return Some("not available (aria-disabled)");
        }
        if can_be.contains(&tag(node)) && has(node, "disabled") {
            return Some("disabled");
        }
        let in_disabled = node.ancestors().any(|around| match tag(around) {
            // What stands in the first legend of the fieldset can still be used: it is often what turns the
            // rest on.
            "fieldset" if has(around, "disabled") => {
                let legend = around.children().find(|child| tag(*child) == "legend");
                !legend.is_some_and(|legend| upwards(node).any(|up| up.id() == legend.id()))
            }
            "optgroup" => tag(node) == "option" && has(around, "disabled"),
            _ => false,
        });
        (in_disabled && can_be.contains(&tag(node))).then_some("in a group that is disabled")
    }

    // What something is.

    pub fn role(&self, node: Node) -> Option<Role> {
        if let Some(named) = attribute(node, "role") {
            if matches!(named, "none" | "presentation") {
                return None;
            }
            if let Some(role) = Role::said(named) {
                return Some(role);
            }
        }
        let is_in = |parts: &[&str]| node.ancestors().any(|around| parts.contains(&tag(around)));
        let is_in_section = || is_in(&["article", "aside", "nav", "section"]);
        // The head and the foot of the whole page stand outside of `main`, and a note beside it can stand in it.
        let is_of_page = || !is_in_section() && !is_in(&["main"]);
        let is_named = || !self.given_name(node).is_empty();
        let when = |holds: bool, role| holds.then_some(role);
        match tag(node) {
            "a" => when(has(node, "href"), Role::Link),
            "article" => Some(Role::Article),
            "aside" => when(!is_in_section() || is_named(), Role::Complementary),
            "button" => Some(Role::Button),
            "caption" => Some(Role::Caption),
            "dialog" => Some(Role::Dialog),
            "details" | "fieldset" | "optgroup" => Some(Role::Group),
            "footer" => when(is_of_page(), Role::ContentInfo),
            "form" => when(is_named(), Role::Form),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Some(Role::Heading),
            "header" => when(is_of_page(), Role::Banner),
            "img" => when(attribute(node, "alt") != Some(""), Role::Image),
            "input" => match kind(node).as_str() {
                "button" | "image" | "reset" | "submit" => Some(Role::Button),
                "checkbox" => Some(Role::Checkbox),
                "number" => Some(Role::SpinButton),
                "radio" => Some(Role::Radio),
                "search" if !has(node, "list") => Some(Role::SearchBox),
                "email" | "search" | "tel" | "text" | "url" => Some(if has(node, "list") {
                    Role::Combobox
                } else {
                    Role::TextBox
                }),
                // A password, a date and a time have no role. They are found by their labels.
                _ => None,
            },
            "li" => {
                let list = node
                    .parent()
                    .is_some_and(|list| self.role(list) == Some(Role::List));
                when(list, Role::ListItem)
            }
            "main" => Some(Role::Main),
            "menu" | "ol" | "ul" => Some(Role::List),
            "nav" => Some(Role::Navigation),
            "option" => Some(Role::Option),
            "output" => Some(Role::Status),
            "progress" => Some(Role::ProgressBar),
            "search" => Some(Role::Search),
            "section" => when(is_named(), Role::Region),
            "select" => {
                let is_list = has(node, "multiple")
                    || attribute(node, "size").is_some_and(|size| size.parse().unwrap_or(0) > 1);
                Some(if is_list {
                    Role::Listbox
                } else {
                    Role::Combobox
                })
            }
            "table" => Some(Role::Table),
            "td" => Some(Role::Cell),
            "textarea" => Some(Role::TextBox),
            "th" => Some(match attribute(node, "scope") {
                Some("row" | "rowgroup") => Role::RowHeader,
                Some(_) => Role::ColumnHeader,
                None => {
                    let in_head = node.ancestors().any(|around| tag(around) == "thead");
                    if in_head {
                        Role::ColumnHeader
                    } else {
                        Role::RowHeader
                    }
                }
            }),
            "tr" => Some(Role::Row),
            _ => None,
        }
    }

    /// Whether somebody presses it.
    pub fn is_pressable(&self, node: Node) -> bool {
        let role = self.role(node);
        let is_option = role == Some(Role::Option) && tag(node) != "option";
        tag(node) == "summary"
            || is_option
            || matches!(role, Some(Role::Button | Role::Link | Role::Tab))
    }

    /// Whether somebody does something with it.
    pub fn is_control(&self, node: Node) -> bool {
        let is_choice = matches!(
            self.role(node),
            Some(Role::Checkbox | Role::Combobox | Role::Listbox | Role::Radio | Role::Switch)
        );
        is_choice || self.is_pressable(node) || self.is_typed_into(node)
    }

    /// Whether somebody types into it. Some of these have no role.
    pub fn is_typed_into(&self, node: Node) -> bool {
        match tag(node) {
            "textarea" => true,
            "input" => !matches!(
                kind(node).as_str(),
                "button" | "checkbox" | "file" | "hidden" | "image" | "radio" | "reset" | "submit"
            ),
            _ => false,
        }
    }

    // What something is called.

    /// What a screen reader calls it.
    pub fn name(&self, node: Node) -> String {
        plain(&self.named(node, Naming::default(), &mut HashSet::new()))
    }

    /// The name that somebody gave it, and not the one that comes from what is in it.
    fn given_name(&self, node: Node) -> String {
        let label = attribute(node, "aria-label").unwrap_or_default();
        let labels = self.referenced(node, "aria-labelledby");
        let mut seen = HashSet::from([node.id()]);
        let labelled = labels
            .into_iter()
            .map(|label| self.label(label, true, &mut seen));
        let labelled = plain(&labelled.collect::<Vec<_>>().join(" "));
        let title = attribute(node, "title").unwrap_or_default();
        [labelled, plain(label), plain(title)]
            .into_iter()
            .find(|name| !name.is_empty())
            .unwrap_or_default()
    }

    /// The text of something that labels something else. A label may be hidden; then what is in it counts all
    /// the same.
    fn label(&self, label: Node, is_labelling: bool, seen: &mut HashSet<NodeId>) -> String {
        let naming = Naming {
            is_part: true,
            is_labelling,
            counts_hidden: self.is_closed(label),
        };
        self.named(label, naming, seen)
    }

    fn named(&self, node: Node, naming: Naming, seen: &mut HashSet<NodeId>) -> String {
        if let Some(text) = node.value().as_text() {
            return text.to_string();
        }
        if element(node).is_none()
            || (self.is_closed(node) && naming.is_part && !naming.counts_hidden)
        {
            return String::new();
        }
        // A label that contains its own field, and one that names itself, would go round for ever.
        if !seen.insert(node.id()) {
            return String::new();
        }
        if !naming.is_labelling {
            let labels = self.referenced(node, "aria-labelledby");
            let labels = labels.into_iter().map(|label| {
                // The same text may label two things on the way, so each starts afresh, except that this
                // element does not name itself with itself, unless it says so.
                let mut seen = seen.clone();
                seen.remove(&label.id());
                self.label(label, true, &mut seen)
            });
            let name = labels.collect::<Vec<_>>().join(" ");
            if !plain(&name).is_empty() {
                return name;
            }
        }
        let role = self.role(node);
        // "Flash the screen [3] times": in a label, a field stands for what is in it.
        if naming.is_part && role.is_some_and(Role::is_typed_into) {
            return if tag(node) == "select" {
                self.chosen(node)
            } else {
                self.value(node)
            };
        }
        if let Some(label) = attribute(node, "aria-label").filter(|label| !plain(label).is_empty())
        {
            return label.to_owned();
        }
        let native = self.native_name(node, naming, seen);
        if let Some(name) = native.filter(|name| !plain(name).is_empty()) {
            return name;
        }
        let by_content = role.is_some_and(Role::is_named_by_its_content) || tag(node) == "summary";
        if naming.is_part || by_content {
            let text = self.content(node, naming, seen);
            if !plain(&text).is_empty() {
                return text;
            }
        }
        let title = attribute(node, "title").filter(|title| !plain(title).is_empty());
        let placeholder = || attribute(node, "placeholder").filter(|_| self.is_typed_into(node));
        title.or_else(placeholder).unwrap_or_default().to_owned()
    }

    /// What is in it, read one after the other.
    fn content(&self, node: Node, naming: Naming, seen: &mut HashSet<NodeId>) -> String {
        let naming = Naming {
            is_part: true,
            ..naming
        };
        let mut text = String::new();
        for child in node.children() {
            let part = self.named(child, naming, seen);
            let is_block = element(child).is_some() && !INLINE.contains(&tag(child));
            if is_block {
                text = format!("{text} {part} ");
            } else {
                text.push_str(&part);
            }
        }
        text
    }

    /// The name that HTML itself has a place for: a label, a legend, a caption, the text for a picture.
    fn native_name(
        &self,
        node: Node,
        naming: Naming,
        seen: &mut HashSet<NodeId>,
    ) -> Option<String> {
        let mut child = |wanted: &str| {
            let child = node.children().find(|child| tag(*child) == wanted)?;
            Some(self.label(child, naming.is_labelling, seen))
        };
        match tag(node) {
            "fieldset" => child("legend"),
            "figure" => child("figcaption"),
            "svg" => child("title"),
            "table" => child("caption"),
            "img" => attribute(node, "alt").map(str::to_owned),
            "optgroup" | "option" => attribute(node, "label").map(str::to_owned),
            "button" | "input" | "meter" | "output" | "progress" | "select" | "textarea" => {
                let labels = self.labels(node).into_iter();
                let labels = labels.map(|label| self.label(label, naming.is_labelling, seen));
                let labels = labels.collect::<Vec<_>>().join(" ");
                if !plain(&labels).is_empty() || tag(node) != "input" {
                    return Some(labels);
                }
                let own = |attributes: &[&str]| {
                    let own = attributes.iter().find_map(|name| attribute(node, name));
                    own.map(str::to_owned)
                };
                match kind(node).as_str() {
                    "submit" => own(&["value"]).or(Some("Submit".to_owned())),
                    "reset" => own(&["value"]).or(Some("Reset".to_owned())),
                    "button" => own(&["value"]),
                    "image" => own(&["alt", "title"]).or(Some("Submit".to_owned())),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The labels of a field, in the order of the page.
    pub fn labels(&self, field: Node) -> Vec<Node<'_>> {
        let labels = self.elements().filter(|label| tag(*label) == "label");
        labels
            .filter(|label| {
                self.labelled(*label)
                    .is_some_and(|node| node.id() == field.id())
            })
            .collect()
    }

    /// What a label belongs to: the element it names in `for`, and only without that the first field in it.
    fn labelled(&self, label: Node) -> Option<Node<'_>> {
        let can_be = |node: &Node| {
            let fields = [
                "button", "meter", "output", "progress", "select", "textarea",
            ];
            fields.contains(&tag(*node)) || (tag(*node) == "input" && kind(*node) != "hidden")
        };
        match attribute(label, "for") {
            Some(id) => self.by_id(id).filter(can_be),
            None => {
                let label = self.node(label.id())?;
                label.descendants().find(can_be)
            }
        }
    }

    /// What a screen reader adds after the name: the hint, or what is wrong.
    pub fn description(&self, node: Node) -> String {
        let described = self.referenced(node, "aria-describedby");
        let described = described
            .into_iter()
            .map(|text| self.label(text, false, &mut HashSet::new()));
        let described = plain(&described.collect::<Vec<_>>().join(" "));
        let title = attribute(node, "title")
            .map(plain)
            .filter(|title| *title != self.name(node));
        if described.is_empty() {
            title.unwrap_or_default()
        } else {
            described
        }
    }

    /// The text that is read out, without what is typed into fields and without what a list has to offer.
    pub fn text(&self, node: Node) -> String {
        fn read(document: &Document, node: Node, text: &mut String) {
            if let Some(own) = node.value().as_text().filter(|_| !document.is_folded(node)) {
                text.push_str(own);
            }
            let is_field = matches!(tag(node), "select" | "textarea");
            if is_field || (element(node).is_some() && document.out_of_reach(node).is_some()) {
                return;
            }
            let is_block = element(node).is_some() && !INLINE.contains(&tag(node));
            if is_block {
                text.push(' ');
            }
            node.children()
                .for_each(|child| read(document, child, text));
            if is_block {
                text.push(' ');
            }
        }
        let mut text = String::new();
        read(self, node, &mut text);
        plain(&text)
    }

    // What is in a field.

    /// What a field holds, as the form would send it.
    pub fn value(&self, node: Node) -> String {
        let typed = self.typed.get(&node.id()).cloned();
        match tag(node) {
            "textarea" => typed.unwrap_or_else(|| {
                node.children()
                    .filter_map(|child| child.value().as_text().map(|text| text.to_string()))
                    .collect()
            }),
            "select" => self
                .options(node)
                .find(|option| self.is_on(*option))
                .map(value_of)
                .unwrap_or_default(),
            _ => {
                let value = typed
                    .unwrap_or_else(|| attribute(node, "value").unwrap_or_default().to_owned());
                as_kept(&kind(node), &value)
            }
        }
    }

    pub fn options<'a>(&'a self, select: Node) -> impl Iterator<Item = Node<'a>> {
        let select = self.node(select.id());
        let all = select.into_iter().flat_map(|select| select.descendants());
        all.filter(|node| tag(*node) == "option")
    }

    /// The label of what is chosen in a list.
    pub fn chosen(&self, select: Node) -> String {
        let chosen = self.options(select).filter(|option| self.is_on(*option));
        chosen
            .map(|option| self.name(option))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Whether a box is ticked, or an option chosen.
    pub fn is_on(&self, node: Node) -> bool {
        if tag(node) != "option" {
            let switched = self.switched.get(&node.id()).copied();
            return switched.unwrap_or(has(node, "checked"));
        }
        let Some(select) = node.ancestors().find(|around| tag(*around) == "select") else {
            return false;
        };
        let is_on = |option: Node| {
            let switched = self.switched.get(&option.id()).copied();
            switched.unwrap_or(has(option, "selected"))
        };
        if has(select, "multiple") {
            return is_on(node);
        }
        // Of several the last counts, and without any the first that can be chosen.
        let last = self.options(select).filter(|option| is_on(*option)).last();
        let first = || {
            self.options(select)
                .find(|option| self.disabled(*option).is_none())
        };
        last.or_else(first)
            .is_some_and(|option| option.id() == node.id())
    }

    // What somebody does.

    pub fn write(&mut self, field: NodeId, text: String) {
        self.typed.insert(field, text);
    }

    pub fn switch(&mut self, node: NodeId, is_on: bool) {
        self.switched.insert(node, is_on);
    }

    pub fn open(&mut self, node: NodeId, is_open: bool) {
        self.opened.insert(node, is_open);
    }

    pub fn is_open(&self, node: Node) -> bool {
        let opened = self.opened.get(&node.id()).copied();
        opened.unwrap_or(has(node, "open"))
    }

    // What a form sends.

    /// The form that something belongs to: the one it names, or the one it stands in.
    pub fn form(&self, node: Node) -> Option<Node<'_>> {
        match attribute(node, "form") {
            Some(id) => self.by_id(id).filter(|form| tag(*form) == "form"),
            None => {
                let form = node.ancestors().find(|around| tag(*around) == "form")?;
                self.node(form.id())
            }
        }
    }

    /// Everything that belongs to a form, in the order of the page.
    pub fn fields<'a>(&'a self, form: Node) -> impl Iterator<Item = Node<'a>> {
        let form = form.id();
        let can_be = ["button", "input", "select", "textarea"];
        let fields = self
            .elements()
            .filter(move |node| can_be.contains(&tag(*node)));
        fields.filter(move |field| self.form(*field).is_some_and(|own| own.id() == form))
    }

    /// Whether pressing it sends its form.
    pub fn sends(&self, node: Node) -> bool {
        match tag(node) {
            // A button without a type sends the form.
            "button" => {
                let kind = attribute(node, "type")
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                !matches!(kind.as_str(), "button" | "reset")
            }
            "input" => matches!(kind(node).as_str(), "image" | "submit"),
            _ => false,
        }
    }

    /// The names and values that a browser sends for a form when `pressed` is what sent it.
    pub fn entries(&self, form: Node, pressed: Option<Node>) -> Vec<(String, String)> {
        let mut entries = Vec::new();
        for field in self.fields(form) {
            let is_pressed = pressed.is_some_and(|pressed| pressed.id() == field.id());
            let is_button = tag(field) == "button"
                || (tag(field) == "input"
                    && matches!(
                        kind(field).as_str(),
                        "button" | "image" | "reset" | "submit"
                    ));
            let is_box =
                tag(field) == "input" && matches!(kind(field).as_str(), "checkbox" | "radio");
            // Only the button that was pressed says so, and a box that is not ticked says nothing at all.
            let is_silent = self.disabled(field).is_some()
                || field.ancestors().any(|around| tag(around) == "datalist")
                || (is_button && !is_pressed)
                || (is_box && !self.is_on(field));
            let name = attribute(field, "name").unwrap_or_default();
            if is_silent || name.is_empty() {
                continue;
            }
            if tag(field) == "select" {
                let options = self.options(field);
                let chosen = options
                    .filter(|option| self.is_on(*option) && self.disabled(*option).is_none());
                entries.extend(chosen.map(|option| (name.to_owned(), value_of(option))));
                continue;
            }
            let value = if is_box {
                attribute(field, "value").unwrap_or("on").to_owned()
            } else if tag(field) == "button" {
                attribute(field, "value").unwrap_or_default().to_owned()
            } else {
                self.value(field)
            };
            entries.push((name.to_owned(), value));
        }
        entries
    }

    /// Why a browser does not send a form and shows a hint of its own instead.
    pub fn refusal(&self, form: Node) -> Option<String> {
        self.fields(form).find_map(|field| {
            if self.disabled(field).is_some() || has(field, "readonly") {
                return None;
            }
            let value = self.value(field);
            let of_group = |other: Node| {
                tag(other) == "input"
                    && kind(other) == "radio"
                    && attribute(other, "name") == attribute(field, "name")
                    && self.is_on(other)
            };
            let is_missing = has(field, "required")
                && match (tag(field), kind(field).as_str()) {
                    ("input", "checkbox") => !self.is_on(field),
                    ("input", "radio") => !self.fields(form).any(of_group),
                    ("input" | "select" | "textarea", _) => value.is_empty(),
                    _ => false,
                };
            let is_email = tag(field) == "input" && kind(field) == "email" && !value.is_empty();
            let is_wrong = is_email
                && !value.split_once('@').is_some_and(|(name, host)| {
                    !name.is_empty() && !host.is_empty() && !host.contains('@')
                });
            let why = match (is_missing, is_wrong, has(field, "pattern")) {
                (true, ..) => "it is empty and has to be filled in",
                (_, true, _) => "that is no email address",
                (.., true) => "it has a pattern, which this visitor cannot check",
                _ => return None,
            };
            Some(format!("“{}”: {why}", self.name(field)))
        })
    }

    // What no page may have.

    /// What is wrong with the page whatever it is about. Every one of these leaves somebody without something, and
    /// most of them do not show when one looks at it.
    pub fn problems(&self) -> Vec<String> {
        let repaired = self.html.errors.iter();
        let repaired = repaired.map(|error| format!("a browser has to repair it: {error}"));
        let mut problems: Vec<_> = repaired.collect();
        let mut ids = HashSet::new();
        let mut with_cursor = HashSet::new();
        for node in self.elements() {
            problems.extend(wrong_id(node, &mut ids));
            problems.extend(second_cursor(node, &mut with_cursor));
            problems.extend(self.lost(node));
            problems.extend(ignored(node));
            problems.extend(self.useless(node));
            problems.extend(says_no_way_out(node));
        }
        for (name, role) in [("<h1>", None), ("main", Some(Role::Main))] {
            let count = self.elements().filter(|node| match role {
                Some(role) => self.role(*node) == Some(role),
                None => tag(*node) == "h1",
            });
            let count = count.count();
            if count != 1 {
                problems.push(format!(
                    "it has {count} times {name}, and every page has one"
                ));
            }
        }
        problems
    }

    /// What it refers to or leads to that is not on the page.
    fn lost(&self, node: Node) -> Vec<String> {
        let mut problems = Vec::new();
        let references = [
            "aria-activedescendant",
            "aria-controls",
            "aria-describedby",
            "aria-labelledby",
            "commandfor",
            "for",
            "form",
            "popovertarget",
        ];
        for name in references {
            let ids = attribute(node, name).unwrap_or_default();
            let ids = ids.split_ascii_whitespace();
            for id in ids.filter(|id| !self.ids.contains_key(*id)) {
                problems.push(format!(
                    "{} refers to {id} in {name}, which is not there",
                    called(node)
                ));
            }
        }
        for address in ["href", "action", "formaction"] {
            let place = attribute(node, address).and_then(|address| address.strip_prefix('#'));
            let place = place.filter(|place| !place.is_empty() && !self.ids.contains_key(*place));
            if let Some(place) = place {
                problems.push(format!(
                    "{} leads to #{place}, which is not there",
                    called(node)
                ));
            }
        }
        problems
    }

    /// Why somebody cannot use it, or not know what it is.
    fn useless(&self, node: Node) -> Vec<String> {
        let mut problems = Vec::new();
        let role = self.role(node);
        let needs_name = self.is_control(node)
            || matches!(role, Some(Role::AlertDialog | Role::Dialog | Role::Image));
        if needs_name && self.closed_by(node).is_none() && self.name(node).is_empty() {
            problems.push(format!(
                "{} has no name, so a screen reader can only say what it is",
                called(node)
            ));
        }
        if self.is_pressable(node) && node.ancestors().any(|around| self.is_pressable(around)) {
            problems.push(format!(
                "{} stands in something else that can be pressed",
                called(node)
            ));
        }
        // Dictating, printing and the like need the program, which shows their buttons when it is there.
        let does_something = self.sends(node)
            || ["popovertarget", "commandfor", "data-part"]
                .iter()
                .any(|name| has(node, name))
            || attribute(node, "type") == Some("reset");
        if tag(node) == "button" && !does_something && self.closed_by(node).is_none() {
            problems.push(format!(
                "nothing happens at {} without the program in the browser",
                called(node)
            ));
        }
        let is_none = |role| Role::said(role).is_none() && !matches!(role, "none" | "presentation");
        if attribute(node, "role").is_some_and(is_none) {
            problems.push(format!("{} has a role that is none", called(node)));
        }
        problems
    }
}

/// How an element is called in what is said about it.
fn called(node: Node) -> String {
    let id = attribute(node, "id").map(|id| format!("#{id}"));
    format!("<{}{}>", tag(node), id.unwrap_or_default())
}

/// What does the same as the way out of a dialog and does not say that it is one. The program in the browser would let
/// somebody press `Keep the payment` while the refund is on its way.
fn says_no_way_out(dialog: Node) -> Vec<String> {
    if tag(dialog) != "dialog" {
        return Vec::new();
    }
    let does = |node: &Node| {
        ["href", "formaction", "name", "value"]
            .map(|name| attribute(*node, name).map(str::to_owned))
    };
    let controls = || {
        dialog
            .descendants()
            .filter(|node| matches!(tag(*node), "a" | "button"))
    };
    let ways_out: Vec<_> = controls()
        .filter(|node| has(*node, "data-close"))
        .map(|node| does(&node))
        .collect();
    let is_one = |node: &Node| !has(*node, "data-close") && ways_out.contains(&does(node));
    let wrong = controls()
        .filter(is_one)
        .filter(|node| does(node) != [None, None, None, None]);
    wrong
        .map(|node| {
            format!(
                "{} leads out of the dialog like its way out, and does not say so",
                called(node)
            )
        })
        .collect()
}

/// What is wrong with its id, when those that stand before it are `known`.
fn wrong_id<'a>(node: Node<'a>, known: &mut HashSet<&'a str>) -> Vec<String> {
    let mut problems = Vec::new();
    let Some(id) = attribute(node, "id") else {
        return problems;
    };
    if id.is_empty() || id.contains(char::is_whitespace) {
        problems.push(format!(
            "{} has an id that nothing can refer to",
            called(node)
        ));
    }
    if !known.insert(id) {
        problems.push(format!("the id {id} is there twice"));
    }
    problems
}

/// Whether it wants a cursor that something before it has. `taken` holds the places whose cursor is given away.
fn second_cursor(node: Node, taken: &mut HashSet<Option<NodeId>>) -> Option<String> {
    if !has(node, "autofocus") {
        return None;
    }
    // A dialog has a cursor of its own, for when it opens.
    let is_apart = |around: &Node| tag(*around) == "dialog" || has(*around, "popover");
    let place = upwards(node).find(is_apart).map(|around| around.id());
    let is_taken = match attribute(node, "role") {
        // What is wrong with a form stands before its fields, so it gets the cursor from the one that has it otherwise.
        Some("alert") => taken.contains(&place),
        _ => !taken.insert(place),
    };
    is_taken.then(|| {
        format!(
            "{} wants the cursor, and something before it has it",
            called(node)
        )
    })
}

/// What is written in the page and has no effect, because our pages allow no script and no style in them.
fn ignored(node: Node) -> Vec<String> {
    let written = element(node).into_iter().flat_map(Element::attrs);
    let ignored = written.filter(|(name, _)| *name == "style" || name.starts_with("on"));
    let mut problems: Vec<_> = ignored
        .map(|(name, _)| {
            format!(
                "{} has the attribute {name}, which the browser ignores here",
                called(node)
            )
        })
        .collect();
    if matches!(tag(node), "script" | "style") && !has(node, "src") {
        problems.push(format!(
            "{} has its content in the page, which the browser ignores here",
            called(node)
        ));
    }
    problems
}

/// What is sent for an option: its value, or else its text.
fn value_of(option: Node) -> String {
    match attribute(option, "value") {
        Some(value) => value.to_owned(),
        None => {
            let texts = option
                .descendants()
                .filter_map(|node| node.value().as_text());
            plain(&texts.map(|text| text.to_string()).collect::<String>())
        }
    }
}

/// What a browser keeps of what is put into a field: a date field that is given something else is empty.
fn as_kept(kind: &str, value: &str) -> String {
    let one_line = || value.replace(['\r', '\n'], "");
    match kind {
        "checkbox" | "hidden" | "radio" | "submit" | "button" => value.to_owned(),
        "email" | "url" => one_line().trim().to_owned(),
        "date" => kept(value, is_date),
        "time" => kept(value, is_time),
        "number" => kept(value, is_number),
        _ => one_line(),
    }
}

fn kept(value: &str, is_one: impl Fn(&str) -> bool) -> String {
    if is_one(value) {
        value.to_owned()
    } else {
        String::new()
    }
}

fn is_date(value: &str) -> bool {
    value.parse::<openrunic_schema::Day>().is_ok()
}

fn is_time(value: &str) -> bool {
    let formats = ["%H:%M", "%H:%M:%S"];
    formats.iter().any(|format| {
        jiff::civil::Time::strptime(format, value)
            .is_ok_and(|time| time.strftime(format).to_string() == value)
    })
}

/// A number the way HTML writes one: no plus, no point at the end, no thousands.
fn is_number(value: &str) -> bool {
    let (number, exponent) = value.split_once(['e', 'E']).unwrap_or((value, "0"));
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let number = number.strip_prefix('-').unwrap_or(number);
    let is_mantissa = match number.split_once('.') {
        Some((whole, decimals)) => (whole.is_empty() || digits(whole)) && digits(decimals),
        None => digits(number),
    };
    is_mantissa && digits(exponent.strip_prefix(['-', '+']).unwrap_or(exponent))
}
