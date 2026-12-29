//! What is in the fields of the page, before and after it changes.

use wasm_bindgen::prelude::*;
use web_sys::{Event, EventInit, HtmlElement, HtmlFormElement, HtmlOptionElement, Node};

use super::page::{all, attempt, document, focused, is, part, says};
use crate::fields::after_change;

/// Where a field keeps what it said before somebody changed it, when the page does not say that any more:
/// a section forgets it as soon as somebody presses it, and a page that has not kept what was sent
/// repeats it all the same. Nothing else sees it there.
const GIVEN: &str = "openrunicGiven";

/// What a person can change without the server hearing of it.
const FIELDS: &str = "input:not([type=hidden], [type=submit], [type=button], [type=reset], \
                      [type=image]), textarea, select, details";

#[wasm_bindgen]
extern "C" {
    /// A field of whatever kind. What its kind does not have is `None`.
    #[wasm_bindgen(extends = HtmlElement, extends = web_sys::Element, extends = Node)]
    #[derive(Clone, PartialEq)]
    pub type Field;
    #[wasm_bindgen(method, getter, js_name = type)]
    fn kind(this: &Field) -> Option<String>;
    #[wasm_bindgen(method, getter)]
    pub fn form(this: &Field) -> Option<HtmlFormElement>;
    #[wasm_bindgen(method, getter)]
    pub fn value(this: &Field) -> Option<String>;
    #[wasm_bindgen(method, setter)]
    pub fn set_value(this: &Field, value: &str);
    #[wasm_bindgen(method, getter, js_name = defaultValue)]
    fn default_value(this: &Field) -> Option<String>;
    #[wasm_bindgen(method, getter)]
    fn checked(this: &Field) -> Option<bool>;
    #[wasm_bindgen(method, setter)]
    fn set_checked(this: &Field, value: bool);
    #[wasm_bindgen(method, getter, js_name = defaultChecked)]
    fn default_checked(this: &Field) -> Option<bool>;
    #[wasm_bindgen(method, getter)]
    fn open(this: &Field) -> Option<bool>;
    #[wasm_bindgen(method, setter)]
    fn set_open(this: &Field, value: bool);
    /// `null` for the kinds whose text cannot be selected by a program.
    #[wasm_bindgen(method, getter, js_name = selectionStart)]
    pub fn selection_start(this: &Field) -> Option<u32>;
    #[wasm_bindgen(method, getter, js_name = selectionEnd)]
    pub fn selection_end(this: &Field) -> Option<u32>;
    #[wasm_bindgen(method, js_name = setSelectionRange)]
    pub fn select(this: &Field, start: u32, end: u32);
}

/// The kinds of field that say something in their own way. Every kind is read as one text, so that
/// one rule holds for all of them.
enum Kind {
    Text,
    Tick,
    Choice,
    Section,
}

impl Field {
    fn sort(&self) -> Kind {
        match self.kind().as_deref() {
            Some("checkbox" | "radio") => Kind::Tick,
            Some("select-one" | "select-multiple") => Kind::Choice,
            _ if self.open().is_some() => Kind::Section,
            _ => Kind::Text,
        }
    }

    fn options(&self) -> Vec<HtmlOptionElement> {
        let options = all(self, "option").into_iter();
        options.map(JsCast::unchecked_into).collect()
    }

    /// What it says now.
    fn current(&self) -> String {
        match self.sort() {
            Kind::Text => self.value().unwrap_or_default(),
            Kind::Tick => tick(self.checked()),
            Kind::Section => tick(self.open()),
            Kind::Choice => chosen(&self.options(), HtmlOptionElement::selected),
        }
    }

    /// What it said before somebody changed it.
    fn given(&self) -> String {
        let known = part(self, GIVEN).and_then(|given| given.as_string());
        known.unwrap_or_else(|| self.of_page())
    }

