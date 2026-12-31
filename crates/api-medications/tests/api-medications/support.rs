//! A chart with medicines in it, and a prescribing network that says what a test tells it to.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use openrunic_adapters::{
    Adapter, BoxFuture, CallRecord, CallbackRequest, Descriptor, Environment, Erx, Failure,
    Feature, Health, HealthState, Operation, Partner, Performs, Recorder, UnauthorizedReason,
    VerifiedCallback, erx::ErxConfig,
};
use openrunic_api_core::{
    Page,
    testing::{Answered, Demo, Person},
};
use openrunic_api_medications::{Network, routes};
use openrunic_database::{
    Filter,
    tables::{
        care::{CareTeam, CareTeamParticipant},
        clinical::{MedicationRequest, PrescriptionFill},
        practice::Facility,
        records::AuditEvent,
        registration::Patient,
        stock::StockPosting,
    },
};
use openrunic_schema::Instant;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use uuid::Uuid;

/// A value with some of its fields changed.
pub fn with(mut value: Value, changes: Value) -> Value {
    let (Value::Object(fields), Value::Object(changes)) = (&mut value, changes) else {
        panic!("only the fields of an object can be changed");
    };
    fields.extend(changes);
    value
}

pub fn at(text: &str) -> Instant {
    serde_json::from_value(json!(text)).unwrap()
}

/// Testina, who has been to the practice, takes one medicine and got one prescription. The clinician
/// looks after her, and the portal of the demo practice is hers.
pub async fn testina(demo: &Demo) -> Uuid {
    demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap()
}

/// Somebody who is new. Nobody has anything to do with them yet.
pub async fn stranger_to_all(demo: &Demo) -> Uuid {
    let patient = json!({
        "mrn": format!("T-{}", Uuid::now_v7().simple()),
        "givenName": "Exampla", "familyName": "Newcomer", "birthDate": "1990-02-03",
    });
    demo.insert::<Patient>(&patient).await.unwrap().id
}

/// Makes this person one of those who look after the patient.
pub async fn takes_care(demo: &Demo, person: &Person<'_>, patient: Uuid) {
    let team = json!({ "patientId": patient, "status": "ACTIVE" });
    let team: CareTeam = demo.insert(&team).await.unwrap();
    let member = json!({
        "careTeamId": team.id, "patientId": patient, "memberType": "USER", "memberUserId": person.user,
        "roleCode": "207Q00000X", "roleSystem": "http://nucc.org/provider-taxonomy",
    });
    demo.insert::<CareTeamParticipant>(&member).await.unwrap();
}

/// Somebody new whom this person looks after.
pub async fn patient_of(demo: &Demo, person: &Person<'_>) -> Uuid {
    let patient = stranger_to_all(demo).await;
    takes_care(demo, person, patient).await;
    patient
}

/// A prescription that can be sent, with some of its columns changed. Its three times are all different,
/// so that none can stand in for another.
pub async fn prescribed(demo: &Demo, patient: Uuid, changes: Value) -> MedicationRequest {
    let row = json!({
        "patientId": patient,
        "prescriberId": demo.signed_in_as("clinician").user,
        "rxnormCode": "308189",
        "ndcCode": "0093-4155-73",
        "display": "Amoxicillin 500 mg oral capsule",
        "sig": { "dose": 1, "unit": "capsule", "timesPerDay": 3 },
        "sigText": "Take 1 capsule by mouth three times daily for 7 days",
        "quantity": 21,
        "quantityUnit": "capsule",
        "refills": 0,
        "daysSupply": 7,
        "dispenseAsWritten": true,
        "pharmacyName": "Testville Pharmacy",
        "pharmacyNcpdpId": "1234567",
        "status": "SIGNED",
        "writtenAt": "2026-03-02T08:00:00.000Z",
        "createdAt": "2026-03-02T08:00:01.000Z",
        "updatedAt": "2026-03-04T16:30:00.000Z",
    });
    demo.insert(&with(row, changes)).await.unwrap()
}

/// The medicine leaves the shelf.
pub async fn handed_out(
    demo: &Demo,
    prescription: &MedicationRequest,
    day: &str,
) -> PrescriptionFill {
    let posting = json!({
        "kind": "DISPENSE",
        "facilityId": demo.id_of::<Facility>("code", "SPR").await.unwrap(),
        "patientId": prescription.patient_id,
        "prescriptionId": prescription.id,
        "occurredOn": day,
        "postedById": prescription.prescriber_id,
    });
    let posting: StockPosting = demo.insert(&posting).await.unwrap();
    let fill = json!({
        "patientId": prescription.patient_id,
        "prescriptionId": prescription.id,
        "stockPostingId": posting.id,
        "filledOn": day,
    });
    demo.insert(&fill).await.unwrap()
}

