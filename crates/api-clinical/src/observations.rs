//! Observations: what was measured, counted, asked or seen about a patient.

use openrunic_api_core::{
    Body, Caller, Change, Created, Direction, Id, Json, Page, Paging, Permission, Problem, Query,
    Resource, Route,
};
use openrunic_database::{
    Filter,
    tables::clinical::{Observation, ObservationCategory, ObservationStatus},
};
use openrunic_schema::{Broken, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::path;

/// Which observations to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObservationQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Of this patient.
    pub patient_id: Option<Uuid>,
    /// Made at this visit.
    pub encounter_id: Option<Uuid>,
    /// Of this kind.
    pub category: Option<ObservationCategory>,
    /// With this code.
    #[schemars(length(min = 1, max = 64))]
    pub code: Option<String>,
    /// With this LOINC code.
    #[schemars(length(min = 1, max = 64))]
    pub loinc_code: Option<String>,
    /// Made at this moment or later.
    pub from: Option<Instant>,
    /// Made before this moment. So a day is from its midnight to the next one.
    pub to: Option<Instant>,
    /// What to sort by.
    #[serde(default)]
    pub sort: ObservationSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of observations can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ObservationSort {
    /// By when they were made.
    #[default]
    EffectiveAt,
    /// By when they were recorded.
    CreatedAt,
}

/// What came out, and what it means.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// What came out, as a number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_number: Option<f64>,
    /// What came out, in words. Beside a number they say what it cannot: with `<20` beside 20 the value is less than 20,
    /// and that is what is compared with what is usual. After any other words nobody takes the number for a usual one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub value_text: Option<String>,
    /// What came out, as a code. Beside a number it counts like words, when there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub value_code: Option<String>,
    /// What came out, as a yes or a no.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_boolean: Option<bool>,
    /// The unit of the number, in UCUM.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub unit: Option<String>,
    /// Where what is usual begins.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_low: Option<f64>,
    /// Where what is usual ends.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_high: Option<f64>,
    /// The code of what it means: high, low, abnormal. `<` and `>` say that the value is off the scale, so `>` beside 500
    /// counts like `>500` in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub interpretation_code: Option<String>,
    /// When it was made known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issued_at: Option<Instant>,
}

/// An observation to record.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewObservation {
    /// Who it is about.
    pub patient_id: Uuid,
    /// At which visit it was made.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter_id: Option<Uuid>,
    /// Of what kind it is. It is a vital sign unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<ObservationCategory>,
    /// What state it is in. It is final unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ObservationStatus>,
    /// The LOINC code of what was observed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub loinc_code: Option<String>,
    /// The code of what was observed.
    #[schemars(length(min = 1, max = 64))]
    pub code: String,
    /// Where the code is from. That is LOINC unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 255))]
    pub code_system: Option<String>,
    /// What that is called.
    #[schemars(length(min = 1, max = 512))]
    pub display: String,
    /// What came out.
    #[serde(flatten)]
    pub outcome: Outcome,
    /// The code of the part of the body.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub body_site_code: Option<String>,
    /// When it was made.
    pub effective_at: Instant,
    /// Who made it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub performer_id: Option<Uuid>,
    /// The filled in form it is from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub form_submission_id: Option<Uuid>,
}

impl Rules for NewObservation {
    fn check(&self, broken: &mut Broken<'_>) {
        let has_a_value = self.outcome.value_number.is_some()
            || self.outcome.value_text.is_some()
            || self.outcome.value_code.is_some()
            || self.outcome.value_boolean.is_some();
        broken.unless(
            has_a_value,
            "valueNumber",
            "an observation must carry a value",
        );
        broken.unless(
            self.outcome.value_number.is_none() || self.outcome.unit.is_some(),
            "unit",
            A_NUMBER_HAS_A_UNIT,
        );
        let in_order = in_order(self.outcome.reference_low, self.outcome.reference_high);
        broken.unless(in_order, "referenceHigh", HIGH_IS_NOT_BELOW_LOW);
        within_reach(self.outcome.value_number, "valueNumber", broken);
        within_reach(self.outcome.reference_low, "referenceLow", broken);
        within_reach(self.outcome.reference_high, "referenceHigh", broken);
    }
}