    /// Writes that down for as long as the page itself does not say it.
    fn remember(&self, given: Option<&str>) {
        let given = given.map_or(JsValue::UNDEFINED, JsValue::from_str);
        attempt(js_sys::Reflect::set(self, &GIVEN.into(), &given));
    }

    /// What the page says it should say.
    fn of_page(&self) -> String {
        match self.sort() {
            Kind::Text => self.default_value().unwrap_or_default(),
            Kind::Tick => tick(self.default_checked()),
            Kind::Section => tick(self.open()),
            Kind::Choice => {
                let options = self.options();
                let is_named = options.iter().any(HtmlOptionElement::default_selected);
                // A list to choose one from shows its first entry when the page names none.
                match options.iter().find(|option| !option.disabled()) {
                    Some(first) if !is_named && !self.has_attribute("multiple") => first.value(),
                    _ => chosen(&options, HtmlOptionElement::default_selected),
                }
            }
        }
    }

    /// Whether it can say this. A list to choose from may have other entries on the new page.
    fn offers(&self, text: &str) -> bool {
        let options = match self.sort() {
            Kind::Choice => self.options(),
            _ => return true,
        };
        let mut chosen = text.split('\n').filter(|value| !value.is_empty());
        chosen.all(|value| options.iter().any(|option| option.value() == value))
    }

    /// Writes a text for somebody who said it or picked it, as if they had typed it: whoever
    /// counts letters or answers while somebody types hears of it. The caret goes to `caret`, or
    /// to the end.
    pub fn fill(&self, text: &str, caret: Option<usize>) {
        self.set_value(text);
        if let Some(caret) = caret.and_then(|caret| u32::try_from(caret).ok()) {
            self.select(caret, caret);
        }
        let bubbles = EventInit::new();
        bubbles.set_bubbles(true);
        if let Some(typed) = attempt(Event::new_with_event_init_dict("input", &bubbles)) {
            attempt(self.dispatch_event(&typed));
        }
    }

    fn write(&self, text: &str) {
        match self.sort() {
            Kind::Text => self.set_value(text),
            Kind::Tick => self.set_checked(!text.is_empty()),
            Kind::Section => self.set_open(!text.is_empty()),
            Kind::Choice => {
                for option in self.options() {
                    option.set_selected(text.split('\n').any(|value| value == option.value()));
                }
            }
        }
    }
}

fn tick(is_set: Option<bool>) -> String {
    if is_set == Some(true) { "on" } else { "" }.to_owned()
}

fn chosen(options: &[HtmlOptionElement], is_chosen: fn(&HtmlOptionElement) -> bool) -> String {
    let chosen = options.iter().filter(|option| is_chosen(option));
    let values: Vec<String> = chosen.map(HtmlOptionElement::value).collect();
    values.join("\n")
}

/// Whether an element is something a person can change.
pub fn is_field(element: &HtmlElement) -> bool {
    is(element, FIELDS)
}

/// What the fields of a form say at the moment it is sent.
pub type Sent = Vec<(Field, String)>;

pub fn sent(form: &HtmlFormElement) -> Sent {
    all(&document(), FIELDS)
        .into_iter()
        .map(JsCast::unchecked_into::<Field>)
        .filter(|field| field.form().as_ref() == Some(form))
        .map(|field| (field.clone(), field.current()))
        .collect()
}

/// Whether somebody has written any of what was sent, or all of it is as the page gave it.
pub fn is_written(sent: &Sent) -> bool {
    sent.iter().any(|(field, text)| field.given() != *text)
}

/// Empties the fields that were sent, unless somebody has already written something else there.
pub fn empty(sent: &Sent) {
    for (field, text) in sent {
        if field.current() == *text {
            field.write(&field.given());
        }
    }
}

