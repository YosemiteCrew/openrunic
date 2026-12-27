//! Publishing a version of a form: whether it can be, the question before it is, and what the API has made of it.

use maud::{Html, html};
use openrunic_api_forms::definitions::{DefinitionAnswer, Publication, Seen};
use openrunic_api_forms::path;
use openrunic_app_core::{
    Answer, Asked, Change, Failure, Form, Message, Mistakes, PostForm, Reply, Visit, address, field,
};
use openrunic_forms_engine::{CompileError, Condition, Definition, Mistake, Scalar};
use openrunic_i18n::{Language, say, verbatim};
use openrunic_schema::Instant;
use openrunic_ui::{Button, ButtonVariant, Control, Icon, Modal, ModalWidth, Press};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::fields::{self, Field};
use crate::forms::{self, Beside, FORMS, Library, Open, Shown, purpose, refused};

/// The address of the question.
pub(crate) const PUBLISH: &str = "/admin/forms/publish";

/// What the question sends.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Sure {
    /// When the version was last changed, as the question had it.
    seen: Option<Instant>,
}

pub(crate) async fn ask(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
    let library = Library::of(&visit, &shown).await;
    // When the forms did not come, the page behind the question says so and there is nothing to ask about.
    let Ok(read) = &library else {
        return forms::page(&visit, &shown, library, Beside::default());
    };
    let open = read.open().map_err(|failure| about(visit.t, failure))?;
    let sure = Sure {
        seen: Some(open.version.updated_at),
    };
    let question = question(visit.t, open, &Form::new(&sure).named("publish"), false);
    // Whoever may only read forms is not asked, and the page behind the question says why.
    let beside = Beside {
        over: read.may_write.then_some(question),
        ..Beside::default()
    };
    forms::page(&visit, &shown, library, beside)
}

pub(crate) async fn publish(Asked(shown): Asked<Shown>, change: Change<Sure>) -> Answer<Reply> {
    let t = change.t;
    let about = |failure| about(t, failure);
    let library = Library::of(&change, &shown).await.map_err(about)?;
    let open = library.open().map_err(about)?;
    let version = &open.version;
    let published = if !open.is_draft() || change.values.seen != Some(version.updated_at) {
        Err(refused(say!(t, "admin.forms.changedMeanwhile")))
    } else if !wrong(version).is_empty() {
        // The question says what is wrong instead of asking.
        Err(Mistakes::default())
    } else {
        let publication = Publication {
            form_definition_id: version.id,
            compiled: Map::new(),
            promotion_manifest: None,
            published_at: None,
        };
        // The API looks once more whether it is still the version that somebody has read.
        let seen = Seen {
            unchanged_since: change.values.seen,
        };
        let path = address(&path::publish_definition(version.id), &seen);
        change.post::<DefinitionAnswer>(&path, &publication).await
    };
    match published {
        Ok(published) => {
            let number = verbatim(published.version);
            let title = say!(t, "admin.forms.published.title", version = number);
            let name = &published.title;
            let text = say!(t, "admin.forms.published.message", name = name);
            let there = address(FORMS, &open.address());
            change.done(there, Message::done(title, text))
        }
        Err(mistakes) => {
            let sure = Sure {
                seen: Some(version.updated_at),
            };
            let form = Form::sent(&sure, &mistakes).named("publish");
            let beside = Beside {
                over: Some(question(t, open, &form, true)),
                ..Beside::default()
            };
            change.again(
                &mistakes,
                forms::page(&change, &shown, Ok(library), beside)?,
            )
        }
    }
}

fn about(t: Language, failure: Failure) -> Failure {
    failure.about(say!(t, "admin.forms.subject"))
}

