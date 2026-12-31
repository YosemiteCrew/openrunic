//! What becomes of a dose until the immunisation registry has it on record.

use openrunic_api_core::testing::{Answered, Person};
use openrunic_api_orders::{
    path,
    registry::{PendingDose, PendingDoses, RegistryMessage, RegistryOutcome},
};
use openrunic_database::tables::{
    clinical::Immunization,
    practice::{Facility, User},
    registration::Patient,
};
use openrunic_hl7v2::{
    AcknowledgementCode, CodedValue, Completion, Immunisation, MessageHeader,
    Patient as Vaccinated, ProcessingId, Provider, Sex, Timestamp, VxuMessage,
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Clinic, NOBODY, answer_about, message_about, refused, says, told, with};

/// A dose that Testina was given, with this to say about it.
async fn dose(clinic: &Clinic, more: Value) -> Immunization {
    clinic.add(clinic.testina.new_dose(), more).await
}

/// The doses that the registry does not know about.
async fn pending(person: &Person<'_>, query: &str) -> Vec<Uuid> {
    let answer = person.get(&format!("{}{query}", path::PENDING_DOSES)).await;
    let doses: PendingDoses = told(&answer, 200);
    assert_eq!(doses.total, doses.items.len());
    doses.items.iter().map(|dose| dose.id).collect()
}

async fn build(person: &Person<'_>, doses: &[Uuid]) -> Answered {
    person
        .post(path::REGISTRY_MESSAGE, &message_about(doses))
        .await
}

/// The message about these doses, as the registry reads it.
async fn message(person: &Person<'_>, doses: &[Uuid]) -> VxuMessage {
    let answer: RegistryMessage = told(&build(person, doses).await, 200);
    VxuMessage::decode(&answer.message).unwrap()
}

/// When each dose was reported.
async fn reported(clinic: &Clinic, doses: &[Uuid]) -> Vec<Option<Instant>> {
    let mut reported = Vec::new();
    for dose in doses {
        reported.push(
            clinic
                .row::<Immunization>(*dose)
                .await
                .reported_to_registry_at,
        );
    }
    reported
}

#[tokio::test]
async fn a_dose_is_on_the_list_until_the_registry_has_it_and_the_oldest_comes_first() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let given = |at: &str| json!({ "administeredAt": at });
    let late = dose(&clinic, given("2020-03-05T09:00:00.000Z")).await.id;
    let first = json!({ "administeredAt": "2020-01-05T09:00:00.000Z", "lotNumber": "LOT-000A" });
    let first = dose(&clinic, first).await;
    // A whole page of doses that are reported already, all of them older.
    let practice = clinic.demo.open().await.unwrap();
    let old = json!({
        "administeredAt": "2019-01-01T09:00:00.000Z",
        "reportedToRegistryAt": "2019-01-02T09:00:00.000Z",
    });
    let old = with(clinic.testina.new_dose(), old);
    for _ in 0..201 {
        practice.insert::<Immunization>(&old).await.unwrap();
    }
    practice.commit().await.unwrap();

    let answer = doctor.get(path::PENDING_DOSES).await;
    let doses: PendingDoses = told(&answer, 200);
    let expected = json!({
        "id": first.id,
        "patientId": clinic.testina.patient,
        "cvxCode": "150",
        "display": "Influenza, injectable",
        "administeredAt": "2020-01-05T09:00:00.000Z",
        "lotNumber": "LOT-000A",
    });
    assert_eq!(json!(doses.items[0]), expected);
    assert_eq!(doses.items[1].id, late);
    // These two, and the ten of the demo practice.
    assert_eq!((doses.total, doses.items.len()), (12, 12));
    assert!(
        doses
            .items
            .is_sorted_by_key(|dose: &PendingDose| dose.administered_at)
    );
}

