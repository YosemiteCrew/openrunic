//! What shows a field, as a sentence somebody can read and type, and the way back to the rule.
//!
//! The rules of the engine are trees, and most forms need only the smallest one: this question has that answer. That one
//! has a sentence. Whatever else is in a form is left alone, because half of a rule shown is worse than none.

use openrunic_forms_engine::{Condition, Effect, Equality, Rule, Scalar};
use openrunic_i18n::{Language, say};
use openrunic_schema::Day;
use serde_json::Value;

use crate::fields::{self, Field};

/// When a field is shown.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Shows {
    Always,
    /// When a question has an answer. This is the sentence that says so.
    When(String),
    /// By a rule that has no sentence here. It stays as it is.
    Otherwise,
}

impl Shows {
    pub(crate) fn of(t: Language, field: Field<'_>, fields: &[Value]) -> Self {
        let rules = field.rules();
        let Some([rule]) = rules.as_deref() else {
            return match rules {
                Some(rules) if rules.is_empty() => Self::Always,
                _ => Self::Otherwise,
            };
        };
        let Rule {
            effect: Effect::Show,
            when:
                Condition::Compare {
                    field: asked,
                    operator: Equality::Equals,
                    value,
                },
        } = rule
        else {
            return Self::Otherwise;
        };
        let asked = fields::find(fields, asked);
        let sentence = asked.and_then(|asked| Some(sentence(t, asked, &words(t, asked, value)?)));
        sentence.map_or(Self::Otherwise, Self::When)
    }
}

fn sentence(t: Language, asked: Field<'_>, answer: &str) -> String {
    say!(
        t,
        "admin.forms.showWhen",
        field = asked.label(),
        answer = answer
    )
}

/// An answer as the form says it.
fn words(t: Language, asked: Field<'_>, answer: &Scalar) -> Option<String> {
    match (asked.kind(), answer) {
        ("boolean", Scalar::Flag(true)) => Some(say!(t, "admin.forms.answer.yes").to_owned()),
        ("boolean", Scalar::Flag(false)) => Some(say!(t, "admin.forms.answer.no").to_owned()),
        ("number" | "scale", Scalar::Number(number)) => Some(number.to_string()),
        ("shortText" | "longText" | "date", Scalar::Text(text)) => Some(text.clone()),
        ("singleSelect" | "multiSelect", Scalar::Text(value)) => {
            let mut choices = asked.choices().into_iter();
            choices
                .find(|choice| choice.value == *value)
                .map(|choice| choice.label)
        }
        _ => None,
    }
}

/// The way back: what is kept for an answer that somebody has typed.
fn answer(t: Language, asked: Field<'_>, typed: &str) -> Option<Scalar> {
    let is = |words: &str| words.eq_ignore_ascii_case(typed);
    match asked.kind() {
        "boolean" if is(say!(t, "admin.forms.answer.yes")) => Some(Scalar::Flag(true)),
        "boolean" if is(say!(t, "admin.forms.answer.no")) => Some(Scalar::Flag(false)),
        "number" | "scale" => {
            let number: Option<f64> = typed.parse().ok();
            number
                .filter(|number| number.is_finite())
                .map(Scalar::Number)
        }
        "date" => {
            let day: Option<Day> = typed.parse().ok();
            day.map(|day| Scalar::Text(day.to_string()))
        }
        "shortText" | "longText" if !typed.is_empty() => Some(Scalar::Text(typed.to_owned())),
        "singleSelect" | "multiSelect" => {
            let mut choices = asked.choices().into_iter();
            choices
                .find(|choice| is(&choice.label))
                .map(|choice| Scalar::Text(choice.value))
        }
        _ => None,
    }
}

/// Stands for the answer while a sentence is taken apart. No label has it.
const ANSWER: &str = "\u{1f}";

/// The rule that a sentence stands for, or `None` when it is about no question of this form.
///
/// The longest question that fits is meant: "Show when Pain at night is Yes" is not about a question "Pain" with the answer
/// "at night is Yes". Of two with the same words it is the first.
pub(crate) fn rule(t: Language, typed: &str, field: &str, fields: &[Value]) -> Option<Rule> {
    let others = fields
        .iter()
        .map(Field)
        .filter(|other| other.key() != field);
    let rules = others.rev().filter_map(|asked| {
        let sentence = sentence(t, asked, ANSWER);
        let (before, after) = sentence.split_once(ANSWER)?;
        let rest = without(typed.trim(), before)?;
        let typed = match after.trim_end() {
            "" => rest,
            after => rest.strip_suffix(after)?,
        };
        let value = answer(t, asked, typed.trim())?;
        let rule = Rule {
            effect: Effect::Show,
            when: Condition::Compare {
                field: asked.key().to_owned(),
                operator: Equality::Equals,
                value,
            },
        };
        Some((asked.label().len(), rule))
    });
    let rule = rules.max_by_key(|(length, _)| *length);
    rule.map(|(_, rule)| rule)
}

/// What comes after the beginning of a sentence, whether somebody has typed it in small letters or not.
fn without<'a>(typed: &'a str, beginning: &str) -> Option<&'a str> {
    let head = typed.get(..beginning.len())?;
    head.eq_ignore_ascii_case(beginning)
        .then(|| typed.get(beginning.len()..))?
}

