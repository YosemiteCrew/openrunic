//! Prescriptions: writing one, signing it, sending it to the pharmacy, cancelling it, and how often it
//! can still be repeated.

use std::{error::Error as _, time::Duration};

use openrunic_adapters::erx::PrescriptionTransmissionStatus as Status;
use openrunic_api_core::{
    About, Body, Caller, Change, Created, Direction, Flag, Id, Json, Kind, Method, Outside, Page,
    Paging, Permission, Problem, Query, Resource, Route, needs, screening, transition,
};
use openrunic_database::{
    Filter, Order,
    tables::clinical::{
        MedicationRequest, MedicationRequestIntent, MedicationRequestStatus, PrescriptionFill,
    },
};
use openrunic_schema::{Broken, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{
    network::{Network, Said, another},
    path,
};

/// Which prescriptions to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrescriptionQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// For this patient.
    pub patient_id: Option<Uuid>,
    /// From this visit.
    pub encounter_id: Option<Uuid>,
    /// Written by this person.
    pub prescriber_id: Option<Uuid>,
    /// In this state.
    pub status: Option<MedicationRequestStatus>,
    /// Only what counts at the moment beside the list of their medicines, each medicine once and the latest first: it is
    /// signed and was not cancelled, and the list does not have the medicine or says nothing newer about it. It needs
    /// `patientId`, unless whoever asks is the patient, takes no notice of the other filters, and has everything on one
    /// page.
    pub beside_the_list: Option<Flag>,
    /// What to sort by.
    #[serde(default)]
    pub sort: PrescriptionSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of prescriptions can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PrescriptionSort {
    /// By when they were written.
    #[default]
    WrittenAt,
    /// By when they were recorded here.
    CreatedAt,
}

/// A prescription to write.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewPrescription {
    /// Who it is for.
    pub patient_id: Uuid,
    /// At which visit it is written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter_id: Option<Uuid>,
    /// Who prescribes it.
    pub prescriber_id: Uuid,
    /// The RxNorm code of the medicine. It can only be sent to a pharmacy with this or an NDC code.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub rxnorm_code: Option<String>,
    /// The NDC code, which names one package of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub ndc_code: Option<String>,
    /// What the medicine is called.
    #[schemars(length(min = 1, max = 512))]
    pub display: String,
    /// How to take it, in parts: dose, route, how often. `sigText` is the same as a sentence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sig: Option<Map<String, Value>>,
    /// How to take it, as it will stand on the label.
    #[schemars(length(min = 1, max = 256))]
    pub sig_text: String,
    /// How much of it.
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub quantity: f64,
    /// Of what: tablets, millilitres.
    #[schemars(length(min = 1, max = 32))]
    pub quantity_unit: String,
    /// How often it may be handed out again after the first time.
    #[schemars(range(min = 0, max = 99))]
    pub refills: i32,
    /// How many days it lasts.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0), range(max = 365))]
    pub days_supply: Option<i32>,
    /// Whether the pharmacy has to hand out exactly this product, and not another with the same
    /// substance. It may choose unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dispense_as_written: Option<bool>,
    /// The schedule, when it is a controlled substance.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub controlled_schedule: Option<ControlledSchedule>,
    /// What the pharmacy is called.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub pharmacy_name: Option<String>,
    /// The NCPDP number of the pharmacy. It can only be sent to one that has this.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub pharmacy_ncpdp_id: Option<String>,
    /// What state it is in. It is a draft unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<MedicationRequestStatus>,
    /// What it is meant as. It is an order unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intent: Option<MedicationRequestIntent>,
}

impl Rules for NewPrescription {
    fn check(&self, broken: &mut Broken<'_>) {
        broken.unless_refused(can_be_kept(self.quantity), "quantity", QUANTITY);
    }
}

