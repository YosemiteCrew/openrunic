//! Clinical forms as data.
//!
//! Whoever runs the practice draws up a form, it is compiled when it is published, and from then on the
//! page, the check of what comes back, the index and the print are all made from the same thing.
//! Everything here depends on its arguments only: no database, no network and no clock, so what a page
//! asks and what is accepted afterwards cannot differ.
//!
//! ```
//! use openrunic_forms_engine::{Definition, Form};
//! use serde_json::json;
//!
//! let definition: Definition = serde_json::from_value(json!({
//!     "key": "intake", "version": 1, "title": "Intake", "bindTo": "PORTAL",
//!     "fields": [
//!         { "type": "boolean", "key": "smokes", "label": "Do you smoke?", "required": true },
//!         { "type": "number", "key": "perDay", "label": "How many a day?", "required": true,
//!           "promote": { "graphable": true },
//!           "conditions": [{ "effect": "show", "when":
//!               { "kind": "compare", "field": "smokes", "operator": "equals", "value": true } }] },
//!     ],
//! }))?;
//! let form = Form::compile(definition).map_err(|errors| format!("{errors:?}"))?;
//!
//! // Nobody is held up by a question that is not on the page.
//! let answers = json!({ "smokes": false });
//! assert!(form.check(answers.as_object().unwrap()).is_ok());
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod answer;
mod compile;
mod condition;
mod definition;
mod error;
mod paper;
mod promotion;

pub use answer::Answer;
pub use compile::{Form, Placed};
pub use condition::{State, States, is_blank};
pub use definition::{
    Binding, Choice, Condition, Definition, Density, Effect, Equality, Field, Kind, Layout,
    Membership, Order, Presence, Promote, Rule, Scalar,
};
pub use error::{AnswerError, CompileError, Fault, Mistake};
pub use paper::{Block, Style};
pub use promotion::{Indexed, IndexedAs, IndexedField, Manifest, Typed};

/// What somebody filled in: one entry for each field that takes an answer, under the field's key.
///
/// The answers to a field in a repeating group are a list with one entry for each repetition, and an
/// entry left empty is `null`. So the number of a repetition is the place in the list, and an indexed
/// value can be followed back to where it came from without a search. A group has as many repetitions
/// as the longest of its lists.
pub type Answers = serde_json::Map<String, serde_json::Value>;
