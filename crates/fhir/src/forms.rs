//! The forms a practice draws up, and what people filled in.
//!
//! A form is run by our own rules, and a `Questionnaire` has fewer of them. One that quietly asked
//! something else than the form did would be worse than none, so whatever is lost on the way is said in the
//! resource, at the question it is about, and as a [`Gap`] beside it.

use std::fmt;

use openrunic_database::tables::forms::{FormBinding, FormDefinition, FormSubmission};
use openrunic_forms_engine::{
    Answer, Answers, Binding, Choice, CompileError, Condition, Definition, Effect, Equality, Field,
    Form, Kind, Membership, Order, Presence, Scalar, is_blank,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    code::Coded,
    element::{code as tidy, content, extension, given, quantity, reference, resource},
    system,
};

/// Why a form that is kept cannot be used.
#[derive(Debug)]
pub enum FormError {
    /// What is kept is not the definition of a form.
    Unreadable {
        /// The key and the version of the form.
        form: String,
        /// The first thing that is wrong with it.
        error: serde_json::Error,
    },
    /// It is one, and it does not compile.
    Refused {
        /// The key and the version of the form.
        form: String,
        /// Everything that is wrong with it.
        errors: Vec<CompileError>,
    },
}

impl fmt::Display for FormError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable { form, error } => {
                write!(f, "The form {form} cannot be read: {error}.")
            }
            Self::Refused { form, errors } => {
                write!(f, "The form {form} does not compile.")?;
                errors
                    .iter()
                    .try_for_each(|error| write!(f, " {}: {error}", error.field_key))
            }
        }
    }
}

impl std::error::Error for FormError {}

/// What a form does and its `Questionnaire` cannot say.
///
/// A program that has only the resource asks something else than the form does, so whoever hands the
/// resource on has to know.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Gap {
    /// When a field is shown. The item is in the resource as one that is always shown.
    ConditionNotRepresentable {
        /// The key of the field.
        field_key: String,
    },
    /// That a field has to be answered in some cases and not in others.
    ConditionalRequirement {
        /// The key of the field.
        field_key: String,
    },
}

impl fmt::Display for Gap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ConditionNotRepresentable { .. } => {
                "FHIR cannot say when this field is shown. An enableWhen is one flat list, and it \
                 compares a question with values that could be its answer."
            }
            Self::ConditionalRequirement { .. } => {
                "FHIR cannot say that a field has to be answered in some cases only."
            }
        })
    }
}

/// What the column `definition` holds. Everything else about a form is in columns of its own, because
/// forms are looked for by it.
#[derive(Deserialize)]
#[serde(expecting = "the fields of a form")]
struct Kept {
    fields: Option<Vec<Field>>,
}

/// Puts a form together from its row, and compiles it.
///
/// It is made from what the practice drew up and not from the column `compiled`. That one comes from
/// whoever published the form, and a resource we put our name to has to come from the record. A form
/// without fields is one that somebody has just begun.
///
/// # Errors
///
/// When what is kept is no form, or one that does not compile.
pub fn form(row: &FormDefinition) -> Result<Form, FormError> {
    let form = || format!("{} v{}", row.key, row.version);
    let kept =
        Option::<Kept>::deserialize(&row.definition).map_err(|error| FormError::Unreadable {
            form: form(),
            error,
        })?;
    let definition = Definition {
        key: row.key.clone(),
        version: row.version,
        title: row.title.clone(),
        description: row.description.clone(),
        bind_to: match row.bind_to {
            FormBinding::Patient => Binding::Patient,
            FormBinding::Encounter => Binding::Encounter,
            FormBinding::Portal => Binding::Portal,
            FormBinding::Referral => Binding::Referral,
        },
        fields: kept.and_then(|kept| kept.fields).unwrap_or_default(),
    };
    Form::compile(definition).map_err(|errors| FormError::Refused {
        form: form(),
        errors,
    })
}

