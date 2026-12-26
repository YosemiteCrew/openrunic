//! The assistant: what it may do on its own, what needs a person, and what it may cost.
//!
//! ```
//! use std::sync::Arc;
//!
//! use futures_util::StreamExt;
//! use openrunic_agent::{Assistant, AuditSink, Mode, Parts, Turn};
//! use openrunic_agent_tools::{Credential, HttpApi, Principal};
//!
//! # async fn ask(session: Principal, authorization: &str, audit: Arc<dyn AuditSink>) -> Result<(), Box<dyn std::error::Error>> {
//! let api = Arc::new(HttpApi::new("http://127.0.0.1:4000")?);
//! let Some(parts) = Parts::read(|name| std::env::var(name).ok(), api)? else {
//!     return Ok(()); // Nobody has asked for an assistant, so there is none.
//! };
//! let assistant = Assistant::new(parts);
//!
//! let mut events = assistant.run(
//!     Turn {
//!         principal: session,
//!         credential: Credential::new(authorization),
//!         message: "When was the last visit?".to_owned(),
//!         index: 0,
//!         mode: Mode::Read,
//!         disclosure_shown: true,
//!     },
//!     audit,
//! );
//! while let Some(event) = events.next().await {
//!     println!("event: {}\ndata: {}\n", event.name(), serde_json::to_string(&event)?);
//! }
//! # Ok(())
//! # }
//! ```
//!
//! # The rules are in the code and not in the prompt
//!
//! A model does what the last thing it read tells it to, and part of what it reads was written by
//! people nobody here knows. So no rule is left to it. It is only offered what the person may do
//! anyway, the half that reads can change nothing, the half that prepares changes reads no record, and
//! every change waits for a person. ADR-0005 and ADR-0006 have the reasons.

mod approval;
mod assistant;
mod audit;
mod budget;
pub mod conform;
mod event;
mod facts;
mod hash;
mod model;
mod prompt;
mod provider;
mod settings;
#[cfg(feature = "testing")]
pub mod testing;
mod turn;

pub use approval::{ApprovalError, SigningKey};
pub use assistant::{Assistant, Confirmation, Parts};
pub use audit::{AuditEvent, AuditSink, Outcome, Recording, Unrecorded};
pub use budget::Rate;
pub use event::{Source, Spent, StepState, TurnEvent, TurnOutcome};
pub use model::{
    Answer, Capabilities, Ended, Message, ModelClient, ModelError, ModelRequest, Offer, Piece,
    Pieces, StructuredOutput, ToolCall, Usage,
};
pub use provider::connect;
pub use settings::{Key, Limits, Misconfigured, ModelSettings, Provider, Settings};
pub use turn::{Mode, Turn, TurnEvents};
