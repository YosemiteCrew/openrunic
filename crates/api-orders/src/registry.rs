//! Telling the immunisation registry which doses were given, in three steps.
//!
//! First comes the list of doses that the registry does not know about, then the message about some of
//! them, and in the end what the registry answered. Building the message records nothing. It is carried
//! to the registry by somebody else, and only the answer says whether it got there. If the doses were
//! marked as reported when the message is built, a transmission that failed would leave a gap in the
//! public record that nobody here could see.

use std::collections::HashSet;

use openrunic_api_core::{
    About, Body, Caller, Event, Json, Method, Paging, Permission, Problem, Query, Route, day_in,
    needs,
};
use openrunic_database::{
    Filter, Order,
    tables::{
        Table,
        clinical::{Immunization, ImmunizationStatus},
        practice::{Facility, User},
        registration::{AdministrativeGender, Patient},
    },
};
use openrunic_hl7v2::{
    Acknowledgement, AcknowledgementCode, CodedValue, Completion, Immunisation, MessageHeader,
    Patient as Vaccinated, ProcessingId, Provider, Sex, Timestamp, VxuMessage,
};
use openrunic_schema::{Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::path;

/// Which of the doses to list that the registry does not know about.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingQuery {
    /// Given at this moment or later.
    pub from: Option<Instant>,
    /// Given before this moment.
    pub to: Option<Instant>,
    /// How many at most. That is 200 unless something else is said.
    #[schemars(extend("exclusiveMinimum" = 0), range(max = 500))]
    pub limit: Option<u32>,
}

/// The doses that the registry does not know about, the oldest first.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingDoses {
    /// The doses.
    pub items: Vec<PendingDose>,
    /// How many are in this answer. There can be more of them than were asked for.
    pub total: usize,
}

/// A dose that the registry does not know about.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingDose {
    /// Which one.
    pub id: Uuid,
    /// Who it was given to.
    pub patient_id: Uuid,
    /// The CVX code of the vaccine.
    pub cvx_code: String,
    /// What the vaccine is called.
    pub display: String,
    /// When it was given.
    pub administered_at: Instant,
    /// The number of the lot it is from.
    pub lot_number: Option<String>,
}

impl From<Immunization> for PendingDose {
    fn from(row: Immunization) -> Self {
        Self {
            id: row.id,
            patient_id: row.patient_id,
            cvx_code: row.cvx_code,
            display: row.display,
            administered_at: row.administered_at,
            lot_number: row.lot_number,
        }
    }
}

/// A message to build for the registry.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewRegistryMessage {
    /// Which doses to report. All of them were given to one patient.
    #[schemars(length(min = 1, max = 200))]
    pub immunisation_ids: Vec<Uuid>,
    /// Who sends it to whom.
    pub sender: RegistrySender,
    /// The number of the message, which the registry quotes in its answer.
    #[schemars(length(min = 1, max = 64))]
    pub control_id: String,
}

impl Rules for NewRegistryMessage {}

/// Who sends a message to whom, in the names the registry has for them.
///
/// Every registry gives out names of its own, so they come with each request.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistrySender {
    /// The program that sends it.
    #[schemars(length(min = 1, max = 64))]
    pub sending_application: String,
    /// The practice that sends it.
    #[schemars(length(min = 1, max = 64))]
    pub sending_facility: String,
    /// The program that receives it.
    #[schemars(length(min = 1, max = 64))]
    pub receiving_application: String,
    /// The registry that receives it.
    #[schemars(length(min = 1, max = 64))]
    pub receiving_facility: String,
    /// Whether it is meant in earnest.
    pub processing_id: RegistryProcessing,
    /// The version of HL7 v2 that the registry asks for, such as `2.5.1`.
    #[schemars(length(min = 1, max = 16))]
    pub version: String,
}

/// Whether a message is meant in earnest.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
pub enum RegistryProcessing {
    /// It is, and the doses go into the public record.
    #[serde(rename = "P")]
    Production,
    /// It is for practising.
    #[serde(rename = "T")]
    Training,
    /// It is for finding out why something does not work.
    #[serde(rename = "D")]
    Debugging,
}

