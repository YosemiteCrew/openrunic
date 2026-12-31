//! The practice the tests work in, what is known there about two patients, and who asks for it.

use openrunic_api_core::{
    Method, Principal, ProblemDocument,
    axum::{body::Body, extract::Request},
    testing::{Answered, Demo, Person},
};
use openrunic_api_orders::routes;
use openrunic_database::{
    Filter, Practice,
    tables::{
        Table,
        clinical::{Encounter, Immunization},
        inbox::Task,
        orders::{DiagnosticReport, ImagingStudy, ResultObservation, ServiceRequest, Specimen},
        practice::Facility,
        registration::Patient,
    },
};
use openrunic_hl7v2::{Acknowledgement, AcknowledgementCode, MessageHeader, ProcessingId};
use openrunic_schema::Instant;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use uuid::Uuid;

/// Nothing and nobody has this identifier.
pub const NOBODY: Uuid = Uuid::from_u128(0x0198_7000_0000_7000_8000_0000_0000_0009);

/// A patient, and what a new record about them starts from.
#[derive(Clone, Copy)]
pub struct Chart {
    /// Who it is.
    pub patient: Uuid,
    /// Their visit.
    pub visit: Uuid,
    /// Whom they saw.
    pub doctor: Uuid,
}

impl Chart {
    /// The chart with this number in the demo practice, or in a copy of it.
    pub async fn numbered(practice: &Practice, mrn: &str) -> Self {
        let number = Filter::default().is("mrn", mrn);
        let patient: Patient = practice.find(&number).await.unwrap().unwrap();
        let theirs = Filter::default().is("patientId", patient.id);
        let visit: Encounter = practice.find(&theirs).await.unwrap().unwrap();
        Self {
            patient: patient.id,
            visit: visit.id,
            doctor: visit.provider_id,
        }
    }

    /// The least there is to say about an order.
    pub fn new_order(&self) -> Value {
        json!({
            "patientId": self.patient,
            "orderedById": self.doctor,
            "code": "58410-2",
            "codeSystem": "http://loinc.org",
            "display": "CBC panel",
        })
    }

    /// The least there is to say about a specimen.
    pub fn new_specimen(&self) -> Value {
        json!({ "patientId": self.patient, "typeCode": "119297000", "typeDisplay": "Blood specimen" })
    }

    /// The least there is to say about a result report.
    pub fn new_report(&self) -> Value {
        json!({ "patientId": self.patient, "code": "58410-2", "display": "CBC panel" })
    }

    /// The least there is to say about an imaging study with this identifier.
    pub fn new_study(&self, uid: &str) -> Value {
        json!({
            "patientId": self.patient,
            "studyInstanceUid": uid,
            "modalities": ["CT"],
            "startedAt": "2026-08-10T09:00:00.000Z",
        })
    }

    /// A dose nobody has told the registry about. It was recorded an hour before the registry is told of anything here.
    pub fn new_dose(&self) -> Value {
        let recorded: Instant = "2026-08-15T09:00:00.000Z".parse().unwrap();
        json!({
            "patientId": self.patient,
            "cvxCode": "150",
            "display": "Influenza, injectable",
            "administeredAt": "2025-10-12T09:00:00.000Z",
            "updatedAt": recorded,
        })
    }

    /// A task for the doctor to look at this report.
    pub fn new_task(&self, report: Uuid) -> Value {
        json!({
            "type": "RESULT",
            "patientId": self.patient,
            "subjectType": "DiagnosticReport",
            "subjectId": report,
            "title": "Review CBC panel",
            "assigneeType": "USER",
            "assigneeUserId": self.doctor,
        })
    }
}

/// The demo practice, and two of its patients. They have both been to the main site and to no other,
/// and both saw the same doctor there.
pub struct Clinic {
    /// The practice.
    pub demo: Demo,
    /// Testina.
    pub testina: Chart,
    /// Somebody else.
    pub dummonde: Chart,
}

impl Clinic {
    /// A new one for a test.
    pub async fn open() -> Self {
        let demo = Demo::new(routes()).await.unwrap();
        let practice = demo.open().await.unwrap();
        Self {
            testina: Chart::numbered(&practice, "OR-100482").await,
            dummonde: Chart::numbered(&practice, "OR-100488").await,
            demo,
        }
    }

    /// The doctor.
    pub fn doctor(&self) -> Person<'_> {
        self.demo.signed_in_as("clinician")
    }

    /// Somebody who may do what the doctor may, works at this site only, and has seen nobody yet.
    pub async fn colleague_at(&self, site: &str) -> Person<'_> {
        self.demo.signed_in(Principal {
            roles: vec!["clinician".to_owned()],
            facilities: vec![self.demo.id_of::<Facility>("code", site).await.unwrap()],
            ..self.demo.principal("front-desk")
        })
    }

    /// Somebody who may do what the doctor may, but only in this chart.
    pub fn confined_to(&self, chart: Chart) -> Person<'_> {
        self.demo.signed_in(Principal {
            own_chart: Some(chart.patient),
            ..self.demo.principal("clinician")
        })
    }

    /// Adds a row behind the back of the API: the least there is to say, and this besides.
    pub async fn add<T: Table>(&self, least: Value, more: Value) -> T {
        self.demo.insert(&with(least, more)).await.unwrap()
    }

    /// The row as it is now.
    pub async fn row<T: Table>(&self, id: Uuid) -> T {
        self.rows("id", id).await.remove(0)
    }

    /// The rows with this in this column.
    pub async fn rows<T: Table>(&self, column: &'static str, id: Uuid) -> Vec<T> {
        let filter = Filter::default().is(column, id);
        self.demo.rows(&filter).await.unwrap()
    }

    /// Changes a row behind the back of the API.
    pub async fn change<T: Table>(&self, id: Uuid, change: Value) {
        let practice = self.demo.open().await.unwrap();
        let this = Filter::default().is("id", id);
        assert_eq!(practice.update::<T>(&this, &change).await.unwrap().len(), 1);
        practice.commit().await.unwrap();
    }

    /// Everything in this practice that a route of this group can change.
    pub async fn records(&self) -> [Value; 7] {
        records(&self.demo.open().await.unwrap()).await
    }
}