#[tokio::test]
async fn the_list_can_be_cut_to_a_time_and_to_a_number() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let mut doses = Vec::new();
    for day in 1..=3 {
        let given = json!({ "administeredAt": format!("2020-01-0{day}T09:00:00.000Z") });
        doses.push(dose(&clinic, given).await.id);
    }
    let (second, third) = ("2020-01-02T09:00:00.000Z", "2020-01-03T09:00:00.000Z");
    // From the first moment on, and up to the last one without it.
    assert_eq!(pending(&doctor, &format!("?to={second}")).await, doses[..1]);
    assert_eq!(
        pending(&doctor, &format!("?from={second}&to={third}")).await,
        doses[1..2]
    );
    assert_eq!(pending(&doctor, "?limit=2").await, doses[..2]);
    let from: Vec<_> = pending(&doctor, &format!("?from={second}&limit=500")).await;
    assert_eq!(from[..2], doses[1..]);
    assert_eq!(from.len(), 12);

    for (query, place) in [
        ("limit=0", "limit"),
        ("limit=501", "limit"),
        ("limit=", "limit"),
        ("from=yesterday", "from"),
        ("limit=1&limit=500", "limit"),
    ] {
        let answer = doctor
            .get(&format!("{}?{query}", path::PENDING_DOSES))
            .await;
        let issues = refused(&answer, 400).errors;
        let places: Vec<_> = issues.iter().map(|issue| issue.path.as_str()).collect();
        assert_eq!(places, [place], "{answer}");
    }
}

#[tokio::test]
async fn the_message_says_who_was_given_what() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let person = json!({ "middleName": "Q", "sexAtBirth": "OTHER" });
    clinic
        .change::<Patient>(clinic.testina.patient, person)
        .await;
    // At both sites this is the first moment of a day, and the other one the last.
    let least = json!({
        "administeredAt": "2025-10-12T07:00:00.000Z",
        // A code that is only a blank is none.
        "mvxCode": " ",
        "doseUnit": " ",
    });
    let least = dose(&clinic, least).await.id;
    let most = json!({
        // Another program sends codes with blanks around them, and no list has those.
        "cvxCode": " 140",
        "mvxCode": "PMC ",
        "display": "Influenza, split virus",
        "lotNumber": "LOT-000A",
        "expirationDate": "2026-06-30",
        "siteCode": " LD",
        "routeCode": "IM ",
        "doseQuantity": 0.5,
        "doseUnit": " mL ",
        "administeredAt": "2025-10-14T06:59:59.000Z",
        "administeredById": doctor.user,
    });
    let most = dose(&clinic, most).await.id;

    let before = Instant::now();
    let answer: RegistryMessage = told(&build(&doctor, &[most, least]).await, 200);
    assert_eq!(answer.control_id, "MSG-000114");
    assert_eq!(answer.immunisation_ids, [most, least]);
    let message = VxuMessage::decode(&answer.message).unwrap();
    let Some(Timestamp::Instant(sent)) = message.header.sent_at else {
        panic!("{message:?}");
    };
    assert!(
        (*before - sent).as_secs() <= 1 && sent <= *Instant::now(),
        "{sent}"
    );

    let code = |code: &str, display: Option<&str>, system: Option<&str>| CodedValue {
        code: code.to_owned(),
        display: display.map(str::to_owned),
        system: system.map(str::to_owned),
    };
    let day = |day: &str| Some(Timestamp::Date(day.parse().unwrap()));
    let expected = VxuMessage {
        header: MessageHeader {
            sending_application: "OPENRUNIC".to_owned(),
            sending_facility: "SPRINGFIELD".to_owned(),
            receiving_application: "IIS".to_owned(),
            receiving_facility: "TESTVILLE".to_owned(),
            sent_at: message.header.sent_at,
            control_id: "MSG-000114".to_owned(),
            processing_id: ProcessingId::Training,
            version: "2.5.1".to_owned(),
        },
        patient: Vaccinated {
            mrn: "OR-100482".to_owned(),
            family_name: "Patientsson".to_owned(),
            given_name: "Testina".to_owned(),
            middle_name: Some("Q".to_owned()),
            birth_date: Some("1991-04-17".parse().unwrap()),
            sex: Some(Sex::Other),
            ..Vaccinated::default()
        },
        immunisations: vec![
            Immunisation {
                id: Some(most.to_string()),
                vaccine: code("140", Some("Influenza, split virus"), Some("CVX")),
                administered_at: day("2025-10-13"),
                amount: Some("0.5".to_owned()),
                units: Some("mL".to_owned()),
                lot_number: Some("LOT-000A".to_owned()),
                lot_expires: Some("2026-06-30".parse().unwrap()),
                manufacturer: Some(code("PMC", None, Some("MVX"))),
                route: Some(code("IM", None, Some("HL70162"))),
                site: Some(code("LD", None, Some("HL70163"))),
                completion: Completion::Complete,
                refusal: None,
                withdrawn: false,
                administering_provider: provider("1999999968", "Okafor"),
            },
            Immunisation {
                id: Some(least.to_string()),
                vaccine: code("150", Some("Influenza, injectable"), Some("CVX")),
                administered_at: day("2025-10-12"),
                amount: None,
                units: None,
                lot_number: None,
                lot_expires: None,
                manufacturer: None,
                route: None,
                site: None,
                completion: Completion::Complete,
                refusal: None,
                withdrawn: false,
                administering_provider: Provider::default(),
            },
        ],
    };
    assert_eq!(message, expected);
}

