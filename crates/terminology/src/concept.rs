//! One code.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A code, with what a chart or a picker needs to show it.
///
/// It names no practice and carries no row id: a caller rendering a problem list has no use for
/// either, and a concept that does not say whose it is cannot be logged into the wrong place.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Concept {
    /// The canonical URI of the code system.
    pub system: String,
    /// The code itself.
    pub code: String,
    /// What a person reads.
    pub display: String,
    /// The release it was loaded from, as the publisher labels it. Empty when there was none, so
    /// that system, code and version are always a complete identity.
    pub version: String,
    /// The code one level up in the publisher's hierarchy.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_code: Option<String>,
    /// False once the publisher retires the code. It stays loaded: an old note still cites it.
    pub is_active: bool,
    /// Whatever else the publisher says about it, untouched.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub properties: Option<Map<String, Value>>,
}

impl Concept {
    /// What makes it this code and no other.
    pub(crate) fn identity(&self) -> (&str, &str, &str) {
        (&self.system, &self.code, &self.version)
    }

    /// Where it sorts in an expansion. System leads, so a set that spans systems reads as sections.
    pub(crate) fn expansion_order(&self) -> [&str; 4] {
        [&self.system, &self.display, &self.code, &self.version]
    }

    /// Where it sorts in a search. Display leads, because a picker is read alphabetically and the
    /// best match should not be buried under the name of its system.
    pub(crate) fn search_order(&self) -> [&str; 4] {
        [&self.display, &self.system, &self.code, &self.version]
    }

    /// Whether the display begins with this text, in any case.
    pub(crate) fn starts_with(&self, text: &str) -> bool {
        self.display
            .to_lowercase()
            .starts_with(&text.to_lowercase())
    }

    /// Whether the display contains this text, in any case.
    pub(crate) fn mentions(&self, text: &str) -> bool {
        self.display.to_lowercase().contains(&text.to_lowercase())
    }
}