/// The sentences nobody has to type: one for each answer that can be chosen somewhere in the form.
pub(crate) fn sentences(t: Language, field: &str, fields: &[Value]) -> Vec<String> {
    let others = fields
        .iter()
        .map(Field)
        .filter(|other| other.key() != field);
    let sentences = others.flat_map(|asked| {
        let answers = match asked.kind() {
            "boolean" => vec![
                say!(t, "admin.forms.answer.yes").to_owned(),
                say!(t, "admin.forms.answer.no").to_owned(),
            ],
            "singleSelect" | "multiSelect" => {
                let choices = asked.choices().into_iter();
                choices.map(|choice| choice.label).collect()
            }
            _ => Vec::new(),
        };
        answers
            .into_iter()
            .map(move |answer| sentence(t, asked, &answer))
    });
    sentences.collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn form() -> Vec<Value> {
        let form = json!([
            { "key": "smoker", "type": "boolean", "label": "Do you smoke?" },
            { "key": "amount", "type": "number", "label": "Cigarettes a day" },
            { "key": "since", "type": "date", "label": "Since when?" },
            { "key": "why", "type": "shortText", "label": "Why?" },
            {
                "key": "help",
                "type": "multiSelect",
                "label": "What would help",
                "options": [{ "value": "gum", "label": "Chewing gum" }],
            },
            { "key": "consent", "type": "signature", "label": "Signed" },
        ]);
        form.as_array().unwrap().clone()
    }

    fn there_and_back(t: Language, typed: &str) -> Shows {
        let mut fields = form();
        let rule = rule(t, typed, "consent", &fields);
        let conditions: Vec<Rule> = rule.into_iter().collect();
        fields.last_mut().unwrap()["conditions"] = json!(conditions);
        Shows::of(t, Field(fields.last().unwrap()), &fields)
    }

    #[test]
    fn a_sentence_about_every_kind_of_question_is_understood() {
        for sentence in [
            "Show when Do you smoke? is Yes",
            "Show when Do you smoke? is No",
            "Show when Cigarettes a day is 20",
            "Show when Cigarettes a day is 0.5",
            "Show when Since when? is 2020-02-29",
            "Show when Why? is Habit, mostly",
            "Show when What would help is Chewing gum",
        ] {
            assert_eq!(
                there_and_back(Language::En, sentence),
                Shows::When(sentence.to_owned())
            );
        }
        let spanish = "Mostrar cuando Do you smoke? sea Sí";
        assert_eq!(
            there_and_back(Language::Es, spanish),
            Shows::When(spanish.to_owned())
        );
    }

    #[test]
    fn small_letters_and_spaces_around_it_do_not_matter() {
        assert_eq!(
            there_and_back(Language::En, "  show WHEN do you smoke? is yes "),
            Shows::When("Show when Do you smoke? is Yes".to_owned())
        );
    }

    #[test]
    fn a_sentence_that_is_not_about_the_form_is_no_rule() {
        for sentence in [
            "Show when Do you smoke? is Perhaps",
            "Show when Do you drink? is Yes",
            "Show when Cigarettes a day is many",
            "Show when Cigarettes a day is NaN",
            "Show when Since when? is 2021-02-29",
            "Show when Why? is ",
            "Show when What would help is A walk",
            "Show when Signed is Yes",
            "If they smoke",
            "ñ",
        ] {
            assert_eq!(
                there_and_back(Language::En, sentence),
                Shows::Always,
                "{sentence}"
            );
        }
    }

    #[test]
    fn a_field_does_not_depend_on_itself() {
        let typed = "Show when Do you smoke? is Yes";
        assert_eq!(rule(Language::En, typed, "smoker", &form()), None);
    }

    #[test]
    fn a_rule_without_a_sentence_is_left_alone() {
        let smokes =
            json!({ "kind": "compare", "field": "smoker", "operator": "equals", "value": true });
        let not =
            json!({ "kind": "compare", "field": "smoker", "operator": "notEquals", "value": true });
        let gone =
            json!({ "kind": "compare", "field": "gone", "operator": "equals", "value": true });
        let wrong =
            json!({ "kind": "compare", "field": "smoker", "operator": "equals", "value": 7.0 });
        let removed =
            json!({ "kind": "compare", "field": "help", "operator": "equals", "value": "patch" });
        for conditions in [
            json!([{ "effect": "hide", "when": smokes }]),
            json!([{ "effect": "show", "when": not }]),
            json!([{ "effect": "show", "when": gone }]),
            json!([{ "effect": "show", "when": wrong }]),
            json!([{ "effect": "show", "when": removed }]),
            json!([{ "effect": "show", "when": smokes }, { "effect": "require", "when": smokes }]),
            json!("nothing the engine reads"),
        ] {
            let field = json!({ "key": "more", "type": "shortText", "conditions": conditions });
            assert_eq!(
                Shows::of(Language::En, Field(&field), &form()),
                Shows::Otherwise,
                "{conditions}"
            );
        }
    }

    #[test]
    fn what_can_be_chosen_is_suggested() {
        let expected = [
            "Show when Do you smoke? is Yes",
            "Show when Do you smoke? is No",
            "Show when What would help is Chewing gum",
        ];
        assert_eq!(sentences(Language::En, "consent", &form()), expected);
        assert_eq!(sentences(Language::En, "smoker", &form()).len(), 1);
    }

    #[test]
    fn the_longest_question_that_fits_is_meant_and_of_two_with_one_name_the_first() {
        let all = json!([
            { "key": "pain", "type": "shortText", "label": "Pain" },
            { "key": "night", "type": "boolean", "label": "Pain is worse at night" },
            { "key": "again", "type": "boolean", "label": "Pain is worse at night" },
        ]);
        let all = all.as_array().unwrap();
        for (typed, meant) in [
            ("Show when Pain is worse at night is Yes", "night"),
            ("Show when Pain is worse", "pain"),
        ] {
            let rule = rule(Language::En, typed, "", all).unwrap();
            let Condition::Compare { field, .. } = rule.when else {
                panic!("{typed}");
            };
            assert_eq!(field, meant, "{typed}");
        }
    }
}
