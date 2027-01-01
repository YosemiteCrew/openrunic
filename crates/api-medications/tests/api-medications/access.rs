//! Whose medicines somebody can get at. Every way in is tried, those that change something as well.

use openrunic_adapters::Feature;
use openrunic_api_core::{
    Principal,
    testing::{Answered, Demo, Person},
};
use openrunic_api_medications::path;
use openrunic_database::{
    Filter,
    tables::{
        clinical::{Encounter, MedicationRequest, MedicationStatement, PrescriptionFill},
        practice::User,
        registration::Patient,
    },
    testing,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    Told, connected, detail, entries, handed_out, listed, prescribed, stranger_to_all, takes_care,
    testina, with,
};

/// Everything there is about the medicines of one patient.
#[derive(Debug, PartialEq)]
struct Medicines {
    statements: Vec<MedicationStatement>,
    prescriptions: Vec<MedicationRequest>,
    fills: Vec<PrescriptionFill>,
}

impl Medicines {
    async fn of(demo: &Demo, patient: Uuid) -> Self {
        let theirs = Filter::default().is("patientId", patient);
        Self {
            statements: demo.rows(&theirs).await.unwrap(),
            prescriptions: demo.rows(&theirs).await.unwrap(),
            fills: demo.rows(&theirs).await.unwrap(),
        }
    }

    /// Gives somebody one of each: something they take, a prescription that is not signed yet, one that is,
    /// and something that was handed out.
    async fn made_up(demo: &Demo, patient: Uuid) -> Self {
        let statement = json!({ "patientId": patient, "display": "Vitamin D" });
        demo.insert::<MedicationStatement>(&statement)
            .await
            .unwrap();
        prescribed(demo, patient, json!({ "status": "DRAFT" })).await;
        let signed = prescribed(demo, patient, json!({})).await;
        handed_out(demo, &signed, "2026-04-02").await;
        Self::of(demo, patient).await
    }

    /// Every way to them: how, where, what is sent, and what somebody is told who must not get in.
    fn ways_in(&self, patient: Uuid) -> Vec<(&'static str, String, Value, &'static str)> {
        let [draft, signed] = [0, 1].map(|index| self.prescriptions[index].id);
        let (statement, fill) = (self.statements[0].id, self.fills[0].id);
        let list = |path: &str| format!("{path}?patientId={patient}");
        let nobody = "No such patient.";
        let (no_statement, no_prescription, no_fill) = (
            "No such medication statement.",
            "No such prescription.",
            "No such prescription fill.",
        );
        let screen = json!({ "patientId": patient, "display": "Penicillin G" });
        vec![
            ("GET", list(path::STATEMENTS), json!(null), nobody),
            ("GET", path::statement(statement), json!(null), no_statement),
            (
                "PATCH",
                path::statement(statement),
                json!({ "note": "Once a week." }),
                no_statement,
            ),
            ("GET", list(path::PRESCRIPTIONS), json!(null), nobody),
            (
                "GET",
                path::prescription(draft),
                json!(null),
                no_prescription,
            ),
            (
                "PATCH",
                path::prescription(draft),
                json!({ "refills": 3 }),
                no_prescription,
            ),
            (
                "GET",
                path::refills_remaining(signed),
                json!(null),
                no_prescription,
            ),
            ("POST", path::sign(draft), json!(null), no_prescription),
            ("POST", path::transmit(signed), json!(null), no_prescription),
            ("POST", path::cancel(draft), json!(null), no_prescription),
            ("GET", list(path::FILLS), json!(null), nobody),
            ("GET", path::fill(fill), json!(null), no_fill),
            ("POST", path::SCREEN.to_owned(), screen, nobody),
        ]
    }
}

async fn ask(person: &Person<'_>, method: &str, path: &str, body: &Value) -> Answered {
    match method {
        "GET" => person.get(path).await,
        "PATCH" => person.patch(path, body).await,
        _ => person.post(path, body).await,
    }
}