/// A form, and what could not be said about it.
///
/// `base` is the address under which this server answers for FHIR. A form is known elsewhere by its
/// address, so it has to be one that leads here.
///
/// What FHIR R4 has no element for is left out: the unit, the limits and the steps of a number, the
/// ends of a scale, how many choices are made, how often a group is repeated, and the words of a choice
/// that is kept as something shorter. The unit is said with every answer. The help below a field and how
/// it is laid out are for whoever fills the form in here. Where a form is offered, which of its answers
/// are indexed, who published it and when, and when it was retired are the practice's own business.
#[must_use]
pub fn questionnaire(row: &FormDefinition, form: &Form, base: &str) -> (Value, Vec<Gap>) {
    let mut gaps = Vec::new();
    let fields = form.definition().fields.iter();
    let items: Vec<_> = fields.map(|field| item(form, field, &mut gaps)).collect();
    let questionnaire = resource(
        "Questionnaire",
        row.id,
        row.updated_at,
        json!({
            "url": address(base, &row.key),
            "version": row.version.to_string(),
            "name": name(&row.key),
            "title": row.title,
            "status": row.status.code(),
            "subjectType": ["Patient"],
            "description": row.description,
            "item": items,
        }),
    );
    (questionnaire, gaps)
}

/// What somebody filled in.
///
/// Answers to questions that are not on the page are left out. FHIR says that such an item has none, and
/// the answer to one is kept only so that it is there again when the question is. An answer that is not
/// what its field asks for is left out as well, because a text where a number belongs makes the whole
/// resource unreadable. An answer that is only out of range is said.
///
/// `authored` is when it was finished. One that is not finished yet goes by the time it is about, so
/// that every response has a date and a list of them has an order.
///
/// `author` is the member of staff who filled it in. Without one it was somebody else, and there is no
/// row that says who. Who signed it and when is said by the signature, which is a `Provenance`.
#[must_use]
pub fn questionnaire_response(row: &FormSubmission, form: &Form, base: &str) -> Value {
    let nothing = Answers::new();
    let answers = row.values.as_object().unwrap_or(&nothing);
    let states = form.states(answers);
    let answered = |field: &Field, repetition, answer: Option<&Value>| {
        let answer = answer.filter(|_| states.shows(&field.key, repetition));
        let name = format!("value{}", types(&field.kind).1);
        let values = answer.map_or_else(Vec::new, |answer| values(field, answer));
        let value = |value| given(value, |value| json!({ name.as_str(): value }));
        let values: Vec<_> = values.into_iter().map(value).collect();
        given(
            values,
            |values| json!({ "linkId": field.key, "text": field.label, "answer": values }),
        )
    };
    let items = form.definition().fields.iter().flat_map(|field| {
        if !matches!(field.kind, Kind::RepeatingGroup { .. }) {
            return vec![answered(field, 0, answers.get(&field.key))];
        }
        let is_shown = states.shows(&field.key, 0);
        let repetitions = if is_shown {
            field.repetitions(answers)
        } else {
            0
        };
        // One in which nothing was answered is still one, or the third medicine would become the second.
        let group = |repetition| {
            let items = field.children().iter().map(|child| {
                let answer = answers.get(&child.key);
                answered(
                    child,
                    repetition,
                    answer.and_then(|all| all.get(repetition)),
                )
            });
            json!({ "linkId": field.key, "text": field.label, "item": items.collect::<Vec<_>>() })
        };
        (0..repetitions).map(group).collect()
    });

    let asked = form.definition();
    resource(
        "QuestionnaireResponse",
        row.id,
        row.updated_at,
        json!({
            "extension": [
                extension(system::extension::LOCAL_STATUS, "valueCode", row.status.unsaid()),
            ],
            "questionnaire": given(address(base, &asked.key), |address| {
                json!(format!("{}|{}", address.as_str().unwrap_or_default(), asked.version))
            }),
            "status": row.status.code(),
            "subject": reference("Patient", row.patient_id),
            "encounter": reference("Encounter", row.encounter_id),
            "authored": row.completed_at.unwrap_or(row.effective_at),
            "author": reference("Practitioner", row.completed_by_user_id),
            "item": items.collect::<Vec<_>>(),
        }),
    )
}

