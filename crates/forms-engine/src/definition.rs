//! What a form can be made of.
//!
//! All of it is data. Somebody at the practice draws a form up, and it is kept as JSON with everything
//! else the practice keeps. If a definition could carry an expression, adding a field to the intake form
//! would mean installing code. So the kinds of field and the tests of a condition are closed lists, and
//! the worst a definition can do is describe a form nobody wants to fill in.
//!
//! Fifteen kinds cover notes, vital signs, screening questionnaires, intake and consent, which are
//! mostly made of the same few controls.

use serde::{
    Deserialize, Deserializer, Serialize,
    de::{DeserializeOwned, Error},
};
use serde_json::{Value, json};

/// A form as it was drawn up.
///
/// Its key and version are what it is known by. A published version is never changed, only followed by
/// the next, so what somebody answered three years ago is still read against the form they saw.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Definition {
    /// What the form is known by, in every version.
    pub key: String,
    /// Which version of it this is.
    pub version: i32,
    /// What it is called on the page.
    pub title: String,
    /// What it is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Where it is filled in.
    pub bind_to: Binding,
    /// What it asks, in the order of the page.
    pub fields: Vec<Field>,
}

/// Where a form is filled in.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Binding {
    /// In a patient's chart.
    Patient,
    /// In a visit.
    Encounter,
    /// By the patient, in the portal.
    Portal,
    /// With a referral.
    Referral,
}

/// One field of a form.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    /// What it is known by, once in the whole form and groups included.
    pub key: String,
    /// What it is called on the page.
    pub label: String,
    /// What helps to answer it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub help_text: Option<String>,
    /// How it is laid out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<Layout>,
    /// What shows, hides or requires it.
    #[serde(default, deserialize_with = "maybe", skip_serializing_if = "is_off")]
    pub conditions: Vec<Rule>,
    /// Whether it needs an answer, before any condition has a say. It says nothing about a field that
    /// takes no answer.
    #[serde(default, deserialize_with = "maybe", skip_serializing_if = "is_off")]
    pub required: bool,
    /// Whether its answers are indexed.
    #[serde(default, deserialize_with = "maybe", skip_serializing_if = "is_off")]
    pub promote: Promote,
    /// What kind of field it is, with what only that kind has.
    #[serde(flatten)]
    pub kind: Kind,
}

/// The kinds of field.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Kind {
    /// One line of text.
    ShortText {
        /// The most characters it takes.
        #[serde(default, deserialize_with = "whole", skip_serializing_if = "is_off")]
        max_length: Option<usize>,
        /// What stands in the empty box.
        #[serde(skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
    },
    /// Several lines of text: a comment, or the body of a note.
    LongText {
        /// The most characters it takes.
        #[serde(default, deserialize_with = "whole", skip_serializing_if = "is_off")]
        max_length: Option<usize>,
        /// How many lines the box is high.
        #[serde(default, deserialize_with = "whole", skip_serializing_if = "is_off")]
        rows: Option<u32>,
    },
    /// A number, which is a quantity if it has a unit.
    ///
    /// The unit is the field's and not the answer's. A chart can label its axis without reading an
    /// answer, and two answers to one field cannot disagree about what they measure.
    Number {
        /// The UCUM code of the unit, such as `mm[Hg]` or `kg`.
        #[serde(skip_serializing_if = "Option::is_none")]
        unit: Option<String>,
        /// The least it can be.
        #[serde(skip_serializing_if = "Option::is_none")]
        min: Option<f64>,
        /// The most it can be.
        #[serde(skip_serializing_if = "Option::is_none")]
        max: Option<f64>,
        /// How far one step of the control goes.
        #[serde(skip_serializing_if = "Option::is_none")]
        step: Option<f64>,
        /// Whether it has to be a whole number.
        #[serde(default, deserialize_with = "maybe", skip_serializing_if = "is_off")]
        integer: bool,
    },
    /// A day.
    Date,
    /// A moment. The answer says how far it is from UTC, so a chart never has to guess.
    Datetime,
    /// One of a list.
    SingleSelect {
        /// What there is to choose from.
        options: Vec<Choice>,
    },
    /// Any number of a list.
    ///
    /// The answer is a list, and each choice is indexed by itself: "every patient who ticked shortness
    /// of breath" is then a look into an index and not a search through text.
    MultiSelect {
        /// What there is to choose from.
        options: Vec<Choice>,
        /// The fewest to choose.
        #[serde(default, deserialize_with = "whole", skip_serializing_if = "is_off")]
        min_selected: Option<usize>,
        /// The most to choose.
        #[serde(default, deserialize_with = "whole", skip_serializing_if = "is_off")]
        max_selected: Option<usize>,
    },
    /// Yes or no. It is a kind of its own because paper has a box to tick for it.
    Boolean,
    /// A place on a scale: pain from 0 to 10, or one question of a questionnaire with a score.
    ///
    /// Whole numbers only. Every instrument that is scored by adding up assumes them.
    Scale {
        /// The lowest place.
        #[serde(deserialize_with = "whole")]
        min: i64,
        /// The highest place.
        #[serde(deserialize_with = "whole")]
        max: i64,
        /// How far apart the places are.
        #[serde(default, deserialize_with = "whole", skip_serializing_if = "is_off")]
        step: Option<i64>,
        /// What the lowest place means.
        #[serde(skip_serializing_if = "Option::is_none")]
        min_label: Option<String>,
        /// What the highest place means.
        #[serde(skip_serializing_if = "Option::is_none")]
        max_label: Option<String>,
    },
    /// A signature. The answer says where the picture is kept and is not the picture, which would make
    /// every look at the chart read a megabyte.
    Signature {
        /// Who signs, such as `patient`, `guardian` or `witness`.
        #[serde(skip_serializing_if = "Option::is_none")]
        signer_role: Option<String>,
    },
    /// A document somebody uploaded, kept in the same way for the same reason.
    FileReference {
        /// The types of file the picker offers. What is accepted is decided where files are uploaded.
        #[serde(default, deserialize_with = "maybe", skip_serializing_if = "is_off")]
        accept: Vec<String>,
    },
    /// A code from a terminology, and not from a list somebody typed.
    ///
    /// The system it is from is what turns a code into words later, and what lets the answer leave as a
    /// code another program understands.
    CodedValue {
        /// The address of the code system, such as `http://loinc.org`.
        system: String,
        /// The address of a value set that narrows the system down.
        #[serde(skip_serializing_if = "Option::is_none")]
        value_set: Option<String>,
        /// The codes themselves, when there are few enough to list.
        #[serde(default, deserialize_with = "maybe", skip_serializing_if = "is_off")]
        options: Vec<Choice>,
    },
    /// A heading, which takes no answer.
    SectionHeader {
        /// How deep it is, from 1.
        #[serde(default, deserialize_with = "whole", skip_serializing_if = "is_off")]
        level: Option<u8>,
    },
    /// Instructions, or the text of a consent. It takes no answer.
    StaticText {
        /// What it says.
        text: String,
    },
    /// Fields that can be filled in several times: medicines, operations, who lives in the house.
    ///
    /// Exactly one level deep. With a group inside a group the number of a repetition would become a
    /// path, in every index, every printed table and every resource. A form that seems to need it
    /// almost always wants two groups.
    RepeatingGroup {
        /// The fewest repetitions.
        #[serde(default, deserialize_with = "whole", skip_serializing_if = "is_off")]
        min_repeats: Option<usize>,
        /// The most repetitions.
        #[serde(default, deserialize_with = "whole", skip_serializing_if = "is_off")]
        max_repeats: Option<usize>,
        /// What each repetition asks.
        fields: Vec<Field>,
    },
}