/// The prescription as the database has it now.
pub async fn as_kept(demo: &Demo, prescription: Uuid) -> MedicationRequest {
    let filter = Filter::default().is("id", prescription);
    demo.rows(&filter).await.unwrap().pop().unwrap()
}

/// What the trail has under this name, from the first to the last.
pub async fn entries(demo: &Demo, action: &str) -> Vec<AuditEvent> {
    let trail = demo.trail().await.unwrap();
    trail
        .into_iter()
        .filter(|entry| entry.action == action)
        .collect()
}

/// The rows of a list, by one of their fields.
pub async fn listed<T: DeserializeOwned + Serialize>(
    person: &Person<'_>,
    address: &str,
) -> Page<T> {
    let answer = person.get(address).await;
    assert_eq!(answer.status, 200, "{address}: {answer}");
    answer.json().unwrap()
}

/// What stands in the way, in the words of the answer.
pub fn detail(answer: &Answered) -> String {
    let problem = answer.problem().unwrap_or_else(|_| panic!("{answer}"));
    assert_eq!(problem.status, answer.status);
    problem.detail
}

/// What the network says next, as soon as it says something.
type Says = BoxFuture<'static, Result<Value, Failure>>;

/// A prescribing network that says what it was told to, one thing after the other, and keeps what it was
/// asked.
pub struct Told {
    about: Descriptor,
    says: Mutex<VecDeque<Says>>,
    asked: Mutex<Vec<(&'static str, Value)>>,
}

impl Told {
    pub fn new(features: &[Feature]) -> Arc<Self> {
        Arc::new(Self {
            about: Descriptor {
                vendor_id: "network-of-a-test".to_owned(),
                display_name: "The network of a test".to_owned(),
                features: features.to_vec(),
            },
            says: Mutex::default(),
            asked: Mutex::default(),
        })
    }

    /// It answers this.
    pub fn says(&self, answer: Value) {
        self.does(async { Ok(answer) });
    }

    /// It answers whatever comes of this.
    pub fn does(&self, answer: impl Future<Output = Result<Value, Failure>> + Send + 'static) {
        self.says.lock().unwrap().push_back(Box::pin(answer));
    }

    /// Everything it was asked, with what was sent.
    pub fn asked(&self) -> Vec<(&'static str, Value)> {
        self.asked.lock().unwrap().clone()
    }

    /// Only the names of that.
    pub fn questions(&self) -> Vec<&'static str> {
        self.asked().into_iter().map(|(name, _)| name).collect()
    }
}

impl Adapter for Told {
    fn descriptor(&self) -> &Descriptor {
        &self.about
    }

    fn health(&self) -> BoxFuture<'_, Health> {
        Box::pin(async {
            Health {
                state: HealthState::Healthy,
                checked_at: Instant::now(),
                detail: None,
            }
        })
    }

    fn verify_callback(&self, _: &CallbackRequest) -> Result<VerifiedCallback, Failure> {
        let reason = UnauthorizedReason::BadSignature;
        Err(Failure::Unauthorized { reason })
    }
}

impl<O: Operation> Performs<O> for Told {
    fn perform(&self, operation: O) -> BoxFuture<'_, Result<O::Answer, Failure>> {
        let sent = serde_json::to_value(&operation).unwrap();
        self.asked.lock().unwrap().push((O::NAME, sent));
        let says = self.says.lock().unwrap().pop_front();
        let says =
            says.unwrap_or_else(|| panic!("nobody told the network what to say to {}", O::NAME));
        Box::pin(async { O::read(says.await?) })
    }
}

struct Unrecorded;

impl Recorder for Unrecorded {
    fn record(&self, _: &CallRecord) {}
}

/// How an installation has set up its network.
pub fn config(enrolled: bool) -> ErxConfig {
    ErxConfig {
        vendor_id: "network-of-a-test".to_owned(),
        environment: Environment::Sandbox,
        credential_ref: "secret://of-a-test".to_owned(),
        callback_secret_ref: None,
        timeout_ms: 600_000,
        base_url: None,
        network_account_id: "practice-of-a-test".to_owned(),
        epcs: enrolled,
    }
}

/// The routes with this network. The practice may be enrolled to send controlled substances or not.
pub async fn connected(network: Arc<dyn Erx>, enrolled: bool) -> Demo {
    let partner = Partner::new(network, config(enrolled), Arc::new(Unrecorded));
    let network = Arc::new(Network::from(partner));
    Demo::with(routes(), |server| server.with(network))
        .await
        .unwrap()
}
