//! The forms that a patient has filled in, or that somebody has filled in with them.

use std::collections::BTreeMap;

use openrunic_api_core::{About, Caller, Json, Method, Permission, Problem, Route, needs};
use openrunic_database::{
    Filter, Order,
    tables::forms::{FormBinding, FormDefinition, FormSubmission, FormSubmissionStatus},
};
use openrunic_forms_engine::{Field, Kind};
use openrunic_schema::Day;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::{TAG, path, patient::signed_in};

/// A form that somebody has begun or sent.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormAnswer {
    /// Which one.
    pub id: Uuid,
    /// What it is called.
    pub title: String,
    /// What it is for, and empty when the practice has not said so.
    pub purpose: String,
    /// Until when the practice needs it.
    pub due_on: Option<Day>,
    /// How far it is.
    pub status: FormProgress,
    /// What is asked. It is always empty: a form is filled in from its definition, which also says which
    /// question belongs to which answer.
    pub questions: Vec<FormQuestion>,
    /// What was answered in words, or with yes or no, by the key of the question. One of several is there by
    /// the word it is kept under, and the definition of the form says what a patient reads for it.
    pub answers: BTreeMap<String, String>,
    /// Whether the patient can go on with it. They save and finish it where everything is that was filled in.
    pub editable: bool,
}

/// How far a form is.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FormProgress {
    /// Nobody has begun.
    NotStarted,
    /// Somebody has begun.
    InProgress,
    /// The practice has it.
    Submitted,
}

/// A question of a form.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormQuestion {
    /// Its key, which the answer has as well.
    pub id: String,
    /// The question.
    pub prompt: String,
    /// What helps to answer it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    /// How it is answered.
    pub kind: QuestionKind,
    /// What there is to choose from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<String>>,
}

/// How a question is answered.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum QuestionKind {
    /// With one of several.
    SingleChoice,
    /// With yes or no.
    YesNo,
    /// In words.
    Text,
}

pub(crate) fn route() -> Route {
    Route::new(
        Method::GET,
        path::FORMS,
        needs(Permission::FormRead, list),
        About {
            operation: "listPortalForms",
            tag: TAG,
            summary: "List the signed-in patient's existing form submissions.",
            description: "",
            answers: &[(200, "The patient form submissions.")],
        },
    )
}

async fn list(caller: &mut Caller) -> Result<Json<Vec<FormAnswer>>, Problem> {
    signed_in(caller).await?;
    let real = Filter::default().is_none_of("status", [FormSubmissionStatus::EnteredInError]);
    let latest = [Order::Falling("effectiveAt")];
    let sent: Vec<FormSubmission> = caller.all(&real, &latest).await?;
    let forms = sent.iter().map(|sent| sent.form_definition_id);
    let forms = Filter::default().is_one_of("id", forms);
    let forms: Vec<FormDefinition> = caller.all(&forms, &[]).await?;
    let answers = sent.into_iter().filter_map(|sent| {
        let form = forms
            .iter()
            .find(|form| form.id == sent.form_definition_id)?;
        Some(answer(&sent, form))
    });
    Ok(Json(answers.collect()))
}

/// Whether a patient can go on with a form: it was drawn up for the portal, somebody has begun it, and the portal has
/// a control for everything in it. A page that left a question out would look complete.
fn can_go_on(sent: &FormSubmission, form: &FormDefinition) -> bool {
    let fields = form.definition.get("fields").map(Vec::<Field>::deserialize);
    let fields = fields.and_then(Result::ok).unwrap_or_default();
    let is_asked_here = |field: &Field| {
        matches!(
            field.kind,
            Kind::ShortText { .. }
                | Kind::LongText { .. }
                | Kind::Boolean
                | Kind::SingleSelect { .. }
                | Kind::SectionHeader { .. }
                | Kind::StaticText { .. }
        )
    };
    sent.status == FormSubmissionStatus::InProgress
        && form.bind_to == FormBinding::Portal
        && fields.iter().any(|field| field.kind.takes_answer())
        && fields.iter().all(is_asked_here)
}

fn answer(sent: &FormSubmission, form: &FormDefinition) -> FormAnswer {
    let values = sent.values.as_object().into_iter().flatten();
    // Everything else needs the form itself to be understood, such as a number without its unit. One of
    // several is kept as a word, and that is the practice's own and not what the form shows for it.
    let in_words = values.filter_map(|(key, value)| {
        let words = match value {
            Value::String(text) => text.clone(),
            Value::Bool(true) => "Yes".to_owned(),
            Value::Bool(false) => "No".to_owned(),
            _ => return None,
        };
        Some((key.clone(), words))
    });
    FormAnswer {
        id: sent.id,
        title: form.title.clone(),
        purpose: form.description.clone().unwrap_or_default(),
        due_on: None,
        status: match sent.status {
            FormSubmissionStatus::InProgress => FormProgress::InProgress,
            _ => FormProgress::Submitted,
        },
        questions: Vec::new(),
        answers: in_words.collect(),
        editable: can_go_on(sent, form),
    }
}
