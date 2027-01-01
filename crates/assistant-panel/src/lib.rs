//! What the assistant of the staff app and the one of the patient portal share.
//!
//! - [`Turn`] is one question and what came back. It decides what of that somebody may be shown, by the rules of ADR-0005
//!   and ADR-0006.
//! - [`Conversation`] sends a question to the API and shows the answer while it is being written.
//! - [`Dictation`] and [`ReadAloud`] are the microphone and the voice, and [`pass`] opens the way to the service of a
//!   practice that has one.
//! - [`configured`] says whether there is an assistant at all.
//!
//! The words, the classes and the way a turn is drawn belong to each app. The README says why it is divided like this.

mod conversation;
mod turn;
mod voice;

use std::time::Duration;

use openrunic_api_assistant::path;
use openrunic_api_assistant::tools::ToolsAnswer;
use openrunic_app_core::{Answer, Failure, FailureKind, Visit};
use tokio::time::timeout;

pub use conversation::{COMPOSER, Conversation, Question, TURNS};
pub use turn::{
    Deferral, Draft, Heard, Outcome, Reader, Step, Trouble, Turn, UNEXPECTED_DRAFT, UNREACHED,
    Withheld,
};
pub use voice::{Dictation, DictationWords, ReadAloud, ReadAloudWords, Spoken, host, pass};

/// How long a page that is ready waits for something that only stands beside it.
const PATIENCE: Duration = Duration::from_secs(2);

/// The assistant of this practice, as the API describes it to whoever is there, or `None` when there is none for them.
///
/// An assistant is something that a practice sets up, and most have not. A page that is about something else is shown
/// without a word about it then. For somebody whose role has none of its tools there is none either: an answer is shown
/// with the records it was drawn from, and it could not read any.
///
/// # Errors
///
/// When the API was too slow, or has said something that is no answer. The page cannot know then whether there is one, so
/// it says nothing about it either, and takes nothing away that somebody has open. A page that is about the assistant
/// asks the API itself and says what is wrong.
pub async fn configured(visit: &Visit) -> Answer<Option<ToolsAnswer>> {
    let tools = timeout(PATIENCE, visit.get(path::TOOLS)).await;
    match tools.unwrap_or_else(|_| Err(Failure::new(FailureKind::Unreachable))) {
        Err(Failure {
            kind: FailureKind::Forbidden | FailureKind::NotFound | FailureKind::NotBuilt,
            ..
        }) => Ok(None),
        tools => tools.map(|tools: ToolsAnswer| (!tools.tools.is_empty()).then_some(tools)),
    }
}