#[tokio::test]
async fn the_message_is_meant_as_seriously_as_whoever_asks_for_it_says() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let dose = dose(&clinic, json!({})).await.id;
    for (code, meant) in [
        ("P", ProcessingId::Production),
        ("T", ProcessingId::Training),
        ("D", ProcessingId::Debugging),
    ] {
        let mut asked = message_about(&[dose]);
        asked["sender"]["processingId"] = json!(code);
        let answer = doctor.post(path::REGISTRY_MESSAGE, &asked).await;
        let answer: RegistryMessage = told(&answer, 200);
        let header = VxuMessage::decode(&answer.message).unwrap().header;
        assert_eq!(header.processing_id, meant);
    }
}

#[tokio::test]
async fn the_registry_is_told_the_sex_that_is_on_record() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let dose = dose(&clinic, json!({})).await.id;
    for (recorded, sent) in [
        ("MALE", Sex::Male),
        ("FEMALE", Sex::Female),
        ("OTHER", Sex::Other),
        ("UNKNOWN", Sex::Unknown),
    ] {
        let recorded = json!({ "sexAtBirth": recorded });
        clinic
            .change::<Patient>(clinic.testina.patient, recorded)
            .await;
        assert_eq!(message(&doctor, &[dose]).await.patient.sex, Some(sent));
    }
}

#[tokio::test]
async fn a_dose_is_reported_for_the_day_that_it_was_where_it_was_given() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    // At both sites it was six in the evening of the twelfth.
    let given = json!({ "administeredAt": "2025-10-13T01:00:00.000Z" });
    let dose = dose(&clinic, given).await;
    let sent = async || message(&doctor, &[dose.id]).await.immunisations[0].administered_at;
    let sites = clinic
        .demo
        .rows::<Facility>(&Default::default())
        .await
        .unwrap();
    let [one, other] = &sites[..] else {
        panic!("{sites:?}");
    };
    let change = async |site: &Facility, change| clinic.change::<Facility>(site.id, change).await;
    let day = Some(Timestamp::Date("2025-10-12".parse().unwrap()));
    assert_eq!(sent().await, day);

    // Now it was the evening at one of them and the next morning at the other, and nobody has said
    // which of the two it was.
    change(other, json!({ "timezone": "Europe/Berlin" })).await;
    let moment = Some(Timestamp::Instant(*dose.administered_at));
    assert_eq!(sent().await, moment);
    // Nobody is given anything at a site that is closed.
    change(other, json!({ "active": false })).await;
    assert_eq!(sent().await, day);

    // A day that is a guess is worse than no message.
    change(one, json!({ "timezone": "Testville" })).await;
    assert_eq!(refused(&build(&doctor, &[dose.id]).await, 500).errors, []);
}

