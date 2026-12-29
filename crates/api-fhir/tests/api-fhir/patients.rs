//! The patients, and the difference between finding somebody and opening their chart.

use openrunic_database::tables::{clinical::Encounter, practice::User, registration::Patient};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    clinician_at, complaints, copy, demo, get, ids, newcomer, seen, sites, trail_since,
};

const MRN: &str = "https://openrunic.org/fhir/sid/mrn";

#[tokio::test]
async fn the_index_finds_somebody_by_what_is_known_about_them() {
    let demo = demo().await;
    let [site, _] = sites(&demo).await;
    let known = newcomer(&demo, site).await;
    let changes = json!({
        "mrn": "DEMO-1",
        "familyName": "O'Demonstra",
        "givenName": "Exampla",
        "preferredName": "Exie",
        "birthDate": "1931-02-28",
        "sexAtBirth": "OTHER",
    });
    let id = copy(&demo, &known, changes).await.id.to_string();
    let person = demo.signed_in_as("front-desk");
    for (query, is_found) in [
        ("family=O'Demonstra", true),
        ("family=o'dem", true),
        ("family=Demonstra", false),
        ("family=%25Demonstra", false),
        ("family=_'Demonstra", false),
        ("family=O'Demonstra,Newcomer", false),
        ("given=exam", true),
        ("given=Exie", false),
        ("name=demonstra", true),
        ("name=xampl", true),
        ("name=Exie", true),
        ("name=demo-1", true),
        ("name=Exampla%20O'Demonstra", false),
        ("name=%25", false),
        ("birthdate=1931-02-28", true),
        ("birthdate=1931-02-27", false),
        ("gender=other", true),
        (
            "gender=http://hl7.org/fhir/administrative-gender|other",
            true,
        ),
        ("gender=female", false),
        ("gender=unknown", false),
        (
            "family=O'Demonstra&given=Exampla&birthdate=1931-02-28&gender=other",
            true,
        ),
        ("family=O'Demonstra&gender=male", false),
    ] {
        let page = get(&person, &format!("/fhir/Patient?_count=100&{query}")).await;
        assert_eq!(ids(&page).contains(&id), is_found, "{query}");
    }
    for refused in [
        "ge1931-02-28",
        "1931",
        "1931-02-29",
        "28.02.1931",
        "0000-01-01",
    ] {
        let answer = person
            .get(&format!("/fhir/Patient?birthdate={refused}"))
            .await;
        assert_eq!(
            complaints(&answer),
            ["invalid at birthdate: expected YYYY-MM-DD"]
        );
    }
    for refused in ["FEMALE", "f", "none", "other|"] {
        let answer = person.get(&format!("/fhir/Patient?gender={refused}")).await;
        assert_eq!(
            complaints(&answer),
            ["invalid at gender: not an administrative gender"]
        );
    }
}

#[tokio::test]
async fn one_patient_is_found_by_their_number_or_their_identifier() {
    let demo = demo().await;
    let id = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
    let person = demo.signed_in_as("clinician");
    for (query, total) in [
        (format!("_id={id}"), 1),
        (format!("_id={}", id.to_string().to_uppercase()), 1),
        (format!("_id={}", Uuid::now_v7()), 0),
        ("identifier=OR-100482".to_owned(), 1),
        (format!("identifier={MRN}|OR-100482"), 1),
        // Upper and lower case are different numbers, and a part of one is none.
        ("identifier=or-100482".to_owned(), 0),
        ("identifier=OR-1004".to_owned(), 0),
        ("identifier=OR-000000".to_owned(), 0),
        // The number of somebody at another place is not theirs.
        (
            "identifier=http://example.org/numbers|OR-100482".to_owned(),
            0,
        ),
        ("identifier=|OR-100482".to_owned(), 0),
        (format!("identifier=OR-000000,{MRN}|OR-100482"), 1),
        (format!("_id={id}&identifier=OR-100482"), 1),
        (format!("_id={id}&identifier=OR-000000"), 0),
    ] {
        let page = get(&person, &format!("/fhir/Patient?{query}")).await;
        assert_eq!(page["total"], total, "{query}");
    }
    let everybody = get(&person, "/fhir/Patient").await["total"].clone();
    let with_a_number = get(&person, &format!("/fhir/Patient?identifier={MRN}|")).await;
    assert_eq!(with_a_number["total"], everybody);
}

/// Somebody has to be found before anybody can look after them. Whoever asks for one person by the number
/// has found them already, and wants the chart.
#[tokio::test]
async fn the_index_shows_everybody_and_a_number_opens_a_chart() {
    let demo = demo().await;
    let [site, _] = sites(&demo).await;
    let nobodys = newcomer(&demo, site).await;
    let clinician = clinician_at(&demo, site);
    let index = format!("/fhir/Patient?_count=100&name={}", nobodys.mrn);
    assert_eq!(
        ids(&get(&clinician, &index).await),
        [nobodys.id.to_string()]
    );
    for query in [
        format!("_id={}", nobodys.id),
        format!("identifier={}", nobodys.mrn),
        format!("identifier={}&family=Newcomer", nobodys.mrn),
        format!("identifier=OR-100482,{}", nobodys.mrn),
    ] {
        let answer = clinician.get(&format!("/fhir/Patient?{query}")).await;
        assert_eq!(answer.status, 404, "{query}");
        assert_eq!(complaints(&answer), ["not-found: No such patient."]);
    }
    // Nobody has said yet which site they belong to, which makes them nobody's patient all the same.
    let changes = json!({ "mrn": "DEMO-1", "primaryFacilityId": null });
    let of_no_site = copy(&demo, &nobodys, changes).await.id;
    let answer = clinician.get(&format!("/fhir/Patient/{of_no_site}")).await;
    assert_eq!(answer.status, 404);

    let one = format!("/fhir/Patient/{}", nobodys.id);
    let before = demo.trail().await.unwrap().len();
    let answer = clinician.get(&one).await;
    assert_eq!(answer.status, 404);
    assert_eq!(complaints(&answer), ["not-found: No such Patient."]);
    let written = trail_since(&demo, before).await;
    let [entry] = written.as_slice() else {
        panic!("{written:#?}")
    };
    assert_eq!(
        (entry.outcome.as_str(), entry.patient_id),
        ("failure", Some(nobodys.id))
    );

    seen(&demo, nobodys.id, site, "2020-08-10").await;
    assert_eq!(get(&clinician, &one).await["id"], nobodys.id.to_string());
    let page = get(&clinician, &format!("/fhir/Patient?_id={}", nobodys.id)).await;
    assert_eq!(page["total"], 1);
}