/// How closely a controlled substance is watched. What is in schedule 1 cannot be prescribed.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
pub enum ControlledSchedule {
    /// Schedule 2, the closest of them.
    #[serde(rename = "2")]
    Two,
    /// Schedule 3.
    #[serde(rename = "3")]
    Three,
    /// Schedule 4.
    #[serde(rename = "4")]
    Four,
    /// Schedule 5.
    #[serde(rename = "5")]
    Five,
}

/// What to change about a prescription. What is not mentioned stays as it is.
///
/// The state is not among it. Signing, sending and cancelling have to look at something or tell somebody
/// first, so each has an address of its own.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrescriptionChange {
    /// What the medicine is called. Only one without a code can be called something else, because the code stays as it is and
    /// the pharmacy goes by that. Another medicine is another prescription.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 512))]
    pub display: Option<String>,
    /// How to take it, as it will stand on the label.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub sig_text: Option<String>,
    /// How much of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub quantity: Option<f64>,
    /// Of what: tablets, millilitres.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub quantity_unit: Option<String>,
    /// How often it may be handed out again after the first time.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0, max = 99))]
    pub refills: Option<i32>,
    /// How many days it lasts.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0), range(max = 365))]
    pub days_supply: Option<i32>,
    /// Whether the pharmacy has to hand out exactly this product.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dispense_as_written: Option<bool>,
    /// What the pharmacy is called.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub pharmacy_name: Option<String>,
    /// The NCPDP number of the pharmacy.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub pharmacy_ncpdp_id: Option<String>,
}

impl Rules for PrescriptionChange {
    fn check(&self, broken: &mut Broken<'_>) {
        let kept = self.quantity.is_none_or(can_be_kept);
        broken.unless_refused(kept, "quantity", QUANTITY);
    }
}

/// Which version of a prescription somebody has read before they change or sign it.
///
/// Several people work on the prescriptions of a practice. Without this, one of them puts their name to directions that
/// another has written a moment ago, and has never seen them.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    /// The `updatedAt` of the prescription as it was read. When somebody has changed it since then, nothing is done.
    /// Without it nothing is compared.
    pub unchanged_since: Option<Instant>,
}

impl Seen {
    fn is_current(self, prescription: &MedicationRequest) -> Result<(), Problem> {
        match self.unchanged_since {
            Some(at) if at != prescription.updated_at => {
                let why = "Somebody has changed this prescription since it was read. Read it again first.";
                Err(Problem::conflict(why))
            }
            _ => Ok(()),
        }
    }
}

/// Whether the database has room for this quantity: nine digits, and three decimals to which it rounds.
fn can_be_kept(quantity: f64) -> bool {
    (0.000_5..999_999_999.999_5).contains(&quantity)
}

/// What to say when it has not.
const QUANTITY: &str = "expected a number from 0.001 to 999999999.999";