/// The address of a form. Every version of it has the same.
fn address(base: &str, key: &str) -> Value {
    let base = base.trim_end_matches('/');
    given(key, |_| json!(format!("{base}/Questionnaire/{key}")))
}

/// The key as the name of a type, which is what FHIR wants a name to be: `intake-vitals` is
/// `IntakeVitals`.
fn name(key: &str) -> Option<String> {
    let words = key.split(|character: char| !character.is_ascii_alphanumeric());
    let name: String = words
        .flat_map(|word| {
            let mut letters = word.chars();
            let first = letters.next().map(|first| first.to_ascii_uppercase());
            first.into_iter().chain(letters)
        })
        .collect();
    name.starts_with(|first: char| first.is_ascii_uppercase())
        .then_some(name)
}

/// What FHIR calls a question of this kind, and what it calls an answer to one.
fn types(kind: &Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::ShortText { .. } => ("string", "String"),
        Kind::LongText { .. } => ("text", "String"),
        Kind::Number { unit: None, .. } => ("decimal", "Decimal"),
        Kind::Number { unit: Some(_), .. } => ("quantity", "Quantity"),
        Kind::Date => ("date", "Date"),
        Kind::Datetime => ("dateTime", "DateTime"),
        Kind::SingleSelect { .. } | Kind::MultiSelect { .. } => ("choice", "String"),
        Kind::Boolean => ("boolean", "Boolean"),
        Kind::Scale { .. } => ("integer", "Integer"),
        Kind::Signature { .. } | Kind::FileReference { .. } => ("attachment", "Attachment"),
        Kind::CodedValue { .. } => ("choice", "Coding"),
        Kind::SectionHeader { .. } | Kind::StaticText { .. } => ("display", ""),
        Kind::RepeatingGroup { .. } => ("group", ""),
    }
}

/// An answer as FHIR writes it: several values where several choices were made, and none when it is
/// blank or not what the field asks for.
fn values(field: &Field, answer: &Value) -> Vec<Value> {
    // Every choice is an answer of its own, so one that is none does not take the others with it.
    if matches!(field.kind, Kind::MultiSelect { .. }) {
        let choices = answer.as_array().into_iter().flatten();
        return choices.filter(|one| one.is_string()).cloned().collect();
    }
    let read = field.kind.read(answer).ok().filter(|_| !is_blank(answer));
    let value = match (read, &field.kind) {
        (None, _) => return Vec::new(),
        (
            Some(Answer::Code {
                code,
                system,
                display,
            }),
            _,
        ) => {
            json!({ "system": system.trim(), "code": tidy(code), "display": display })
        }
        (
            Some(Answer::Number(number)),
            Kind::Number {
                unit: Some(unit), ..
            },
        ) => quantity(number, unit),
        // An integer of FHIR has 32 bits, and a number that needs more is not one.
        (Some(Answer::Number(number)), Kind::Scale { .. }) => {
            json!(number.to_string().parse::<i32>().ok())
        }
        // Where a file is kept is nobody else's business, and FHIR wants an address to lead to it. So
        // this says that there is one, and what it is.
        (_, Kind::Signature { .. } | Kind::FileReference { .. }) => json!({ "title": field.label }),
        _ => answer.clone(),
    };
    vec![value]
}

