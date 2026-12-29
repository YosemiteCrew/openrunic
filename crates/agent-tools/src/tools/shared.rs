//! What several tools have in common.

use std::{fmt, str::FromStr};

use jiff::SignedDuration;
use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What stands in a line that has nothing to say.
pub(super) const NOTHING: &str = "\u{2014}";

// Where something was read: a record, and the field of it that says so.
#[derive(Clone, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Source {
    #[schemars(length(min = 1, max = 64))]
    pub resource_type: String,
    #[schemars(length(min = 1, max = 64))]
    pub resource_id: String,
    #[schemars(length(min = 1, max = 64))]
    pub field: String,
}

impl Source {
    pub fn new(resource_type: &str, resource_id: impl ToString, field: &str) -> Self {
        Self {
            resource_type: resource_type.to_owned(),
            resource_id: resource_id.to_string(),
            field: field.to_owned(),
        }
    }
}

// A code, the system it belongs to and that system's words for it.
#[derive(Clone, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Coded {
    #[schemars(length(min = 1, max = 64))]
    pub system: String,
    #[schemars(length(min = 1, max = 64))]
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 160))]
    pub display: Option<String>,
}

// A moment the model names, in UTC. It is passed on and shown exactly as it was written.
#[derive(Clone, Deserialize, JsonSchema)]
#[serde(try_from = "String")]
#[schemars(extend("format" = "date-time", "pattern" = "Z$"))]
pub(super) struct Moment {
    written: String,
    pub at: Instant,
}

impl TryFrom<String> for Moment {
    type Error = <Instant as FromStr>::Err;

    fn try_from(written: String) -> Result<Self, Self::Error> {
        Ok(Self {
            at: written.parse()?,
            written,
        })
    }
}

impl fmt::Display for Moment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.written)
    }
}

/// Something the API always sends and that can be null. Were it missing altogether, the answer
/// would not be the one this program knows, and it is refused.
#[derive(Deserialize, JsonSchema, Serialize)]
pub(super) struct Nullable<T>(pub Option<T>);

/// A row of somebody's chart, which says whose.
///
/// The check on everything a tool gives back compares that chart with the one that is open. On the
/// portal every row is one of these, so that it is checked and not only expected that a patient sees
/// nothing but their own chart. The practice's own cards do not have it, because a clinician reads
/// many charts.
#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Owned<Row> {
    pub patient_id: String,
    #[serde(flatten)]
    pub row: Row,
}

impl<Row> Owned<Row> {
    /// Something else about the same chart.
    pub fn map<Other>(self, change: impl FnOnce(Row) -> Other) -> Owned<Other> {
        Owned {
            patient_id: self.patient_id,
            row: change(self.row),
        }
    }
}

/// One page of a list, as the API gives it.
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Page<Row> {
    pub data: Vec<Row>,
    pub page: Extent,
    /// How many more there are in charts and accounts that are closed to whoever asks. Only a question about many
    /// patients has an answer to that.
    pub left_out: Option<usize>,
}

/// How much there is beyond a page.
#[derive(Deserialize, JsonSchema)]
pub(super) struct Extent {
    pub total: usize,
}

/// A record, as a tool shows it.
///
/// Everything on it was stored. A model chooses which cards to show and in what order, and never
/// what one of them says.
#[derive(Deserialize, JsonSchema, Serialize)]
pub(super) struct Card {
    #[serde(rename = "type")]
    #[schemars(length(min = 1, max = 64))]
    kind: String,
    #[schemars(length(min = 1, max = 64))]
    id: String,
    #[schemars(length(max = 256))]
    label: String,
    #[schemars(length(max = 24))]
    fields: Vec<Field>,
    source: Source,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct Field {
    #[schemars(length(min = 1, max = 64))]
    name: String,
    #[schemars(length(max = 512))]
    value: String,
}

impl Card {
    /// A record under a label, and the field of it that somebody checking the card looks at.
    pub fn new(kind: &str, id: String, cited: &str, label: &str) -> Self {
        Self {
            source: Source::new(kind, &id, cited),
            kind: kind.to_owned(),
            id,
            label: cut(label, 256),
            fields: Vec::new(),
        }
    }

    /// The same card, and whose record it is. The label says it as well, because that is all that whoever reads the answer
    /// sees of a card.
    pub fn of(mut self, patient: &str) -> Self {
        self.label = cut(&format!("{patient}: {}", self.label), 256);
        self.with("Patient", patient)
    }

    /// The same card with one more line on it.
    pub fn with(mut self, name: &str, value: impl ToString) -> Self {
        self.fields.push(Field {
            name: name.to_owned(),
            value: cut(&value.to_string(), 512),
        });
        self
    }

    /// The same card with one more line, if there is anything to put on it.
    pub fn with_known(self, name: &str, value: Option<impl ToString>) -> Self {
        match value {
            Some(value) => self.with(name, value),
            None => self,
        }
    }
}

/// The beginning of a text, as long as there is room for.
pub(super) fn cut(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

/// The longest an appointment can be. One that began this long before a moment may still go on then.
pub(super) const LONGEST_APPOINTMENT: SignedDuration = SignedDuration::from_hours(24);

/// Records that were found.
///
/// How many there are is given next to how many are shown, because nobody can tell a complete
/// answer from an incomplete one by looking at it.
#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Retrieval<Row> {
    /// What was asked, written so that a person can check it. Never a sentence.
    #[schemars(length(max = 512))]
    query_ran: String,
    total: usize,
    shown: usize,
    /// How many more there are in charts and accounts that whoever asks cannot open. They are not in the total. The model
    /// has nothing but the name of this to go by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    closed_to_this_person: Option<usize>,
    rows: Vec<Row>,
}

impl<Row> Retrieval<Row> {
    pub fn new(query_ran: impl Into<String>, total: usize, rows: Vec<Row>) -> Self {
        Self {
            query_ran: query_ran.into(),
            total,
            shown: rows.len(),
            closed_to_this_person: None,
            rows,
        }
    }

    /// The same, and how many more there are in charts and accounts that are closed to whoever asks.
    pub fn without(mut self, left_out: Option<usize>) -> Self {
        self.closed_to_this_person = left_out.filter(|left_out| *left_out > 0);
        self
    }
}

/// What a question about many patients begins with. One closed chart would keep the others back as well, so the API is
/// asked for the open ones and for how many are left out.
pub(super) fn of_many(most_rows: usize) -> Terms {
    vec![
        ("pageSize", most_rows.to_string()),
        ("leaveOutClosed", true.to_string()),
    ]
}

/// What is asked for, as names and values.
pub(super) type Terms = Vec<(&'static str, String)>;

/// The terms that were given, in the order the tool takes them.
pub(super) fn given<const N: usize>(terms: [(&'static str, Option<String>); N]) -> Terms {
    let given = |(name, value): (_, Option<_>)| Some((name, value?));
    terms.into_iter().filter_map(given).collect()
}

/// Terms as a person reads them, each with a space before it to follow whatever they belong to.
pub(super) fn written(terms: &[(&'static str, String)]) -> String {
    let terms = terms.iter().map(|(name, value)| format!(" {name}={value}"));
    terms.collect()
}