/// Asks before a version is published, and says what that means. A version that cannot be published gets the reasons
/// instead, each with the way to its field.
fn question(t: Language, open: &Open, form: &Form<'_, Sure>, is_refused: bool) -> Html {
    let version = &open.version;
    let number = verbatim(version.version);
    let wrong = if open.is_draft() {
        wrong(version)
    } else {
        Vec::new()
    };
    let is_ready = open.is_draft() && wrong.is_empty();
    let there = open.address();
    let back = address(FORMS, &there);
    let back = Press::Open(&back);
    let purpose = t.text(purpose(version.bind_to));
    let (title, description) = if let Some(settled) = open.settled(t) {
        (settled, say!(t, "admin.forms.publish.already").to_owned())
    } else if is_ready {
        (
            say!(t, "admin.forms.publish.title", version = number),
            say!(
                t,
                "admin.forms.publish.description",
                name = version.title,
                version = number,
                purpose = purpose
            ),
        )
    } else {
        (
            say!(t, "admin.forms.publish.notReady.title", version = number),
            say!(t, "admin.forms.publish.notReady.description").to_owned(),
        )
    };
    let all = fields::of(&version.definition);
    let body = html! {
        (field!(form.seen).hidden())
        @if is_refused { (form.summary(t)) }
        @if !wrong.is_empty() {
            ul class="or-publish__wrong" {
                @for (key, mistake) in &wrong {
                    @let field = Shown { field: around(all, key).to_owned(), ..there.clone() };
                    li {
                        // Without the class of the links that stand alone: inside a sentence a link needs its line.
                        a href=(address(FORMS, &field)) { (called(all, key)) }
                        ": " (in_words(t, all, mistake))
                    }
                }
            }
        }
    };
    let modal = html! {
        (Modal {
            alert: true,
            width: ModalWidth::Decision,
            title: &title,
            description: &description,
            body: Some(body),
            close: Some(Control { label: say!(t, "common.close"), press: back }),
            footer: Some(html! {
                (Button {
                    label: say!(t, "admin.forms.publish.back"),
                    variant: ButtonVariant::Secondary,
                    press: back,
                    closes: true,
                    ..Button::default()
                })
                @if is_ready {
                    (Button {
                        label: &say!(t, "admin.forms.publishVersion", version = number),
                        icon: Some(Icon::Upload),
                        busy: say!(t, "admin.forms.publish.busy"),
                        ..Button::default()
                    })
                }
            }),
            ..Modal::default()
        })
    };
    let here = address(PUBLISH, &there);
    html! { (PostForm::new(t, form, &here, modal)) }
}

/// Why a version cannot be published: a field, and what is wrong with it. The API has the last word and asks the same
/// engine. Asking it here first lets the page say it in the language of whoever reads it.
///
/// The engine takes a rule that waits for a choice the list does not have. The field would never be shown, and nobody could
/// change that once it is published, so that is looked for here.
fn wrong(version: &DefinitionAnswer) -> Vec<(String, Reason)> {
    let mut whole = version.definition.clone();
    whole.extend(
        [
            ("key", json!(version.key)),
            ("version", json!(version.version)),
            ("title", json!(version.title)),
            ("bindTo", json!(version.bind_to)),
        ]
        .map(|(member, value)| (member.to_owned(), value)),
    );
    let Ok(definition) = serde_json::from_value::<Definition>(Value::Object(whole)) else {
        let fields = fields::of(&version.definition).iter();
        let odd = fields.filter(|field| {
            serde_json::from_value::<openrunic_forms_engine::Field>((*field).clone()).is_err()
        });
        return odd
            .map(|field| (Field(field).key().to_owned(), Reason::Unreadable))
            .collect();
    };
    let errors = openrunic_forms_engine::Form::compile(definition)
        .err()
        .unwrap_or_default();
    let reason = |error: CompileError| (error.field_key, Reason::Mistake(error.mistake));
    let errors = errors.into_iter().map(reason);
    errors.chain(without_choice(&version.definition)).collect()
}

/// The fields that wait for a choice nobody can make, because it was taken out of its list or has other words now.
fn without_choice(definition: &Map<String, Value>) -> Vec<(String, Reason)> {
    let all = fields::of(definition);
    let is_gone = |asked: &str, answer: &Scalar| {
        let mut lists = every(all).filter(|field| field.key() == asked && field.is_list());
        let is_it = |value: &str| matches!(answer, Scalar::Text(text) if text == value);
        lists.any(|list| !list.choices().iter().any(|choice| is_it(&choice.value)))
    };
    let mut gone = Vec::new();
    for field in every(all) {
        let rules = field.rules().unwrap_or_default();
        let answers = rules.iter().flat_map(|rule| awaited(&rule.when));
        for (asked, _) in answers.filter(|(asked, answer)| is_gone(asked, answer)) {
            let reason = Reason::GoneChoice(asked.to_owned());
            gone.push((field.key().to_owned(), reason));
        }
    }
    gone
}

/// The answers that a rule names, each with the key of its question.
fn awaited(when: &Condition) -> Vec<(&str, &Scalar)> {
    match when {
        Condition::All { of } | Condition::Any { of } => of.iter().flat_map(awaited).collect(),
        Condition::Not { of } => awaited(of),
        Condition::Compare { field, value, .. } => vec![(field, value)],
        Condition::Membership { field, values, .. } => {
            values.iter().map(|value| (field.as_str(), value)).collect()
        }
        _ => Vec::new(),
    }
}

/// What is wrong with a field.
enum Reason {
    /// The engine cannot read it at all.
    Unreadable,
    /// It waits for a choice that this question does not have.
    GoneChoice(String),
    Mistake(Mistake),
}