/// A field as an item, with whatever is in it.
fn item(form: &Form, field: &Field, gaps: &mut Vec<Gap>) -> Value {
    let kind = &field.kind;
    let mut lost = Vec::new();
    let shown = shown(form, field, &mut lost);
    let unsaid: Vec<_> = lost
        .iter()
        .map(|gap| extension(system::extension::FORM_GAP, "valueString", gap.to_string()))
        .collect();
    gaps.append(&mut lost);
    let several = shown.as_ref().filter(|shown| shown.each.len() > 1);
    let children = field.children().iter();
    let children: Vec<_> = children.map(|child| item(form, child, gaps)).collect();
    let (options, value_set) = choices(kind);
    let text = match kind {
        Kind::StaticText { text } => text,
        _ => &field.label,
    };
    let max_length = match kind {
        Kind::ShortText { max_length, .. } | Kind::LongText { max_length, .. } => *max_length,
        _ => None,
    };
    let repeats = matches!(kind, Kind::MultiSelect { .. } | Kind::RepeatingGroup { .. });

    json!({
        "extension": unsaid,
        "linkId": field.key,
        "text": text,
        "type": types(kind).0,
        "enableBehavior": several.map(|shown| if shown.any { "any" } else { "all" }),
        "enableWhen": shown.map(|shown| shown.each),
        "required": kind.takes_answer().then_some(field.required),
        "repeats": repeats.then_some(true),
        "maxLength": max_length.and_then(|length| i32::try_from(length).ok()),
        "answerValueSet": value_set,
        "answerOption": options,
        "item": children,
    })
}

/// What can be chosen, or the name of the list it is in. FHIR takes one or the other, and where a form
/// has a list of its own that is what people are offered.
fn choices(kind: &Kind) -> (Vec<Value>, Option<&String>) {
    match kind {
        Kind::SingleSelect { options } | Kind::MultiSelect { options, .. } => {
            let option = |option: &Choice| json!({ "valueString": option.value });
            (options.iter().map(option).collect(), None)
        }
        Kind::CodedValue {
            system,
            value_set,
            options,
        } => {
            let code = |option: &Choice| json!({ "system": system.trim(), "code": tidy(&option.value), "display": option.label });
            let options: Vec<_> = options
                .iter()
                .map(|option| json!({ "valueCoding": code(option) }))
                .collect();
            let value_set = value_set.as_ref().filter(|_| options.is_empty());
            (options, value_set)
        }
        _ => (Vec::new(), None),
    }
}

/// When a field is on the page, or nothing if it always is. What FHIR has no way to say is a gap.
fn shown(form: &Form, field: &Field, gaps: &mut Vec<Gap>) -> Option<Comparisons> {
    let field_key = || field.key.clone();
    let mut rules = Vec::new();
    let mut is_required_sometimes = false;
    for rule in &field.conditions {
        match rule.effect {
            Effect::Show => rules.push(comparisons(form, &rule.when, true)),
            Effect::Hide => rules.push(comparisons(form, &rule.when, false)),
            // A heading cannot be answered, so nothing is lost with a rule that asks for it.
            Effect::Require | Effect::Optional => is_required_sometimes = field.kind.takes_answer(),
        }
    }
    if is_required_sometimes {
        gaps.push(Gap::ConditionalRequirement {
            field_key: field_key(),
        });
    }
    if rules.is_empty() {
        return None;
    }
    let shown = join(false, rules);
    if shown.is_none() {
        gaps.push(Gap::ConditionNotRepresentable {
            field_key: field_key(),
        });
    }
    shown
}

/// Comparisons of which all have to hold, or any one.
struct Comparisons {
    any: bool,
    each: Vec<Value>,
}