/// Where somebody was registered decides in whose index they are, and not who may treat them.
#[tokio::test]
async fn the_index_is_that_of_the_sites_somebody_works_at() {
    let demo = demo().await;
    let [here, there] = sites(&demo).await;
    let theirs = newcomer(&demo, there).await;
    let clinician = clinician_at(&demo, here);
    let index = format!("/fhir/Patient?name={}", theirs.mrn);
    assert_eq!(get(&clinician, &index).await["total"], 0);
    assert_eq!(get(&clinician_at(&demo, there), &index).await["total"], 1);
    let named = format!("/fhir/Patient?_id={}", theirs.id);
    assert_eq!(get(&clinician, &named).await["total"], 0);
    // A bill from long ago is a reason to open the account, and this is about the chart.
    let colleague = demo.id_of::<User>("email", "b.testberg@demo.invalid").await;
    let long_ago = json!({
        "patientId": theirs.id,
        "facilityId": here,
        "providerId": colleague.unwrap(),
        "class": "AMBULATORY",
        "status": "COMPLETED",
        "startedAt": "2020-08-10T09:00:00.000Z",
    });
    demo.insert::<Encounter>(&long_ago).await.unwrap();
    assert_eq!(get(&clinician, &named).await["total"], 0);

    seen(&demo, theirs.id, here, "2026-08-10").await;
    let one = format!("/fhir/Patient/{}", theirs.id);
    assert_eq!(get(&clinician, &one).await["id"], theirs.id.to_string());
    // Asking for the same number in another way finds the same patient.
    let page = get(&clinician, &named).await;
    assert_eq!(
        (ids(&page), &page["total"]),
        (vec![theirs.id.to_string()], &json!(1))
    );
    assert_eq!(get(&clinician, &index).await["total"], 0);
}

#[tokio::test]
async fn a_patient_has_their_own_chart_and_no_other() {
    let demo = demo().await;
    let portal = demo.principal("patient-portal");
    let own = portal.own_chart.unwrap();
    let portal = demo.signed_in(portal);
    let one = get(&portal, &format!("/fhir/Patient/{own}")).await;
    assert_eq!(one["id"], own.to_string());
    let index = get(&portal, "/fhir/Patient").await;
    assert_eq!(
        (&index["total"], ids(&index)),
        (&json!(1), vec![own.to_string()])
    );
    let other = demo
        .rows::<Patient>(&openrunic_database::Filter::default())
        .await;
    let other = other.unwrap().into_iter().find(|patient| patient.id != own);
    let other = other.unwrap().id;
    let answer = portal.get(&format!("/fhir/Patient/{other}")).await;
    assert_eq!(answer.status, 404);
    assert_eq!(complaints(&answer), ["not-found: No such Patient."]);
    let index = get(&portal, &format!("/fhir/Patient?_id={other}")).await;
    assert_eq!(index["total"], 0);
    let in_it = portal
        .get(&format!("/fhir/Observation?patient={other}"))
        .await;
    assert_eq!(in_it.status, 404);
    assert_eq!(complaints(&in_it), ["not-found: No such patient."]);
}

#[tokio::test]
async fn a_patient_is_read_with_all_that_is_known_about_them() {
    let demo = demo().await;
    let [site, _] = sites(&demo).await;
    let known = newcomer(&demo, site).await;
    let changes = json!({
        "mrn": "DEMO-1",
        "middleName": "Demonstra",
        "sexAtBirth": "FEMALE",
        "phoneMobile": "+1 555 0100",
        "email": "exampla@example.org",
        "addressLine1": "1 Example Street",
        "city": "Testville",
        "languageCode": "es",
    });
    let row = copy(&demo, &known, changes).await;
    seen(&demo, row.id, site, "2026-08-10").await;
    let address = format!("/fhir/Patient/{}", row.id);
    let read: Value = get(&demo.signed_in_as("clinician"), &address).await;
    assert_eq!(read["resourceType"], "Patient");
    assert_eq!(read["identifier"][0]["system"], MRN);
    assert_eq!(read["identifier"][0]["value"], "DEMO-1");
    assert_eq!(read["name"][0]["family"], "Newcomer");
    assert_eq!(read["name"][0]["given"], json!(["Exampla", "Demonstra"]));
    assert_eq!(
        (&read["birthDate"], &read["gender"]),
        (&json!("1990-02-03"), &json!("female"))
    );
    assert_eq!(read["address"][0]["city"], "Testville");
    assert_eq!(read["telecom"].as_array().unwrap().len(), 2);
    let language = &read["communication"][0]["language"]["coding"][0]["code"];
    assert_eq!(language, "es");
}