#[tokio::test]
async fn only_whoever_looks_after_somebody_gets_at_their_medicines() {
    let network = Told::new(&[Feature::Cancel]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = stranger_to_all(&demo).await;
    let medicines = Medicines::made_up(&demo, patient).await;

    for (index, (method, path, body, told)) in medicines.ways_in(patient).iter().enumerate() {
        let answer = ask(&clinician, method, path, body).await;
        assert_eq!(
            (answer.status, detail(&answer).as_str()),
            (404, *told),
            "{method} {path}"
        );
        let denied = entries(&demo, "chart.access.denied").await;
        assert_eq!(denied.len(), index + 1, "{method} {path}");
        assert_eq!(denied[index].patient_id, Some(patient));
    }
    // One that is signed already would be a conflict, if anybody had looked that far.
    let signed = path::sign(medicines.prescriptions[1].id);
    assert_eq!(clinician.post(&signed, &()).await.status, 404);

    assert_eq!(Medicines::of(&demo, patient).await, medicines);
    assert_eq!(network.asked(), []);
    let trail = demo.trail().await.unwrap();
    let theirs = trail
        .iter()
        .filter(|entry| entry.patient_id == Some(patient));
    let mut written: Vec<_> = theirs.map(|entry| entry.action.as_str()).collect();
    written.dedup();
    assert_eq!(written, ["chart.access.denied"]);

    // The same requests of the same person, who looks after the patient now.
    takes_care(&demo, &clinician, patient).await;
    network.says(json!({
        "transmissionRef": "net-1", "status": "queued", "acceptedAt": "2026-04-01T09:15:00.000Z",
    }));
    for (method, path, body, _) in medicines.ways_in(patient) {
        let answer = ask(&clinician, method, &path, &body).await;
        assert_eq!(answer.status, 200, "{method} {path}: {answer}");
    }
}

/// Whoever writes the first thing into a chart cannot look after the patient yet. What they have written
/// is not theirs to read for that.
#[tokio::test]
async fn a_medicine_can_be_written_into_a_chart_that_cannot_be_read() {
    let demo = Demo::new(openrunic_api_medications::routes())
        .await
        .unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = stranger_to_all(&demo).await;
    let prescription = json!({
        "patientId": patient, "prescriberId": clinician.user, "display": "Amoxicillin",
        "sigText": "Twice daily", "quantity": 14, "quantityUnit": "capsule", "refills": 0,
    });
    for (path, new) in [
        (
            path::STATEMENTS,
            json!({ "patientId": patient, "display": "Vitamin D" }),
        ),
        (path::PRESCRIPTIONS, prescription),
    ] {
        let answer = clinician.post(path, &new).await;
        assert_eq!(answer.status, 201, "{answer}");
        assert_eq!(clinician.get(answer.header("location")).await.status, 404);
    }
}

#[tokio::test]
async fn patients_see_their_own_medicines_and_nobody_elses() {
    let network = Told::new(&[]);
    let demo = connected(network.clone(), false).await;
    let patient = demo.signed_in_as("patient-portal");
    let own = testina(&demo).await;
    assert_eq!(patient.user, own);
    let mine = Medicines::made_up(&demo, own).await;
    let somebody_else = stranger_to_all(&demo).await;
    let theirs = Medicines::made_up(&demo, somebody_else).await;

    for (method, path, body, _) in mine.ways_in(own) {
        let expected = if method == "GET" { 200 } else { 403 };
        let answer = ask(&patient, method, &path, &body).await;
        assert_eq!(answer.status, expected, "{method} {path}: {answer}");
    }
    for (method, path, body, _) in theirs.ways_in(somebody_else) {
        let answer = ask(&patient, method, &path, &body).await;
        if method != "GET" {
            assert_eq!(answer.status, 403, "{method} {path}: {answer}");
        } else if answer.status == 200 {
            // A list that is narrowed to somebody else has nothing in it for them.
            assert_eq!(answer.json::<Value>().unwrap()["data"], json!([]), "{path}");
        } else {
            assert_eq!(answer.status, 404, "{method} {path}: {answer}");
        }
    }
    // Without a word about whom, a list has what is theirs.
    for (path, expected) in [
        (path::STATEMENTS, mine.statements.len()),
        (path::PRESCRIPTIONS, mine.prescriptions.len()),
        (path::FILLS, mine.fills.len()),
    ] {
        let page: openrunic_api_core::Page<Value> = listed(&patient, path).await;
        assert!(
            page.data.iter().all(|row| row["patientId"] == json!(own)),
            "{path}"
        );
        assert_eq!(page.page.total, u64::try_from(expected).unwrap(), "{path}");
    }
    assert_eq!(Medicines::of(&demo, own).await, mine);
    assert_eq!(Medicines::of(&demo, somebody_else).await, theirs);

    // Whose list it is held against is known as well.
    let name = json!({ "display": "Ramipril", "rxnormCode": null, "status": "TRANSMITTED" });
    let also = [(own, "mine"), (somebody_else, "theirs")];
    for (whose, sig) in also {
        let row = with(name.clone(), json!({ "sigText": sig }));
        prescribed(&demo, whose, row).await;
    }
    let beside = format!("{}?besideTheList=true", path::PRESCRIPTIONS);
    for asks in [beside.clone(), format!("{beside}&patientId={own}")] {
        let page: openrunic_api_core::Page<Value> = listed(&patient, &asks).await;
        let theirs = |row: &&Value| row["display"] == json!("Ramipril");
        let found: Vec<_> = page.data.iter().filter(theirs).collect();
        assert_eq!(found.len(), 1, "{asks}");
        assert_eq!(found[0]["sigText"], json!("mine"), "{asks}");
        assert!(page.data.iter().all(|row| row["patientId"] == json!(own)));
    }
    let asks = format!("{beside}&patientId={somebody_else}");
    assert_eq!(patient.get(&asks).await.status, 404);
}

/// Whatever somebody may do in their own practice, here they find nothing.
#[tokio::test]
async fn nobody_gets_at_the_medicines_of_another_practice() {
    let network = Told::new(&[Feature::Cancel]);
    let demo = connected(network.clone(), false).await;
    let patient = testina(&demo).await;
    let medicines = Medicines::made_up(&demo, patient).await;
    let practice = testing::practice(&demo.database).await.unwrap();
    let theirs = demo.database.practice(practice).await.unwrap();
    let somebody = json!({
        "givenName": "Somebody", "familyName": "Else", "email": "somebody.else@example.org",
    });
    let somebody: User = theirs.insert(&somebody).await.unwrap();
    theirs.commit().await.unwrap();
    let somebody = demo.signed_in(Principal {
        subject: somebody.id.to_string(),
        practice,
        facilities: Vec::new(),
        ..demo.principal("clinician")
    });

    for (method, path, body, told) in medicines.ways_in(patient) {
        let answer = ask(&somebody, method, &path, &body).await;
        assert_eq!(
            (answer.status, detail(&answer).as_str()),
            (404, told),
            "{method} {path}"
        );
    }
    assert_eq!(Medicines::of(&demo, patient).await, medicines);
    assert_eq!(network.asked(), []);
}

/// Whatever a prescription or a statement names has to belong to this practice, however real it is
/// somewhere else.
#[tokio::test]
async fn nothing_of_another_practice_can_be_named() {
    let demo = Demo::new(openrunic_api_medications::routes())
        .await
        .unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let elsewhere = testing::demo(&demo.database).await.unwrap();
    let elsewhere = demo.database.practice(elsewhere).await.unwrap();
    let any = Filter::default();
    let visit: Encounter = elsewhere.find(&any).await.unwrap().unwrap();
    let prescriber: User = elsewhere.find(&any).await.unwrap().unwrap();
    let stranger: Patient = elsewhere.find(&any).await.unwrap().unwrap();
    drop(elsewhere);

    let statement = json!({ "patientId": patient, "display": "Vitamin D" });
    let prescription = json!({
        "patientId": patient, "prescriberId": clinician.user, "display": "Amoxicillin",
        "sigText": "Twice daily", "quantity": 14, "quantityUnit": "capsule", "refills": 0,
    });
    for (path, new, field, id) in [
        (path::STATEMENTS, &statement, "encounterId", visit.id),
        (path::PRESCRIPTIONS, &prescription, "encounterId", visit.id),
        (
            path::PRESCRIPTIONS,
            &prescription,
            "prescriberId",
            prescriber.id,
        ),
    ] {
        let sent = with(new.clone(), json!({ field: id }));
        let answer = clinician.post(path, &sent).await;
        assert_eq!(answer.status, 422, "{field}: {answer}");
        let issues = answer.problem().unwrap().errors;
        assert_eq!(issues.len(), 1, "{answer}");
        assert_eq!(issues[0].path, field);
    }
    let medicine = json!({ "patientId": patient, "display": "Vitamin D" });
    for (path, new) in [
        (path::STATEMENTS, statement),
        (path::PRESCRIPTIONS, prescription),
        (path::SCREEN, medicine),
    ] {
        let sent = with(new, json!({ "patientId": stranger.id }));
        let answer = clinician.post(path, &sent).await;
        assert_eq!(
            (answer.status, detail(&answer).as_str()),
            (404, "No such patient."),
            "{path}"
        );
    }
}

/// A list that would have somebody on it whom one does not look after is no list to be shown in part.
#[tokio::test]
async fn a_list_with_a_strangers_medicine_on_it_is_refused() {
    let demo = Demo::new(openrunic_api_medications::routes())
        .await
        .unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = stranger_to_all(&demo).await;
    let medicines = Medicines::made_up(&demo, patient).await;
    for (list, query) in [
        (path::STATEMENTS, "status=ACTIVE&pageSize=100".to_owned()),
        (
            path::PRESCRIPTIONS,
            format!("prescriberId={}&pageSize=100", clinician.user),
        ),
        (
            path::FILLS,
            format!("prescriptionId={}", medicines.prescriptions[1].id),
        ),
    ] {
        let answer = clinician.get(&format!("{list}?{query}")).await;
        assert_eq!(
            (answer.status, detail(&answer).as_str()),
            (404, "No such patient."),
            "{list}"
        );
    }
}
