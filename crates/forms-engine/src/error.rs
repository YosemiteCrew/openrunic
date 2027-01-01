//! What can be wrong with a form, and with what somebody filled in.
//!
//! Neither is an accident. A form that does not compile is what drawing one up looks like, and answers
//! that do not pass are what filling one in looks like. Both have to reach a page as a list, each entry
//! beside its field, so everything that is wrong is found in one go.
//!
//! The code of an error is what a program goes by. The sentence is for whoever reads a log: what a page
//! says is a translation chosen by the code.

use serde::Serialize;
use std::fmt;

/// Why a definition does not compile.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompileError {
    /// The field it is about.
    pub field_key: String,
    /// What is wrong with it.
    #[serde(flatten)]
    pub mistake: Mistake,
}

/// What can be wrong with a field of a definition.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "code",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Mistake {
    /// Its key could not be a name in the answers, in FHIR and in an index as it is.
    InvalidFieldKey,
    /// Another field has the key already.
    DuplicateFieldKey,
    /// It is a group inside a group.
    NestedRepeatingGroup {
        /// The group it is in.
        group_key: String,
    },
    /// It is a group of nothing.
    EmptyRepeatingGroup,
    /// It has nothing to choose from.
    EmptyOptionList,
    /// Two of its choices are kept as the same value.
    DuplicateOptionValue {
        /// The value.
        option_value: String,
    },
    /// Its lowest place is not below its highest.
    InvalidScaleRange,
    /// It asks for a code and does not say from which system.
    MissingCodeSystem,
    /// Its answers are to be indexed, and no index has a place for them.
    UnpromotableField {
        /// What kind of field it is.
        field_type: &'static str,
    },
    /// A condition reads a field that is not there.
    UnknownConditionField {
        /// The key nothing has.
        referenced_key: String,
    },
    /// A condition reads a field nobody answers.
    ConditionTargetHasNoAnswer {
        /// The key of that field.
        referenced_key: String,
        /// What kind of field that is.
        referenced_type: &'static str,
    },
    /// A condition reads a field of a group it is not in itself.
    CrossRepeatReference {
        /// The key of that field.
        referenced_key: String,
    },
    /// A condition wants all of nothing, or one of nothing.
    EmptyConditionGroup,
    /// Whether it is on the page depends on itself.
    ConditionCycle {
        /// The way round, from a field back to the same one.
        cycle: Vec<String>,
    },
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match &self.mistake {
            Mistake::InvalidFieldKey => {
                "A field key must start with a letter and contain only letters, digits and \
                 underscores, up to 64 characters."
            }
            Mistake::DuplicateFieldKey => {
                "Field keys must be unique across the whole definition, groups included."
            }
            Mistake::NestedRepeatingGroup { .. } => {
                "A repeating group may not contain another one; repeatIndex would have to become a path."
            }
            Mistake::EmptyRepeatingGroup => "A repeating group with no fields repeats nothing.",
            Mistake::EmptyOptionList => "A select with no options is a question nobody can answer.",
            Mistake::DuplicateOptionValue { .. } => {
                "Two options share a value, so a stored answer would be ambiguous."
            }
            Mistake::InvalidScaleRange => "A scale needs min < max, otherwise it has no positions.",
            Mistake::MissingCodeSystem => {
                "A coded field must bind a terminology system, or its codes cannot be resolved."
            }
            Mistake::UnpromotableField {
                field_type: "multiSelect",
            } => {
                "A multi-select inside a repeating group promotes to a list of lists, which has no \
                 single indexed row."
            }
            Mistake::UnpromotableField { .. } => {
                "This field type has no indexed value column, so it cannot be promoted."
            }
            Mistake::UnknownConditionField { .. } => {
                "The condition reads a field this definition does not declare."
            }
            Mistake::ConditionTargetHasNoAnswer { .. } => {
                "The condition reads a field that carries no answer."
            }
            Mistake::CrossRepeatReference { .. } => {
                "A condition may read top-level fields and its own repetition, never another \
                 repetition."
            }
            Mistake::EmptyConditionGroup => {
                "An all/any node with no children is vacuously true or false, never intended."
            }
            Mistake::ConditionCycle { cycle } => {
                return write!(f, "Conditions form a cycle: {}.", cycle.join(" -> "));
            }
        })
    }
}

impl std::error::Error for CompileError {}

/// What is wrong with an answer.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnswerError {
    /// The field it is about.
    pub field_key: String,
    /// Which repetition, if the field is in a group, so that a page can put the message on the right
    /// line and not on all of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeat_index: Option<usize>,
    /// What is wrong with it.
    #[serde(flatten)]
    pub fault: Fault,
}

/// What can be wrong with an answer.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum Fault {
    /// It is not of the kind the field asks for, or outside what the field allows.
    SchemaViolation {
        /// What was expected.
        message: String,
    },
    /// The form has no such field, so the answers were given to another version of it.
    UnknownField,
    /// There is none, and the field needs one.
    RequiredMissing,
    /// The group was filled in too often, or not often enough.
    RepeatCountOutOfRange {
        /// What was expected.
        message: String,
    },
}

impl fmt::Display for AnswerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match (&self.fault, self.repeat_index) {
            (Fault::SchemaViolation { message } | Fault::RepeatCountOutOfRange { message }, _) => {
                message
            }
            (Fault::UnknownField, _) => {
                "The document answers a field this definition version does not declare."
            }
            (Fault::RequiredMissing, None) => "This field is required and has no answer.",
            (Fault::RequiredMissing, Some(_)) => {
                "This field is required in this repetition and has no answer."
            }
        })
    }
}

impl std::error::Error for AnswerError {}