/// A message for the registry.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryMessage {
    /// The message itself, in HL7 v2.
    pub message: String,
    /// Its number.
    pub control_id: String,
    /// The doses that are in it.
    pub immunisation_ids: Vec<Uuid>,
}

/// What the registry answered about some doses.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryAcknowledgement {
    /// The doses that were in the message.
    #[schemars(length(min = 1, max = 200))]
    pub immunisation_ids: Vec<Uuid>,
    /// The acknowledgement, exactly as it came.
    #[schemars(length(min = 1, max = 1_000_000))]
    pub acknowledgement: String,
    /// When the registry was told, which is when the message was sent. A dose that was changed since then stays on the list.
    pub reported_at: Instant,
}

impl Rules for RegistryAcknowledgement {}

/// What was recorded after the registry had answered.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryOutcome {
    /// Whether the registry took the doses.
    pub accepted: bool,
    /// The code it said that with. `AA` is the only one that means yes.
    pub acknowledgement_code: String,
    /// The doses that are recorded as reported now. When the registry refuses, there are none, and all
    /// of them stay on the list. So does one that was changed after the registry was told.
    pub reported: Vec<Uuid>,
    /// What else the registry said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// How many doses are listed when nobody says how many.
const USUAL: u32 = 200;

pub(crate) fn routes() -> Vec<Route> {
    let tag = "immunisations";
    let routes = [
        Route::new(
            Method::GET,
            path::PENDING_DOSES,
            needs(Permission::EncounterRead, pending),
            About {
                operation: "listPendingRegistrySubmissions",
                tag,
                summary: "Doses this practice has not yet reported to the registry.",
                description: "The work queue. A dose stays on it until an acknowledgement arrives, \
                    which is what makes a failed transmission visible rather than silent. Oldest \
                    first, because a submission that has been failing for a month should surface the \
                    month-old dose rather than the one given this morning.",
                answers: &[(200, "Doses awaiting submission.")],
            },
        ),
        Route::new(
            Method::POST,
            path::REGISTRY_MESSAGE,
            needs(Permission::EncounterRead, build),
            About {
                operation: "buildRegistryMessage",
                tag,
                summary: "Build the VXU for a set of doses. Records nothing.",
                description: "Returns the message as text; transport belongs to an interface engine. \
                    Deliberately stamps nothing: building a message is not reporting one, and this \
                    endpoint cannot tell a message that was sent from one that was generated and \
                    thrown away. A batch naming doses it cannot all find is refused rather than \
                    partly built, and a batch spanning several patients is refused because a VXU \
                    carries one PID - building one with the first patient’s demographics and \
                    everybody’s doses would report every dose against one person.",
                answers: &[(200, "The message and what went into it.")],
            },
        )
        .says(400, "The batch spans several patients.")
        .says(404, "Some named dose was not found."),
        Route::new(
            Method::POST,
            path::REGISTRY_ACKNOWLEDGEMENT,
            needs(Permission::EncounterWrite, acknowledge),
            About {
                operation: "acknowledgeRegistrySubmission",
                tag,
                summary: "Record that the registry accepted the doses.",
                description: "Sets `reportedToRegistryAt`, as only somebody does who writes that \
                    moment into a dose because it was reported in another way. The acknowledgement is \
                    parsed rather than taken on trust: `AA` is accepted, and `AE` or `AR` leaves \
                    every dose on the pending list where somebody will see it. Stamping on a \
                    rejection would produce exactly the silent gap this three-step shape exists to \
                    prevent - the practice believing it reported, the registry holding nothing, and \
                    nobody finding out until a school asks a parent for a record the state cannot \
                    produce.",
                answers: &[(200, "What the registry said, and what was recorded as a result.")],
            },
        )
        .says(400, "The acknowledgement could not be read; nothing was recorded.")
        .says(404, "No such patient; nothing was recorded."),
    ];
    let routes = routes.map(|route| {
        route
            .says(401, "No bearer token.")
            .says(403, "The role lacks the permission.")
    });
    routes.into()
}

