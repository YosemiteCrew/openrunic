//! Immunisations: what a patient was given against which disease, and what they did not want.

use openrunic_api_core::{
    Body, Caller, Change, Created, Direction, Id, Json, Page, Paging, Permission, Problem, Query,
    Resource, Route,
};
use openrunic_database::{
    Filter,
    tables::clinical::{Immunization, ImmunizationStatus},
};
use openrunic_schema::{Broken, Day, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::path;

/// Which immunisations to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImmunisationQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Of this patient.
    pub patient_id: Option<Uuid>,
    /// Given at this visit.
    pub encounter_id: Option<Uuid>,
    /// With this vaccine.
    #[schemars(length(min = 1, max = 64))]
    pub cvx_code: Option<String>,
    /// Given at this moment or later.
    pub from: Option<Instant>,
    /// Given before this moment. So a day is from its midnight to the next one.
    pub to: Option<Instant>,
    /// What to sort by.
    #[serde(default)]
    pub sort: ImmunisationSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of immunisations can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ImmunisationSort {
    /// By when they were given.
    #[default]
    AdministeredAt,
    /// By when they were recorded.
    CreatedAt,
}

/// What there may be to say about an immunisation, when it is recorded and later.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImmunisationDetails {
    /// The number of the lot it is from.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub lot_number: Option<String>,
    /// The day until which that lot is good.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expiration_date: Option<Day>,
    /// The code of where on the body it was given.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub site_code: Option<String>,
    /// The code of how it was given.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub route_code: Option<String>,
    /// The code of why they did not get it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub refusal_reason_code: Option<String>,
}

/// An immunisation to record.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewImmunisation {
    /// Who got it.
    pub patient_id: Uuid,
    /// At which visit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter_id: Option<Uuid>,
    /// Whether they did get it. They did unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ImmunizationStatus>,
    /// The CVX code of the vaccine.
    #[schemars(length(min = 1, max = 64))]
    pub cvx_code: String,
    /// The MVX code of who makes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub mvx_code: Option<String>,
    /// The NDC code, which names one package of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub ndc_code: Option<String>,
    /// What the vaccine is called.
    #[schemars(length(min = 1, max = 512))]
    pub display: String,
    /// Whatever else there is to say about it.
    #[serde(flatten)]
    pub details: ImmunisationDetails,
    /// How much of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub dose_quantity: Option<f64>,
    /// In which unit.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub dose_unit: Option<String>,
    /// When it was given, or when they did not want it. Midnight in UTC says that only the day is known.
    pub administered_at: Instant,
    /// Who gave it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub administered_by_id: Option<Uuid>,
    /// The day the leaflet they were handed was published.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vis_date: Option<Day>,
}

impl Rules for NewImmunisation {
    fn check(&self, broken: &mut Broken<'_>) {
        let kept = self.dose_quantity.is_none_or(can_be_kept);
        broken.unless_refused(kept, "doseQuantity", DOSE);
    }
}

/// Whether the database has room for this dose: five digits, and three decimals to which it rounds.
fn can_be_kept(dose: f64) -> bool {
    (0.000_5..99_999.999_5).contains(&dose)
}

/// What to say when it has not.
const DOSE: &str = "expected a number from 0.001 to 99999.999";

/// What to change about an immunisation. What is not mentioned stays as it is.
///
/// The patient and the vaccine cannot be changed. That would be another immunisation.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImmunisationChange {
    /// Whether they did get it. When they did, the reason why they did not is taken away.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ImmunizationStatus>,
    /// Whatever else there is to say about it.
    #[serde(flatten)]
    pub details: ImmunisationDetails,
    /// When the registry was told, for a practice that reports in another way than with the messages of this API. Those
    /// set it by themselves once the registry has accepted them. A dose that has it is not waiting to be reported any
    /// more, until something else about it is changed: then the registry has to be told again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reported_to_registry_at: Option<Instant>,
}

impl Rules for ImmunisationChange {}