const A_NUMBER_HAS_A_UNIT: &str = "a numeric observation must carry a UCUM unit";
const HIGH_IS_NOT_BELOW_LOW: &str = "referenceHigh must not be below referenceLow";

fn in_order(low: Option<f64>, high: Option<f64>) -> bool {
    low.is_none() || high.is_none() || high >= low
}

/// Whether the column can hold a number. It has room for twelve digits before the point and for six behind
/// it, to which it rounds. What is too small for that would be kept as 0, which is another result.
fn within_reach(number: Option<f64>, name: &'static str, broken: &mut Broken<'_>) {
    let fits = |number: f64| number == 0.0 || (0.000_000_5..1e12).contains(&number.abs());
    let fits = number.is_none_or(fits);
    broken.unless(fits, name, "this number has too many digits");
}

/// What to change about an observation. What is not mentioned stays as it is. Only what was said about a wrong value goes with
/// it, unless it is sent along. Another value or unit loses the interpretation. Another number, code, or yes or no also loses
/// the code, the yes or no and the words that stood beside the old one.
///
/// The patient, the visit, the code and the time cannot be changed. An observation that is wrong in one
/// of these was entered in error, and the right one is recorded next to it.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObservationChange {
    /// What state it is in now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ObservationStatus>,
    /// What came out.
    #[serde(flatten)]
    pub outcome: Outcome,
}

impl Rules for ObservationChange {
    fn check(&self, broken: &mut Broken<'_>) {
        let in_order = in_order(self.outcome.reference_low, self.outcome.reference_high);
        broken.unless(in_order, "referenceHigh", HIGH_IS_NOT_BELOW_LOW);
        within_reach(self.outcome.value_number, "valueNumber", broken);
        within_reach(self.outcome.reference_low, "referenceLow", broken);
        within_reach(self.outcome.reference_high, "referenceHigh", broken);
    }
}

