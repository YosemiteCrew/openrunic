//! Charges: the fee sheet of a visit, line by line.

use openrunic_api_core::{
    About, Body, Caller, Change, Created, Direction, Flag, Id, Json, MaybeBody, Method, Page,
    Paging, Permission, Problem, Query, Resource, Route, needs, transition,
};
use openrunic_api_payments::lines::LeftBefore;
use openrunic_database::{
    Filter,
    tables::{
        clinical::{Encounter, EncounterStatus},
        financial::{ChargeItem, ChargeItemStatus, Claim, ClaimLine, ClaimStatus},
    },
};
use openrunic_schema::{Broken, Day, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{WRONG_STATE, path};

/// Which charges to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChargeQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// For this patient.
    pub patient_id: Option<Uuid>,
    /// Of this visit.
    pub encounter_id: Option<Uuid>,
    /// At this site.
    pub facility_id: Option<Uuid>,
    /// In this state.
    pub status: Option<ChargeItemStatus>,
    /// For a service on this day or later.
    pub from: Option<Day>,
    /// For a service before this day. So a single day is from that day to the next one.
    pub to: Option<Day>,
    /// Only what nobody has billed: it is open, and in no claim that stands. One that was voided or replaced does not. A
    /// visit that was cancelled or entered in error is not billed, so its charges are not among them. This says something
    /// about claims, so it takes `claim.read` as well. Charges in closed accounts are left out and counted. Those of one
    /// patient or visit are kept back all the same.
    pub unbilled_only: Option<Flag>,
    /// What to sort by.
    #[serde(default)]
    pub sort: ChargeSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of charges can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChargeSort {
    /// By the day of the service.
    #[default]
    ServiceDate,
    /// By what it costs altogether.
    TotalPriceCents,
    /// By when it was recorded.
    CreatedAt,
}

/// A charge to record.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewCharge {
    /// Where the visit was.
    pub facility_id: Uuid,
    /// Which visit it is for.
    pub encounter_id: Uuid,
    /// Whose visit that was.
    pub patient_id: Uuid,
    /// The code of the service.
    #[schemars(length(min = 1, max = 64))]
    pub code: String,
    /// What the service is called.
    #[schemars(length(min = 1, max = 512))]
    pub display: String,
    /// What one unit costs.
    #[schemars(range(min = 0))]
    pub unit_price_cents: i32,
    /// What all of them cost.
    #[schemars(range(min = 0))]
    pub total_price_cents: i32,
    /// Who did it.
    pub rendering_provider_id: Uuid,
    /// The day of the service.
    pub service_date: Day,
    /// What state it is in. It is open unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ChargeItemStatus>,
    /// Why it is voided, for one that is recorded as such.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub void_reason: Option<String>,
    /// Everything else.
    #[serde(flatten)]
    pub details: ChargeDetails,
}

impl Rules for NewCharge {
    fn check(&self, broken: &mut Broken<'_>) {
        broken.unless(
            self.status != Some(ChargeItemStatus::Voided) || self.void_reason.is_some(),
            "voidReason",
            "a voided charge must record why",
        );
        self.details.check(broken);
    }
}

/// What to change about a charge. What is not mentioned stays as it is.
///
/// The state cannot be changed. A charge is billed or voided, and voiding one has to say why and by
/// whom.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChargeChange {
    /// The code of the service.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub code: Option<String>,
    /// What the service is called.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 512))]
    pub display: Option<String>,
    /// What one unit costs.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0))]
    pub unit_price_cents: Option<i32>,
    /// What all of them cost.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0))]
    pub total_price_cents: Option<i32>,
    /// Who did it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rendering_provider_id: Option<Uuid>,
    /// The day of the service.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_date: Option<Day>,
    /// Everything else.
    #[serde(flatten)]
    pub details: ChargeDetails,
}

impl Rules for ChargeChange {
    fn check(&self, broken: &mut Broken<'_>) {
        self.details.check(broken);
    }
}