/// One entry of a list to choose from.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Choice {
    /// What is kept when it is chosen.
    pub value: String,
    /// What the page says.
    pub label: String,
}

/// How a field is laid out. A narrow page may not follow it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Layout {
    /// How many of twelve columns it takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column_span: Option<f64>,
    /// How much room it has.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub density: Option<Density>,
    /// Whether it starts a new page on paper, so that a signature does not land there alone.
    #[serde(deserialize_with = "maybe", skip_serializing_if = "is_off")]
    pub page_break_before: bool,
}

/// How much room a field has.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Density {
    /// The usual.
    #[default]
    Comfortable,
    /// Less.
    Compact,
}

/// What the answers of a field are indexed for.
///
/// Any of them has the answers indexed. They are apart because a chart, a search and a report each
/// offer their own list of fields.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Promote {
    /// It can be drawn over time.
    #[serde(deserialize_with = "maybe", skip_serializing_if = "is_off")]
    pub graphable: bool,
    /// Patients can be found by it.
    #[serde(deserialize_with = "maybe", skip_serializing_if = "is_off")]
    pub searchable: bool,
    /// Reports can use it.
    #[serde(deserialize_with = "maybe", skip_serializing_if = "is_off")]
    pub reportable: bool,
}

/// What a field does when a condition holds.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Rule {
    /// What it does.
    pub effect: Effect,
    /// When.
    pub when: Condition,
}

/// What a condition can do to a field.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Effect {
    /// The field is on the page only if this holds. With several, all of them have to.
    Show,
    /// The field is not on the page if this holds, whatever else does.
    Hide,
    /// The field needs an answer. Of these and the next, the last that holds decides, so a broad rule
    /// can be followed by a narrow exception and read from top to bottom.
    Require,
    /// The field needs no answer.
    Optional,
}