/// Puts every field in this part of the page back to what the page gave it, and says which forms
/// answer while somebody types and have to hear of it.
pub fn reset(whole: &Node) -> Vec<HtmlFormElement> {
    let mut forms = Vec::new();
    for field in all(whole, FIELDS) {
        let field: Field = field.unchecked_into();
        let given = field.given();
        if field.current() != given {
            field.write(&given);
            let form = field.form().filter(|form| form.has_attribute("data-live"));
            forms.extend(form.filter(|form| !forms.contains(form)));
        }
    }
    forms
}

/// What a change of the page is the answer to.
#[derive(Default)]
pub struct Change<'a> {
    /// The form that it answers.
    pub form: Option<&'a HtmlFormElement>,
    /// Whether that was accepted, and this is the page after it. The same form may be there for the next
    /// record then.
    pub is_done: bool,
    /// What was sent.
    pub sent: &'a [(Field, String)],
    /// Whether what comes back counts as the server's own. After a refusal, and after a form was only
    /// looked over, it is still what somebody has typed.
    pub is_kept: bool,
    /// Whether somebody waits for it. Otherwise they may be typing while the page changes behind
    /// them.
    pub is_awaited: bool,
    /// Whether this is another page and not the same one in another state.
    pub is_another_page: bool,
}

impl Change<'_> {
    /// What tells a form for one record from the same form for another: where it is sent, and what is
    /// sent with it that nobody sees. The form that is answered is the same one whatever goes with it
    /// by now, if its `id` says so. Once it was accepted, only the version of the record may be another.
    ///
    /// Read from the attributes, because a field that is called `action` or `id` hides the form's own.
    pub fn purpose(&self, form: &HtmlElement) -> String {
        let action = says(form, "action");
        let is_it = |answered: &&HtmlFormElement| {
            let id = says(answered, "id");
            !id.is_empty() && id == says(form, "id") && says(answered, "action") == action
        };
        let hidden = match self.form.as_ref().is_some_and(is_it) {
            true if !self.is_done => return action,
            true => "input[type=hidden]:not([data-version])",
            false => "input[type=hidden]",
        };
        let hidden = all(form, hidden).into_iter();
        let hidden: Vec<String> = hidden
            .map(|field| format!("{}={}", says(&field, "name"), says(&field, "value")))
            .collect();
        format!("{action}\n{}", hidden.join("\n"))
    }
}

/// The purposes of forms, each worked out once: a form can have hundreds of fields.
struct Purposes<'a> {
    why: &'a Change<'a>,
    known: Vec<(HtmlFormElement, String)>,
}

impl<'a> Purposes<'a> {
    fn new(why: &'a Change<'a>) -> Self {
        Self {
            why,
            known: Vec::new(),
        }
    }

    fn of(&mut self, field: &Field) -> String {
        let Some(form) = field.form() else {
            return String::new();
        };
        if let Some((_, known)) = self.known.iter().find(|(known, _)| *known == form) {
            return known.clone();
        }
        let purpose = self.why.purpose(&form);
        self.known.push((form, purpose.clone()));
        purpose
    }
}

/// The fields as they were before the page changed.
pub struct Fields {
    fields: Vec<Noted>,
    caret: Option<(Field, u32, u32)>,
}

struct Noted {
    field: Field,
    purpose: String,
    given: String,
    current: String,
}

impl Fields {
    pub fn note(whole: &Node, why: &Change<'_>) -> Self {
        let mut purposes = Purposes::new(why);
        let fields = all(whole, FIELDS).into_iter();
        let fields = fields
            .map(JsCast::unchecked_into::<Field>)
            .map(|field| Noted {
                purpose: purposes.of(&field),
                given: field.given(),
                current: field.current(),
                field,
            });
        let caret = focused().and_then(|field| {
            let field: Field = field.unchecked_into();
            let (start, end) = (field.selection_start()?, field.selection_end()?);
            Some((field, start, end))
        });
        Self {
            fields: fields.collect(),
            caret,
        }
    }