#[tokio::test]
async fn a_dose_of_which_only_the_day_is_known_is_reported_for_that_day() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    // This is what a field for a date sends. At both sites it was still the eleventh at that moment.
    let given = json!({ "administeredAt": "2025-10-12T00:00:00.000Z" });
    let dose = dose(&clinic, given).await.id;
    let sent = async || message(&doctor, &[dose]).await.immunisations[0].administered_at;
    let day = Some(Timestamp::Date("2025-10-12".parse().unwrap()));
    assert_eq!(sent().await, day);

    let annex = clinic.demo.id_of::<Facility>("code", "RIV").await.unwrap();
    let elsewhere = json!({ "timezone": "Europe/Berlin" });
    clinic.change::<Facility>(annex, elsewhere).await;
    assert_eq!(sent().await, day);
}

#[tokio::test]
async fn whoever_was_not_given_a_dose_is_not_reported_as_vaccinated() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let objection = CodedValue {
        code: "02".to_owned(),
        display: Some("Patient objection".to_owned()),
        system: Some("NIP002".to_owned()),
    };
    // One that was given has no reason for a refusal, whatever else is on record.
    for (state, reason, completion, refusal, withdrawn) in [
        ("COMPLETED", "PATOBJ", Completion::Complete, None, false),
        (
            "NOT_DONE",
            "PATOBJ ",
            Completion::Refused,
            Some(objection),
            false,
        ),
        (
            "NOT_DONE",
            "OSTOCK",
            Completion::NotAdministered,
            None,
            false,
        ),
        (
            "ENTERED_IN_ERROR",
            "PATOBJ",
            Completion::NotAdministered,
            None,
            true,
        ),
    ] {
        let more = json!({ "status": state, "refusalReasonCode": reason });
        let dose = dose(&clinic, more).await.id;
        let sent = message(&doctor, &[dose]).await.immunisations.remove(0);
        assert_eq!(sent.completion, completion, "{state} {reason}");
        assert_eq!(sent.refusal, refusal, "{state} {reason}");
        assert_eq!(sent.withdrawn, withdrawn, "{state} {reason}");
        // Only what the registry has filed, or is to file, has a number there.
        let filed = withdrawn || completion == Completion::Complete;
        assert_eq!(sent.id, filed.then(|| dose.to_string()), "{state} {reason}");
    }
}

#[tokio::test]
async fn whoever_gave_a_dose_is_named_by_their_npi_or_not_at_all() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let colleague = clinic.demo.id_of::<User>("npi", "1999999950").await;
    let colleague = colleague.unwrap();
    let mut doses = Vec::new();
    for giver in [Some(colleague), Some(doctor.user), None, Some(colleague)] {
        let more = json!({ "administeredById": giver });
        doses.push(dose(&clinic, more).await.id);
    }
    let okafor = provider("1999999968", "Okafor");
    let testberg = provider("1999999950", "Testberg");
    let nobody = Provider::default();
    let named = [&testberg, &okafor, &nobody, &testberg].map(Clone::clone);
    assert_eq!(givers(&doctor, &doses).await, named);

    let without = json!({ "npi": null });
    clinic.change::<User>(colleague, without).await;
    let named = [&nobody, &okafor, &nobody, &nobody].map(Clone::clone);
    assert_eq!(givers(&doctor, &doses).await, named);
}

fn provider(npi: &str, name: &str) -> Provider {
    Provider {
        id: Some(npi.to_owned()),
        name: Some(name.to_owned()),
    }
}

