//! The row that a form was drawn from, for two people who change it at the same time.
//!
//! Whoever saves second has not seen what the first one saved. What they typed counts, and nothing else of their form: every
//! other field says what the row said when they opened it, and would put that back.

use maud::{Html, html};
use openrunic_schema::Instant;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The row that a form was drawn from. The server remembers no page, so this goes along with what is typed.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Seen {
    /// When it was changed last.
    at: Option<Instant>,
    /// What the fields said before somebody typed into them.
    was: String,
}

impl Seen {
    /// The row that is on the page, with what its fields say. It is the row and never what was sent: whoever was told that
    /// it has changed has it in front of them now.
    #[must_use]
    pub fn of(updated_at: Instant, fields: &impl Serialize) -> Self {
        Self {
            at: Some(updated_at),
            was: serde_json::to_string(fields).unwrap_or_default(),
        }
    }

    /// Whether the row is still the one that was on the page.
    #[must_use]
    pub fn is_of(&self, updated_at: Instant) -> bool {
        self.at == Some(updated_at)
    }

    /// The fields of the form that nobody sees.
    #[must_use]
    pub fn hidden(&self) -> Html {
        html! {
            @if let Some(at) = self.at { input type="hidden" name="seen.at" value=(at); }
            input type="hidden" name="seen.was" value=(self.was);
        }
    }
}

/// What goes into the form for the row that is on the page: [`Seen::of`].
pub fn seen(updated_at: Instant, fields: &impl Serialize) -> Html {
    Seen::of(updated_at, fields).hidden()
}

/// What somebody typed into the form of a row, laid over the row as it is at this moment. A field that says what it said
/// when the form was opened was not typed into, so it says what the row says by now. Otherwise whoever comes second would
/// put back everything that somebody else has changed since.
///
/// There is none when the form does not say what was in it. All of it counts as typed then.
pub fn laid_over<D: Serialize + DeserializeOwned>(typed: &D, row: &D) -> Option<D> {
    let mut typed = serde_json::to_value(typed).ok()?;
    let row = serde_json::to_value(row).ok()?;
    let was = typed.pointer("/seen/was").and_then(Value::as_str)?;
    let was: Value = serde_json::from_str(was).ok()?;
    for (name, field) in typed.as_object_mut()? {
        if is_left(was.get(name)?, field) {
            *field = row.get(name)?.clone();
        }
    }
    serde_json::from_value(typed).ok()
}

/// Whether a field still says what it said. Spaces around a text say nothing. A browser ends lines in its own way, and
/// joins them where there is room for one.
fn is_left(was: &Value, field: &Value) -> bool {
    match (was.as_str(), field.as_str()) {
        (Some(was), Some(field)) => {
            let (was, field) = (was.replace('\r', ""), field.trim());
            field == was.trim() || field == was.replace('\n', "").trim()
        }
        _ => was == field,
    }
}