/// What there may be to say about a charge besides what it is for and what it costs.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChargeDetails {
    /// The system the code is from. That is CPT unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 255))]
    pub code_system: Option<String>,
    /// The modifiers of the code. A claim has room for four.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 4), inner(length(equal = 2)))]
    pub modifiers: Option<Vec<String>>,
    /// How many of it. That is one unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub units: Option<f64>,
    /// What it was needed for, as places in the list of diagnoses of the claim. The first is 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 4), inner(range(min = 1, max = 12)))]
    pub diagnosis_pointers: Option<Vec<i32>>,
    /// Who supervised it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supervising_provider_id: Option<Uuid>,
    /// The code for the kind of place it was done at.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 4))]
    pub place_of_service_code: Option<String>,
}

impl ChargeDetails {
    fn check(&self, broken: &mut Broken<'_>) {
        broken.unless_refused(can_be_kept(self.units), "units", UNITS);
    }
}

/// Whether the database has room for this many units: six digits, and three decimals to which it rounds.
pub(crate) fn can_be_kept(units: Option<f64>) -> bool {
    units.is_none_or(|units| (0.000_5..999_999.999_5).contains(&units))
}

/// What to say when it has not.
pub(crate) const UNITS: &str = "expected a number from 0.001 to 999999.999";

/// Why a charge is voided.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChargeVoid {
    /// The reason.
    #[schemars(length(min = 1, max = 256))]
    pub void_reason: String,
}

impl Rules for ChargeVoid {}

