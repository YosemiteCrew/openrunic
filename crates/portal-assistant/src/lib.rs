//! The assistant of the patient portal: somebody asks what stands in their own record, and every answer shows the records
//! that it was drawn from.
//!
//! What stands around its page is in `openrunic-portal`, and what it shares with the assistant of the staff app is in
//! `openrunic-assistant-panel`. ADR-0006 says what it may do, and the README what somebody would otherwise undo.

mod escalation;
mod page;
mod turn;

use axum::Router;
use axum::routing::{get, post};
use openrunic_api_assistant::path::TOOLS;
use openrunic_api_assistant::tools::ToolsAnswer;
use openrunic_api_portal::path::PATIENT;
use openrunic_api_portal::patient::PatientAnswer;
use openrunic_app_core::{Answer, Asked, Change, Failure, FailureKind, Reply, Visit};
use openrunic_assistant_panel::{Question, Reader, Turn, pass};
use openrunic_i18n::{Language, say};
use serde::Deserialize;

use crate::escalation::is_for_a_person;
use crate::turn::CONVERSATION;

/// The rules that its page adds to the stylesheet of the portal.
pub const STYLES: &str = include_str!("styles.css");

/// Its page, and where a question goes.
const ASSISTANT: &str = "/assistant";

/// Where the program in the browser gets the way to the service that writes down what somebody says.
const PASS: &str = "/assistant/dictation";

/// Where somebody writes to their care team. It belongs to another area, so this knows its address and nothing else about
/// it.
const MESSAGES: &str = "/messages";

/// Its addresses.
pub fn pages() -> Router {
    Router::new()
        .route(ASSISTANT, get(show).post(ask))
        .route(PASS, post(pass))
}

/// What has to be known before the page takes a question.
struct Ready {
    /// What the assistant can look for, and which model answers.
    tools: ToolsAnswer,
    /// Whose record it is.
    patient: PatientAnswer,
}

impl Ready {
    /// Asks the API for both.
    ///
    /// ADR-0006 takes everything but a clear yes for "there is no assistant", and then its address is one like any other
    /// that leads nowhere. Why there was no yes is in the log.
    async fn of(visit: &Visit) -> Answer<Self> {
        let (tools, patient) = tokio::join!(
            visit.get::<ToolsAnswer>(TOOLS),
            visit.get::<PatientAnswer>(PATIENT),
        );
        let patient = match patient {
            // Whoever is not signed in any more is sent to sign in, as everywhere.
            Err(failure) if failure.kind == FailureKind::SignedOut => return Err(failure),
            patient => patient,
        };
        Ok(Self {
            tools: tools.map_err(|_| Failure::new(FailureKind::NotFound))?,
            patient: patient?,
        })
    }
}

/// What the address says behind the question mark.
#[derive(Default, Deserialize)]
#[serde(default)]
struct From {
    about: Option<Topic>,
}

/// What another page of the portal offers to ask about.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Topic {
    Visits,
    Bills,
}

impl Topic {
    /// The question that stands in the field then. Nobody has asked it yet: it can be changed, and is sent like any other.
    /// It is not there when the assistant has nothing to look for the answer with.
    fn question(self, t: Language, tools: &ToolsAnswer) -> &'static str {
        let (needed, question) = match self {
            Self::Visits => (
                "visits.list",
                say!(t, "portal.assistant.help.visits.question"),
            ),
            Self::Bills => (
                "bills.list",
                say!(t, "portal.assistant.help.bills.question"),
            ),
        };
        let has_it = tools.tools.iter().any(|tool| tool.id == needed);
        if has_it { question } else { "" }
    }
}

async fn show(visit: Visit, Asked(from): Asked<From>) -> Answer {
    let ready = Ready::of(&visit).await?;
    let question = from
        .about
        .map(|topic| topic.question(visit.t, &ready.tools));
    let question = question.unwrap_or_default();
    Ok(page::draw(&visit, Some(&ready), question, None, 0))
}

/// Answers a question, whatever goes wrong. A conversation stands on the page, and a page that only says what has failed
/// would take it away.
async fn ask(mut change: Change<Question>) -> Answer<Reply> {
    let asked = change.values.question.trim().to_owned();
    if asked.is_empty() {
        return change.go(ASSISTANT);
    }
    let is_for_a_person = is_for_a_person(&asked);
    let ready = if is_for_a_person && change.takes_pieces() {
        // The page is there already, and nothing that the API could say changes this answer.
        None
    } else {
        match Ready::of(&change).await {
            Err(failure) if failure.kind == FailureKind::SignedOut => return Err(failure),
            ready => ready.ok(),
        }
    };
    // What a browser says about whose record it is counts for nothing.
    change.values.chart = ready.as_ref().map(|ready| ready.patient.id);
    let number = change.values.turn;
    let page = |turn: Option<&Turn>| {
        page::draw(&change, ready.as_ref(), "", turn, number.saturating_add(1))
    };
    if is_for_a_person {
        let turn = Turn::redirected(number, &asked, Reader::Patient);
        return CONVERSATION.at_once(&change, turn, page);
    }
    if ready.is_none() {
        let turn = Turn::new(number, &asked, Reader::Patient).broken_off();
        return CONVERSATION.at_once(&change, turn, page);
    }
    CONVERSATION.answer(&change, page).await
}
