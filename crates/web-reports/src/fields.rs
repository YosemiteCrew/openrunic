//! The fields of a form, as they are kept.
//!
//! A definition is read and changed as the JSON it is, and not as what the engine makes of it. So a form that was recorded
//! in another way is still shown, and whatever the builder has no control for stays as it was.

use openrunic_forms_engine::{Choice, Rule};
use openrunic_i18n::{Language, Message, message, say};
use openrunic_ui::Icon;
use serde_json::{Map, Value, json};

/// The word of a definition for a heading.
const HEADING: &str = "sectionHeader";

/// A kind of field: what it is called, and what it is for.
pub(crate) struct KindOfField {
    /// The word of a definition for it.
    pub word: &'static str,
    pub icon: Icon,
    pub name: Message,
    /// What it is for. There is none for a kind that is only shown, because no control adds it.
    pub hint: Option<Message>,
}

const fn offered(word: &'static str, icon: Icon, name: Message, hint: Message) -> KindOfField {
    KindOfField {
        word,
        icon,
        name,
        hint: Some(hint),
    }
}

const fn shown(word: &'static str, icon: Icon, name: Message) -> KindOfField {
    KindOfField {
        word,
        icon,
        name,
        hint: None,
    }
}

/// Every kind of the engine, in the order of the catalogue.
pub(crate) const KINDS: [KindOfField; 15] = [
    offered(
        "shortText",
        Icon::Type,
        message!("admin.forms.kind.shortText"),
        message!("admin.forms.kind.shortText.hint"),
    ),
    offered(
        "longText",
        Icon::AlignLeft,
        message!("admin.forms.kind.longText"),
        message!("admin.forms.kind.longText.hint"),
    ),
    offered(
        "number",
        Icon::Hash,
        message!("admin.forms.kind.number"),
        message!("admin.forms.kind.number.hint"),
    ),
    offered(
        "date",
        Icon::Calendar,
        message!("admin.forms.kind.date"),
        message!("admin.forms.kind.date.hint"),
    ),
    offered(
        "datetime",
        Icon::Clock,
        message!("admin.forms.kind.datetime"),
        message!("admin.forms.kind.datetime.hint"),
    ),
    offered(
        "singleSelect",
        Icon::List,
        message!("admin.forms.kind.singleSelect"),
        message!("admin.forms.kind.singleSelect.hint"),
    ),
    offered(
        "multiSelect",
        Icon::ListChecks,
        message!("admin.forms.kind.multiSelect"),
        message!("admin.forms.kind.multiSelect.hint"),
    ),
    offered(
        "boolean",
        Icon::ToggleLeft,
        message!("admin.forms.kind.boolean"),
        message!("admin.forms.kind.boolean.hint"),
    ),
    offered(
        "codedValue",
        Icon::Search,
        message!("admin.forms.kind.codedValue"),
        message!("admin.forms.kind.codedValue.hint"),
    ),
    offered(
        "scale",
        Icon::SlidersHorizontal,
        message!("admin.forms.kind.scale"),
        message!("admin.forms.kind.scale.hint"),
    ),
    offered(
        "signature",
        Icon::PenLine,
        message!("admin.forms.kind.signature"),
        message!("admin.forms.kind.signature.hint"),
    ),
    offered(
        "fileReference",
        Icon::Paperclip,
        message!("admin.forms.kind.fileReference"),
        message!("admin.forms.kind.fileReference.hint"),
    ),
    offered(
        HEADING,
        Icon::Heading,
        message!("admin.forms.kind.sectionHeader"),
        message!("admin.forms.kind.sectionHeader.hint"),
    ),
    shown(
        "staticText",
        Icon::AlignLeft,
        message!("admin.forms.kind.staticText"),
    ),
    shown(
        "repeatingGroup",
        Icon::List,
        message!("admin.forms.kind.repeatingGroup"),
    ),
];

/// The code systems a code can be from: their address and what they are called, which is the same in every language.
pub(crate) const SYSTEMS: [(&str, Message); 3] = [
    (
        "http://hl7.org/fhir/sid/icd-10-cm",
        message!("admin.forms.system.icd10"),
    ),
    (
        "http://snomed.info/sct",
        message!("admin.forms.system.snomed"),
    ),
    (
        "http://www.nlm.nih.gov/research/umls/rxnorm",
        message!("admin.forms.system.rxnorm"),
    ),
];

/// The fields of a definition, in the order of the page.
pub(crate) fn of(definition: &Map<String, Value>) -> &[Value] {
    list(definition.get("fields"))
}

fn list(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// One field.
#[derive(Clone, Copy)]
pub(crate) struct Field<'a>(pub &'a Value);

