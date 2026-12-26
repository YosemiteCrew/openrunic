//! The tools the assistant may reach, who may use which, and how far each one sees.
//!
//! ```
//! use std::sync::Arc;
//!
//! use openrunic_agent_tools::{ALLOWLIST, Context, Credential, HttpApi, Principal, Registry, catalogue};
//!
//! # async fn turn(session: Principal, authorization: &str) -> Result<(), Box<dyn std::error::Error>> {
//! let registry = Registry::new(catalogue::tools(), ALLOWLIST)?;
//! let api = Arc::new(HttpApi::new("http://127.0.0.1:4000")?);
//! let context = Context::new(session, Credential::new(authorization), api);
//!
//! // What the model is offered is what this person may use, and nothing says there is more.
//! let mut offered = registry.visible(context.principal());
//! if let Some(search) = offered.find(|tool| tool.definition.id == "chart.search") {
//!     let sent = serde_json::json!({ "resource": "patient", "family": "Patientsson" });
//!     println!("{}", search.run(sent, &context).await?);
//! }
//! # Ok(())
//! # }
//! ```
//!
//! # A tool asks the API, as the person
//!
//! No tool is given a database, and nothing this crate depends on can open one. A tool sends the
//! API the request a screen would send, with the credential of the person who is asking, so
//! everything that guards a record guards it here too. ADR-0005 has the reasons.

mod allowlist;
mod api;
pub mod catalogue;
mod compartment;
mod error;
mod principal;
mod proposal;
mod registry;
#[cfg(feature = "testing")]
pub mod testing;
mod tool;
pub mod tools;

pub use allowlist::{ALLOWLIST, Grant};
pub use api::{Answer, ApiClient, HttpApi, Method, Request};
pub use error::Error;
pub use principal::{Credential, Principal, Surface};
pub use proposal::{Affected, Commit, Draft, Effect, Proposal};
pub use registry::{Registry, RegistryError};
pub use tool::{Context, Definition, Tier, Tool};