/// An observation.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObservationAnswer {
    /// Which one.
    pub id: Uuid,
    /// Who it is about.
    pub patient_id: Uuid,
    /// At which visit it was made.
    pub encounter_id: Option<Uuid>,
    /// Of what kind it is.
    pub category: ObservationCategory,
    /// What state it is in.
    pub status: ObservationStatus,
    /// The LOINC code of what was observed.
    pub loinc_code: Option<String>,
    /// The code of what was observed.
    pub code: String,
    /// Where the code is from.
    pub code_system: String,
    /// What that is called.
    pub display: String,
    /// What came out, as a number.
    pub value_number: Option<f64>,
    /// What came out, in words.
    pub value_text: Option<String>,
    /// What came out, as a code.
    pub value_code: Option<String>,
    /// What came out, as a yes or a no.
    pub value_boolean: Option<bool>,
    /// The unit of the number, in UCUM.
    pub unit: Option<String>,
    /// Where what is usual begins.
    pub reference_low: Option<f64>,
    /// Where what is usual ends.
    pub reference_high: Option<f64>,
    /// The code of what it means: high, low, abnormal.
    pub interpretation_code: Option<String>,
    /// The code of the part of the body.
    pub body_site_code: Option<String>,
    /// When it was made.
    pub effective_at: Instant,
    /// When it was made known.
    pub issued_at: Option<Instant>,
    /// Who made it.
    pub performer_id: Option<Uuid>,
    /// The filled in form it is from.
    pub form_submission_id: Option<Uuid>,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<Observation> for ObservationAnswer {
    fn from(row: Observation) -> Self {
        Self {
            id: row.id,
            patient_id: row.patient_id,
            encounter_id: row.encounter_id,
            category: row.category,
            status: row.status,
            loinc_code: row.loinc_code,
            code: row.code,
            code_system: row.code_system,
            display: row.display,
            value_number: row.value_number,
            value_text: row.value_text,
            value_code: row.value_code,
            value_boolean: row.value_boolean,
            unit: row.unit,
            reference_low: row.reference_low,
            reference_high: row.reference_high,
            interpretation_code: row.interpretation_code,
            body_site_code: row.body_site_code,
            effective_at: row.effective_at,
            issued_at: row.issued_at,
            performer_id: row.performer_id,
            form_submission_id: row.form_submission_id,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const OBSERVATIONS: Resource = Resource {
    path: path::OBSERVATIONS,
    one: "observation",
    many: "observations",
    operation: "Observation",
    tag: "observations",
    read: Permission::EncounterRead,
    write: Permission::EncounterWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    vec![
        OBSERVATIONS.list(list).describe(
            "The vitals flowsheet is `patientId` plus `category=VITAL_SIGNS` plus a `from`/`to` window \
             over `effectiveAt`, sorted by `effectiveAt`. A single trend line adds `loincCode`.",
        ),
        OBSERVATIONS.create(record),
        OBSERVATIONS.read(read),
        OBSERVATIONS.update(change),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<ObservationQuery>,
) -> Result<Json<Page<ObservationAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("encounterId", query.encounter_id)
        .maybe_is("category", query.category)
        .maybe_is("code", query.code)
        .maybe_is("loincCode", query.loinc_code)
        .within("effectiveAt", query.from, query.to);
    let order = match query.sort {
        ObservationSort::EffectiveAt => query.order.of("effectiveAt"),
        ObservationSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<Observation>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(ObservationAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<ObservationAnswer>, Problem> {
    Ok(Json(caller.read::<Observation>(id).await?.into()))
}

async fn record(
    caller: &mut Caller,
    Body(new): Body<NewObservation>,
) -> Result<Created<ObservationAnswer>, Problem> {
    let observed: Observation = caller.insert(&new).await?;
    Ok(Created::at(path::observation(observed.id), observed.into()))
}

/// What a change mentions is checked against what it leaves alone. The rest is not, so that something that
/// was recorded wrongly can still be marked as entered in error.
async fn change(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<ObservationChange>,
) -> Result<Json<ObservationAnswer>, Problem> {
    let mut observed = caller.hold::<Observation>(id).await?;
    if change.outcome.value_number.is_some()
        && change.outcome.unit.is_none()
        && observed.unit.is_none()
    {
        return Err(Problem::invalid("unit", A_NUMBER_HAS_A_UNIT));
    }
    let low = change.outcome.reference_low.or(observed.reference_low);
    let high = change.outcome.reference_high.or(observed.reference_high);
    let moves = change.outcome.reference_low.is_some() || change.outcome.reference_high.is_some();
    if moves && !in_order(low, high) {
        return Err(Problem::invalid("referenceHigh", HIGH_IS_NOT_BELOW_LOW));
    }
    // What was said about the wrong value is not true of the right one.
    let new = &change.outcome;
    let is_another_value = is_replaced(&observed.value_number, &new.value_number)
        || is_replaced(&observed.value_code, &new.value_code)
        || is_replaced(&observed.value_boolean, &new.value_boolean);
    // Words can be a remark beside a value, so other words leave it as it is.
    let is_another = is_another_value
        || is_replaced(&observed.value_text, &new.value_text)
        || is_replaced(&observed.unit, &new.unit);
    for (column, is_wrong, is_sent) in [
        (
            "interpretationCode",
            is_another,
            new.interpretation_code.is_some(),
        ),
        ("valueCode", is_another_value, new.value_code.is_some()),
        (
            "valueBoolean",
            is_another_value,
            new.value_boolean.is_some(),
        ),
        ("valueText", is_another_value, new.value_text.is_some()),
    ] {
        if is_wrong && !is_sent {
            observed = observed.emptying(column);
        }
    }
    Ok(Json(caller.update(observed, &change).await?.into()))
}

/// Whether something else is said in place of what was there.
fn is_replaced<T: PartialEq>(was: &Option<T>, is: &Option<T>) -> bool {
    matches!((was, is), (Some(was), Some(is)) if was != is)
}