impl<'a> Field<'a> {
    fn text(self, member: &str) -> &'a str {
        let text = self.0.get(member).and_then(Value::as_str);
        text.unwrap_or_default()
    }

    /// What it is known by in the form, and in every answer.
    pub fn key(self) -> &'a str {
        self.text("key")
    }

    /// What it is called on the page.
    pub fn label(self) -> &'a str {
        match self.text("label") {
            "" => self.key(),
            label => label,
        }
    }

    pub fn help(self) -> &'a str {
        self.text("helpText")
    }

    pub fn kind(self) -> &'a str {
        self.text("type")
    }

    /// What kind of field it is, in words. A kind that nobody here knows keeps its own word.
    pub fn kind_in_words(self, t: Language) -> String {
        let known = KINDS.iter().find(|kind| kind.word == self.kind());
        known.map_or_else(
            || self.kind().to_owned(),
            |kind| t.text(kind.name).to_lowercase(),
        )
    }

    pub fn is_heading(self) -> bool {
        self.kind() == HEADING
    }

    /// What a text says that takes no answer.
    pub fn words(self) -> &'a str {
        self.text("text")
    }

    pub fn takes_answer(self) -> bool {
        !matches!(self.kind(), HEADING | "staticText" | "repeatingGroup")
    }

    /// Whether its answers have a place in the index, which is what a graph is drawn from.
    pub fn can_be_graphed(self) -> bool {
        self.takes_answer() && !matches!(self.kind(), "signature" | "fileReference")
    }

    /// Whether somebody chooses from a list that stands in the form.
    pub fn is_list(self) -> bool {
        matches!(self.kind(), "singleSelect" | "multiSelect")
    }

    pub fn is_coded(self) -> bool {
        self.kind() == "codedValue"
    }

    pub fn system(self) -> &'a str {
        self.text("system")
    }

    pub fn is_required(self) -> bool {
        self.0.get("required") == Some(&Value::Bool(true))
    }

    pub fn is_graphable(self) -> bool {
        self.0.pointer("/promote/graphable") == Some(&Value::Bool(true))
    }

    pub fn choices(self) -> Vec<Choice> {
        let choices = self.0.get("options").cloned().unwrap_or_default();
        serde_json::from_value(choices).unwrap_or_default()
    }

    /// What shows, hides or requires it, or `None` when nobody can read that.
    pub fn rules(self) -> Option<Vec<Rule>> {
        match self.0.get("conditions") {
            None | Some(Value::Null) => Some(Vec::new()),
            Some(rules) => serde_json::from_value(rules.clone()).ok(),
        }
    }

    /// The fields in it, when it is a group that can be filled in several times.
    pub fn children(self) -> &'a [Value] {
        list(self.0.get("fields"))
    }
}

/// The field with a key.
pub(crate) fn find<'a>(fields: &'a [Value], key: &str) -> Option<Field<'a>> {
    fields.iter().map(Field).find(|field| field.key() == key)
}

/// Where the field with a key stands.
pub(crate) fn place(fields: &[Value], key: &str) -> Option<usize> {
    fields.iter().position(|field| Field(field).key() == key)
}

/// A heading with the fields below it. What comes before the first heading has none.
pub(crate) struct Section<'a> {
    pub heading: Option<Field<'a>>,
    pub fields: Vec<Field<'a>>,
}

/// A form as somebody reads it, heading by heading.
pub(crate) fn sections(fields: &[Value]) -> Vec<Section<'_>> {
    let mut sections: Vec<Section<'_>> = Vec::new();
    for field in fields.iter().map(Field) {
        match sections.last_mut() {
            Some(last) if !field.is_heading() => last.fields.push(field),
            _ if field.is_heading() => sections.push(Section {
                heading: Some(field),
                fields: Vec::new(),
            }),
            _ => sections.push(Section {
                heading: None,
                fields: vec![field],
            }),
        }
    }
    sections
}

/// Adds a field, and says by which key it is known from now on.
///
/// It goes to the end of the first section. A heading goes to the end of the form, where it begins a section of its own.
pub(crate) fn add(t: Language, fields: &mut Vec<Value>, kind: &KindOfField) -> String {
    let mut number = 1;
    let mut key = format!("{}{number}", kind.word);
    while is_taken(fields, &key) {
        number += 1;
        key = format!("{}{number}", kind.word);
    }
    let graphable = json!({ "graphable": true });
    let mut field = json!({ "key": key, "type": kind.word, "label": t.text(kind.name) });
    let more = match kind.word {
        "shortText" => json!({ "maxLength": 120 }),
        "number" => json!({ "promote": graphable }),
        "scale" => json!({ "min": 0, "max": 10, "promote": graphable }),
        "singleSelect" | "multiSelect" => {
            let first = json!({ "value": "option-1", "label": say!(t, "admin.forms.firstChoice") });
            json!({ "options": [first] })
        }
        "codedValue" => json!({ "system": SYSTEMS.first().map(|(system, _)| system) }),
        _ => Value::Null,
    };
    if let (Some(field), Value::Object(more)) = (field.as_object_mut(), more) {
        field.extend(more);
    }
    let headings = fields.iter().enumerate().skip(1);
    let next = headings.filter(|_| kind.word != HEADING);
    let next = next.map(|(at, field)| (at, Field(field)));
    let place = next
        .filter(|(_, field)| field.is_heading())
        .map(|(at, _)| at)
        .next();
    fields.insert(place.unwrap_or(fields.len()), field);
    key
}