/// An immunisation.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImmunisationAnswer {
    /// Which one.
    pub id: Uuid,
    /// Who got it.
    pub patient_id: Uuid,
    /// At which visit.
    pub encounter_id: Option<Uuid>,
    /// Whether they did get it.
    pub status: ImmunizationStatus,
    /// The CVX code of the vaccine.
    pub cvx_code: String,
    /// The MVX code of who makes it.
    pub mvx_code: Option<String>,
    /// The NDC code, which names one package of it.
    pub ndc_code: Option<String>,
    /// What the vaccine is called.
    pub display: String,
    /// The number of the lot it is from.
    pub lot_number: Option<String>,
    /// The day until which that lot is good.
    pub expiration_date: Option<Day>,
    /// The code of where on the body it was given.
    pub site_code: Option<String>,
    /// The code of how it was given.
    pub route_code: Option<String>,
    /// How much of it.
    pub dose_quantity: Option<f64>,
    /// In which unit.
    pub dose_unit: Option<String>,
    /// When it was given, or when they did not want it. Midnight in UTC says that only the day is known.
    pub administered_at: Instant,
    /// Who gave it.
    pub administered_by_id: Option<Uuid>,
    /// The day the leaflet they were handed was published.
    pub vis_date: Option<Day>,
    /// The code of why they did not get it.
    pub refusal_reason_code: Option<String>,
    /// When the registry was told.
    pub reported_to_registry_at: Option<Instant>,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<Immunization> for ImmunisationAnswer {
    fn from(row: Immunization) -> Self {
        Self {
            id: row.id,
            patient_id: row.patient_id,
            encounter_id: row.encounter_id,
            status: row.status,
            cvx_code: row.cvx_code,
            mvx_code: row.mvx_code,
            ndc_code: row.ndc_code,
            display: row.display,
            lot_number: row.lot_number,
            expiration_date: row.expiration_date,
            site_code: row.site_code,
            route_code: row.route_code,
            dose_quantity: row.dose_quantity,
            dose_unit: row.dose_unit,
            administered_at: row.administered_at,
            administered_by_id: row.administered_by_id,
            vis_date: row.vis_date,
            refusal_reason_code: row.refusal_reason_code,
            reported_to_registry_at: row.reported_to_registry_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const IMMUNISATIONS: Resource = Resource {
    path: path::IMMUNISATIONS,
    one: "immunisation",
    many: "immunisations",
    operation: "Immunisation",
    tag: "immunisations",
    read: Permission::EncounterRead,
    write: Permission::EncounterWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    vec![
        IMMUNISATIONS.list(list).describe(
            "The immunisation record is `patientId`; a registry submission window is `cvxCode` plus \
             `from`/`to` over `administeredAt`.",
        ),
        IMMUNISATIONS.create(record),
        IMMUNISATIONS.read(read),
        IMMUNISATIONS.update(change),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<ImmunisationQuery>,
) -> Result<Json<Page<ImmunisationAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("encounterId", query.encounter_id)
        .maybe_is("cvxCode", query.cvx_code)
        .within("administeredAt", query.from, query.to);
    let order = match query.sort {
        ImmunisationSort::AdministeredAt => query.order.of("administeredAt"),
        ImmunisationSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<Immunization>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(ImmunisationAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<ImmunisationAnswer>, Problem> {
    Ok(Json(caller.read::<Immunization>(id).await?.into()))
}

async fn record(
    caller: &mut Caller,
    Body(new): Body<NewImmunisation>,
) -> Result<Created<ImmunisationAnswer>, Problem> {
    let dose: Immunization = caller.insert(&new).await?;
    Ok(Created::at(path::immunisation(dose.id), dose.into()))
}

async fn change(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<ImmunisationChange>,
) -> Result<Json<ImmunisationAnswer>, Problem> {
    let mut dose = caller.hold::<Immunization>(id).await?;
    if change.status == Some(ImmunizationStatus::Completed) {
        dose = dose.emptying("refusalReasonCode");
    }
    // What the registry has is what the record said before. So the dose waits to be reported again, unless this change is
    // about that.
    if change.reported_to_registry_at.is_none() {
        dose = dose.emptying("reportedToRegistryAt");
    }
    Ok(Json(caller.update(dose, &change).await?.into()))
}