/// Who gave each of these doses, as the registry reads it.
async fn givers(person: &Person<'_>, doses: &[Uuid]) -> Vec<Provider> {
    let sent = message(person, doses).await.immunisations.into_iter();
    sent.map(|dose| dose.administering_provider).collect()
}

#[tokio::test]
async fn a_message_that_was_built_is_not_yet_a_report() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let dose = dose(
        &clinic,
        json!({ "administeredAt": "2020-01-05T09:00:00.000Z" }),
    )
    .await
    .id;
    let before = clinic.records().await;
    assert_eq!(build(&doctor, &[dose]).await.status, 200);
    assert_eq!(clinic.records().await, before);
    assert_eq!(pending(&doctor, "?limit=1").await, [dose]);
}

#[tokio::test]
async fn a_message_is_about_one_patient_and_about_every_dose_that_was_named() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let hers = dose(&clinic, json!({})).await.id;
    let his: Immunization = clinic.add(clinic.dummonde.new_dose(), json!({})).await;

    let mixed = build(&doctor, &[hers, his.id, hers]).await;
    let one_patient = "A VXU carries one patient. Build one message per patient rather than one for \
                       a mixed batch.";
    assert_eq!(refused(&mixed, 400).detail, one_patient);

    let missing = build(&doctor, &[NOBODY, hers]).await;
    let one_of_two = "Only 1 of 2 doses were found. A registry message is built for exactly the \
                      doses it names.";
    assert_eq!(refused(&missing, 404).detail, one_of_two);

    // Named twice, it is in the message twice, and the answer says so.
    let twice: RegistryMessage = told(&build(&doctor, &[hers, hers]).await, 200);
    assert_eq!(twice.immunisation_ids, [hers, hers]);
    let doses = VxuMessage::decode(&twice.message).unwrap().immunisations;
    assert_eq!(doses.len(), 2);
}

#[tokio::test]
async fn a_message_cannot_be_asked_for_without_everything_a_registry_needs() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let asked = message_about(&[dose(&clinic, json!({})).await.id]);
    let sender = |fields: Value| json!({ "sender": with(asked["sender"].clone(), fields) });
    for (fields, place) in [
        (json!({ "immunisationIds": [] }), "immunisationIds"),
        (
            json!({ "immunisationIds": vec![NOBODY; 201] }),
            "immunisationIds",
        ),
        (json!({ "controlId": "" }), "controlId"),
        (json!({ "controlId": "M".repeat(65) }), "controlId"),
        (
            sender(json!({ "sendingFacility": "" })),
            "sender.sendingFacility",
        ),
        (
            sender(json!({ "version": "2.5.1".repeat(4) })),
            "sender.version",
        ),
        (
            sender(json!({ "processingId": "X" })),
            "sender.processingId",
        ),
    ] {
        let answer = doctor
            .post(path::REGISTRY_MESSAGE, &with(asked.clone(), fields))
            .await;
        let issues = refused(&answer, 422).errors;
        let places: Vec<_> = issues.iter().map(|issue| issue.path.as_str()).collect();
        assert_eq!(places, [place], "{answer}");
    }
}

#[tokio::test]
async fn what_the_registry_takes_is_off_the_list() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let mut doses = Vec::new();
    for _ in 0..3 {
        doses.push(dose(&clinic, json!({})).await.id);
    }
    // In the order in which they were named, as often as they were named, and without what is not there.
    let named = [doses[2], doses[0], NOBODY, doses[1], doses[0]];
    let taken = answer_about(&named, AcknowledgementCode::Accepted, None);
    let answer = doctor.post(path::REGISTRY_ACKNOWLEDGEMENT, &taken).await;
    let expected = RegistryOutcome {
        accepted: true,
        acknowledgement_code: "AA".to_owned(),
        reported: vec![doses[2], doses[0], doses[1], doses[0]],
        text: None,
    };
    assert_eq!(told::<RegistryOutcome>(&answer, 200), expected);
    let at: Instant = "2026-08-15T10:00:00.000Z".parse().unwrap();
    assert_eq!(reported(&clinic, &doses).await, [Some(at); 3]);
    let left = pending(&doctor, "?limit=500").await;
    assert!(doses.iter().all(|dose| !left.contains(dose)), "{left:?}");
}