/// A test of the other answers: a tree of a few closed kinds, so it always comes to an end.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Condition {
    /// All of them hold.
    All {
        /// Which.
        of: Vec<Condition>,
    },
    /// One of them holds.
    Any {
        /// Which.
        of: Vec<Condition>,
    },
    /// It does not hold.
    Not {
        /// What.
        of: Box<Condition>,
    },
    /// The answer is this, or is not.
    ///
    /// Of a list, one entry has to be it: "show if high blood pressure was ticked". Of a coded answer,
    /// the code has to be.
    Compare {
        /// The field whose answer is looked at.
        field: String,
        /// Whether it has to be this, or must not.
        operator: Equality,
        /// What it is compared with.
        value: Scalar,
    },
    /// The answer is one of these, or none of them.
    Membership {
        /// The field whose answer is looked at.
        field: String,
        /// Whether it has to be one of them, or must not.
        operator: Membership,
        /// What it is compared with.
        values: Vec<Scalar>,
    },
    /// The answer comes before or after this. A number and a text have no order, and then it does not
    /// hold.
    Ordering {
        /// The field whose answer is looked at.
        field: String,
        /// On which side.
        operator: Order,
        /// Of what.
        value: Scalar,
    },
    /// There is an answer, or there is none.
    Presence {
        /// The field whose answer is looked at.
        field: String,
        /// Which of the two.
        operator: Presence,
    },
}

/// Whether an answer has to be something.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Equality {
    /// It has to.
    Equals,
    /// It must not.
    NotEquals,
}

/// Whether an answer has to be in a list.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Membership {
    /// It has to.
    In,
    /// It must not.
    NotIn,
}

/// On which side of something an answer has to be.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Order {
    /// After it.
    GreaterThan,
    /// Not before it.
    GreaterThanOrEqual,
    /// Before it.
    LessThan,
    /// Not after it.
    LessThanOrEqual,
}

/// Whether there has to be an answer.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Presence {
    /// There must be none.
    IsEmpty,
    /// There has to be one.
    IsNotEmpty,
}

/// What an answer can be compared with.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Scalar {
    /// Yes or no.
    Flag(bool),
    /// A number.
    Number(f64),
    /// A text, a day, a moment, or a code.
    Text(String),
}

impl Definition {
    /// Whether it asks anything. Headings and texts alone leave nothing to fill in.
    #[must_use]
    pub fn has_question(&self) -> bool {
        let mut fields = self.fields.iter();
        fields.any(|field| {
            let children = field.children().iter();
            children
                .chain([field])
                .any(|field| field.kind.takes_answer())
        })
    }
}

impl Field {
    /// The fields of a group. No other kind has any.
    #[must_use]
    pub fn children(&self) -> &[Self] {
        match &self.kind {
            Kind::RepeatingGroup { fields, .. } => fields,
            _ => &[],
        }
    }

    /// How many of twelve columns the field takes.
    ///
    /// A number off the grid is put on it. It is a slip, and no reason to refuse a whole form, and a
    /// page that took it as it is would fall apart.
    #[must_use]
    pub fn columns(&self) -> u8 {
        let span = self.layout.as_ref().and_then(|layout| layout.column_span);
        span.map_or(12, |span| span.round().clamp(1.0, 12.0) as u8)
    }

    /// How deep a heading is: below the title of the form unless its author said something else.
    #[must_use]
    pub fn heading_level(&self) -> u8 {
        match self.kind {
            Kind::SectionHeader { level: Some(level) } => level,
            _ => 2,
        }
    }
}

impl Kind {
    /// Whether somebody answers it. A heading, a text and the group itself are not answered, and
    /// counting them would make every "how many questions were filled in" wrong.
    #[must_use]
    pub fn takes_answer(&self) -> bool {
        !matches!(
            self,
            Self::SectionHeader { .. } | Self::StaticText { .. } | Self::RepeatingGroup { .. }
        )
    }

    /// The name of the kind in a definition.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::ShortText { .. } => "shortText",
            Self::LongText { .. } => "longText",
            Self::Number { .. } => "number",
            Self::Date => "date",
            Self::Datetime => "datetime",
            Self::SingleSelect { .. } => "singleSelect",
            Self::MultiSelect { .. } => "multiSelect",
            Self::Boolean => "boolean",
            Self::Scale { .. } => "scale",
            Self::Signature { .. } => "signature",
            Self::FileReference { .. } => "fileReference",
            Self::CodedValue { .. } => "codedValue",
            Self::SectionHeader { .. } => "sectionHeader",
            Self::StaticText { .. } => "staticText",
            Self::RepeatingGroup { .. } => "repeatingGroup",
        }
    }
}

impl Promote {
    /// Whether the answers are indexed at all.
    #[must_use]
    pub fn is_on(self) -> bool {
        self.graphable || self.searchable || self.reportable
    }
}

/// Whether a member says no more than leaving it out would.
fn is_off<T: Default + PartialEq>(member: &T) -> bool {
    *member == T::default()
}

/// Reads a member that can be left out. One that is `null` was left out as well.
fn maybe<'de, D, T>(from: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Option::deserialize(from).map(Option::unwrap_or_default)
}

/// Reads a whole number, or none where there can be none. JSON has one kind of number, and a program that
/// writes all of them with a point means 10 by `10.0`. One beyond 64 bits becomes the last there is, and
/// no answer reaches either.
fn whole<'de, D, T>(from: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let mut written = Value::deserialize(from)?;
    if let Some(number) = written.as_f64()
        && written.is_f64()
        && number.fract() == 0.0
    {
        written = json!(number as i64);
    }
    T::deserialize(written).map_err(D::Error::custom)
}