    /// The same without what was just sent, and without what no form sends: that is a setting of this page and nothing
    /// that somebody could lose.
    pub fn without(mut self, sent: &[(Field, String)]) -> Self {
        self.fields.retain(|noted| {
            let is_it =
                |(field, text): &(Field, String)| *field == noted.field && *text == noted.current;
            noted.field.form().is_some() && !sent.iter().any(is_it)
        });
        self
    }

    /// Whether something that somebody has written, and the server has not seen, has no place in this
    /// part of a new page.
    pub fn are_lost_in(&self, new: &Node) -> bool {
        let why = Change::default();
        let mut purposes = Purposes::new(&why);
        let new = all(new, FIELDS).into_iter();
        let new: Vec<(String, String)> = new
            .map(|field| (field.id(), purposes.of(field.unchecked_ref())))
            .collect();
        let mut written = self.fields.iter().filter(|noted| {
            noted.current != noted.given && !matches!(noted.field.sort(), Kind::Section)
        });
        written.any(|noted| {
            let is_it = |(id, purpose): &(String, String)| {
                *id == noted.field.id() && *purpose == noted.purpose
            };
            !new.iter().any(is_it)
        })
    }

    /// Puts back what somebody has typed and the server has not kept, and leaves everything else as
    /// the new page says it. Gives back the forms in which something stands that the page does not know.
    pub fn settle(mut self, why: &Change<'_>) -> Vec<HtmlFormElement> {
        let mut ahead = Vec::new();
        let mut purposes = Purposes::new(why);
        // Of a group in which one can be chosen the last one counts that is written, and that is what
        // somebody has chosen.
        self.fields
            .sort_by_key(|noted| noted.current != noted.given);
        for noted in self.fields {
            let field = noted.field;
            if !field.is_connected() {
                continue;
            }
            let new = field.of_page();
            let kind = field.sort();
            // Nothing says whom a field is about that stands in no form, except the page itself. A
            // section that is open is about nobody.
            let is_about_nobody = field.form().is_none() && !matches!(kind, Kind::Section);
            let is_same =
                purposes.of(&field) == noted.purpose && !(is_about_nobody && why.is_another_page);
            let is_writing = !why.is_awaited && matches!(kind, Kind::Text) && is(&field, ":focus");
            let is_answered = why.form.is_some() && field.form().as_ref() == why.form;
            field.remember(match kind {
                Kind::Section => Some(&new),
                _ if is_same && is_answered && !why.is_kept => Some(&noted.given),
                _ => None,
            });
            // The server never sends these back, so they stay until it has accepted them.
            let is_withheld =
                !(why.is_kept && why.is_awaited) && is(&field, "[type=file], [type=password]");
            let sent = why.sent.iter().find(|(sent, _)| *sent == field);
            let sent = sent.filter(|_| !is_withheld).map(|(_, text)| text);
            let wanted = match (is_same, is_writing) {
                (false, _) => new.clone(),
                // The server may have tidied up what was sent, and nobody wants that to happen
                // under their fingers.
                (_, true) => noted.current,
                _ => after_change(&noted.given, noted.current, sent, new.clone()),
            };
            let is_theirs = wanted != new && field.offers(&wanted);
            if is_theirs {
                ahead.extend(field.form().filter(|form| !ahead.contains(form)));
            }
            let wanted = if is_theirs { wanted } else { new };
            // Not even the same text can be written into a field for files.
            if field.current() != wanted {
                field.write(&wanted);
            }
        }
        if let Some((field, start, end)) = self.caret
            && is(&field, ":focus")
            && (field.selection_start(), field.selection_end()) != (Some(start), Some(end))
            && field.selection_start().is_some()
        {
            field.select(start, end);
        }
        ahead
    }
}

/// Writes down whether the sections that have just arrived are open.
pub fn remember_sections() {
    for section in all(&document(), "details") {
        let section: Field = section.unchecked_into();
        section.remember(Some(&section.given()));
    }
}
