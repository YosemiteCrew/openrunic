//! Writing rows, reading them back, and what is kept.

use std::{sync::Arc, time::Duration};

use jiff::{Timestamp, civil::date};
use openrunic_database::{
    Database, Error, Filter, Order, Practice,
    tables::{
        Table,
        care::{CarePlan, CareTeam, CareTeamParticipant, Device, Goal},
        clinical::{ClinicalNote, Encounter, Immunization, Observation},
        financial::{ChargeItem, Payment, Statement},
        forms::FormSubmission,
        inbox::Task,
        orders::Specimen,
        practice::{Facility, Organisation, OrganisationMode, OrganisationStatus, Role, User},
        records::BreakGlassGrant,
        registration::{AdministrativeGender, Patient, RelatedPerson},
        scheduling::{Appointment, AppointmentStatus, TelehealthVisit},
        stock::{StockItem, StockPosting},
    },
    testing::{self, APPLICATION, OWNER},
};
use openrunic_schema::{Day, Instant};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Opened, ask, ask_within, connect, connect_to, new_patient};

const EVERYONE: fn() -> Filter = Filter::default;

#[tokio::test]
async fn a_new_row_is_complete() {
    let opened = Opened::new().await;
    let patient = &opened.patient;
    assert_eq!(patient.tenant_id, opened.id);
    assert_eq!(patient.id.get_version_num(), 7);
    assert_eq!(patient.birth_date, Day::from(date(1994, 3, 2)));
    // Left to the database.
    assert_eq!(patient.sex_at_birth, AdministrativeGender::Unknown);
    assert_eq!(patient.race_codes, [""; 0]);
    let age = Instant::now().duration_since(*patient.created_at);
    assert!(age.abs() < jiff::SignedDuration::from_secs(30), "{age}");
    // So a row that was changed later can be told from one that never was.
    assert_eq!(patient.updated_at, patient.created_at);

    let found = opened
        .open()
        .await
        .find::<Patient>(&EVERYONE())
        .await
        .unwrap();
    assert_eq!(found.as_ref(), Some(patient));
}

/// A payment and what came of it later are read in the order of these times, so all of them are from one clock.
#[tokio::test]
async fn a_time_that_nobody_gave_is_the_one_at_which_the_row_was_made() {
    let opened = Opened::new().await;
    let open = opened.open().await;
    let row: Payment = open.insert(&json!({ "amountCents": 1 })).await.unwrap();
    assert_eq!(row.received_at, row.created_at);
    let given = "2026-08-17T09:30:00Z";
    let row = json!({ "amountCents": 1, "receivedAt": given });
    let row: Payment = open.insert(&row).await.unwrap();
    assert_eq!(json!(row.received_at), json!("2026-08-17T09:30:00.000Z"));
}

/// Nobody has to change a row that means "for ever" before this can read it, and reading it changes nothing either.
#[tokio::test]
async fn a_later_moment_than_the_last_one_is_read_as_the_last_one_and_stays_what_it_is() {
    let opened = Opened::new().await;
    let open = opened.open().await;
    let row = json!({
        "patientId": opened.patient.id,
        "balanceCents": 2_500,
        "holdUntil": "9999-12-31T23:59:59.999",
        "holdReason": "Disputed.",
    });
    let held: Statement = open.insert(&row).await.unwrap();
    assert_eq!(held.hold_until, Some(Timestamp::MAX.into()));
    let found = open.find::<Statement>(&EVERYONE()).await.unwrap();
    assert_eq!(found.as_ref(), Some(&held));
    let all = open.list::<Statement>(&EVERYONE(), &[], 0..50).await;
    assert_eq!(all.unwrap(), [held]);
    let change = json!({ "balanceCents": 2_000 });
    open.update::<Statement>(&EVERYONE(), &change)
        .await
        .unwrap();
    open.commit().await.unwrap();

    let kept = r#"SELECT "holdUntil" FROM "Statement""#;
    let kept = ask_within(&connect(APPLICATION).await, opened.id, kept).await;
    assert_eq!(kept.unwrap(), ["9999-12-31 23:59:59.999"]);
}

#[test]
fn identifiers_are_in_the_order_they_were_made_in() {
    let ids: Vec<Uuid> = (0..10_000).map(|_| Uuid::now_v7()).collect();
    assert!(ids.is_sorted_by(|earlier, later| earlier < later));
    let (seconds, _) = ids[0].get_timestamp().unwrap().to_unix();
    let age = Timestamp::now().as_second() - i64::try_from(seconds).unwrap();
    assert!((0..30).contains(&age), "{age}");
}

#[tokio::test]
async fn a_practice_is_a_row_of_its_own() {
    let opened = Opened::new().await;
    let practice: Organisation = opened
        .open()
        .await
        .find(&EVERYONE())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(practice.id, opened.id);
    assert_eq!(practice.mode, OrganisationMode::SelfHost);
    assert_eq!(practice.status, OrganisationStatus::Active);
}

#[tokio::test]
async fn a_row_goes_to_the_practice_that_is_open_whatever_it_says() {
    let opened = Opened::new().await;
    let mut row = new_patient("OR-1");
    let id = Uuid::now_v7();
    row["tenantId"] = json!(Uuid::now_v7());
    row["id"] = json!(id);
    row["updatedAt"] = json!("2020-01-01T00:00:00.000Z");
    let patient: Patient = opened.open().await.insert(&row).await.unwrap();
    assert_eq!(patient.tenant_id, opened.id);
    // What it may say for itself is kept.
    assert_eq!(patient.id, id);
    assert_eq!(patient.updated_at.to_string(), "2020-01-01T00:00:00.000Z");
}

#[tokio::test]
async fn a_change_is_made_to_what_it_names_and_nothing_else() {
    let opened = Opened::new().await;
    let open = opened.open().await;
    let other: Patient = open.insert(&new_patient("OR-2")).await.unwrap();
    let theirs = Filter::default().is("id", opened.patient.id);

    let change = json!({ "preferredName": "Tess", "email": "tess@example.com" });
    let changed: Vec<Patient> = open.update(&theirs, &change).await.unwrap();
    let [changed] = changed.as_slice() else {
        panic!("{} rows changed", changed.len());
    };
    assert!(changed.updated_at > opened.patient.updated_at);
    let expected = Patient {
        preferred_name: Some("Tess".to_owned()),
        email: Some("tess@example.com".to_owned()),
        updated_at: changed.updated_at,
        ..opened.patient.clone()
    };
    assert_eq!(*changed, expected);

    // Null empties a field, and what is left out stays.
    let changed: Vec<Patient> = open
        .update(&theirs, &json!({ "preferredName": null }))
        .await
        .unwrap();
    assert_eq!(changed[0].preferred_name, None);
    assert_eq!(changed[0].email, expected.email);

    let untouched = Filter::default().is("id", other.id);
    assert_eq!(open.find::<Patient>(&untouched).await.unwrap(), Some(other));
    let nobody = Filter::default().is("id", Uuid::now_v7());
    assert_eq!(open.update::<Patient>(&nobody, &change).await.unwrap(), []);
}

