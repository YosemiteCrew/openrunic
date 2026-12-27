//! What a patient sees first.

use openrunic_api_core::{About, Caller, Json, Method, Permission, Problem, Route, needs};
use openrunic_schema::Day;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    TAG,
    appointments::{self, AppointmentAnswer},
    messages, path,
    patient::{PatientAnswer, signed_in},
    statements::{self, Money},
};

/// What a patient sees first.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeAnswer {
    /// Who they are.
    pub patient: PatientAnswer,
    /// When they will be at the practice next.
    pub next_appointment: Option<AppointmentAnswer>,
    /// What they owe.
    pub balance: BalanceAnswer,
    /// In how many conversations the practice has said something they have not read.
    pub unread_messages: usize,
    /// What the practice needs from them. Nothing is asked for this way yet.
    pub action_items: Vec<ActionItem>,
    /// Whether somebody can ask for an appointment here. Nobody can yet.
    pub appointment_requests_supported: bool,
}

/// What a patient owes altogether.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BalanceAnswer {
    /// How much. There is none when no statement was sent, and when they are not all in one currency.
    pub outstanding: Option<Money>,
    /// Until when.
    pub due_on: Option<Day>,
    /// How many statements they were sent.
    pub statement_count: usize,
}

/// Something the practice needs from a patient.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionItem {
    /// Which one.
    pub id: String,
    /// What it is.
    pub title: String,
    /// What there is to know about it.
    pub detail: String,
    /// Where to do it.
    pub href: String,
    /// What to write on the way there.
    pub action_label: String,
}

pub(crate) fn route() -> Route {
    Route::new(
        Method::GET,
        path::HOME,
        needs(Permission::PatientRead, read)
            .and(Permission::AppointmentRead)
            .and(Permission::MessageRead)
            .and(Permission::PaymentRead),
        About {
            operation: "readPortalHome",
            tag: TAG,
            summary: "Read the signed-in patient's home summary.",
            description: "",
            answers: &[(200, "The portal home summary.")],
        },
    )
}

async fn read(caller: &mut Caller) -> Result<Json<HomeAnswer>, Problem> {
    let patient = signed_in(caller).await?;
    let appointments = appointments::theirs(caller).await?;
    let threads = messages::theirs(caller, &patient).await?;
    let statements = statements::theirs(caller).await?;
    let messages = threads.iter().flat_map(|thread| &thread.messages);
    Ok(Json(HomeAnswer {
        patient,
        next_appointment: appointments.upcoming.into_iter().next(),
        balance: BalanceAnswer {
            outstanding: statements::outstanding(&statements),
            due_on: None,
            statement_count: statements.len(),
        },
        unread_messages: messages.filter(|message| message.unread).count(),
        action_items: Vec::new(),
        appointment_requests_supported: false,
    }))
}
