//! Partners at arm's length.
//!
//! A practice needs other people's systems: a prescription network, a clearinghouse, laboratories,
//! a card processor, fax, text messages, telehealth and the post. The application knows what each
//! of them can be asked and never which company answers. That is what makes a change of vendor a
//! change to an installation: somebody writes an adapter, in a crate of their own, and the code
//! that sends a claim stays as it is.
//!
//! A **seam** is a trait with everything that one kind of partner can be asked, such as [`Erx`]. An
//! **adapter** is what implements it for one vendor. A [`Partner`] is an adapter at work, and
//! [`Partners`] has at most one for each seam. In [`mock`] there is an adapter for every seam that
//! needs nobody at the other end.
//!
//! This is an adapter for a vendor that checks addresses and makes no suggestions.
//!
//! ```
//! use std::sync::Arc;
//!
//! use openrunic_adapters::{
//!     Adapter, AdapterError, AddressVerify, BoxFuture, CallbackRequest, Descriptor, Failure,
//!     Feature, Health, HealthState, Host, Operation, Partner, Partners, Performs, Recorder,
//!     VerifiedCallback,
//!     address_verify::{
//!         AddressSuggestions, AddressVerificationResult, AddressVerifyConfig, SuggestAddresses,
//!         VerifyAddress,
//!     },
//!     secrets,
//! };
//! use openrunic_schema::Instant;
//! use serde::Serialize;
//! use serde_json::Value;
//!
//! struct Post {
//!     descriptor: Descriptor,
//!     credential: String,
//! }
//!
//! impl Post {
//!     /// An adapter that cannot work does not come into being.
//!     async fn start(
//!         config: &AddressVerifyConfig,
//!         host: &dyn Host,
//!     ) -> Result<Self, AdapterError> {
//!         let secrets = secrets::<dyn AddressVerify>(config, host).await?;
//!         let descriptor = Descriptor {
//!             vendor_id: config.vendor_id.clone(),
//!             display_name: "Post".to_owned(),
//!             features: Vec::new(),
//!         };
//!         Ok(Self { descriptor, credential: secrets.credential })
//!     }
//!
//!     /// Asks the vendor, and says what came back or why nothing did.
//!     async fn ask(&self, path: &str, question: &impl Serialize) -> Result<Value, Failure> {
//!         // Here goes the vendor's own protocol, and its answer in the words of the seam.
//! #       let _ = (path, question, &self.credential);
//! #       Ok(Value::Null)
//!     }
//! }
//!
//! impl Adapter for Post {
//!     fn descriptor(&self) -> &Descriptor {
//!         &self.descriptor
//!     }
//!
//!     fn health(&self) -> BoxFuture<'_, Health> {
//!         Box::pin(async {
//!             let state = match self.ask("status", &()).await {
//!                 Ok(_) => HealthState::Healthy,
//!                 Err(_) => HealthState::Unavailable,
//!             };
//!             Health { state, checked_at: Instant::now(), detail: None }
//!         })
//!     }
//!
//!     fn verify_callback(&self, request: &CallbackRequest) -> Result<VerifiedCallback, Failure> {
//!         request.verify(None)
//!     }
//! }
//!
//! impl Performs<VerifyAddress> for Post {
//!     fn perform(
//!         &self,
//!         question: VerifyAddress,
//!     ) -> BoxFuture<'_, Result<AddressVerificationResult, Failure>> {
//!         Box::pin(async move { VerifyAddress::read(self.ask("addresses", &question).await?) })
//!     }
//! }
//!
//! /// The vendor has no such feature, and a partner refuses it before anybody gets here.
//! impl Performs<SuggestAddresses> for Post {
//!     fn perform(
//!         &self,
//!         _: SuggestAddresses,
//!     ) -> BoxFuture<'_, Result<AddressSuggestions, Failure>> {
//!         let feature = Feature::Suggestions;
//!         Box::pin(async move { Err(Failure::UnsupportedOperation { feature }) })
//!     }
//! }
//!
//! /// Where the application starts, a vendor is chosen.
//! async fn partners(
//!     config: AddressVerifyConfig,
//!     host: &dyn Host,
//!     recorder: Arc<dyn Recorder>,
//! ) -> Result<Partners, AdapterError> {
//!     let post = Post::start(&config, host).await?;
//!     Ok(Partners {
//!         address_verify: Some(Partner::new(Arc::new(post), config, recorder)),
//!         ..Partners::default()
//!     })
//! }
//! ```

mod adapter;
pub mod address_verify;
mod callback;
pub mod clearinghouse;
mod config;
mod error;
pub mod erx;
pub mod fax;
pub mod labs;
pub mod mock;
mod partner;
pub mod payments;
mod seam;
pub mod sms;
pub mod video;

pub use adapter::{
    Adapter, BoxFuture, Descriptor, Event, Health, HealthState, Host, Level, LogEntry,
};
pub use address_verify::AddressVerify;
pub use callback::{CallbackRequest, SIGNATURE_HEADER, VerifiedCallback, sign_callback};
pub use clearinghouse::Clearinghouse;
pub use config::{Configuration, Environment, Secrets, secrets};
pub use error::{
    AdapterError, Failure, ItemOutcome, MisconfiguredReason, UnauthorizedReason, issue_paths,
};
pub use erx::Erx;
pub use fax::Fax;
pub use labs::Labs;
pub use partner::{CallRecord, Outcome, Partner, Partners, Recorder};
pub use payments::Payments;
pub use seam::{Capability, Feature, Operation, Performs, Seam};
pub use sms::Sms;
pub use video::Video;