async fn pending(
    caller: &mut Caller,
    Query(query): Query<PendingQuery>,
) -> Result<Json<PendingDoses>, Problem> {
    let filter = Filter::default()
        .is_set("reportedToRegistryAt", false)
        .within("administeredAt", query.from, query.to);
    let first = Paging {
        page_size: query.limit.unwrap_or(USUAL),
        ..Paging::default()
    };
    let doses = caller.list::<Immunization>(&filter, &[Order::Rising("administeredAt")], first);
    let items: Vec<_> = doses
        .await?
        .data
        .into_iter()
        .map(PendingDose::from)
        .collect();
    let total = items.len();
    Ok(Json(PendingDoses { items, total }))
}

async fn build(
    caller: &mut Caller,
    Body(asked): Body<NewRegistryMessage>,
) -> Result<Json<RegistryMessage>, Problem> {
    let named = &asked.immunisation_ids;
    let filter = Filter::default().is_one_of("id", named);
    let found: Vec<Immunization> = caller.all(&filter, &[]).await?;
    let dose = |id: &Uuid| found.iter().find(|dose| dose.id == *id);
    let doses: Vec<&Immunization> = named.iter().filter_map(dose).collect();
    if doses.len() != named.len() {
        // Whoever sends a message about four of five doses and records the answer for all five has
        // one marked as reported that never left.
        return Err(Problem::not_found(format!(
            "Only {} of {} doses were found. A registry message is built for exactly the doses it \
             names.",
            doses.len(),
            named.len(),
        )));
    }
    let mut patients: Vec<Uuid> = doses.iter().map(|dose| dose.patient_id).collect();
    patients.dedup();
    let &[patient] = patients.as_slice() else {
        // There is room for one patient in it. The doses of everybody else would be reported as theirs.
        return Err(Problem::malformed(
            "A VXU carries one patient. Build one message per patient rather than one for a mixed \
             batch.",
        ));
    };
    let patient: Patient = caller.read(patient).await?;
    let zone = common_zone(caller).await?;
    let givers = doses.iter().filter_map(|dose| dose.administered_by_id);
    let givers = Filter::default().is_one_of("id", givers);
    let givers: Vec<User> = caller.all(&givers, &[]).await?;
    let immunisations = doses
        .iter()
        .map(|dose| {
            let giver = givers
                .iter()
                .find(|user| dose.administered_by_id == Some(user.id));
            Ok(immunisation(dose, given(dose, zone.as_deref())?, giver))
        })
        .collect::<Result<_, Problem>>()?;

    caller.note(Event {
        action: "registry.message.built",
        target: Patient::NAME,
        id: patient.id.to_string(),
        chart: Some(patient.id),
        facility: None,
        metadata: json!({ "controlId": asked.control_id, "doses": doses.len() }),
    });
    let message = VxuMessage {
        header: header(asked.sender, asked.control_id.clone(), caller.now()),
        patient: vaccinated(patient),
        immunisations,
    };
    Ok(Json(RegistryMessage {
        message: message.encode(),
        control_id: asked.control_id,
        immunisation_ids: asked.immunisation_ids,
    }))
}

fn header(sender: RegistrySender, control_id: String, now: Instant) -> MessageHeader {
    MessageHeader {
        sending_application: sender.sending_application,
        sending_facility: sender.sending_facility,
        receiving_application: sender.receiving_application,
        receiving_facility: sender.receiving_facility,
        sent_at: Some((*now).into()),
        control_id,
        processing_id: match sender.processing_id {
            RegistryProcessing::Production => ProcessingId::Production,
            RegistryProcessing::Training => ProcessingId::Training,
            RegistryProcessing::Debugging => ProcessingId::Debugging,
        },
        version: sender.version,
    }
}