/// The same for any practice.
pub async fn records(practice: &Practice) -> [Value; 7] {
    async fn all<T: Table + Serialize>(practice: &Practice) -> Value {
        let rows: Vec<T> = practice
            .list(&Filter::default(), &[], 0..u32::MAX)
            .await
            .unwrap();
        json!(rows)
    }
    [
        all::<ServiceRequest>(practice).await,
        all::<Specimen>(practice).await,
        all::<DiagnosticReport>(practice).await,
        all::<ResultObservation>(practice).await,
        all::<ImagingStudy>(practice).await,
        all::<Immunization>(practice).await,
        all::<Task>(practice).await,
    ]
}

/// What asks for the message about these doses.
pub fn message_about(doses: &[Uuid]) -> Value {
    let sender = json!({
        "sendingApplication": "OPENRUNIC",
        "sendingFacility": "SPRINGFIELD",
        "receivingApplication": "IIS",
        "receivingFacility": "TESTVILLE",
        "processingId": "T",
        "version": "2.5.1",
    });
    json!({ "immunisationIds": doses, "sender": sender, "controlId": "MSG-000114" })
}

/// What passes on the answer of the registry about these doses.
pub fn answer_about(doses: &[Uuid], code: AcknowledgementCode, text: Option<&str>) -> Value {
    let acknowledgement = Acknowledgement {
        header: MessageHeader {
            sending_application: "IIS".to_owned(),
            sending_facility: "TESTVILLE".to_owned(),
            receiving_application: "OPENRUNIC".to_owned(),
            receiving_facility: "SPRINGFIELD".to_owned(),
            sent_at: None,
            control_id: "ACK-1".to_owned(),
            processing_id: ProcessingId::Training,
            version: "2.5.1".to_owned(),
        },
        event: "V04".to_owned(),
        code,
        control_id: "MSG-000114".to_owned(),
        text: text.map(str::to_owned),
    };
    json!({
        "immunisationIds": doses,
        "acknowledgement": acknowledgement.encode(),
        "reportedAt": "2026-08-15T10:00:00.000Z",
    })
}

/// The same object, with these fields in place of its own.
pub fn with(mut object: Value, fields: Value) -> Value {
    let fields = fields.as_object().unwrap().clone();
    object.as_object_mut().unwrap().extend(fields);
    object
}

/// What was answered, once it is certain that it has this status.
#[track_caller]
pub fn told<T: DeserializeOwned + Serialize>(answer: &Answered, status: u16) -> T {
    assert_eq!(answer.status, status, "{answer}");
    answer.json().unwrap()
}

/// Why it was refused, once it is certain that it was, and with this status.
#[track_caller]
pub fn refused(answer: &Answered, status: u16) -> ProblemDocument {
    told(answer, status)
}

/// What is wrong with which field, once it is certain that something is.
#[track_caller]
pub fn wrong(answer: &Answered) -> Vec<String> {
    let issues = refused(answer, 422).errors.into_iter();
    issues
        .map(|issue| format!("{}: {}", issue.path, issue.message))
        .collect()
}

/// Makes sure that the answer has these fields, with these values.
#[track_caller]
pub fn says(answer: &Answered, status: u16, expected: &Value) {
    let said: Value = told(answer, status);
    for (name, value) in expected.as_object().unwrap() {
        assert_eq!(&said[name], value, "{name} in {answer}");
    }
}

/// Takes a step without saying anything about it, not even `{}`.
pub async fn just(person: &Person<'_>, address: &str) -> Answered {
    let request = Request::builder().method(Method::POST).uri(address);
    person.send(request.body(Body::empty()).unwrap()).await
}

/// Corrects something, and makes sure that everything that was not mentioned is as it was.
pub async fn changes_only(person: &Person<'_>, address: &str, change: &Value) {
    let before: Value = told(&person.get(address).await, 200);
    let after: Value = told(&person.patch(address, change).await, 200);
    assert_ne!(after["updatedAt"], before["updatedAt"]);
    let now = json!({ "updatedAt": after["updatedAt"] });
    assert_eq!(after, with(with(before, change.clone()), now));
    assert_eq!(told::<Value>(&person.get(address).await, 200), after);
}

/// Asks a list all of these questions, and makes sure which of these rows it shows, and in which order.
pub async fn finds(person: &Person<'_>, list: &str, rows: &[Uuid], questions: &[(&str, &[Uuid])]) {
    for (query, expected) in questions {
        let answer = person.get(&format!("{list}?pageSize=100&{query}")).await;
        let page: Value = told(&answer, 200);
        let found = page["data"].as_array().unwrap().iter();
        let found = found.map(|row| row["id"].as_str().unwrap().parse().unwrap());
        let found: Vec<Uuid> = found.filter(|id| rows.contains(id)).collect();
        assert_eq!(found, *expected, "{list}?{query}");
    }
}
