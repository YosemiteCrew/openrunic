//! The diary, as another program sees it.

use openrunic_database::{
    Filter,
    tables::{registration::Patient, scheduling::Appointment},
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{copy, demo, get, ids, is_for_its_site, sites};

#[tokio::test]
async fn an_appointment_is_found_by_whom_it_is_for_when_with_whom_and_where() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let colleague = demo.signed_in_as("biller").user;
    let [first, second] = sites(&demo).await;
    let patients: Vec<Patient> = demo.rows(&Filter::default()).await.unwrap();
    let [one, other] = [patients[0].id, patients[1].id];
    let book = async |patient: Uuid, provider: Uuid, site: Uuid, start: &str| {
        let row = json!({
            "facilityId": site,
            "patientId": patient,
            "providerId": provider,
            "typeCode": "DEMO",
            "typeDisplay": "Demonstration",
            "status": "BOOKED",
            "start": start,
            "end": "2099-03-04T09:00:00.000Z",
            "durationMinutes": 20,
            "createdVia": "STAFF",
        });
        let row: Appointment = demo.insert(&row).await.unwrap();
        row.id.to_string()
    };
    let late = book(one, clinician.user, first, "2099-03-01T15:00:00.000Z").await;
    let early = book(one, colleague, second, "2099-03-01T09:00:00.000Z").await;
    let next = book(other, clinician.user, second, "2099-03-02T09:00:00.000Z").await;

    let found =
        async |query: &str| ids(&get(&clinician, &format!("/fhir/Appointment?{query}")).await);
    let all = [early, late.clone(), next];
    let day = "date=2099-03-01";
    let from = "date=ge2099-03-01";
    assert_eq!(found(from).await, all);
    let user = clinician.user;
    for (query, expected) in [
        (day.to_owned(), &all[..2]),
        (format!("{from}&patient={one}"), &all[..2]),
        (format!("{from}&patient=Patient/{other}"), &all[2..]),
        (
            format!("{from}&practitioner=Practitioner/{user}"),
            &all[1..],
        ),
        (format!("{from}&practitioner={colleague}"), &all[..1]),
        (format!("{from}&location=Location/{first}"), &all[1..2]),
        (format!("{day}&location={second}"), &all[..1]),
        (format!("_id={late}"), &all[1..2]),
        (format!("_id={late}&location={second}"), &[]),
    ] {
        assert_eq!(found(&query).await, expected, "{query}");
    }
}

#[tokio::test]
async fn an_appointment_is_there_for_those_who_work_where_it_is() {
    let demo = demo().await;
    let [here, elsewhere] = sites(&demo).await;
    let known = Filter::default()
        .is("facilityId", here)
        .is_set("patientId", true);
    let known: Appointment = demo.rows(&known).await.unwrap().remove(0);
    let there = copy(&demo, &known, json!({ "facilityId": elsewhere })).await;
    let patient = known.patient_id.unwrap();
    is_for_its_site(&demo, "Appointment", patient, [known.id, there.id]).await;
}

/// A meeting is in the diary as well, and is about nobody's chart.
#[tokio::test]
async fn an_appointment_without_a_patient_names_whoever_is_there() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let [site, _] = sites(&demo).await;
    let row = json!({
        "facilityId": site,
        "providerId": clinician.user,
        "typeCode": "MEET",
        "typeDisplay": "Meeting of the team",
        "status": "BOOKED",
        "start": "2099-03-01T12:00:00.000Z",
        "end": "2099-03-01T12:30:00.000Z",
        "durationMinutes": 30,
        "createdVia": "STAFF",
    });
    let meeting: Appointment = demo.insert(&row).await.unwrap();
    let address = format!("/fhir/Appointment/{}", meeting.id);
    let read = get(&clinician, &address).await;
    let actors = read["participant"].as_array().unwrap().iter();
    let actors: Vec<_> = actors.map(|one| &one["actor"]["reference"]).collect();
    let [provider, place] = [
        format!("Practitioner/{}", clinician.user),
        format!("Location/{site}"),
    ];
    assert_eq!(actors, [&Value::from(provider), &Value::from(place)]);
    assert_eq!(read["minutesDuration"], 30);
    let entries = demo.trail().await.unwrap();
    assert_eq!(entries.last().unwrap().patient_id, None);
}