fn vaccinated(patient: Patient) -> Vaccinated {
    Vaccinated {
        mrn: patient.mrn,
        family_name: patient.family_name,
        given_name: patient.given_name,
        middle_name: patient.middle_name,
        birth_date: Some(*patient.birth_date),
        sex: Some(match patient.sex_at_birth {
            AdministrativeGender::Male => Sex::Male,
            AdministrativeGender::Female => Sex::Female,
            AdministrativeGender::Other => Sex::Other,
            AdministrativeGender::Unknown => Sex::Unknown,
        }),
        ..Vaccinated::default()
    }
}

/// The time zone that every open site of the practice is in, if they are all in the same one.
async fn common_zone(caller: &mut Caller) -> Result<Option<String>, Problem> {
    let open = Filter::default().is("active", true);
    let sites: Vec<Facility> = caller.all(&open, &[]).await?;
    let mut zones: Vec<_> = sites.into_iter().map(|site| site.timezone).collect();
    zones.sort_unstable();
    zones.dedup();
    Ok(zones.pop().filter(|_| zones.is_empty()))
}

/// When a dose was given, in a way that the registry understands.
///
/// It files a dose under the day that is written, and pays no heed to an offset. In UTC the afternoon in
/// California is the next day already, and the dose would be on record for a day on which nobody was
/// vaccinated. A dose has no site of its own, and need not belong to a visit that has one. So the day is
/// certain when all sites are in one time zone, and otherwise the moment is sent as it is.
///
/// Of a dose that somebody had elsewhere often only the day is known, and then that day is sent.
fn given(dose: &Immunization, zone: Option<&str>) -> Result<Timestamp, Problem> {
    let moment = dose.administered_at;
    match (moment.whole_day(), zone) {
        (Some(day), _) => Ok(Timestamp::Date(*day)),
        (None, Some(zone)) => day_in(zone, moment).map(|day| Timestamp::Date(*day)),
        (None, None) => Ok(Timestamp::Instant(*moment)),
    }
}

/// The reason of a dose that somebody did not want. The other reasons there are, such as one that was out of stock,
/// are not a refusal.
const OBJECTION: &str = "PATOBJ";

/// A code from the list that a registry reads, or as it is, without the name of a list, when that one has none for it.
fn listed(code: &str, known: Option<&str>, list: &str) -> CodedValue {
    CodedValue {
        code: known.unwrap_or(code).to_owned(),
        display: None,
        system: known.map(|_| list.to_owned()),
    }
}

/// How a dose was given. The record has the codes that FHIR uses as well, and a registry reads an older list.
fn route(code: &str) -> CodedValue {
    let known = match code {
        "IM" | "PO" => Some(code),
        "SQ" => Some("SC"),
        "IDINJ" => Some("ID"),
        "NASINHL" | "NASINHLC" => Some("NS"),
        _ => None,
    };
    listed(code, known, "HL70162")
}

/// Where in the body a dose was given. Arm, shoulder and thigh have the same codes in both lists.
fn site(code: &str) -> CodedValue {
    let is_known = matches!(code, "LA" | "RA" | "LD" | "RD" | "LT" | "RT");
    listed(code, is_known.then_some(code), "HL70163")
}

