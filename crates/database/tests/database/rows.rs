//! Writing rows, reading them back, and what is kept.

use std::{sync::Arc, time::Duration};

use chrono::NaiveDate;
use openrunic_database::{
    Error, Filter, Order,
    tables::{
        Table,
        practice::{Facility, Organisation, OrganisationMode, OrganisationStatus, Role, User},
        registration::{AdministrativeGender, Patient},
        scheduling::{Appointment, AppointmentStatus},
        stock::StockItem,
    },
    testing::OWNER,
};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::support::{Opened, ask, connect, new_patient};

const EVERYONE: fn() -> Filter = Filter::default;

#[tokio::test]
async fn a_new_row_is_complete() {
    let opened = Opened::new().await;
    let patient = &opened.patient;
    assert_eq!(patient.tenant_id, opened.id);
    assert_eq!(patient.id.get_version_num(), 7);
    assert_eq!(
        patient.birth_date,
        NaiveDate::from_ymd_opt(1994, 3, 2).unwrap()
    );
    // Left to the database.
    assert_eq!(patient.sex_at_birth, AdministrativeGender::Unknown);
    assert_eq!(patient.race_codes, [""; 0]);
    let age = patient
        .updated_at
        .signed_duration_since(*patient.created_at);
    assert!(age.abs() < chrono::Duration::seconds(30), "{age}");

    let found = opened
        .open()
        .await
        .find::<Patient>(&EVERYONE())
        .await
        .unwrap();
    assert_eq!(found.as_ref(), Some(patient));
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

/// A patient as somebody might mistake it for.
#[derive(Debug, Deserialize)]
struct Mistaken {
    #[expect(dead_code, reason = "it is only there to be read")]
    mrn: u32,
}

impl Table for Mistaken {
    const NAME: &'static str = "Patient";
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
}

/// Three patients to look for.
async fn three() -> Opened {
    let opened = Opened::new().await;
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