/// Whether a key is in the form already. What is in a group counts, because its keys are in the same answers.
fn is_taken(fields: &[Value], key: &str) -> bool {
    let mut all = fields.iter().map(Field);
    all.any(|field| field.key() == key || is_taken(field.children(), key))
}

/// Moves a field one place up or down. At the end it stays where it is.
pub(crate) fn shift(fields: &mut [Value], key: &str, is_up: bool) {
    let Some(from) = place(fields, key) else {
        return;
    };
    let to = if is_up {
        from.checked_sub(1)
    } else {
        Some(from + 1).filter(|to| *to < fields.len())
    };
    if let Some(to) = to {
        fields.swap(from, to);
    }
}

/// A name that nothing has yet: this one, or this one with a number after it.
pub(crate) fn unused(name: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let mut free = name.to_owned();
    let mut number = 1;
    while is_taken(&free) {
        number += 1;
        free = format!("{name}-{number}");
    }
    free
}

/// Words as something a program goes by: small letters and digits, with a hyphen between them. It is empty when there is
/// none of these in the words.
pub(crate) fn slug(words: &str) -> String {
    let words = words.to_lowercase();
    let parts = words.split(|sign: char| !sign.is_ascii_alphanumeric());
    let parts: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
    parts.join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_is_taken_gets_the_next_number() {
        let taken = ["diary", "diary-2", "diary-4"];
        let is_taken = |name: &str| taken.contains(&name);
        assert_eq!(unused("diary", is_taken), "diary-3");
        assert_eq!(unused("sleep", is_taken), "sleep");
    }

    fn keys(fields: &[Value]) -> Vec<&str> {
        fields.iter().map(|field| Field(field).key()).collect()
    }

    fn kind(word: &str) -> &'static KindOfField {
        KINDS.iter().find(|kind| kind.word == word).unwrap()
    }

    fn form() -> Vec<Value> {
        let form = json!([
            { "key": "about", "type": "sectionHeader", "label": "About" },
            { "key": "reason", "type": "longText", "label": "Reason" },
            { "key": "care", "type": "sectionHeader", "label": "Care" },
            { "key": "consent", "type": "signature", "label": "Consent" },
        ]);
        form.as_array().unwrap().clone()
    }

    #[test]
    fn a_new_field_stands_at_the_end_of_the_first_section() {
        let mut fields = form();
        assert_eq!(add(Language::En, &mut fields, kind("number")), "number1");
        assert_eq!(add(Language::En, &mut fields, kind("number")), "number2");
        let expected = ["about", "reason", "number1", "number2", "care", "consent"];
        assert_eq!(keys(&fields), expected);
    }

    #[test]
    fn a_new_field_stands_before_the_first_heading_when_the_form_begins_without_one() {
        let mut fields = form().split_off(1);
        add(Language::En, &mut fields, kind("date"));
        assert_eq!(keys(&fields), ["reason", "date1", "care", "consent"]);
        let mut nothing = Vec::new();
        add(Language::En, &mut nothing, kind("date"));
        assert_eq!(keys(&nothing), ["date1"]);
    }

    #[test]
    fn a_new_heading_begins_the_last_section() {
        let mut fields = form();
        add(Language::En, &mut fields, kind("sectionHeader"));
        assert_eq!(keys(&fields).last(), Some(&"sectionHeader1"));
    }

    #[test]
    fn a_new_key_is_not_one_that_a_group_has() {
        let mut fields = vec![json!({
            "key": "medicines",
            "type": "repeatingGroup",
            "label": "Medicines",
            "fields": [{ "key": "number1", "type": "number", "label": "Dose" }],
        })];
        assert_eq!(add(Language::En, &mut fields, kind("number")), "number2");
    }

    #[test]
    fn a_field_moves_one_place_and_never_out_of_the_form() {
        let mut fields = form();
        shift(&mut fields, "consent", true);
        assert_eq!(keys(&fields), ["about", "reason", "consent", "care"]);
        shift(&mut fields, "about", true);
        shift(&mut fields, "care", false);
        shift(&mut fields, "nobody", false);
        assert_eq!(keys(&fields), ["about", "reason", "consent", "care"]);
        shift(&mut fields, "about", false);
        assert_eq!(keys(&fields), ["reason", "about", "consent", "care"]);
    }

    #[test]
    fn whatever_is_written_down_differently_is_still_a_field() {
        let odd = json!({ "key": "odd", "type": "hologram", "options": 5, "conditions": "never" });
        let odd = Field(&odd);
        assert_eq!(odd.label(), "odd");
        assert_eq!(odd.kind_in_words(Language::En), "hologram");
        assert!(odd.choices().is_empty());
        assert!(odd.rules().is_none());
        assert_eq!(of(&Map::new()), &[] as &[Value]);
    }

    #[test]
    fn a_name_becomes_something_a_program_goes_by() {
        assert_eq!(slug("  Sports physical (2026) "), "sports-physical-2026");
        assert_eq!(slug("?!"), "");
    }
}
