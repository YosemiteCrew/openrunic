//! A case a payer decides on, and what that payer asks for.

use schemars::JsonSchema;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Number, Value, json};
use uuid::Uuid;

use super::shared::{Coded, NOTHING};
use crate::{Context, Effect, Error, Request};

/// A kind of case, and where the API has it.
pub(super) trait Stored: DeserializeOwned + JsonSchema {
    /// What such a record is called where something is cited from it.
    const KIND: &'static str;
    /// The same with its article, for a message.
    const WHAT: &'static str;
    /// The path all of them are under.
    const PATH: &'static str;
}

/// What is known about a form that asks a payer for permission. Any of it can be missing.
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Form {
    pub status: Option<String>,
    pub payer: Option<Coded>,
    pub member_id: Option<String>,
    pub service_code: Option<Coded>,
    #[serde(default)]
    pub diagnosis_codes: Vec<Coded>,
    pub requested_units: Option<Number>,
    pub start_date: Option<String>,
    pub rendering_provider_id: Option<String>,
    pub justification: Option<String>,
}

impl Stored for Form {
    const KIND: &'static str = "Form";
    const WHAT: &'static str = "a form";
    const PATH: &'static str = "/bff/v0/forms";
}

/// What is known about a claim that was denied. Any of it can be missing.
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Claim {
    pub status: Option<String>,
    pub denial_reason_code: Option<String>,
    pub service_date: Option<String>,
    pub total_cents: Option<Number>,
    pub narrative: Option<String>,
}

impl Stored for Claim {
    const KIND: &'static str = "Claim";
    const WHAT: &'static str = "a claim";
    const PATH: &'static str = "/bff/v0/claims";
}

/// A case, and what its payer asks for.
pub(super) struct Case<Known> {
    id: Uuid,
    pub known: Known,
    /// The names of the fields the payer wants, each with whether the case has something there.
    pub wanted: Vec<(String, bool)>,
}

#[derive(Deserialize, JsonSchema)]
struct Profiles {
    data: Vec<Profile>,
}

#[derive(Deserialize, JsonSchema)]
struct Profile {
    fields: Vec<String>,
}

impl<Known: Stored> Case<Known> {
    /// Reads a case and then the profile of the payer it goes to.
    pub async fn read(
        tool: &'static str,
        id: Uuid,
        payer: &Coded,
        context: &Context,
    ) -> Result<Self, Error> {
        let request = Request::get(format!("{}/{id}", Known::PATH), Vec::new());
        let mut record = context.call(request).await?;
        take_out_nulls(&mut record);
        // A payer may want any field there is, so all of the case is kept.
        let known = openrunic_schema::read(record.clone()).map_err(|_| Error::Unexpected {
            tool,
            what: Known::WHAT,
        })?;

        let code = vec![("code", payer.code.clone())];
        let request = Request::get("/bff/v0/payer-profiles", code);
        let profiles: Profiles = context.read(tool, "a payer profile", request).await?;
        let Some(profile) = profiles.data.into_iter().next() else {
            let reason = format!("Payer profile \"{}\" not found.", payer.code);
            return Err(Error::Failed(reason));
        };
        let wanted = profile.fields.into_iter().map(|field| {
            let has = record.get(&field).is_some_and(is_recorded);
            (field, has)
        });
        Ok(Self {
            id,
            known,
            wanted: wanted.collect(),
        })
    }

    /// What a preview of this case says about what the payer asks for.
    pub fn requirements(&self) -> Requirements {
        let of = |wanted: bool| -> Vec<&str> {
            let fields = self.wanted.iter().filter(|(_, has)| *has == wanted);
            fields.map(|(field, _)| field.as_str()).collect()
        };
        let (met, missing) = (of(true), of(false));
        let reference = format!("{}/{}", Known::KIND, self.id);
        let citation = |field| json!({ "field": field, "reference": reference });
        Requirements {
            effect: [
                Effect::new(
                    "Requirements met",
                    format!("{} of {}", met.len(), self.wanted.len()),
                ),
                Effect::new(
                    "Missing",
                    if missing.is_empty() {
                        NOTHING.to_owned()
                    } else {
                        missing.join(", ")
                    },
                ),
            ],
            citations: met.into_iter().map(citation).collect(),
        }
    }
}

/// What a preview says about what the payer asks for.
pub(super) struct Requirements {
    /// How much of it there is, and what is missing.
    pub effect: [Effect; 2],
    /// Where everything that is there was read.
    pub citations: Vec<Value>,
}

/// Takes out what is null. The API says so where nobody wrote anything down, and a field that is not
/// there at all means the same.
fn take_out_nulls(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(take_out_nulls),
        Value::Object(fields) => {
            fields.retain(|_, field| !field.is_null());
            fields.values_mut().for_each(take_out_nulls);
        }
        _ => {}
    }
}

/// Whether there is anything in a field. A blank text and an empty list are nothing to show a payer.
fn is_recorded(value: &Value) -> bool {
    let is_blank = |letter: char| letter.is_whitespace() || letter == '\u{feff}';
    match value {
        Value::String(text) => !text.chars().all(is_blank),
        Value::Array(items) => !items.is_empty(),
        _ => true,
    }
}