#[tokio::test]
async fn nothing_is_kept_until_it_is_committed() {
    let opened = Opened::new().await;
    let open = opened.open().await;
    open.insert::<Patient>(&new_patient("OR-2")).await.unwrap();
    assert_eq!(open.count::<Patient>(&EVERYONE()).await.unwrap(), 2);
    assert_eq!(
        opened
            .open()
            .await
            .count::<Patient>(&EVERYONE())
            .await
            .unwrap(),
        1
    );
    drop(open);
    assert_eq!(
        opened
            .open()
            .await
            .count::<Patient>(&EVERYONE())
            .await
            .unwrap(),
        1
    );

    let open = opened.open().await;
    open.insert::<Patient>(&new_patient("OR-2")).await.unwrap();
    open.commit().await.unwrap();
    assert_eq!(
        opened
            .open()
            .await
            .count::<Patient>(&EVERYONE())
            .await
            .unwrap(),
        2
    );
}

#[tokio::test]
async fn a_connection_is_clean_when_the_next_one_gets_it() {
    let opened = Opened::new().await;
    let another = Opened::new().await;
    // Ten connections are all there are, so letting go of more than that shows whether each one
    // comes back, and comes back without what was done with it.
    for round in 0..25 {
        let open = opened.open().await;
        open.insert::<Patient>(&new_patient(&format!("OR-{round}")))
            .await
            .unwrap();
        drop(open);
        let theirs = opened.database.practice(another.id).await.unwrap();
        let seen: Vec<Patient> = theirs.list(&EVERYONE(), &[], 0..9).await.unwrap();
        assert_eq!(
            seen.as_slice(),
            std::slice::from_ref(&another.patient),
            "round {round}"
        );
    }
    assert_eq!(
        opened
            .open()
            .await
            .count::<Patient>(&EVERYONE())
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn somebody_who_goes_away_in_the_middle_leaves_nothing_behind() {
    let opened = Arc::new(Opened::new().await);
    for delay in [0, 1, 2, 5, 10] {
        let task = tokio::spawn({
            let opened = Arc::clone(&opened);
            async move {
                let open = opened.open().await;
                loop {
                    let patient = new_patient(&Uuid::now_v7().to_string());
                    open.insert::<Patient>(&patient).await.unwrap();
                }
            }
        });
        tokio::time::sleep(Duration::from_millis(delay)).await;
        task.abort();
        let _ = task.await;
    }
    assert_eq!(
        opened
            .open()
            .await
            .count::<Patient>(&EVERYONE())
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn nothing_can_be_kept_after_something_failed() {
    let opened = Opened::new().await;
    let open = opened.open().await;
    open.insert::<Patient>(&new_patient("OR-2")).await.unwrap();
    let error = open
        .insert::<Patient>(&json!({ "mrn": "OR-3" }))
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("violates not-null constraint"),
        "{error}"
    );
    let error = open.commit().await.unwrap_err();
    assert!(
        error.to_string().contains("current transaction is aborted"),
        "{error}"
    );
    assert_eq!(
        opened
            .open()
            .await
            .count::<Patient>(&EVERYONE())
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn a_row_that_is_there_already_is_told_from_other_failures() {
    let opened = Opened::new().await;
    let twice = opened
        .open()
        .await
        .insert::<Patient>(&new_patient("OR-100482"))
        .await;
    let twice = twice.unwrap_err();
    assert_eq!(twice.taken(), Some("Patient_tenantId_mrn_key"));
    assert!(!twice.unfit());
    // The record number is somebody's, so it is not in the message.
    assert!(
        !format!("{twice} {twice:?}").contains("OR-100482"),
        "{twice}"
    );

    let incomplete = opened
        .open()
        .await
        .insert::<Patient>(&json!({ "mrn": "OR-3" }))
        .await;
    assert_eq!(incomplete.unwrap_err().taken(), None);
    let nowhere = opened
        .open()
        .await
        .insert::<Patient>(&json!(["OR-3"]))
        .await
        .unwrap_err();
    assert_eq!(nowhere.taken(), None);
    assert!(matches!(nowhere, Error::Unreadable(_)), "{nowhere}");
}

/// What refuses it is a trigger, and that has no constraint to name.
#[tokio::test]
async fn an_emergency_that_was_declared_already_is_told_from_other_failures_too() {
    let opened = Opened::new().await;
    let open = opened.open().await;
    let user = json!({ "email": "a@example.com", "givenName": "Testy", "familyName": "Readerson" });
    let user: User = open.insert(&user).await.unwrap();
    let emergency = json!({
        "userId": user.id,
        "patientId": opened.patient.id,
        "reason": "Collapsed in reception.",
        "expiresAt": "2099-01-01T00:00:00.000Z",
    });
    open.insert::<BreakGlassGrant>(&emergency).await.unwrap();
    let twice = open.insert::<BreakGlassGrant>(&emergency).await;
    assert_eq!(twice.unwrap_err().taken(), Some(""));
}

/// A patient as somebody might mistake it for.
#[derive(Debug, Deserialize)]
struct Mistaken {
    #[expect(dead_code, reason = "it is only there to be read")]
    mrn: u32,
}

impl Table for Mistaken {
    const NAME: &str = "Patient";
}

#[tokio::test]
async fn a_row_that_is_not_what_it_should_be_is_not_repeated() {
    let opened = Opened::new().await;
    let error = opened
        .open()
        .await
        .find::<Mistaken>(&EVERYONE())
        .await
        .unwrap_err();
    assert!(matches!(error, Error::Unreadable(_)), "{error}");
    let (error, printed) = (error.to_string(), format!("{error:?}"));
    assert!(
        error.starts_with("a row is not what it should be, at 1:"),
        "{error}"
    );
    assert_eq!(printed, error);
}

#[tokio::test]
async fn a_connection_that_was_cut_is_not_given_to_anybody_else() {
    let opened = Opened::new().await;
    let (administrator, open) = (connect(OWNER).await, opened.open().await);
    // What it did last was to say which practice it is for, so it can be found by that.
    let cut = format!(
        "SET ROLE NONE; SELECT pg_terminate_backend(pid) FROM pg_stat_activity
            WHERE query LIKE 'BEGIN;%{}%' AND pid <> pg_backend_pid()",
        opened.id
    );
    assert_eq!(
        ask(&administrator, &cut).await.unwrap(),
        [Some("t".to_owned())]
    );
    let error = open.count::<Patient>(&EVERYONE()).await.unwrap_err();
    assert_eq!(error.taken(), None);
    assert!(matches!(error, Error::Refused(_)), "{error}");
    // There is nothing more to be had from it, and that is said as well.
    let error = open.count::<Patient>(&EVERYONE()).await.unwrap_err();
    assert_eq!(
        error.to_string(),
        "the connection to the database failed: connection closed"
    );
    drop(open);
    assert_eq!(
        opened
            .open()
            .await
            .count::<Patient>(&EVERYONE())
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn one_of_two_that_add_the_same_row_at_once_is_refused() {
    let opened = Opened::new().await;
    let add = async || {
        let open = opened.open().await;
        let user = json!({
            "email": "contested@clinic.invalid",
            "givenName": "Testy",
            "familyName": "Readerson",
        });
        open.insert::<User>(&user).await?;
        open.commit().await
    };
    let (first, second) = tokio::join!(add(), add());
    assert_ne!(first.is_ok(), second.is_ok());
    let refused = first.and(second).unwrap_err();
    assert_eq!(refused.taken(), Some("User_tenantId_email_key"));
    assert_eq!(
        opened
            .open()
            .await
            .count::<User>(&EVERYONE())
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn a_value_the_database_cannot_use_is_not_repeated() {
    let opened = Opened::new().await;
    let mut row = new_patient("OR-2");
    row["birthDate"] = json!("the day Testina was born");
    let error = opened
        .open()
        .await
        .insert::<Patient>(&row)
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), "the database refused a value (22007)");
    assert_eq!(format!("{error:?}"), error.to_string());
    assert!(error.unfit());
}

/// Adds the row with each of these changes to it, which the rule of that name has to refuse. The
/// ones without a name are accepted.
async fn keeps_to<T: Table>(opened: &Opened, mut row: Value, changes: Value) {
    let plain = row.clone();
    for change in changes.as_array().unwrap() {
        let (rule, fields) = (change[0].as_str().unwrap(), change[1].as_object().unwrap());
        row.clone_from(&plain);
        row.as_object_mut().unwrap().extend(fields.clone());
        let Err(refused) = opened.open().await.insert::<T>(&row).await else {
            assert_eq!(rule, "", "{change}");
            continue;
        };
        let expected = format!("violates check constraint \"{rule}\" (23514)");
        let said = refused.to_string();
        assert!(said.ends_with(&expected), "{change}: {said}");
        assert!(refused.unfit());
    }
}

/// Nothing reads these from outside yet, so what a table itself refuses is all that is refused.
#[tokio::test]
async fn a_row_that_makes_no_sense_is_refused_by_its_table() {
    let opened = Opened::new().await;
    let patient = opened.patient.id;
    let open = opened.open().await;
    let user = json!({ "email": "a@example.com", "givenName": "Testy", "familyName": "Readerson" });
    let user = open.insert::<User>(&user).await.unwrap().id;
    let mother = json!({ "patientId": patient, "relationshipCode": "MTH",
                         "givenName": "Marta", "familyName": "Patientsson" });
    let mother = open.insert::<RelatedPerson>(&mother).await.unwrap().id;
    let team = json!({ "patientId": patient });
    let team = open.insert::<CareTeam>(&team).await.unwrap().id;
    open.commit().await.unwrap();

    let goal = json!({ "patientId": patient, "description": "HbA1c below 7%" });
    let changes = json!([
        ["", {}],
        ["", { "targetValue": 7, "targetUnit": "%" }],
        ["", { "targetLow": 110, "targetHigh": 130, "targetUnit": "mm[Hg]" }],
        ["", { "targetLow": 7, "targetHigh": 7, "targetUnit": "%" }],
        // Whoever reads one of the two gets another answer than whoever reads the other.
        ["Goal_target_value_or_range",
            { "targetValue": 7, "targetLow": 6, "targetHigh": 8, "targetUnit": "%" }],
        ["Goal_target_range_ordered",
            { "targetLow": 130, "targetHigh": 110, "targetUnit": "mm[Hg]" }],
        // Below seven of what?
        ["Goal_target_needs_unit", { "targetValue": 7 }],
        ["Goal_target_needs_unit", { "targetLow": 110, "targetHigh": 130 }],
        ["Goal_description_not_blank", { "description": "   " }],
    ]);
    keeps_to::<Goal>(&opened, goal, changes).await;

    let device = json!({ "patientId": patient, "typeText": "Cardiac pacemaker" });
    let snomed = "http://snomed.info/sct";
    let changes = json!([
        // From a letter, as most older implants are.
        ["", {}],
        // From a scanner, which reads out more than anybody would type.
        ["", { "deviceIdentifier": "08717648200274", "udiCarrierHrf": "+".repeat(300) }],
        ["", { "typeCode": "14106009", "typeSystem": snomed }],
        ["Device_type_code_with_system", { "typeCode": "14106009" }],
        ["Device_type_code_with_system", { "typeSystem": snomed }],
        ["Device_type_text_not_blank", { "typeText": "   " }],
        ["Device_dates_ordered",
            { "manufactureDate": "2026-01-05", "expirationDate": "2025-01-05" }],
    ]);
    keeps_to::<Device>(&opened, device, changes).await;

    let plan = json!({ "patientId": patient, "narrative": "Continue metformin." });
    let changes = json!([
        ["", {}],
        ["CarePlan_narrative_not_blank", { "narrative": "   " }],
        ["CarePlan_period_ordered",
            { "periodStart": "2026-03-01T00:00:00Z", "periodEnd": "2026-02-01T00:00:00Z" }],
    ]);
    keeps_to::<CarePlan>(&opened, plan, changes).await;

    let member = json!({ "careTeamId": team, "patientId": patient, "roleCode": "207Q00000X",
                         "roleSystem": "http://nucc.org/provider-taxonomy" });
    // Each kind of member names somebody of that kind, and the patient is named by the team.
    let rule = "CareTeamParticipant_member_matches_type";
    let changes = json!([
        ["", { "memberType": "USER", "memberUserId": user }],
        ["", { "memberType": "RELATED_PERSON", "memberRelatedPersonId": mother }],
        ["", { "memberType": "PATIENT" }],
        [rule, { "memberType": "USER" }],
        [rule, { "memberType": "RELATED_PERSON" }],
        [rule, { "memberType": "USER", "memberUserId": user, "memberRelatedPersonId": mother }],
        [rule, { "memberType": "PATIENT", "memberUserId": user }],
    ]);
    keeps_to::<CareTeamParticipant>(&opened, member, changes).await;

    let emergency = json!({ "userId": user, "patientId": patient, "reason": "Collapsed.",
                            "grantedAt": "2026-08-17T15:00:00Z",
                            "expiresAt": "2026-08-17T16:00:00Z" });
    let changes = json!([
        ["", {}],
        ["BreakGlassGrant_reason_not_blank", { "reason": "   " }],
        ["BreakGlassGrant_window_ordered", { "expiresAt": "2026-08-17T14:00:00Z" }],
        // It would look as if somebody had been let in, and nobody ever was.
        ["BreakGlassGrant_window_ordered", { "expiresAt": "2026-08-17T15:00:00Z" }],
    ]);
    keeps_to::<BreakGlassGrant>(&opened, emergency, changes).await;
}

/// Three patients to look for. The first one is older than the others.
async fn three() -> Opened {
    let opened = Opened::new().await;
    // A moment is a thousandth of a second, and a row is written faster than that.
    while Instant::now() <= opened.patient.created_at {
        tokio::task::yield_now().await;
    }
    let open = opened.open().await;
    for (mrn, name, sex, email) in [
        ("AB_7", "Quux", "FEMALE", Some("quux@example.com")),
        ("ABC7", "O'Brien 100%", "MALE", None),
    ] {
        let mut patient = new_patient(mrn);
        patient["familyName"] = json!(name);
        patient["sexAtBirth"] = json!(sex);
        patient["email"] = json!(email);
        open.insert::<Patient>(&patient).await.unwrap();
    }
    open.commit().await.unwrap();
    opened
}

#[tokio::test]
async fn a_filter_finds_the_rows_it_describes() {
    let opened = three().await;
    let open = opened.open().await;
    let none: Option<&str> = None;
    let first = opened.patient.created_at;
    let filter = Filter::default;
    for (name, filter, expected) in [
        ("everything", filter(), "ABC7 AB_7 OR-100482"),
        ("text", filter().is("mrn", "ABC7"), "ABC7"),
        (
            "an identifier",
            filter().is("id", opened.patient.id),
            "OR-100482",
        ),
        (
            "an enum",
            filter().is("sexAtBirth", AdministrativeGender::Male),
            "ABC7",
        ),
        (
            "a day",
            filter().is("birthDate", "1994-03-02"),
            "ABC7 AB_7 OR-100482",
        ),
        ("a flag", filter().is("active", false), ""),
        ("nothing is not a value", filter().is("email", none), ""),
        ("a quote", filter().is("familyName", "O'Brien 100%"), "ABC7"),
        (
            "not asked",
            filter().maybe_is("mrn", none),
            "ABC7 AB_7 OR-100482",
        ),
        ("asked", filter().maybe_is("mrn", Some("AB_7")), "AB_7"),
        (
            "one of",
            filter().is_one_of("mrn", ["AB_7", "ABC7", "?"]),
            "ABC7 AB_7",
        ),
        ("one of none", filter().is_one_of("mrn", [""; 0]), ""),
        (
            "none of",
            filter().is_none_of("mrn", ["AB_7", "?"]),
            "ABC7 OR-100482",
        ),
        (
            "none of an empty column",
            filter().is_none_of("email", ["?"]),
            "AB_7",
        ),
        (
            "none of none",
            filter().is_none_of("email", [""; 0]),
            "AB_7",
        ),
        (
            "none of these, one of which is absent",
            filter().is_none_of("email", [none, Some("?")]),
            "AB_7",
        ),
        ("set", filter().is_set("email", true), "AB_7"),
        ("not set", filter().is_set("email", false), "ABC7 OR-100482"),
        ("after", filter().after("createdAt", first), "ABC7 AB_7"),
        (
            "from",
            filter().within("createdAt", Some(first), none),
            "ABC7 AB_7 OR-100482",
        ),
        ("until", filter().within("createdAt", none, Some(first)), ""),
        (
            "a window",
            filter().within("mrn", Some("AB"), Some("B")),
            "ABC7 AB_7",
        ),
        (
            "an open window",
            filter().within("mrn", none, none),
            "ABC7 AB_7 OR-100482",
        ),
        ("contains", filter().contains("familyName", "UU"), "AB_7"),
        (
            "contains no wildcard",
            filter().contains("mrn", "B_7"),
            "AB_7",
        ),
        (
            "contains a sign",
            filter().contains("familyName", "0%"),
            "ABC7",
        ),
        (
            "contains only a sign",
            filter().contains("familyName", "\\"),
            "",
        ),
        (
            "starts with",
            filter().starts_with("familyName", "q"),
            "AB_7",
        ),
        (
            "does not start with",
            filter().starts_with("familyName", "uux"),
            "",
        ),
        (
            "starts with no wildcard",
            filter().starts_with("mrn", "_"),
            "",
        ),
        (
            "either",
            filter().either([
                filter().is("mrn", "AB_7"),
                filter().contains("familyName", "brien"),
            ]),
            "ABC7 AB_7",
        ),
        ("either of none", filter().either([]), ""),
        (
            "words in several columns",
            filter().has_words(&["familyName", "email", "mrn"], "example.COM,  qu"),
            "AB_7",
        ),
        (
            "words of which one is nowhere",
            filter().has_words(&["familyName", "mrn"], "brien, quux"),
            "",
        ),
        (
            "no words",
            filter().has_words(&["familyName"], " , "),
            "ABC7 AB_7 OR-100482",
        ),
        (
            "either of anything",
            filter().either([filter()]),
            "ABC7 AB_7 OR-100482",
        ),
        (
            "either, and more",
            filter()
                .either([filter().is("mrn", "AB_7"), filter().is("mrn", "ABC7")])
                .is_set("email", false),
            "ABC7",
        ),
        (
            "both",
            filter().is("mrn", "AB_7").is("sexAtBirth", "MALE"),
            "",
        ),
    ] {
        let found: Vec<Patient> = open
            .list(&filter, &[Order::Rising("mrn")], 0..9)
            .await
            .unwrap();
        let mut found: Vec<_> = found.iter().map(|patient| patient.mrn.as_str()).collect();
        found.sort_unstable();
        assert_eq!(found.join(" "), expected, "{name}");
        let count = open.count::<Patient>(&filter).await.unwrap();
        assert_eq!(count, found.len() as u64, "{name}");
    }
}

#[tokio::test]
async fn a_filter_can_name_any_text_and_any_number_of_them() {
    let opened = Opened::new().await;
    let open = opened.open().await;
    let odd = r#"{a,"b\ NULL}"#;
    open.insert::<Patient>(&new_patient(odd)).await.unwrap();
    let count = async |filter: Filter| open.count::<Patient>(&filter).await.unwrap();
    let texts = [odd, "NULL", ""];
    assert_eq!(count(EVERYONE().is_one_of("mrn", texts)).await, 1);
    assert_eq!(count(EVERYONE().is_none_of("mrn", texts)).await, 1);

    // A statement has room for fewer values than this.
    let many = || (0..70_000).map(|_| Uuid::now_v7());
    let with_one = many().chain([opened.patient.id]);
    assert_eq!(count(EVERYONE().is_one_of("id", with_one)).await, 1);
    assert_eq!(count(EVERYONE().is_none_of("id", many())).await, 2);
}

#[tokio::test]
async fn a_list_is_in_order_and_in_parts() {
    let opened = three().await;
    let open = opened.open().await;
    let list = async |order: &[Order], range| {
        let found: Vec<Patient> = open.list(&EVERYONE(), order, range).await.unwrap();
        let found: Vec<_> = found.into_iter().map(|patient| patient.mrn).collect();
        found.join(" ")
    };
    // By age when nothing else is asked, because identifiers are made in order.
    assert_eq!(list(&[], 0..9).await, "OR-100482 AB_7 ABC7");
    assert_eq!(
        list(&[Order::Falling("sexAtBirth")], 0..9).await,
        "OR-100482 ABC7 AB_7"
    );
    // The same day for all three, so the identifier decides.
    assert_eq!(
        list(&[Order::Rising("birthDate")], 0..9).await,
        "OR-100482 AB_7 ABC7"
    );
    // What is empty comes last going up and first going down.
    let up = [Order::Rising("email"), Order::Falling("familyName")];
    assert_eq!(list(&up, 0..9).await, "AB_7 OR-100482 ABC7");
    let down = [Order::Falling("email"), Order::Rising("familyName")];
    assert_eq!(list(&down, 0..9).await, "ABC7 OR-100482 AB_7");

    assert_eq!(list(&[], 0..1).await, "OR-100482");
    assert_eq!(list(&[], 1..3).await, "AB_7 ABC7");
    assert_eq!(list(&[], 3..9).await, "");
    assert_eq!(list(&[], 2..2).await, "");
}

/// Such as a goal without a date, which is more urgent than any with one.
#[tokio::test]
async fn what_has_nothing_in_the_column_can_be_the_smallest() {
    let opened = three().await;
    let open = opened.open().await;
    for (mrn, name) in [("AB_7", "Ada"), ("ABC7", "Bea")] {
        let this = Filter::default().is("mrn", mrn);
        let change = json!({ "preferredName": name });
        open.update::<Patient>(&this, &change).await.unwrap();
    }
    for (order, expected) in [
        (
            Order::EmptyThenRising("preferredName"),
            "OR-100482 AB_7 ABC7",
        ),
        (
            Order::FallingThenEmpty("preferredName"),
            "ABC7 AB_7 OR-100482",
        ),
    ] {
        let found: Vec<Patient> = open.list(&EVERYONE(), &[order], 0..9).await.unwrap();
        let found: Vec<_> = found.iter().map(|patient| patient.mrn.as_str()).collect();
        assert_eq!(found.join(" "), expected, "{order:?}");
    }
}

/// That is most of the work, and a practice can have a hundred thousand patients.
#[tokio::test]
async fn only_the_rows_that_are_asked_for_are_written_as_json() {
    let address = testing::empty().await.unwrap();
    let database = Database::at(&address).unwrap();
    database.migrate(APPLICATION).await.unwrap();
    let client = connect_to(&address).await;
    // A column that counts how often it is written as JSON.
    let counted = r#"CREATE TYPE counted AS ENUM ('it');
        CREATE SEQUENCE written;
        CREATE FUNCTION written(counted) RETURNS json LANGUAGE sql
            AS $$ SELECT to_json(nextval('written')) $$;
        CREATE CAST (counted AS json) WITH FUNCTION written(counted);
        ALTER TABLE "Patient" ADD COLUMN "counted" counted NOT NULL DEFAULT 'it'"#;
    client.batch_execute(counted).await.unwrap();
    let id = testing::practice(&database).await.unwrap();
    let open = database.practice(id).await.unwrap();
    for mrn in ["OR-1", "OR-2", "OR-3"] {
        open.insert::<Patient>(&new_patient(mrn)).await.unwrap();
    }
    client
        .batch_execute("SELECT setval('written', 1)")
        .await
        .unwrap();
    let last = [Order::Falling("mrn")];
    let last: Vec<Patient> = open.list(&EVERYONE(), &last, 0..1).await.unwrap();
    assert_eq!(last[0].mrn, "OR-3");
    let written = ask(&client, "SELECT last_value FROM written").await;
    assert_eq!(written.unwrap(), [Some("2".to_owned())]);
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn a_column_that_is_not_there_is_an_error() {
    let opened = Opened::new().await;
    let odd = Filter::default().is("mrn\" OR \"mrn", "OR-100482");
    let error = opened.open().await.find::<Patient>(&odd).await.unwrap_err();
    assert!(error.to_string().contains("(42703)"), "{error}");
    let error = opened
        .open()
        .await
        .insert::<Role>(&json!({ "a\"b": 1 }))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("(42703)"), "{error}");
}

#[tokio::test]
async fn numbers_moments_and_documents_come_back_as_they_went() {
    let opened = Opened::new().await;
    let open = opened.open().await;
    let item = json!({ "sku": "GLV-M", "name": "Gloves", "unit": "each", "reorderLevel": 0.1 });
    let item: StockItem = open.insert(&item).await.unwrap();
    assert_eq!(item.reorder_level, Some(0.1));

    let facility = json!({ "name": "Main street", "code": "MAIN" });
    let facility: Facility = open.insert(&facility).await.unwrap();
    let user = json!({ "email": "a@example.com", "givenName": "Testy", "familyName": "Carer" });
    let provider: User = open.insert(&user).await.unwrap();
    let rule = json!({ "every": 0.1, "until": null, "big": 9_007_199_254_740_993_i64, "\u{1f600}": ["\"\\\n"] });
    let appointment = json!({
        "facilityId": facility.id,
        "providerId": provider.id,
        "typeCode": "FU",
        "typeDisplay": "Follow-up",
        "start": "2026-08-17T07:30:00.125Z",
        "end": "2026-08-17T08:00:00Z",
        "durationMinutes": 30,
        "status": AppointmentStatus::CheckedIn,
        "recurrenceRule": rule,
    });
    let appointment: Appointment = open.insert(&appointment).await.unwrap();
    assert_eq!(appointment.start.to_string(), "2026-08-17T07:30:00.125Z");
    assert_eq!(appointment.status, AppointmentStatus::CheckedIn);
    assert_eq!(appointment.recurrence_rule, Some(rule));
}

/// Two people take the last chair in a waiting room. The second has to see that it is gone.
#[tokio::test]
async fn a_row_that_is_held_waits_for_nobody_but_its_holder() {
    let opened = Opened::new().await;
    let mrn = |mrn: &'static str| Filter::default().is("mrn", mrn);
    let first = opened.open().await;
    let held: Patient = first.hold(&mrn("OR-100482")).await.unwrap().unwrap();
    assert_eq!(held, opened.patient);
    assert_eq!(first.hold::<Patient>(&mrn("?")).await.unwrap(), None);

    // Reading does not wait, and neither does holding another row.
    let second = opened.open().await;
    let other: Patient = second.insert(&new_patient("OR-2")).await.unwrap();
    assert_eq!(second.hold(&mrn("OR-2")).await.unwrap(), Some(other));
    let unchanged: Patient = second.find(&mrn("OR-100482")).await.unwrap().unwrap();
    assert_eq!(unchanged.preferred_name, None);

    let waits = tokio::spawn(async move {
        let held: Option<Patient> = second.hold(&mrn("OR-100482")).await.unwrap();
        held.unwrap().preferred_name
    });
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!waits.is_finished());

    let change = json!({ "preferredName": "Tess" });
    first
        .update::<Patient>(&mrn("OR-100482"), &change)
        .await
        .unwrap();
    first.commit().await.unwrap();
    assert_eq!(waits.await.unwrap().as_deref(), Some("Tess"));
}

#[tokio::test]
async fn a_column_can_be_asked_for_by_itself() {
    let opened = three().await;
    let open = opened.open().await;
    let day = Filter::default().is("birthDate", "1994-03-02");
    let days: Vec<Day> = open.values::<Patient, _>("birthDate", &day).await.unwrap();
    assert_eq!(days, [Day::from(date(1994, 3, 2))]);

    let named = Filter::default().is_set("email", true);
    let emails: Vec<String> = open.values::<Patient, _>("email", &named).await.unwrap();
    assert_eq!(emails, ["quux@example.com"]);
    let every = open.values::<Patient, _>("email", &EVERYONE()).await;
    let mut every: Vec<Option<String>> = every.unwrap();
    every.sort_unstable();
    assert_eq!(every, [None, Some("quux@example.com".to_owned())]);
    // One practice never answers for another here either.
    let other = Opened::new().await;
    let ids: Vec<Uuid> = other
        .open()
        .await
        .values::<Patient, _>("id", &EVERYONE())
        .await
        .unwrap();
    assert_eq!(ids, [other.patient.id]);
}

#[test]
fn a_filter_says_which_values_it_names() {
    let names = |filter: Filter| filter.names("mrn").map(str::to_owned).collect::<Vec<_>>();
    let none: Option<&str> = None;
    assert_eq!(names(Filter::default()), [""; 0]);
    assert_eq!(names(Filter::default().is("mrn", "A").is("id", "B")), ["A"]);
    assert_eq!(names(Filter::default().is("mrn", none)), [""; 0]);
    let both = Filter::default()
        .is_one_of("mrn", ["A", "B"])
        .is("mrn", "C");
    assert_eq!(names(both), ["A", "B", "C"]);
    let others = Filter::default()
        .is_none_of("mrn", ["A"])
        .contains("mrn", "B")
        .after("mrn", "C")
        .is_set("mrn", true)
        .either([Filter::default().is("mrn", "D")]);
    assert_eq!(names(others), [""; 0]);
}

#[tokio::test]
async fn a_row_can_be_found_by_the_row_it_points_at() {
    let opened = Opened::new().await;
    let open = opened.open().await;
    let (facility, provider) = site_and_provider(&open).await;
    let mut visits = Vec::new();
    for day in [17, 18] {
        let start = format!("2026-08-{day}T07:30:00Z");
        let booked = booking(facility, provider, &start);
        let booked: Appointment = open.insert(&booked).await.unwrap();
        let visit = json!({
            "appointmentId": booked.id,
            "vendorId": "demo",
            "roomRef": format!("room-{day}"),
            "joinUrl": "https://video.example.org/room",
            "scheduledStart": start,
            "expiresAt": start,
        });
        visits.push(open.insert::<TelehealthVisit>(&visit).await.unwrap());
    }

    let later = Filter::default().after("start", "2026-08-17T12:00:00.000Z");
    let theirs = Filter::default().whose::<Appointment>("appointmentId", later.clone());
    let found: Vec<TelehealthVisit> = open.list(&theirs, &[], 0..9).await.unwrap();
    assert_eq!(found, visits[1..]);
    // The condition is about the appointment, so it goes together with others about the visit.
    let both = theirs.is("roomRef", "room-17");
    assert_eq!(open.count::<TelehealthVisit>(&both).await.unwrap(), 0);
    let nobody = later.is("providerId", Uuid::now_v7());
    let nobody = Filter::default().whose::<Appointment>("appointmentId", nobody);
    assert_eq!(open.count::<TelehealthVisit>(&nobody).await.unwrap(), 0);
    let every = Filter::default().whose::<Appointment>("appointmentId", EVERYONE());
    assert_eq!(open.count::<TelehealthVisit>(&every).await.unwrap(), 2);
    // Only the visit has such a column. So this is a mistake, and not one more condition on it.
    let mistaken = Filter::default().is("roomRef", "room-17");
    let mistaken = Filter::default().whose::<Appointment>("appointmentId", mistaken);
    let error = open.count::<TelehealthVisit>(&mistaken).await.unwrap_err();
    assert!(error.to_string().contains("(42703)"), "{error}");
}

#[tokio::test]
async fn a_row_can_be_found_because_of_what_stands_beside_a_number() {
    let opened = Opened::new().await;
    let open = opened.open().await;
    for (name, number, low, code) in [
        ("above", 3.6, Some(3.5), Some("\u{a0}HH\t")),
        ("at", 3.5, Some(3.5), Some("HH")),
        ("below", 3.4, Some(3.5), Some("H H")),
        ("open", 3.4, None, None),
        ("small", 9.9, Some(3.5), Some("hh")),
    ] {
        let value = json!({
            "patientId": opened.patient.id,
            "category": "LABORATORY",
            "code": "2823-3",
            "display": name,
            "effectiveAt": "2026-08-12T08:00:00.000Z",
            "valueNumber": number,
            "referenceLow": low,
            "interpretationCode": code,
        });
        open.insert::<Observation>(&value).await.unwrap();
    }
    let found = async |filter: Filter| {
        let order = [Order::Rising("display")];
        let found: Vec<Observation> = open.list(&filter, &order, 0..9).await.unwrap();
        let names = found.into_iter().map(|value| value.display);
        names.collect::<Vec<_>>()
    };
    let beside = |operator| Filter::default().beside("valueNumber", operator, "referenceLow");
    assert_eq!(found(beside("<")).await, ["below"]);
    assert_eq!(found(beside("=")).await, ["at"]);
    let coded = Filter::default().is_one_of_trimmed("interpretationCode", ["HH", "LL"]);
    assert_eq!(found(coded.clone()).await, ["above", "at"]);
    // Where nothing stands there is nothing to compare, so these are among the others both times.
    let others = Filter::default().except(beside("<"));
    assert_eq!(found(others).await, ["above", "at", "open", "small"]);
    let others = Filter::default().except(coded);
    assert_eq!(found(others).await, ["below", "open", "small"]);
}

#[tokio::test]
async fn rows_can_be_read_one_after_the_other() {
    let opened = Opened::new().await;
    let open = opened.open().await;
    for number in ["OR-100483", "OR-100484"] {
        open.insert::<Patient>(&new_patient(number)).await.unwrap();
    }
    let mut numbers = Vec::new();
    let look = |patient: Patient| {
        numbers.push(patient.mrn);
        Ok::<_, Error>(())
    };
    open.each(&EVERYONE(), look).await.unwrap();
    numbers.sort_unstable();
    assert_eq!(numbers, ["OR-100482", "OR-100483", "OR-100484"]);

    // Somebody who has seen enough is shown no more.
    let mut seen = 0;
    let look = |_: Patient| {
        seen += 1;
        Err(Error::Busy)
    };
    let error = open.each(&EVERYONE(), look).await.unwrap_err();
    assert!(matches!(error, Error::Busy), "{error}");
    assert_eq!(seen, 1);
    assert_eq!(open.count::<Patient>(&EVERYONE()).await.unwrap(), 3);
    let mistaken = Filter::default().is("roomRef", "room-17");
    let nobody = |_: Patient| Ok::<_, Error>(());
    let error = open.each(&mistaken, nobody).await.unwrap_err();
    assert!(error.to_string().contains("(42703)"), "{error}");
}

#[tokio::test]
async fn a_row_can_be_found_because_no_other_points_at_it() {
    let opened = Opened::new().await;
    let open = opened.open().await;
    let (facility, provider) = site_and_provider(&open).await;
    let mut booked = Vec::new();
    for day in [17, 18, 19] {
        let start = format!("2026-08-{day}T07:30:00Z");
        let appointment = booking(facility, provider, &start);
        let appointment: Appointment = open.insert(&appointment).await.unwrap();
        if day < 19 {
            let visit = json!({
                "appointmentId": appointment.id,
                "vendorId": "demo",
                "roomRef": format!("room-{day}"),
                "joinUrl": "https://video.example.org/room",
                "scheduledStart": start,
                "expiresAt": start,
            });
            open.insert::<TelehealthVisit>(&visit).await.unwrap();
        }
        booked.push(appointment.id);
    }

    let unnamed = async |visits: Filter| {
        let filter = Filter::default().unnamed_by::<TelehealthVisit>("appointmentId", visits);
        let order = [Order::Rising("start")];
        let found: Vec<Appointment> = open.list(&filter, &order, 0..9).await.unwrap();
        found
            .iter()
            .map(|appointment| appointment.id)
            .collect::<Vec<_>>()
    };
    let named = async |visits: Filter| {
        let filter = Filter::default().named_by::<TelehealthVisit>("appointmentId", visits);
        open.count::<Appointment>(&filter).await.unwrap()
    };
    assert_eq!(unnamed(EVERYONE()).await, booked[2..]);
    assert_eq!(named(EVERYONE()).await, 2);
    // Only the rows for which the condition holds count, and one that nothing names is always there.
    let first = Filter::default().is("roomRef", "room-17");
    assert_eq!(unnamed(first.clone()).await, booked[1..]);
    assert_eq!(named(first.clone()).await, 1);
    // The condition can go on to the row that the other one names.
    let later = Filter::default().after("start", "2026-08-17T12:00:00.000Z");
    let later = Filter::default().whose::<Appointment>("appointmentId", later);
    assert_eq!(unnamed(later).await, [booked[0], booked[2]]);
    // It goes together with others about the row itself.
    let both = Filter::default()
        .unnamed_by::<TelehealthVisit>("appointmentId", first)
        .is("id", booked[0]);
    assert_eq!(open.count::<Appointment>(&both).await.unwrap(), 0);
    // Only the appointment has such a column. So this is a mistake, and not one more condition on it.
    let mistaken = Filter::default().is("providerId", provider);
    let mistaken = Filter::default().unnamed_by::<TelehealthVisit>("appointmentId", mistaken);
    let error = open.count::<Appointment>(&mistaken).await.unwrap_err();
    assert!(error.to_string().contains("(42703)"), "{error}");
}

/// Postgres would take the first of these: there is such a provider, only not in this practice.
#[tokio::test]
async fn a_row_cannot_point_at_one_of_another_practice() {
    let opened = Opened::new().await;
    let elsewhere = Opened::new().await;
    let there = elsewhere.open().await;
    let (_, stranger) = site_and_provider(&there).await;
    there.commit().await.unwrap();

    let open = opened.open().await;
    let (facility, provider) = site_and_provider(&open).await;
    let start = "2026-08-17T07:30:00Z";
    let theirs = booking(facility, stranger, start);
    let error = open.insert::<Appointment>(&theirs).await.unwrap_err();
    assert_eq!(error.dangling().unwrap(), ["providerId"]);
    assert_eq!(
        error.to_string(),
        "there is no such row as is named in providerId"
    );
    assert_eq!(error.taken(), None);

    let nowhere = booking(Uuid::now_v7(), Uuid::now_v7(), start);
    let error = open.insert::<Appointment>(&nowhere).await.unwrap_err();
    let mut columns = error.dangling().unwrap().to_vec();
    columns.sort_unstable();
    assert_eq!(columns, ["facilityId", "providerId"]);

    // Nothing was asked of the table yet, so the transaction goes on, and what is there is taken.
    let booked = booking(facility, provider, start);
    let booked: Appointment = open.insert(&booked).await.unwrap();
    let this = Filter::default().is("id", booked.id);
    let change = json!({ "providerId": stranger });
    let error = open.update::<Appointment>(&this, &change).await;
    assert_eq!(error.unwrap_err().dangling().unwrap(), ["providerId"]);
    let change = json!({ "patientId": opened.patient.id });
    let changed: Vec<Appointment> = open.update(&this, &change).await.unwrap();
    assert_eq!(changed[0].patient_id, Some(opened.patient.id));
}

/// How many rows there are about one visit says something about whoever came. How many there are at a site, or of a
/// clinician, does not.
#[tokio::test]
async fn a_question_about_one_record_is_told_from_one_about_many_people() {
    let opened = Opened::new().await;
    let open = opened.open().await;
    let one = Uuid::now_v7();
    let by = |column| Filter::default().is(column, one);
    let several = Filter::default().is_one_of("encounterId", [one, Uuid::now_v7()]);
    for (names, asked) in [
        (true, open.names_a_record::<ChargeItem>(&by("id")).await),
        (
            true,
            open.names_a_record::<ChargeItem>(&by("encounterId")).await,
        ),
        (true, open.names_a_record::<ChargeItem>(&several).await),
        (
            true,
            open.names_a_record::<TelehealthVisit>(&by("appointmentId"))
                .await,
        ),
        (true, open.names_a_record::<Task>(&by("subjectId")).await),
        (
            true,
            open.names_a_record::<StockPosting>(&by("prescriptionId"))
                .await,
        ),
        (
            true,
            open.names_a_record::<StockPosting>(&by("immunizationId"))
                .await,
        ),
        (false, open.names_a_record::<ChargeItem>(&EVERYONE()).await),
        (
            false,
            open.names_a_record::<ChargeItem>(&by("facilityId")).await,
        ),
        (
            false,
            open.names_a_record::<ChargeItem>(&by("renderingProviderId"))
                .await,
        ),
        (
            false,
            open.names_a_record::<Task>(&by("assigneeUserId")).await,
        ),
        (
            false,
            open.names_a_record::<StockPosting>(&by("stockItemId"))
                .await,
        ),
        (
            true,
            open.names_a_record::<ChargeItem>(&by("patientId")).await,
        ),
    ] {
        assert_eq!(asked.unwrap(), names);
    }
}

/// No foreign key says that this has to be a user, and a name that stands beside a dose or a note has to be
/// somebody's here.
#[tokio::test]
async fn a_colleague_who_is_named_works_in_this_practice() {
    let opened = Opened::new().await;
    let elsewhere = Opened::new().await;
    let there = elsewhere.open().await;
    let (_, stranger) = site_and_provider(&there).await;
    there.commit().await.unwrap();
    let open = opened.open().await;
    let (_, colleague) = site_and_provider(&open).await;
    open.commit().await.unwrap();

    // The rows lack everything else, so somebody of this practice gets as far as the table.
    macro_rules! compares {
        ($($table:ty: $column:literal),+) => {$(
            for (who, expected) in [
                (stranger, Some(vec![$column.to_owned()])),
                (Uuid::now_v7(), Some(vec![$column.to_owned()])),
                (colleague, None),
            ] {
                let row = json!({ $column: who });
                let error = opened.open().await.insert::<$table>(&row).await.unwrap_err();
                assert_eq!(error.dangling().map(<[String]>::to_vec), expected, "{error}");
            }
        )+};
    }
    compares!(
        ChargeItem: "supervisingProviderId",
        ClinicalNote: "cosignerId",
        FormSubmission: "completedByUserId",
        Immunization: "administeredById",
        Observation: "performerId",
        Specimen: "collectedById"
    );
}

/// Both are there, and in this practice, but what was done for one patient was not done at a visit of another.
#[tokio::test]
async fn a_row_in_a_chart_points_at_nothing_in_another() {
    let opened = Opened::new().await;
    let open = opened.open().await;
    let (facility, provider) = site_and_provider(&open).await;
    let mine = opened.patient.id;
    let other: Patient = open.insert(&new_patient("OR-2")).await.unwrap();
    let start = "2026-08-17T07:30:00Z";
    let visit = |patient: Uuid, booked: Option<Uuid>| {
        json!({
            "patientId": patient,
            "facilityId": facility,
            "providerId": provider,
            "startedAt": start,
            "appointmentId": booked,
        })
    };
    let theirs: Encounter = open.insert(&visit(other.id, None)).await.unwrap();
    let note = |patient: Uuid, author: Uuid| {
        json!({
            "patientId": patient,
            "encounterId": theirs.id,
            "authorId": author,
            "title": "Progress",
        })
    };
    let refused = async |row: Value, elsewhere: &[&str]| {
        let row = open.insert_in_chart::<ClinicalNote>(&row, Some(mine), elsewhere);
        let mut columns = row.await.unwrap_err().dangling().unwrap().to_vec();
        columns.sort_unstable();
        columns
    };
    assert_eq!(refused(note(mine, provider), &[]).await, ["encounterId"]);
    // Everything that is wrong is said at once, and what may lead elsewhere has to be there all the same.
    let nobody = Uuid::now_v7();
    let both = refused(note(mine, nobody), &[]).await;
    assert_eq!(both, ["authorId", "encounterId"]);
    let one = refused(note(mine, nobody), &["encounterId", "authorId"]).await;
    assert_eq!(one, ["authorId"]);

    let row = note(mine, provider);
    let taken = open.insert_in_chart::<ClinicalNote>(&row, Some(mine), &["encounterId"]);
    let taken = taken.await.unwrap();
    let row = note(other.id, provider);
    let theirs_too = open.insert_in_chart::<ClinicalNote>(&row, Some(other.id), &[]);
    theirs_too.await.unwrap();
    // A time that nobody has taken is in no chart.
    let free: Appointment = open
        .insert(&booking(facility, provider, start))
        .await
        .unwrap();
    let seen = visit(mine, Some(free.id));
    let seen = open.insert_in_chart::<Encounter>(&seen, Some(mine), &[]);
    seen.await.unwrap();

    // Only what changes is compared, so what is wrong already is in nobody's way.
    let this = Filter::default().is("id", taken.id);
    let change = json!({ "title": "Another" });
    let changed = open.update_in_chart::<ClinicalNote>(&this, &change, Some(mine), &[], &[]);
    assert_eq!(changed.await.unwrap()[0].encounter_id, theirs.id);
    let change = json!({ "encounterId": theirs.id, "cosignerId": nobody });
    let error = open.update_in_chart::<ClinicalNote>(&this, &change, Some(mine), &[], &[]);
    let error = error.await.unwrap_err();
    let mut columns = error.dangling().unwrap().to_vec();
    columns.sort_unstable();
    assert_eq!(columns, ["cosignerId", "encounterId"]);
    // What the row says already is no change of it.
    let known = ["cosignerId", "encounterId"];
    let changed = open.update_in_chart::<ClinicalNote>(&this, &change, Some(mine), &[], &known);
    let changed = changed.await.unwrap();
    assert_eq!(changed[0].cosigner_id, Some(nobody));
}

/// Both are there, but the member would be in the team of somebody else.
#[tokio::test]
async fn two_columns_that_do_not_go_together_are_told_apart_from_a_failure() {
    let opened = Opened::new().await;
    let open = opened.open().await;
    let other: Patient = open.insert(&new_patient("OR-2")).await.unwrap();
    let team = json!({ "patientId": opened.patient.id, "name": "Diabetes", "status": "ACTIVE" });
    let team: CareTeam = open.insert(&team).await.unwrap();
    let member = json!({
        "careTeamId": team.id,
        "patientId": other.id,
        "memberType": "PATIENT",
        "roleCode": "116154003",
        "roleSystem": "http://snomed.info/sct",
    });
    let error = open.insert::<CareTeamParticipant>(&member).await;
    let error = error.unwrap_err();
    assert_eq!(error.dangling().unwrap(), [""; 0], "{error}");
}

/// Where to book, and with whom.
async fn site_and_provider(open: &Practice) -> (Uuid, Uuid) {
    let facility = json!({ "name": "Main street", "code": "MAIN" });
    let facility: Facility = open.insert(&facility).await.unwrap();
    let user = json!({ "email": "a@example.com", "givenName": "Testy", "familyName": "Carer" });
    let user: User = open.insert(&user).await.unwrap();
    (facility.id, user.id)
}

fn booking(facility: Uuid, provider: Uuid, start: &str) -> Value {
    json!({
        "facilityId": facility,
        "providerId": provider,
        "typeCode": "FU",
        "typeDisplay": "Follow-up",
        "start": start,
        "end": start,
        "durationMinutes": 30,
    })
}
