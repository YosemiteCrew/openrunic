//! The practice the tests work in, and what they start from.

use openrunic_api_claims::routes;
use openrunic_api_core::{
    Method, Principal, ProblemDocument, Route,
    axum::{body::Body, extract::Request},
    testing::{Answered, Demo, Person},
};
use openrunic_database::{
    Filter,
    tables::{
        Table,
        financial::{ChargeItem, Claim, ClaimStatus, Remittance, RemittanceLine, RemittanceStatus},
        practice::Facility,
        registration::{Coverage, Patient, Payer},
    },
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use uuid::Uuid;

/// The demo practice, and what is in it about Testina and the visit that is billed.
pub struct Office {
    /// The practice.
    pub demo: Demo,
    /// Testina.
    pub patient: Uuid,
    /// Her visit.
    pub visit: Uuid,
    /// Whom she saw.
    pub provider: Uuid,
    /// Where that was.
    pub site: Uuid,
    /// The other site. She has never been there.
    pub annex: Uuid,
    /// Who insures her.
    pub payer: Uuid,
    /// Somebody else who insures people.
    pub other_payer: Uuid,
    /// Her policy.
    pub coverage: Uuid,
    /// The charge for her visit.
    pub charge: Uuid,
}

impl Office {
    /// A new one for a test.
    pub async fn open() -> Self {
        Self::which_answers(routes()).await
    }

    /// One where patients pay as well. What changes on a fee sheet can change what a statement says.
    pub async fn open_with_payments() -> Self {
        let mut both = routes();
        both.extend(openrunic_api_payments::routes());
        Self::which_answers(both).await
    }

    async fn which_answers(routes: Vec<Route>) -> Self {
        let demo = Demo::new(routes).await.unwrap();
        let patient = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
        let of_hers = Filter::default().is("patientId", patient);
        let charge = demo.rows::<ChargeItem>(&of_hers).await.unwrap().remove(0);
        let coverage = demo.rows::<Coverage>(&of_hers).await.unwrap().remove(0);
        Self {
            patient,
            visit: charge.encounter_id,
            provider: charge.rendering_provider_id,
            site: demo.id_of::<Facility>("code", "SPR").await.unwrap(),
            annex: demo.id_of::<Facility>("code", "RIV").await.unwrap(),
            payer: demo.id_of::<Payer>("x12PayerId", "PMH01").await.unwrap(),
            other_payer: demo.id_of::<Payer>("x12PayerId", "ESM99").await.unwrap(),
            coverage: coverage.id,
            charge: charge.id,
            demo,
        }
    }

    /// Somebody who bills, for both sites.
    pub fn biller(&self) -> Person<'_> {
        self.demo.signed_in_as("biller")
    }

    /// Somebody who bills for the other site only. Nothing connects them with Testina.
    pub fn stranger_to_her(&self) -> Person<'_> {
        self.demo.signed_in(Principal {
            facilities: vec![self.annex],
            ..self.demo.principal("biller")
        })
    }

    /// The least there is to say about a policy.
    pub fn new_coverage(&self) -> Value {
        json!({ "patientId": self.patient, "payerId": self.payer, "memberId": "MEM-1" })
    }

    /// The least there is to say about a charge of 125.00.
    pub fn new_charge(&self) -> Value {
        json!({
            "facilityId": self.site,
            "encounterId": self.visit,
            "patientId": self.patient,
            "code": "DEMO-VISIT-3",
            "display": "Demo office visit",
            "unitPriceCents": 12_500,
            "totalPriceCents": 12_500,
            "renderingProviderId": self.provider,
            "serviceDate": "2026-08-01",
        })
    }

    /// The least there is to say about a claim for 125.00 and 32.00.
    pub fn new_claim(&self) -> Value {
        json!({
            "patientId": self.patient,
            "encounterId": self.visit,
            "coverageId": self.coverage,
            "payerId": self.payer,
            "diagnosisCodes": ["J06.9"],
            "lines": [self.new_line(1, 12_500), self.new_line(2, 3_200)],
        })
    }

    /// One service a claim asks this much for.
    pub fn new_line(&self, sequence: i32, cents: i32) -> Value {
        json!({
            "chargeItemId": self.charge,
            "sequence": sequence,
            "code": "DEMO-VISIT-3",
            "chargedCents": cents,
            "serviceDateFrom": "2026-08-01",
        })
    }

    /// A claim for 157.00 in this state, without lines.
    pub async fn claim_in(&self, status: ClaimStatus) -> Claim {
        let mut claim = with(
            self.new_claim(),
            json!({ "status": status, "totalChargedCents": 15_700 }),
        );
        claim.as_object_mut().unwrap().remove("lines");
        self.demo.insert(&claim).await.unwrap()
    }

    /// A remittance over 100.00 in this state, with these lines.
    pub async fn remittance_in(&self, status: RemittanceStatus, lines: Vec<Value>) -> Remittance {
        let remittance = json!({
            "payerId": self.payer,
            "status": status,
            "checkOrEftNumber": "EFT-90210",
            "totalPaidCents": 10_000,
            "receivedAt": "2026-08-11T09:00:00.000Z",
        });
        let remittance: Remittance = self.demo.insert(&remittance).await.unwrap();
        for line in lines {
            let line = with(line, json!({ "remittanceId": remittance.id }));
            self.demo.insert::<RemittanceLine>(&line).await.unwrap();
        }
        remittance
    }

    /// The row as it is now.
    pub async fn row<T: Table>(&self, id: Uuid) -> T {
        self.rows("id", id).await.remove(0)
    }

    /// Changes a claim behind the back of the API.
    pub async fn becomes(&self, claim: Uuid, change: Value) {
        let practice = self.demo.open().await.unwrap();
        let claim = Filter::default().is("id", claim);
        practice.update::<Claim>(&claim, &change).await.unwrap();
        practice.commit().await.unwrap();
    }

    /// The rows with this in this column, in the order they were made.
    pub async fn rows<T: Table>(&self, column: &'static str, id: Uuid) -> Vec<T> {
        let filter = Filter::default().is(column, id);
        self.demo.rows(&filter).await.unwrap()
    }

    /// Every row of a table.
    pub async fn every<T: Table>(&self) -> Vec<T> {
        self.demo.rows(&Filter::default()).await.unwrap()
    }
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

/// Which ones are on a list, in its order.
#[track_caller]
pub fn listed(answer: &Answered) -> Vec<Uuid> {
    let page: Value = told(answer, 200);
    let rows = page["data"].as_array().unwrap().iter();
    rows.map(|row| row["id"].as_str().unwrap().parse().unwrap())
        .collect()
}

/// Takes a step without saying anything about it, not even `{}`.
pub async fn just(person: &Person<'_>, address: &str) -> Answered {
    let request = Request::builder().method(Method::POST).uri(address);
    person.send(request.body(Body::empty()).unwrap()).await
}

/// Changes something, and makes sure that everything else about it is as it was.
pub async fn changes_only(person: &Person<'_>, address: &str, change: Value) {
    let before: Value = told(&person.get(address).await, 200);
    let after: Value = told(&person.patch(address, &change).await, 200);
    assert_ne!(after["updatedAt"], before["updatedAt"]);
    let now = json!({ "updatedAt": after["updatedAt"] });
    assert_eq!(after, with(with(before, change), now));
}