/// The fields of a form, with those that stand in a group.
fn every(all: &[Value]) -> impl Iterator<Item = Field<'_>> {
    let children = all.iter().flat_map(|field| Field(field).children());
    all.iter().chain(children).map(Field)
}

/// What a field is called, wherever in the form it is.
fn called<'a>(all: &'a [Value], key: &'a str) -> &'a str {
    let mut every = every(all);
    every
        .find(|field| field.key() == key)
        .map_or(key, Field::label)
}

/// What can be opened in the builder to get to a field: itself, or the group that it stands in.
fn around<'a>(all: &'a [Value], key: &'a str) -> &'a str {
    let is_it = |field: &Value| Field(field).key() == key;
    let mut fields = all.iter();
    fields
        .find(|field| is_it(field) || Field(field).children().iter().any(is_it))
        .map_or(key, |field| Field(field).key())
}

fn in_words(t: Language, all: &[Value], reason: &Reason) -> String {
    let mistake = match reason {
        Reason::Mistake(mistake) => mistake,
        Reason::Unreadable => return say!(t, "admin.forms.mistake.unreadable").to_owned(),
        Reason::GoneChoice(asked) => {
            let asked = called(all, asked);
            return say!(t, "admin.forms.mistake.goneChoice", field = asked);
        }
    };
    let words = match mistake {
        Mistake::InvalidFieldKey => say!(t, "admin.forms.mistake.key"),
        Mistake::DuplicateFieldKey => say!(t, "admin.forms.mistake.sameKey"),
        Mistake::NestedRepeatingGroup { .. } => say!(t, "admin.forms.mistake.nestedGroup"),
        Mistake::EmptyRepeatingGroup => say!(t, "admin.forms.mistake.emptyGroup"),
        Mistake::EmptyOptionList => say!(t, "admin.forms.mistake.noChoices"),
        Mistake::DuplicateOptionValue { option_value } => {
            return say!(t, "admin.forms.mistake.sameValue", value = option_value);
        }
        Mistake::InvalidScaleRange => say!(t, "admin.forms.mistake.scale"),
        Mistake::MissingCodeSystem => say!(t, "admin.forms.mistake.system"),
        Mistake::UnpromotableField { .. } => say!(t, "admin.forms.mistake.notIndexed"),
        Mistake::UnknownConditionField { .. } => say!(t, "admin.forms.mistake.goneQuestion"),
        Mistake::ConditionTargetHasNoAnswer { referenced_key, .. } => {
            let asked = called(all, referenced_key);
            return say!(t, "admin.forms.mistake.noAnswer", field = asked);
        }
        Mistake::CrossRepeatReference { referenced_key } => {
            let asked = called(all, referenced_key);
            return say!(t, "admin.forms.mistake.otherGroup", field = asked);
        }
        Mistake::EmptyConditionGroup => say!(t, "admin.forms.mistake.emptyRule"),
        Mistake::ConditionCycle { cycle } => {
            let labels: Vec<_> = cycle.iter().map(|key| called(all, key)).collect();
            return say!(t, "admin.forms.mistake.circle", fields = labels.join(", "));
        }
    };
    words.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is said about a form with these fields, with the name of the field before it.
    fn said(fields: &Value) -> Vec<String> {
        let version = json!({
            "id": "019f7285-e062-7000-8b30-557a9fc4e90e",
            "key": "sleep-diary",
            "version": 1,
            "status": "DRAFT",
            "title": "Sleep diary",
            "description": null,
            "bindTo": "PORTAL",
            "definition": { "fields": fields },
            "compiled": null,
            "promotionManifest": null,
            "publishedAt": null,
            "publishedById": null,
            "retiredAt": null,
            "createdAt": "2026-08-01T09:00:00.000Z",
            "updatedAt": "2026-08-01T09:00:00.000Z",
        });
        let version: DefinitionAnswer = serde_json::from_value(version).unwrap();
        let all = fields::of(&version.definition);
        let wrong = wrong(&version).into_iter();
        wrong
            .map(|(key, reason)| {
                let field = called(all, &key);
                format!("{field}: {}", in_words(Language::En, all, &reason))
            })
            .collect()
    }

    #[test]
    fn a_form_without_a_mistake_can_be_published() {
        assert!(said(&json!([{ "key": "hours", "type": "number", "label": "Hours" }])).is_empty());
        assert!(said(&json!([])).is_empty());
    }

    #[test]
    fn every_mistake_is_said_in_words_and_with_the_name_of_its_field() {
        let after = |field: &str| {
            json!([{
                "effect": "show",
                "when": { "kind": "compare", "field": field, "operator": "equals", "value": true },
            }])
        };
        // A rule as another program may have written it, with one answer inside of another rule.
        let waits = |answer: Value| {
            json!([{
                "effect": "show",
                "when": { "kind": "not", "of": { "kind": "any", "of": [
                    { "kind": "compare", "field": "mood", "operator": "equals", "value": "good" },
                    { "kind": "membership", "field": "mood", "operator": "in", "values": [answer] },
                ] } },
            }])
        };
        let hours = json!({ "key": "hours", "type": "number", "label": "Hours" });
        let group = |key: &str, fields: Value| json!({ "key": key, "type": "repeatingGroup", "label": "Nights", "fields": fields });
        for (fields, expected) in [
            (
                json!([{ "key": "1st", "type": "date", "label": "First" }]),
                "First: Its key can only have letters, digits and underscores, and begins with a letter.",
            ),
            (
                json!([hours, { "key": "hours", "type": "date", "label": "Again" }]),
                "Hours: Another field of this form has the same key.",
            ),
            (
                json!([group("nights", json!([group("deeper", json!([hours]))]))]),
                "Nights: A group cannot stand in another group.",
            ),
            (
                json!([group("nights", json!([]))]),
                "Nights: The group has no fields.",
            ),
            (
                json!([{ "key": "mood", "type": "singleSelect", "label": "Mood", "options": [] }]),
                "Mood: There is nothing to choose from.",
            ),
            (
                json!([{
                    "key": "mood",
                    "type": "singleSelect",
                    "label": "Mood",
                    "options": [{ "value": "a", "label": "Good" }, { "value": "a", "label": "Bad" }],
                }]),
                "Mood: Two choices are kept as \u{201c}a\u{201d}, so an answer could mean either.",
            ),
            (
                json!([{ "key": "rest", "type": "scale", "label": "Rest", "min": 5, "max": 5 }]),
                "Rest: The lowest number of the scale has to be below the highest.",
            ),
            (
                json!([{ "key": "why", "type": "codedValue", "label": "Why", "system": " " }]),
                "Why: It does not say which code system its codes are from.",
            ),
            (
                json!([{
                    "key": "name",
                    "type": "signature",
                    "label": "Name",
                    "promote": { "graphable": true },
                }]),
                "Name: Its answers cannot be graphed.",
            ),
            (
                json!([{ "key": "more", "type": "date", "label": "More", "conditions": after("gone") }]),
                "More: It depends on a question that is no longer in the form.",
            ),
            (
                json!([
                    { "key": "top", "type": "sectionHeader", "label": "Top" },
                    { "key": "more", "type": "date", "label": "More", "conditions": after("top") },
                ]),
                "More: It depends on \u{201c}Top\u{201d}, which nobody answers.",
            ),
            (
                json!([
                    group("nights", json!([{ "key": "slept", "type": "boolean", "label": "Slept" }])),
                    { "key": "more", "type": "date", "label": "More", "conditions": after("slept") },
                ]),
                "More: It depends on \u{201c}Slept\u{201d}, which is answered several times in a group.",
            ),
            (
                json!([{
                    "key": "more",
                    "type": "date",
                    "label": "More",
                    "conditions": [{ "effect": "show", "when": { "kind": "all", "of": [] } }],
                }]),
                "More: Its rule says nothing.",
            ),
            (
                json!([
                    { "key": "one", "type": "boolean", "label": "One", "conditions": after("two") },
                    { "key": "two", "type": "boolean", "label": "Two", "conditions": after("one") },
                ]),
                "One: Whether it is shown depends on itself: One, Two, One.",
            ),
            (
                json!([
                    { "key": "mood", "type": "multiSelect", "label": "Mood", "options": [{ "value": "good", "label": "Good" }] },
                    { "key": "more", "type": "date", "label": "More", "conditions": waits(json!("bad")) },
                ]),
                "More: It depends on a choice of \u{201c}Mood\u{201d} that is no longer there.",
            ),
            (
                json!([hours, { "key": "odd", "type": "hologram", "label": "Odd" }]),
                "Odd: The form engine cannot read it. Remove the field and add it again.",
            ),
        ] {
            assert_eq!(said(&fields), [expected]);
        }
    }

    #[test]
    fn a_field_in_a_group_is_reached_through_the_group() {
        let all = json!([
            { "key": "first", "type": "date", "label": "First" },
            { "key": "nights", "type": "repeatingGroup", "label": "Nights", "fields": [
                { "key": "slept", "type": "boolean", "label": "Slept" },
            ] },
        ]);
        let all = all.as_array().unwrap();
        for (key, opens) in [
            ("first", "first"),
            ("nights", "nights"),
            ("slept", "nights"),
            ("gone", "gone"),
        ] {
            assert_eq!(around(all, key), opens);
        }
    }
}
