//! A kind of resource that only these tests have, for what can be so and is not for every other one: rows that
//! are no resource, rows that cannot be written as one, and something that is read for a whole page.

use std::collections::HashMap;

use openrunic_api_core::{
    Caller, Json, Method, Paging, Permission, Problem, Purpose, Route, Shared,
    limits::{Kept, Limits},
    needs,
};
use openrunic_api_fhir::{
    Installation,
    parameter::Parameter,
    resource::{Parts, Records, Resource, Served},
};
use openrunic_database::{
    Filter, Order,
    tables::{Table, clinical::AllergyIntolerance, registration::Patient},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{complaints, get, ids, newcomer, sites, somebody_with_every_role, with};

/// An allergy to food, by the number of the patient who has it.
#[derive(Deserialize, Serialize)]
struct Allergy(AllergyIntolerance);

impl Table for Allergy {
    const NAME: &'static str = AllergyIntolerance::NAME;
}

impl Kept for Allergy {
    const LIMITS: Limits<Self> = Limits::of_a_patient("allergy", "allergy");
}

impl Resource for Allergy {
    const KIND: &'static str = "AllergyIntolerance";
    const PROFILE: Option<&'static str> = None;
    const NEEDS: Permission = Permission::EncounterRead;
    const PARAMETERS: &'static [Parameter] = &[Parameter::patient()];
    const ORDER: &'static [Order] = &[Order::Rising("substanceDisplay")];
    type Parts = Numbers;

    fn only() -> Filter {
        Filter::default().is("category", "FOOD")
    }

    fn write(&self, Numbers(numbers): &Numbers) -> Result<Value, String> {
        let Self(row) = self;
        if row.substance_code.is_none() {
            return Err(format!("AllergyIntolerance/{} has no code.", row.id));
        }
        let number = numbers.get(&row.patient_id);
        Ok(json!({ "resourceType": Self::KIND, "id": row.id, "identifier": number }))
    }
}

/// The numbers of the patients on a page.
struct Numbers(HashMap<Uuid, String>);

impl Parts<Allergy> for Numbers {
    async fn of(rows: &[Allergy], records: &mut Records<'_>) -> Result<Self, Problem> {
        let patients = rows.iter().map(|Allergy(row)| row.patient_id);
        let patients = Filter::default().is_one_of("id", patients);
        let patients = records.all::<Patient>(&patients, &[]).await?.into_iter();
        Ok(Self(
            patients.map(|patient| (patient.id, patient.mrn)).collect(),
        ))
    }
}

fn allergies() -> Served {
    Served::of::<Allergy>()
}

fn row(patient: Uuid, name: &str, changes: Value) -> Value {
    let mut row = json!({
        "patientId": patient,
        "type": "ALLERGY",
        "category": "FOOD",
        "criticality": "LOW",
        "clinicalStatus": "ACTIVE",
        "substanceCode": "DEMO-1",
        "substanceDisplay": name,
        "recordedAt": "2026-08-10T10:00:00.000Z",
    });
    let columns = row.as_object_mut().unwrap();
    columns.extend(changes.as_object().unwrap().clone());
    row
}

/// A page that is one short and does not say so would look like one on which there was one less to find.
#[tokio::test]
async fn a_row_that_cannot_be_a_resource_is_named_in_its_place() {
    let demo = with(allergies().routes()).await;
    let person = demo.signed_in_as("clinician");
    let patient: Patient = demo.rows(&Filter::default()).await.unwrap().remove(0);
    let insert = async |name: &str, changes: Value| {
        let row = demo
            .insert::<Allergy>(&row(patient.id, name, changes))
            .await;
        row.unwrap().0.id
    };
    let first = insert("A", json!({})).await;
    let without = insert("B", json!({ "substanceCode": null })).await;
    let last = insert("C", json!({})).await;

    let list = format!("/fhir/AllergyIntolerance?patient={}", patient.id);
    let page = get(&person, &list).await;
    assert_eq!(page["total"], 3);
    assert_eq!(ids(&page), [first.to_string(), last.to_string()]);
    let entries = page["entry"].as_array().unwrap();
    assert_eq!(entries[0]["resource"]["identifier"], patient.mrn);
    let reason = format!("AllergyIntolerance/{without} has no code.");
    let [_, _, outcome] = entries.as_slice() else {
        panic!("{entries:#?}")
    };
    assert_eq!(outcome["search"]["mode"], "outcome");
    let expected = json!({
        "resourceType": "OperationOutcome",
        "issue": [{ "severity": "warning", "code": "incomplete", "diagnostics": reason }],
    });
    assert_eq!(outcome["resource"], expected);

    // Nothing is said on a page that nothing is missing from.
    let whole = get(&person, &format!("{list}&_count=1")).await;
    assert_eq!(whole["entry"].as_array().unwrap().len(), 1);
    // Turning the pages is the same as if there were nothing wrong with it.
    let second = get(&person, &format!("{list}&_count=1&_offset=1")).await;
    assert_eq!((&second["total"], ids(&second).len()), (&json!(3), 0));
    assert_eq!(second["link"].as_array().unwrap().len(), 3);

    let address = |id: Uuid| format!("/fhir/AllergyIntolerance/{id}");
    assert_eq!(get(&person, &address(first)).await["id"], first.to_string());
    let answer = person.get(&address(without)).await;
    assert_eq!(answer.status, 501);
    assert_eq!(complaints(&answer), [format!("not-supported: {reason}")]);
}

/// What no search shows is not there for somebody who knows its identifier either.
#[tokio::test]
async fn a_row_that_is_no_resource_is_neither_found_nor_read() {
    let demo = with(allergies().routes()).await;
    let person = demo.signed_in_as("clinician");
    let patient: Patient = demo.rows(&Filter::default()).await.unwrap().remove(0);
    let other = row(patient.id, "Dust", json!({ "category": "ENVIRONMENT" }));
    let Allergy(other) = demo.insert(&other).await.unwrap();
    let list = format!("/fhir/AllergyIntolerance?patient={}", patient.id);
    assert_eq!(get(&person, &list).await["total"], 0);
    let one = format!("/fhir/AllergyIntolerance/{}", other.id);
    let answer = person.get(&one).await;
    assert_eq!(answer.status, 404);
    assert_eq!(
        complaints(&answer),
        ["not-found: No such AllergyIntolerance."]
    );
}

async fn all_of_them(
    caller: &mut Caller,
    Shared(installation): Shared<Installation>,
) -> Result<Json<Value>, Problem> {
    let mut records = Records::new(caller, Some(Purpose::Export), &installation);
    let paging = Paging {
        page: 1,
        page_size: 500,
    };
    let allergies = allergies();
    let found = allergies.find(&mut records, Filter::default(), paging);
    let found = found.await?;
    let withheld = found.withheld.into_iter().map(|issue| issue.diagnostics);
    Ok(Json(json!({
        "total": found.total,
        "numbers": found.resources.iter().map(|one| &one["identifier"]).collect::<Vec<_>>(),
        "withheld": withheld.collect::<Vec<_>>(),
    })))
}

/// What an export reads besides the rows has to reach as far as the rows, or it would be refused for the first
/// patient whom whoever asks does not look after.
#[tokio::test]
async fn whoever_goes_through_everything_reaches_every_chart() {
    let mut routes = allergies().routes();
    let serves = needs(Permission::PatientRead, all_of_them);
    routes.push(Route::unlisted(Method::GET, "/fhir/everything", serves));
    let demo = with(routes).await;
    let [site, _] = sites(&demo).await;
    let before = demo.rows::<Allergy>(&Allergy::only()).await.unwrap().len();
    let nobodys = newcomer(&demo, site).await;
    for (name, changes) in [("A", json!({})), ("B", json!({ "substanceCode": null }))] {
        let row = row(nobodys.id, name, changes);
        demo.insert::<Allergy>(&row).await.unwrap();
    }
    let person = demo.signed_in(somebody_with_every_role(&demo));
    let all: Value = person.get("/fhir/everything").await.json().unwrap();
    assert_eq!(all["total"], before + 2);
    let numbers = all["numbers"].as_array().unwrap();
    assert!(numbers.contains(&json!(nobodys.mrn)), "{numbers:?}");
    assert_eq!(numbers.len(), before + 1);
    assert_eq!(all["withheld"].as_array().unwrap().len(), 1);
}