#[tokio::test]
async fn what_the_registry_refuses_stays_on_the_list() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let dose = dose(
        &clinic,
        json!({ "administeredAt": "2020-01-05T09:00:00.000Z" }),
    )
    .await
    .id;
    let before = clinic.records().await;
    for (code, text) in [
        (
            AcknowledgementCode::Rejected,
            Some("Unknown sending facility"),
        ),
        (AcknowledgementCode::Error, None),
    ] {
        let answer = answer_about(&[dose], code, text);
        let answer = doctor.post(path::REGISTRY_ACKNOWLEDGEMENT, &answer).await;
        let mut expected = json!({
            "accepted": false, "acknowledgementCode": code.code(), "reported": [],
        });
        if let Some(text) = text {
            expected["text"] = json!(text);
        }
        assert_eq!(told::<Value>(&answer, 200), expected);
        told::<RegistryOutcome>(&answer, 200);
    }
    assert_eq!(clinic.records().await, before);
    assert_eq!(pending(&doctor, "?limit=1").await, [dose]);
}

#[tokio::test]
async fn an_answer_that_nobody_can_read_records_nothing() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let dose = dose(&clinic, json!({})).await.id;
    let before = clinic.records().await;
    let taken = answer_about(&[dose], AcknowledgementCode::Accepted, None);
    let unread = "That acknowledgement could not be read, so nothing was recorded as reported.";
    for (text, why) in [
        (
            "this is not an HL7 message",
            "A message must begin with MSH.",
        ),
        (
            "MSH|^~\\&|IIS|T||S|20260815||ACK^V04^ACK|A|P|2.5.1",
            "This message has no MSA segment.",
        ),
    ] {
        let answer = with(taken.clone(), json!({ "acknowledgement": text }));
        let answer = doctor.post(path::REGISTRY_ACKNOWLEDGEMENT, &answer).await;
        assert_eq!(refused(&answer, 400).detail, format!("{unread} {why}"));
    }
    for (fields, place) in [
        (json!({ "acknowledgement": "" }), "acknowledgement"),
        (
            json!({ "acknowledgement": "|".repeat(1_000_001) }),
            "acknowledgement",
        ),
        (json!({ "immunisationIds": [] }), "immunisationIds"),
        (
            json!({ "immunisationIds": vec![NOBODY; 201] }),
            "immunisationIds",
        ),
        (json!({ "reportedAt": "2026-08-15" }), "reportedAt"),
    ] {
        let answer = with(taken.clone(), fields);
        let answer = doctor.post(path::REGISTRY_ACKNOWLEDGEMENT, &answer).await;
        let issues = refused(&answer, 422).errors;
        let places: Vec<_> = issues.iter().map(|issue| issue.path.as_str()).collect();
        assert_eq!(places, [place], "{answer}");
    }
    assert_eq!(clinic.records().await, before);
}

#[tokio::test]
async fn an_answer_counts_whatever_number_it_quotes() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let dose = dose(&clinic, json!({})).await.id;
    // Nothing that can be made shorter, so that it is as long in an index as it is here.
    let long: String = (0..300)
        .map(|_| Uuid::now_v7().simple().to_string())
        .collect();
    let answer = answer_about(&[dose], AcknowledgementCode::Accepted, None);
    let text = answer["acknowledgement"].as_str().unwrap();
    let text = text.replace("MSG-000114", &long);
    let answer = with(answer, json!({ "acknowledgement": text }));
    let answer = doctor.post(path::REGISTRY_ACKNOWLEDGEMENT, &answer).await;
    says(&answer, 200, &json!({ "reported": [dose] }));
    let mut trail = clinic.demo.trail().await.unwrap();
    trail.retain(|entry| entry.target_type == "RegistryMessage");
    let numbers: Vec<_> = trail
        .iter()
        .map(|entry| entry.target_id.as_deref())
        .collect();
    assert_eq!(numbers, [long.get(..64)]);
}