/// A charge.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChargeAnswer {
    /// Which one.
    pub id: Uuid,
    /// Where the visit was.
    pub facility_id: Uuid,
    /// Which visit it is for.
    pub encounter_id: Uuid,
    /// Whose visit that was.
    pub patient_id: Uuid,
    /// The code of the service.
    pub code: String,
    /// The system the code is from.
    pub code_system: String,
    /// What the service is called.
    pub display: String,
    /// The modifiers of the code.
    pub modifiers: Vec<String>,
    /// How many of it.
    pub units: f64,
    /// What one unit costs.
    pub unit_price_cents: i32,
    /// What all of them cost.
    pub total_price_cents: i32,
    /// What it was needed for, as places in the list of diagnoses of the claim. The first is 1.
    pub diagnosis_pointers: Vec<i32>,
    /// Who did it.
    pub rendering_provider_id: Uuid,
    /// Who supervised it.
    pub supervising_provider_id: Option<Uuid>,
    /// The code for the kind of place it was done at.
    pub place_of_service_code: Option<String>,
    /// The day of the service.
    pub service_date: Day,
    /// What state it is in.
    pub status: ChargeItemStatus,
    /// Why it was voided.
    pub void_reason: Option<String>,
    /// Who voided it.
    pub voided_by_id: Option<Uuid>,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<ChargeItem> for ChargeAnswer {
    fn from(row: ChargeItem) -> Self {
        Self {
            id: row.id,
            facility_id: row.facility_id,
            encounter_id: row.encounter_id,
            patient_id: row.patient_id,
            code: row.code,
            code_system: row.code_system,
            display: row.display,
            modifiers: row.modifiers,
            units: row.units,
            unit_price_cents: row.unit_price_cents,
            total_price_cents: row.total_price_cents,
            diagnosis_pointers: row.diagnosis_pointers,
            rendering_provider_id: row.rendering_provider_id,
            supervising_provider_id: row.supervising_provider_id,
            place_of_service_code: row.place_of_service_code,
            service_date: row.service_date,
            status: row.status,
            void_reason: row.void_reason,
            voided_by_id: row.voided_by_id,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const CHARGES: Resource = Resource {
    path: path::CHARGES,
    one: "charge",
    many: "charges",
    operation: "Charge",
    tag: "charges",
    read: Permission::ChargeRead,
    write: Permission::ChargeWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    vec![
        CHARGES.list(list).describe(
            "The fee sheet for a visit is `encounterId`; what nobody has billed yet is \
             `unbilledOnly=true`, which is OPEN, in no claim that stands, and of a visit that was \
             neither CANCELLED nor ENTERED_IN_ERROR. That says something about \
             claims, so it takes `claim.read` as well. It leaves out charges in accounts that are closed \
             to whoever asks, and `leftOut` says how many there are; those of one patient or of one \
             visit are kept back all the same. `from` is inclusive and `to` exclusive on the service \
             date, so one day is `[day, next day)`.",
        ),
        CHARGES.create(record).says(409, HIDDEN_CLAIM),
        CHARGES.read(read),
        CHARGES
            .update(change)
            .describe(
                "Corrects the charge in its place. When it costs more again, a statement that a payment \
                 has brought up to date in the meantime asks for that in the same step, up to what the \
                 patient was told.",
            )
            .says(409, HIDDEN_CLAIM),
        Route::new(
            Method::POST,
            path::void_charge("{id}"),
            needs(CHARGES.write, void),
            About {
                operation: "voidCharge",
                tag: CHARGES.tag,
                summary: "Void a charge.",
                description: "OPEN and BILLED charges become VOIDED. A reason is required and the \
                              acting principal is recorded. A charge is never deleted, because the \
                              fee sheet has to keep showing what was once billed.",
                answers: &[(200, "The voided charge.")],
            },
        )
        .id_is("Charge id (UUIDv7).")
        .says(409, WRONG_STATE),
        Route::new(
            Method::POST,
            path::restore_charge("{id}"),
            needs(CHARGES.write, restore),
            About {
                operation: "restoreCharge",
                tag: CHARGES.tag,
                summary: "Restore a voided charge.",
                description: "A VOIDED charge becomes OPEN, and is the same charge as before. What was \
                              paid for it is for it again, and a statement that asked for it does so \
                              again. When a payment has brought its balance up to date meanwhile, the \
                              balance goes up in the same step. When somebody has said its balance \
                              anew without the charge, the charge waits for the next statement. \
                              Whoever records a charge like it instead has a second service, which \
                              waits for the next statement as well.",
                answers: &[(200, "The restored charge.")],
            },
        )
        .id_is("Charge id (UUIDv7).")
        .says(409, WRONG_STATE),
    ]
}

/// The states of a claim that stands: all but VOID and REBILLED.
///
/// They are named one by one for the reason that [`EncounterStatus::BILLABLE`] gives.
const STANDING: [ClaimStatus; 8] = [
    ClaimStatus::Draft,
    ClaimStatus::Scrubbed,
    ClaimStatus::Submitted,
    ClaimStatus::Acknowledged,
    ClaimStatus::Rejected,
    ClaimStatus::Denied,
    ClaimStatus::Paid,
    ClaimStatus::Partial,
];

async fn list(
    caller: &mut Caller,
    Query(query): Query<ChargeQuery>,
) -> Result<Json<Page<ChargeAnswer>>, Problem> {
    let mut filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("encounterId", query.encounter_id)
        .maybe_is("facilityId", query.facility_id)
        .maybe_is("status", query.status)
        .within("serviceDate", query.from, query.to);
    let order = match query.sort {
        ChargeSort::ServiceDate => query.order.of("serviceDate"),
        ChargeSort::TotalPriceCents => query.order.of("totalPriceCents"),
        ChargeSort::CreatedAt => query.order.of("createdAt"),
    };
    let mut paging = query.paging;
    if query.unbilled_only == Some(Flag::True) {
        caller.needs(Permission::ClaimRead)?;
        // Everybody who bills works off what is left, so one closed account does not keep all of it back.
        paging.leave_out_closed = Some(Flag::True);
        let standing = Filter::default().is_one_of("status", STANDING);
        let billed = Filter::default().whose::<Claim>("claimId", standing);
        let billable = Filter::default().is_one_of("status", EncounterStatus::BILLABLE);
        filter = filter
            .is("status", ChargeItemStatus::Open)
            .whose::<Encounter>("encounterId", billable)
            .unnamed_by::<ClaimLine>("chargeItemId", billed);
    }
    let page = caller.list::<ChargeItem>(&filter, &[order], paging).await?;
    Ok(Json(page.map(ChargeAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<ChargeAnswer>, Problem> {
    Ok(Json(caller.read::<ChargeItem>(id).await?.into()))
}

async fn record(
    caller: &mut Caller,
    Body(new): Body<NewCharge>,
) -> Result<Created<ChargeAnswer>, Problem> {
    on_no_hidden_claim(caller, new.encounter_id).await?;
    let charge: ChargeItem = caller.insert(&new).await?;
    Ok(Created::at(path::charge(charge.id), charge.into()))
}

async fn change(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<ChargeChange>,
) -> Result<Json<ChargeAnswer>, Problem> {
    let (left, charge) = LeftBefore::of(caller, id).await?;
    on_no_hidden_claim(caller, charge.encounter_id).await?;
    let changed = caller.update(charge, &change).await?;
    left.ask_again(caller).await?;
    Ok(Json(changed.into()))
}

/// Takes a charge off the bill, and says why and by whom. It stays on the fee sheet.
async fn void(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(void): MaybeBody<ChargeVoid>,
) -> Result<Json<ChargeAnswer>, Problem> {
    let charge = caller.hold::<ChargeItem>(id).await?;
    on_no_hidden_claim(caller, charge.encounter_id).await?;
    let to = ChargeItemStatus::Voided;
    transition("charge", charge.status, to, next(charge.status))?;
    let voided = json!({
        "status": to,
        "voidReason": void.void_reason,
        "voidedById": caller.user().await?,
    });
    Ok(Json(caller.update(charge, &voided).await?.into()))
}

/// Takes that back. It is the same charge as before, so what was paid for it and what a statement says about it is about it
/// again. Another charge like it would be another service to both. Who had voided it is in the trail.
async fn restore(caller: &mut Caller, Id(id): Id) -> Result<Json<ChargeAnswer>, Problem> {
    let (left, charge) = LeftBefore::of(caller, id).await?;
    on_no_hidden_claim(caller, charge.encounter_id).await?;
    let to = ChargeItemStatus::Open;
    transition("charge", charge.status, to, next(charge.status))?;
    let charge = charge.emptying("voidReason").emptying("voidedById");
    let restored = caller.update(charge, &json!({ "status": to })).await?;
    left.ask_again(caller).await?;
    Ok(Json(restored.into()))
}

/// A claim has a copy of the charges of its visit, and would say something else than they do after a change. Whoever may
/// read claims knows of it, and has to be able to correct what the payer has turned down. Anybody else is told.
async fn on_no_hidden_claim(caller: &mut Caller, visit: Uuid) -> Result<(), Problem> {
    if caller.may(Permission::ClaimRead) {
        return Ok(());
    }
    let standing = Filter::default()
        .is("encounterId", visit)
        .is_one_of("status", STANDING);
    let claims: Vec<Claim> = caller.unseen().all(&standing, &[]).await?;
    match claims.is_empty() {
        true => Ok(()),
        false => Err(Problem::conflict(ON_A_CLAIM)),
    }
}

const HIDDEN_CLAIM: &str =
    "The visit is on a claim that stands, and whoever asks may not read claims.";

const ON_A_CLAIM: &str = "This visit is billed already, and the claim has a copy of its charges. Ask whoever bills it to \
    change them.";

/// Where a charge can go from here. Whether it was billed before it was voided is not kept, because a claim says which charges
/// it is about. One that was billed to the patient without a claim counts as not billed yet when it is restored.
fn next(from: ChargeItemStatus) -> &'static [ChargeItemStatus] {
    match from {
        ChargeItemStatus::Open | ChargeItemStatus::Billed => &[ChargeItemStatus::Voided],
        ChargeItemStatus::Voided => &[ChargeItemStatus::Open],
    }
}
