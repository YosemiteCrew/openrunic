//! Everything that is sent and answered, as the apps and the server read and write it.

use openrunic_api_core::{
    Page, openapi,
    testing::{Demo, query_there_and_back, there_and_back},
};
use openrunic_api_patients::{
    appointments::{AppointmentAnswer, AppointmentChange, AppointmentQuery, NewAppointment},
    break_glass::{BreakGlassAnswer, NewBreakGlass},
    path,
    patients::{NewPatient, PatientAnswer, PatientChange, PatientQuery},
    routes,
};
use openrunic_database::tables::registration::Patient;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::support::{newcomer, sites};

/// Reading an answer fails when the type does not hold everything that was sent.
#[tokio::test]
async fn the_apps_can_read_every_answer_of_the_demo_practice() {
    let demo = Demo::new(routes()).await.unwrap();
    let [site, _] = sites(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let index = clinician
        .get(&format!("{}?pageSize=100", path::PATIENTS))
        .await;
    assert_eq!(index.json::<Page<PatientAnswer>>().unwrap().len(), 20);
    let id = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
    clinician
        .get(&path::patient(id))
        .await
        .json::<PatientAnswer>()
        .unwrap();
    let diary = clinician
        .get(&format!("{}?pageSize=100", path::APPOINTMENTS))
        .await;
    let diary: Page<AppointmentAnswer> = diary.json().unwrap();
    assert_eq!(diary.len(), 20);
    let theirs = diary
        .iter()
        .find(|booked| booked.patient_id == Some(id))
        .unwrap();
    let booked = clinician.get(&path::appointment(theirs.id)).await;
    assert_eq!(booked.json::<AppointmentAnswer>().unwrap(), *theirs);
    let new = json!({ "reason": "Unconscious at the door" });
    let patient = newcomer(&demo, site).await.id;
    let grant = clinician.post(&path::break_glass(patient), &new).await;
    grant.json::<BreakGlassAnswer>().unwrap();
}

#[test]
fn the_server_reads_every_request_the_apps_write() {
    let id = Uuid::now_v7();
    let details = json!({
        "primaryFacilityId": id,
        "middleName": "Demonstra",
        "prefix": "Dr.",
        "suffix": "Jr.",
        "preferredName": "Tess",
        "deceasedAt": "2026-01-02T03:04:05.678Z",
        "sexAtBirth": "FEMALE",
        "genderIdentityCode": "446141000124107",
        "pronouns": "she/her",
        "raceCodes": ["2106-3"],
        "ethnicityCodes": [],
        "languageCode": "es",
        "maritalStatusCode": "M",
        "email": "testina@example.org",
        "phoneMobile": "+1 555 0100",
        "phoneHome": "+1 555 0101",
        "addressLine1": "1 Example Street",
        "addressLine2": "Flat 2",
        "city": "Testville",
        "state": "IL",
        "postalCode": "62701",
        "country": "US",
        "sensitivityClass": "RESTRICTED",
        "portalEnabled": true,
        "active": false,
        "givenName": "Testina",
        "familyName": "Newcomer",
        "birthDate": "1990-02-03",
    });
    let mut new = details.clone();
    new["mrn"] = json!("T-1");
    there_and_back::<NewPatient>(&new).unwrap();
    there_and_back::<PatientChange>(&details).unwrap();
    there_and_back::<PatientChange>(&json!({ "city": "Testville" })).unwrap();
    let emergency = json!({ "reason": "Unconscious at the door", "minutes": 30 });
    there_and_back::<NewBreakGlass>(&emergency).unwrap();
    let mut booking = json!({
        "facilityId": id,
        "patientId": id,
        "providerId": id,
        "typeCode": "check-up",
        "typeDisplay": "Check-up",
        "status": "BOOKED",
        "start": "2026-08-17T09:00:00.000Z",
        "end": "2026-08-17T09:30:00.000Z",
        "durationMinutes": 30,
        "room": "2",
        "reasonText": "Sore throat",
        "recurrenceGroupId": id,
        "recurrenceRule": { "every": "week" },
        "createdVia": "STAFF",
    });
    there_and_back::<NewAppointment>(&booking).unwrap();
    let fields = booking.as_object_mut().unwrap();
    for never in [
        "facilityId",
        "patientId",
        "recurrenceGroupId",
        "recurrenceRule",
        "createdVia",
    ] {
        fields.remove(never).unwrap();
    }
    fields.insert("cancelReason".to_owned(), json!("Has a cold"));
    there_and_back::<AppointmentChange>(&booking).unwrap();

    let ids = format!("ids={id}%2C{id}&q=tess&mrn=T-1&family=New&given=Tes");
    let sorted = "birthDate=1990-02-03&active=true&sort=createdAt&order=desc&page=2&pageSize=5";
    query_there_and_back::<PatientQuery>(&format!("{ids}&{sorted}")).unwrap();
    let who = format!("facilityId={id}&providerId={id}&patientId={id}&status=CHECKED_IN");
    let when = "from=2026-08-17T00:00:00Z&to=2026-08-18T00:00:00%2B02:00&sort=createdAt&order=desc";
    query_there_and_back::<AppointmentQuery>(&format!("{who}&{when}&page=2&pageSize=5")).unwrap();
}

/// Whoever has only the published document can register somebody.
#[tokio::test]
async fn what_is_published_is_what_the_server_takes() {
    let document = openapi::document(&routes()).unwrap();
    let schema = &document["paths"][path::PATIENTS]["post"]["requestBody"]["content"];
    let schema = &schema["application/json"]["schema"];
    let required = schema["required"].as_array().unwrap();
    assert_eq!(*required, ["mrn", "givenName", "familyName", "birthDate"]);
    let example = |name: &Value| {
        let field = &schema["properties"][name.as_str().unwrap()];
        assert_eq!(field["type"], "string", "{name}");
        let is_a_day = field["format"] == "date";
        json!(if is_a_day { "1990-01-01" } else { "Example" })
    };
    let names = required
        .iter()
        .map(|name| (name.as_str().unwrap().to_owned(), example(name)));
    let body: Map<String, Value> = names.collect();
    let demo = Demo::new(routes()).await.unwrap();
    let answer = demo
        .signed_in_as("front-desk")
        .post(path::PATIENTS, &body)
        .await;
    assert_eq!(answer.status, 201, "{answer}");
}