/// A prescription.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrescriptionAnswer {
    /// Which one.
    pub id: Uuid,
    /// Who it is for.
    pub patient_id: Uuid,
    /// At which visit it was written.
    pub encounter_id: Option<Uuid>,
    /// Who prescribed it.
    pub prescriber_id: Uuid,
    /// The RxNorm code of the medicine.
    pub rxnorm_code: Option<String>,
    /// The NDC code, which names one package of it.
    pub ndc_code: Option<String>,
    /// What the medicine is called.
    pub display: String,
    /// How to take it, in parts.
    pub sig: Map<String, Value>,
    /// How to take it, as it stands on the label.
    pub sig_text: String,
    /// How much of it.
    pub quantity: f64,
    /// Of what: tablets, millilitres.
    pub quantity_unit: String,
    /// How often it may be handed out again after the first time.
    pub refills: i32,
    /// How many days it lasts.
    pub days_supply: Option<i32>,
    /// Whether the pharmacy has to hand out exactly this product.
    pub dispense_as_written: bool,
    /// The schedule, when it is a controlled substance.
    pub controlled_schedule: Option<String>,
    /// What the pharmacy is called.
    pub pharmacy_name: Option<String>,
    /// The NCPDP number of the pharmacy.
    pub pharmacy_ncpdp_id: Option<String>,
    /// What state it is in.
    pub status: MedicationRequestStatus,
    /// What it is meant as.
    pub intent: MedicationRequestIntent,
    /// What the prescribing network calls it. A signed one with this and without `transmittedAt` is on
    /// its way, and the pharmacy does not have it yet.
    pub erx_ref: Option<String>,
    /// When it was written.
    pub written_at: Instant,
    /// When the pharmacy got it, as the prescribing network says.
    pub transmitted_at: Option<Instant>,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<MedicationRequest> for PrescriptionAnswer {
    fn from(row: MedicationRequest) -> Self {
        Self {
            id: row.id,
            patient_id: row.patient_id,
            encounter_id: row.encounter_id,
            prescriber_id: row.prescriber_id,
            rxnorm_code: row.rxnorm_code,
            ndc_code: row.ndc_code,
            display: row.display,
            // The column can hold any JSON, and whatever is no object has no parts to show.
            sig: match row.sig {
                Value::Object(sig) => sig,
                _ => Map::new(),
            },
            sig_text: row.sig_text,
            quantity: row.quantity,
            quantity_unit: row.quantity_unit,
            refills: row.refills,
            days_supply: row.days_supply,
            dispense_as_written: row.dispense_as_written,
            controlled_schedule: row.controlled_schedule,
            pharmacy_name: row.pharmacy_name,
            pharmacy_ncpdp_id: row.pharmacy_ncpdp_id,
            status: row.status,
            intent: row.intent,
            erx_ref: row.erx_ref,
            written_at: row.written_at,
            transmitted_at: row.transmitted_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

impl screening::Prescribed for PrescriptionAnswer {
    fn medicine(&self) -> (Option<&str>, &str) {
        (self.rxnorm_code.as_deref(), &self.display)
    }

    fn status(&self) -> MedicationRequestStatus {
        self.status
    }

    fn sent_at(&self) -> Option<Instant> {
        self.transmitted_at
    }

    fn changed_at(&self) -> Instant {
        self.updated_at
    }
}

/// How often a prescription can still be repeated.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefillsRemaining {
    /// The prescription.
    pub prescription_id: Uuid,
    /// How often it may be handed out again after the first time.
    pub authorised_refills: i32,
    /// How often it was handed out, the first time included.
    pub fills_recorded: u64,
    /// How often it may still be handed out again.
    pub refills_remaining: u64,
}

const PRESCRIPTIONS: Resource = Resource {
    path: path::PRESCRIPTIONS,
    one: "prescription",
    many: "prescriptions",
    operation: "Prescription",
    tag: "medications",
    read: Permission::EncounterRead,
    write: Permission::EncounterWrite,
};

/// What the three steps of a prescription have in common.
const STEP: About = About {
    operation: "",
    tag: "medications",
    summary: "",
    description: "",
    answers: &[(200, "The prescription, as it now stands.")],
};

/// How long it may take to send a prescription or to cancel one.
///
/// An installation can give the network ten minutes to answer, and a request that was sent has to be
/// there when the answer comes: the pharmacy has the prescription then, and nobody here would know what
/// the network calls it. The rest is for whoever has to wait for their turn, and for writing down what was
/// said, which is tried for a while.
const PATIENCE: Duration = Duration::from_secs(12 * 60);

pub(crate) fn routes() -> Vec<Route> {
    let id = "Prescription id (UUIDv7).";
    let sign = Route::new(
        Method::POST,
        path::sign("{id}"),
        needs(Permission::EncounterWrite, sign),
        About {
            operation: "signPrescription",
            summary: "Sign a prescription.",
            description: "Moves a `DRAFT` or `PENDED` prescription to `SIGNED`.",
            ..STEP
        },
    );
    let transmit = Route::new(
        Method::POST,
        path::transmit("{id}"),
        needs(Permission::EncounterWrite, transmit),
        About {
            operation: "transmitPrescription",
            summary: "Send a signed prescription to the prescribing network.",
            description: "Hands a `SIGNED` prescription to the deployment's eRx network and records only \
                what the network confirmed. Three outcomes, and they are different facts about this \
                prescription. **Accepted by the network** is the usual first answer: `erxRef` is set, \
                the status stays `SIGNED` and `transmittedAt` stays null, because the network holds the \
                message and the pharmacy does not have it yet. **Transmitted onward** moves the status \
                to `TRANSMITTED` and stamps `transmittedAt` with the instant the network reported, which \
                is the record that it left. **Filled** means the pharmacy has dispensed it; the status \
                and stamp are unchanged, since it left when it left. Call this again for a prescription \
                already in flight, which is one with an `erxRef`, and it asks the network what became of \
                it rather than sending a second one. Without an `erxRef` it sends, and after a 500, a \
                502 or no answer at all the network may have the prescription without one. So unless \
                `detail` says that it has not been sent, ask the pharmacy before you call this again. A \
                deployment with no prescribing network answers 501 and changes nothing.",
            ..STEP
        },
    );
    let cancel = Route::new(
        Method::POST,
        path::cancel("{id}"),
        needs(Permission::EncounterWrite, cancel),
        About {
            operation: "cancelPrescription",
            summary: "Cancel a prescription, recalling it from the network where possible.",
            description: "Allowed from any state that is not already terminal. A cancelled prescription \
                stays on the chart: it is a fact about what was intended. A prescription with an \
                `erxRef` is recalled from the network first, and the cancellation is not recorded if \
                that recall fails - a chart saying cancelled while the pharmacy holds a live \
                prescription is the outcome this refuses. Retrying an unconfirmed cancellation repeats \
                the idempotent recall against the same transmission reference; the stored reference \
                proves a transmission exists, but does not prove a recall was already requested. A \
                prescription without an `erxRef`, or one on a network that does not offer recall or that \
                this deployment no longer has, is cancelled here alone; nothing in the response says the \
                pharmacy was told, because it was not, and somebody has to telephone. When nobody knows \
                whether the network has the prescription, there is nothing to recall it by, so ask the \
                pharmacy before you cancel it.",
            ..STEP
        },
    );
    let refills_remaining = Route::new(
        Method::GET,
        path::refills_remaining("{id}"),
        needs(Permission::EncounterRead, refills_remaining),
        About {
            operation: "readPrescriptionRefillsRemaining",
            tag: "medications",
            summary: "Read the remaining refills for a prescription.",
            description: "Returns the authorised refills, the number of fills recorded, and the refills \
                remaining. A fill is recorded on dispense and is append-only. `authorisedRefills` is the \
                repeats allowed in addition to the original dispense, so the first fill spends no refill \
                and each one after it spends one; remaining is floored at zero.",
            answers: &[(200, "The refills remaining for this prescription.")],
        },
    );
    vec![
        PRESCRIPTIONS.list(list).describe(
            "What this practice wrote. A prescriber queue is `prescriberId` plus `status`; status itself \
             moves through the sign, transmit and cancel operations rather than through a patch.",
        ),
        PRESCRIPTIONS.create(prescribe),
        PRESCRIPTIONS.read(read),
        PRESCRIPTIONS
            .update(amend)
            .says(409, "The prescription was changed after `unchangedSince`."),
        sign.id_is(id).says(
            409,
            "The prescription is not in a state that can be signed, or was changed after `unchangedSince`.",
        ),
        transmit
            .id_is(id)
            .says(
                409,
                "The prescription is not signed, it carries no coded drug or no pharmacy to send it to, it \
                 is a controlled substance that the network does not carry or the practice is not enrolled \
                 for, or somebody was just sending it and nobody knows yet whether the network has it. \
                 `detail` says which.",
            )
            .says(501, "This deployment has no prescribing network.")
            .says(
                502,
                "The network did not take the prescription, nobody knows whether it has it, or it did not \
                 say what became of one that was sent. `detail` says which.",
            )
            .may_take(PATIENCE),
        cancel
            .id_is(id)
            .says(
                409,
                "The prescription has already reached a terminal state, or the pharmacy may still hand it \
                 out and nothing was changed. `detail` says which.",
            )
            .says(502, "The network did not confirm the recall.")
            .may_take(PATIENCE),
        refills_remaining.id_is(id),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<PrescriptionQuery>,
) -> Result<Json<Page<PrescriptionAnswer>>, Problem> {
    if query.beside_the_list == Some(Flag::True) {
        let Some(patient) = query.patient_id.or(caller.principal().own_chart) else {
            return Err(Problem::invalid(
                "patientId",
                "`besideTheList` is about the medicines of one patient",
            ));
        };
        let beside = screening::beside_what_they_take(&mut caller.unseen(), patient).await?;
        // Only these are handed out. The others and the list of their medicines were read to find them.
        let these = Filter::default()
            .is("patientId", patient)
            .is_one_of("id", beside.iter().map(|one| one.id));
        let rows = caller
            .all::<MedicationRequest>(&these, &[Order::Falling("writtenAt")])
            .await?;
        let page = Page::whole(rows, query.paging.page_size);
        return Ok(Json(page.map(PrescriptionAnswer::from)));
    }
    let filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("encounterId", query.encounter_id)
        .maybe_is("prescriberId", query.prescriber_id)
        .maybe_is("status", query.status);
    let order = match query.sort {
        PrescriptionSort::WrittenAt => query.order.of("writtenAt"),
        PrescriptionSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<MedicationRequest>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(PrescriptionAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<PrescriptionAnswer>, Problem> {
    Ok(Json(caller.read::<MedicationRequest>(id).await?.into()))
}

/// What is written when a prescription is new, which is what was sent and when.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Prescribed {
    #[serde(flatten)]
    new: NewPrescription,
    written_at: Instant,
}

async fn prescribe(
    caller: &mut Caller,
    Body(new): Body<NewPrescription>,
) -> Result<Created<PrescriptionAnswer>, Problem> {
    let written_at = caller.now();
    let prescription: MedicationRequest = caller.insert(&Prescribed { new, written_at }).await?;
    Ok(Created::at(
        path::prescription(prescription.id),
        prescription.into(),
    ))
}

async fn amend(
    caller: &mut Caller,
    Id(id): Id,
    Query(seen): Query<Seen>,
    Change(change): Change<PrescriptionChange>,
) -> Result<Json<PrescriptionAnswer>, Problem> {
    let prescription = caller.hold::<MedicationRequest>(id).await?;
    seen.is_current(&prescription)?;
    let is_coded = prescription.rxnorm_code.is_some() || prescription.ndc_code.is_some();
    keeps_its_name(is_coded, &prescription.display, change.display.as_deref())?;
    Ok(Json(caller.update(prescription, &change).await?.into()))
}

/// Refuses another name for a medicine with a code. The chart would say the one and everybody who goes by the code the other:
/// the pharmacy, which gets the code, and whatever checks it against the allergies.
pub(crate) fn keeps_its_name(
    is_coded: bool,
    known: &str,
    new: Option<&str>,
) -> Result<(), Problem> {
    if is_coded && new.is_some_and(|new| new != known) {
        let why = "stays as it is beside a code; another medicine is an entry of its own";
        return Err(Problem::invalid("display", why));
    }
    Ok(())
}

async fn refills_remaining(
    caller: &mut Caller,
    Id(id): Id,
) -> Result<Json<RefillsRemaining>, Problem> {
    let prescription = caller.read::<MedicationRequest>(id).await?;
    let filter = Filter::default().is("prescriptionId", id);
    // Only how many there are is of interest, and that comes with every page.
    let one = Paging {
        page_size: 1,
        ..Paging::default()
    };
    let fills = caller
        .list::<PrescriptionFill>(&filter, &[Order::Falling("filledOn")], one)
        .await?;
    let fills_recorded = fills.page.total;
    // Handing it out for the first time is no repetition. Counting it as one would refuse the patient
    // the last that the prescriber allowed.
    let repeated = fills_recorded.saturating_sub(1);
    let authorised_refills = prescription.refills;
    let allowed = u64::try_from(authorised_refills).unwrap_or_default();
    Ok(Json(RefillsRemaining {
        prescription_id: id,
        authorised_refills,
        fills_recorded,
        refills_remaining: allowed.saturating_sub(repeated),
    }))
}

/// Where a prescription can go from here.
const fn next(status: MedicationRequestStatus) -> &'static [MedicationRequestStatus] {
    use MedicationRequestStatus::{
        Active, Cancelled, Completed, Draft, Error, OnHold, Pended, Signed, Stopped, Transmitted,
    };
    match status {
        Draft | Pended => &[Signed, Cancelled],
        Signed => &[Transmitted, Cancelled],
        Transmitted | Active | OnHold => &[Cancelled],
        Cancelled | Completed | Stopped | Error => &[],
    }
}

/// Refuses a step that a prescription cannot take.
fn can_become(
    prescription: &MedicationRequest,
    to: MedicationRequestStatus,
) -> Result<(), Problem> {
    transition(
        "prescription",
        prescription.status,
        to,
        next(prescription.status),
    )
}

async fn sign(
    caller: &mut Caller,
    Id(id): Id,
    Query(seen): Query<Seen>,
) -> Result<Json<PrescriptionAnswer>, Problem> {
    let prescription = caller.hold::<MedicationRequest>(id).await?;
    seen.is_current(&prescription)?;
    let to = MedicationRequestStatus::Signed;
    can_become(&prescription, to)?;
    Ok(Json(
        caller
            .update(prescription, &json!({ "status": to }))
            .await?
            .into(),
    ))
}

const NO_NETWORK: &str = "This deployment has no prescribing network configured, so a prescription \
    cannot be transmitted.";

/// Sends a prescription, or asks what became of one that was sent. What the network calls it is what
/// tells the two apart: with that, the network has it, and nothing is sent a second time.
async fn transmit(
    caller: &mut Caller,
    Id(id): Id,
    network: Outside<Network>,
) -> Result<Json<PrescriptionAnswer>, Problem> {
    // Two requests at once would both find that it was not sent yet.
    caller.take_turn(id).await?;
    let prescription = caller.read::<MedicationRequest>(id).await?;
    let network = network.after(caller, NO_NETWORK).await?;
    if let Some(reference) = &prescription.erx_ref {
        let said = network.ask(reference).await?;
        let prescription = write_down(caller, id, &said).await?;
        // The record says that it is on its way, and nobody would find out that it is not. Where it is
        // over anyway, nobody waits for it.
        if said.status == Status::Rejected && !next(prescription.status).is_empty() {
            let detail = "The prescribing network has rejected this prescription after it was sent, so \
                the pharmacy does not get it. The record is unchanged; print it or telephone the pharmacy.";
            return Err(Problem::upstream(
                detail,
                "the network rejected what it had accepted",
            ));
        }
        return Ok(Json(prescription.into()));
    }

    can_become(&prescription, MedicationRequestStatus::Transmitted)?;
    is_settled(caller)?;
    let said = network.send(&prescription).await?;
    // From here on the network has it. A record without its reference says that it was never sent, and
    // the next one who looks at it would send it again.
    let reference = said.reference.clone();
    let written = caller
        .insist(async move |caller: &mut Caller| write_down(caller, id, &said).await)
        .await;
    match written {
        Ok(prescription) => Ok(Json(prescription.into())),
        Err(problem) if problem.kind == Kind::UpstreamFailed => Err(problem),
        Err(problem) => {
            let what = format!("the network has it as {reference}, and the record does not");
            caller
                .trail()
                .tell(&what, problem.source().unwrap_or(&problem));
            let detail = "The prescribing network has this prescription, and the record could not be \
                changed to say so. Do not send it again, and quote the request id when reporting this.";
            Err(Problem::new(Kind::InternalError, detail))
        }
    }
}

/// Refuses to send or to cancel a prescription without a reference that somebody else was just sending. The network
/// may have it and not have said so, and whoever asks for this now could not know that when they did.
fn is_settled(caller: &Caller) -> Result<(), Problem> {
    if !caller.had_to_wait() {
        return Ok(());
    }
    Err(Problem::conflict(
        "Somebody was busy with this prescription just now, and nothing says that the prescribing network \
         has it. Find out what came of that before you send it or cancel it.",
    ))
}

/// Writes down what the network has said about a prescription, as far as it is news.
async fn write_down(
    caller: &mut Caller,
    id: Uuid,
    said: &Said,
) -> Result<MedicationRequest, Problem> {
    // It may have been changed while the network was asked.
    let prescription = caller.hold::<MedicationRequest>(id).await?;
    let known = prescription.erx_ref.as_ref();
    if known.is_some_and(|known| *known != said.reference) {
        let detail = "The prescribing network speaks of another transmission than the record does, so it \
            may have this prescription twice. The record is unchanged; telephone the pharmacy.";
        return Err(Problem::upstream(detail, another(&said.reference)));
    }
    let learned = learned(&prescription, said);
    if learned == Learned::default() {
        return Ok(prescription.clone());
    }
    caller.update(prescription, &learned).await
}

/// What changes about a prescription when the network has said something.
#[derive(Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Learned {
    erx_ref: Option<String>,
    status: Option<MedicationRequestStatus>,
    transmitted_at: Option<Instant>,
}

fn learned(prescription: &MedicationRequest, said: &Said) -> Learned {
    let to = match said.status {
        Status::Transmitted | Status::Filled => Some(MedicationRequestStatus::Transmitted),
        Status::Cancelled => Some(MedicationRequestStatus::Cancelled),
        // The network has it, and nobody can say yet that the pharmacy has it or gave it up. There is no
        // state for what the network rejected afterwards, so whoever asked is told instead.
        Status::Queued | Status::CancelRequested | Status::Rejected => None,
    };
    // The network is asked and does not decide. What was cancelled here stays cancelled, although a
    // network that cannot take it back goes on saying that it was transmitted.
    let to = to.filter(|to| next(prescription.status).contains(to));
    let arrives = to == Some(MedicationRequestStatus::Transmitted);
    Learned {
        // This is kept whatever else was said. Without it nobody could ask about this one again.
        erx_ref: prescription
            .erx_ref
            .is_none()
            .then(|| said.reference.clone()),
        status: to,
        transmitted_at: (arrives && prescription.transmitted_at.is_none()).then_some(said.at),
    }
}

/// Cancels a prescription, and tells the pharmacy first when the network has given it a reference. A chart
/// must not say that it is cancelled while somebody can still go and get the medicine.
async fn cancel(
    caller: &mut Caller,
    Id(id): Id,
    network: Outside<Network>,
) -> Result<Json<PrescriptionAnswer>, Problem> {
    // While it is being sent nobody knows yet that there is something to take back.
    caller.take_turn(id).await?;
    let prescription = caller.hold::<MedicationRequest>(id).await?;
    let to = MedicationRequestStatus::Cancelled;
    can_become(&prescription, to)?;
    let change = json!({ "status": to });
    if let Some(reference) = prescription.erx_ref.clone() {
        // Where there is nobody to tell any more, the decision has to be recorded all the same.
        if let Some(network) = network.if_any_after(caller).await? {
            network.recall(&reference).await?;
            // Where the network could take it back, the pharmacy does not hand it out any more, and the
            // chart has to say so too.
            let cancelled = caller.insist(async move |caller: &mut Caller| {
                let prescription = caller.hold::<MedicationRequest>(id).await?;
                caller.update(prescription, &change).await
            });
            return Ok(Json(cancelled.await?.into()));
        }
    } else {
        is_settled(caller)?;
    }
    Ok(Json(caller.update(prescription, &change).await?.into()))
}