#[tokio::test]
async fn an_answer_that_comes_twice_changes_nothing_but_the_time() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let dose = dose(&clinic, json!({})).await.id;
    let first = answer_about(&[dose], AcknowledgementCode::Accepted, Some("Recorded."));
    let second = with(
        first.clone(),
        json!({ "reportedAt": "2026-08-16T10:00:00.000Z" }),
    );
    for (answer, at) in [(first, "2026-08-15"), (second, "2026-08-16")] {
        let answer = doctor.post(path::REGISTRY_ACKNOWLEDGEMENT, &answer).await;
        says(
            &answer,
            200,
            &json!({ "reported": [dose], "text": "Recorded." }),
        );
        let at: Instant = format!("{at}T10:00:00.000Z").parse().unwrap();
        assert_eq!(reported(&clinic, &[dose]).await, [Some(at)]);
    }
}

/// The registry has what the record said when the message was made. Nobody would tell it of the change.
#[tokio::test]
async fn a_dose_that_was_changed_on_the_way_waits_for_the_next_message() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let mut doses = Vec::new();
    // It was told at ten.
    for changed in ["09:59:59.999Z", "10:00:00.000Z", "10:00:00.001Z"] {
        let changed: Instant = format!("2026-08-15T{changed}").parse().unwrap();
        let more = json!({ "updatedAt": changed });
        doses.push(dose(&clinic, more).await.id);
    }
    let answer = answer_about(&doses, AcknowledgementCode::Accepted, None);
    for _ in 0..2 {
        // The same answer can be recorded again.
        let told = doctor.post(path::REGISTRY_ACKNOWLEDGEMENT, &answer).await;
        says(&told, 200, &json!({ "reported": doses[..2] }));
        let left = pending(&doctor, "?limit=500").await;
        let waits: Vec<_> = doses.iter().map(|dose| left.contains(dose)).collect();
        assert_eq!(waits, [false, false, true]);
    }
}

/// A registry that does not know a code leaves it out, or turns the whole message away.
#[tokio::test]
async fn how_and_where_a_dose_was_given_is_said_in_the_codes_of_a_registry() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let (routes, sites) = (Some("HL70162"), Some("HL70163"));
    // What is recorded, and what the registry is told. The last one came from another program.
    let cases = [
        ("IM", "LD", ("IM", routes), ("LD", sites)),
        ("SQ", "RD", ("SC", routes), ("RD", sites)),
        ("IDINJ", "LA", ("ID", routes), ("LA", sites)),
        ("PO", "RA", ("PO", routes), ("RA", sites)),
        ("NASINHL", "LT", ("NS", routes), ("LT", sites)),
        ("NASINHLC", "RT", ("NS", routes), ("RT", sites)),
        ("IVINJ", "BN", ("IVINJ", None), ("BN", None)),
    ];
    for (route, site, told_route, told_site) in cases {
        let given = json!({ "routeCode": route, "siteCode": site });
        let given = dose(&clinic, given).await.id;
        let message = message(&doctor, &[given]).await;
        let [said] = &message.immunisations[..] else {
            panic!("{message:?}");
        };
        let code = |(code, system): (&str, Option<&str>)| {
            Some(CodedValue {
                code: code.to_owned(),
                display: None,
                system: system.map(str::to_owned),
            })
        };
        assert_eq!(
            (said.route.clone(), said.site.clone()),
            (code(told_route), code(told_site))
        );
    }
}