/// A dose as a registry is told of it. A code that somebody copied with a blank beside it goes out without that blank:
/// no registry has it in its list otherwise.
fn immunisation(dose: &Immunization, given: Timestamp, giver: Option<&User>) -> Immunisation {
    let code = |code: &Option<String>| {
        let code = code.as_deref().map(str::trim);
        code.filter(|code| !code.is_empty()).map(str::to_owned)
    };
    let reason = code(&dose.refusal_reason_code);
    let refused =
        dose.status == ImmunizationStatus::NotDone && reason.as_deref() == Some(OBJECTION);
    Immunisation {
        id: Some(dose.id.to_string()),
        vaccine: CodedValue {
            code: dose.cvx_code.trim().to_owned(),
            display: Some(dose.display.clone()),
            system: Some("CVX".to_owned()),
        },
        administered_at: Some(given),
        amount: dose.dose_quantity.map(|amount| amount.to_string()),
        units: code(&dose.dose_unit),
        lot_number: dose.lot_number.clone(),
        lot_expires: dose.expiration_date.map(|day| *day),
        manufacturer: code(&dose.mvx_code).map(|code| CodedValue {
            code,
            display: None,
            system: Some("MVX".to_owned()),
        }),
        route: code(&dose.route_code).as_deref().map(route),
        site: code(&dose.site_code).as_deref().map(site),
        // Somebody who refused was not vaccinated, and must not be on record there as if they were.
        completion: match dose.status {
            ImmunizationStatus::Completed => Completion::Complete,
            _ if refused => Completion::Refused,
            _ => Completion::NotAdministered,
        },
        // The table of reasons tells the decision of a parent from that of the patient. The record does not, so
        // this is the entry for any other reason, which asks for a few words.
        refusal: refused.then(|| CodedValue {
            code: "02".to_owned(),
            display: Some("Patient objection".to_owned()),
            system: Some("NIP002".to_owned()),
        }),
        withdrawn: dose.status == ImmunizationStatus::EnteredInError,
        // A registry knows people by their NPI. The number that they have here would mean nothing to it.
        administering_provider: giver
            .filter(|giver| giver.npi.is_some())
            .map(|giver| Provider {
                id: giver.npi.clone(),
                name: Some(giver.family_name.clone()),
            })
            .unwrap_or_default(),
    }
}

async fn acknowledge(
    caller: &mut Caller,
    Body(told): Body<RegistryAcknowledgement>,
) -> Result<Json<RegistryOutcome>, Problem> {
    let answer = Acknowledgement::decode(&told.acknowledgement).map_err(|error| {
        Problem::malformed(format!(
            "That acknowledgement could not be read, so nothing was recorded as reported. {error}"
        ))
    })?;
    let accepted = answer.code == AcknowledgementCode::Accepted;
    let code = answer.code.code();

    let (action, reported, metadata) = if accepted {
        let reported = mark_as_reported(caller, &told).await?;
        let (doses, reported_at) = (reported.len(), told.reported_at);
        let metadata = json!({ "code": code, "doses": doses, "reportedAt": reported_at });
        ("registry.reported", reported, metadata)
    } else {
        let doses = told.immunisation_ids.len();
        let why = answer.text.as_ref().map(|text| ("text", json!(text)));
        let metadata = [("code", json!(code)), ("doses", json!(doses))];
        let metadata = metadata.into_iter().chain(why).collect();
        ("registry.rejected", Vec::new(), metadata)
    };
    caller.note(Event {
        action,
        target: "RegistryMessage",
        // The number of a message that was built here is no longer than this. A registry can quote anything, and
        // the index of the trail has no room for a text of any length.
        id: answer.control_id.chars().take(64).collect(),
        chart: None,
        facility: None,
        metadata,
    });
    Ok(Json(RegistryOutcome {
        accepted,
        acknowledgement_code: code.to_owned(),
        reported,
        text: answer.text,
    }))
}

/// Takes the doses off the list, and says which ones, in the order in which they were named.
///
/// A dose that is not there is not among them. So the answer says what was recorded, and not what
/// somebody asked for. Neither is one that was changed after the registry was told: it has what the record said before, and
/// the next message says what is right.
async fn mark_as_reported(
    caller: &mut Caller,
    told: &RegistryAcknowledgement,
) -> Result<Vec<Uuid>, Problem> {
    let named = &told.immunisation_ids;
    let filter = Filter::default().is_one_of("id", named);
    let reported = json!({ "reportedToRegistryAt": told.reported_at });
    let mut marked = HashSet::new();
    for dose in caller.hold_all::<Immunization>(&filter).await? {
        // A change takes the mark away, so one that still has it is as the registry knows it.
        if dose.reported_to_registry_at.is_none() && dose.updated_at > told.reported_at {
            continue;
        }
        marked.insert(dose.id);
        caller.update(dose, &reported).await?;
    }
    Ok(named
        .iter()
        .copied()
        .filter(|id| marked.contains(id))
        .collect())
}