/// What has to hold for a condition to be met, or not to be met, as FHIR says it. Nothing when it cannot.
///
/// FHIR has no "not", so what is negated is said the other way round. Its comparisons treat a question
/// without an answer as ours do: it is different from everything, and it is neither before nor after
/// anything.
fn comparisons(form: &Form, condition: &Condition, is_met: bool) -> Option<Comparisons> {
    let same = |is_same: bool| if is_same { "=" } else { "!=" };
    match condition {
        Condition::Not { of } => comparisons(form, of, !is_met),
        Condition::All { of } => join(!is_met, of.iter().map(|one| comparisons(form, one, is_met))),
        Condition::Any { of } => join(is_met, of.iter().map(|one| comparisons(form, one, is_met))),
        Condition::Compare {
            field,
            operator,
            value,
        } => {
            let is_same = (*operator == Equality::Equals) == is_met;
            comparison(form, field, same(is_same), value)
        }
        Condition::Membership {
            field,
            operator,
            values,
        } => {
            let is_same = (*operator == Membership::In) == is_met;
            let each = values.iter();
            join(
                is_same,
                each.map(|value| comparison(form, field, same(is_same), value)),
            )
        }
        Condition::Ordering {
            field,
            operator,
            value,
        } => {
            let sign = match (operator, is_met) {
                (Order::GreaterThan, true) | (Order::LessThanOrEqual, false) => ">",
                (Order::GreaterThanOrEqual, true) | (Order::LessThan, false) => ">=",
                (Order::LessThan, true) | (Order::GreaterThanOrEqual, false) => "<",
                (Order::LessThanOrEqual, true) | (Order::GreaterThan, false) => "<=",
            };
            let side = comparison(form, field, sign, value);
            // "Not more than 5" is also true of a question nobody answered, and "5 or less" is not.
            let unanswered = (!is_met).then(|| exists(field, false));
            join(true, std::iter::once(side).chain(unanswered.map(Some)))
        }
        Condition::Presence { field, operator } => {
            Some(exists(field, (*operator == Presence::IsNotEmpty) == is_met))
        }
    }
}

/// Several conditions as one list. FHIR joins everything in it in one way, so a condition that is
/// joined in the other way has no place there, and neither has one that nothing is said about.
fn join(
    any: bool,
    conditions: impl IntoIterator<Item = Option<Comparisons>>,
) -> Option<Comparisons> {
    let mut all: Vec<Comparisons> = conditions.into_iter().collect::<Option<_>>()?;
    if all.len() == 1 {
        return all.pop();
    }
    let fits = |one: &Comparisons| one.any == any || one.each.len() == 1;
    let each: Vec<_> = all
        .iter()
        .all(fits)
        .then_some(all)?
        .into_iter()
        .flat_map(|one| one.each)
        .collect();
    (!each.is_empty()).then_some(Comparisons { any, each })
}

/// Whether a question has an answer.
fn exists(question: &str, answer: bool) -> Comparisons {
    let one = json!({ "question": question, "operator": "exists", "answerBoolean": answer });
    Comparisons {
        any: false,
        each: vec![one],
    }
}

/// A question compared with a value. Nothing when the value could not be its answer, because FHIR writes
/// it as one: 4.5 is no `answerInteger`, and a moment is no `answerDate`.
fn comparison(form: &Form, question: &str, operator: &str, value: &Scalar) -> Option<Comparisons> {
    let field = form.field(question)?.field;
    let name = types(&field.kind).1;
    // Of several choices it is one that is looked for. There is no first or last among them, nor among
    // codes, and a file is compared with nothing.
    let is_one_of_several = matches!(field.kind, Kind::MultiSelect { .. });
    let has_order = !is_one_of_several && !["Boolean", "Coding"].contains(&name);
    if name == "Attachment" || !(has_order || ["=", "!="].contains(&operator)) {
        return None;
    }
    let answer = if is_one_of_several {
        json!([value])
    } else {
        json!(value)
    };
    let mut value = values(field, &answer).pop().and_then(content)?;
    // A code is the same code whatever it is called.
    if let Value::Object(parts) = &mut value {
        parts.remove("display");
    }
    let name = format!("answer{name}");
    let one = json!({ "question": question, "operator": operator, name: value });
    Some(Comparisons {
        any: false,
        each: vec![one],
    })
}
