//! Which codes a field accepts.

use schemars::JsonSchema;
use serde::Deserialize;

use crate::Concept;

/// A named set of codes, described by rules.
///
/// A value set is data, never code. Which diagnoses an order form takes is a clinical decision the
/// practice makes, and a practice cannot deploy a function. As data it can be checked before it is
/// saved, compared between deployments, and asked about one code without listing the rest.
///
/// One that comes from a settings screen or a file is read with [`openrunic_schema::read`]. A
/// field it does not know is refused: a misspelled `parentcode` that quietly widened a set to a
/// whole code system would be found by a clinician, not by whoever typed it.
#[derive(Clone, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ValueSet {
    /// The canonical identifier: what a form field, a request and an audit entry all call it.
    #[schemars(length(min = 1))]
    pub url: String,
    /// What people call it.
    #[schemars(length(min = 1))]
    pub name: Option<String>,
    /// What it is for.
    #[schemars(length(min = 1))]
    pub description: Option<String>,
    /// A code is a candidate when any of these selects it.
    #[schemars(length(min = 1))]
    pub include: Vec<Rule>,
    /// A code that any of these selects is out, whatever the includes say.
    #[serde(default)]
    pub exclude: Vec<Rule>,
    /// Admits retired codes. Only for a set whose job is to describe old records, such as a
    /// reporting cohort that has to keep matching notes written years ago.
    #[serde(default)]
    pub include_retired: bool,
}

/// One selection. Every field after `system` narrows it, so a rule with only a system means the
/// whole system.
///
/// `parent_code` matches the publisher's own link, which is one level and not a walk through every
/// descendant. A set built from a walk would change shape whenever a publisher rearranged its
/// hierarchy; a deeper selection is written as more rules.
#[derive(Clone, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Rule {
    /// The canonical URI of the system it selects from.
    #[schemars(length(min = 1))]
    pub system: String,
    /// These codes and no others.
    #[schemars(length(min = 1), inner(length(min = 1)))]
    pub codes: Option<Vec<String>>,
    /// Only the direct children of this code.
    #[schemars(length(min = 1))]
    pub parent_code: Option<String>,
    /// Only this release. Without it every release that was loaded counts.
    pub version: Option<String>,
}

impl ValueSet {
    /// Whether a code belongs.
    ///
    /// It costs one pass over the rules, however many codes stand behind them. Whether the code is
    /// retired is not considered: that is for whoever is asking to decide.
    #[must_use]
    pub fn contains(&self, concept: &Concept) -> bool {
        self.include.iter().any(|rule| rule.selects(concept)) && !self.excludes(concept)
    }

    pub(crate) fn excludes(&self, concept: &Concept) -> bool {
        self.exclude.iter().any(|rule| rule.selects(concept))
    }
}

impl Rule {
    /// Whether the rule selects a code, retired or not.
    #[must_use]
    pub fn selects(&self, concept: &Concept) -> bool {
        let codes = self.codes.as_ref();
        let (parent, version) = (self.parent_code.as_ref(), self.version.as_ref());
        self.system == concept.system
            && codes.is_none_or(|codes| codes.contains(&concept.code))
            && parent.is_none_or(|parent| concept.parent_code.as_ref() == Some(parent))
            && version.is_none_or(|version| *version == concept.version)
    }
}
