//! Everybody who works with the software.

use openrunic_api_platform::{
    path,
    users::{UserAnswer, UserFacilityAnswer},
};
use openrunic_database::{
    Filter,
    tables::practice::{User, UserFacility},
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    column, entries, listed, only_at, only_entry_since, practice, refused, sites, told,
};

/// A clinician with everything that can be said about one.
fn testa() -> Value {
    json!({
        "email": "testa.newcomer@example.org",
        "givenName": "Testa",
        "familyName": "Newcomer",
        "credential": "NP",
        "npi": "1999999992",
        "dea": "TN0000000",
        "taxonomyCode": "363L00000X",
        "isProvider": true,
        "locale": "es-US",
        "status": "ACTIVE",
    })
}

/// The number to prescribe controlled medicines under is kept, and nobody is ever shown it.
#[tokio::test]
async fn a_user_is_added_with_all_that_is_known_about_them() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let before = entries(&demo).await;
    let answer = admin.post(path::USERS, &testa()).await;
    let added: Value = told(&answer, 201);
    let user: UserAnswer = answer.json().unwrap();
    assert_eq!(answer.header("location"), path::user(user.id));
    assert_eq!(
        added,
        json!({
            "id": user.id,
            "email": "testa.newcomer@example.org",
            "givenName": "Testa",
            "familyName": "Newcomer",
            "credential": "NP",
            "npi": "1999999992",
            "taxonomyCode": "363L00000X",
            "isProvider": true,
            "locale": "es-US",
            "status": "ACTIVE",
            "lastLoginAt": null,
            "createdAt": user.created_at,
            "updatedAt": user.updated_at,
        })
    );
    let entry = only_entry_since(&demo, before).await;
    assert_eq!(entry.action, "user.created");
    assert_eq!(entry.target_id, Some(user.id.to_string()));
    assert_eq!(entry.actor_id, admin.user.to_string());
    assert!(!json!(entry).to_string().contains("TN0000000"));
    assert_eq!(entry.metadata.unwrap()["isProvider"], true);

    let this_one = Filter::default().is("id", user.id);
    let dea = demo.rows::<User>(&this_one).await.unwrap().remove(0).dea;
    assert_eq!(dea.as_deref(), Some("TN0000000"));
    for address in [path::user(user.id), format!("{}?q=testa", path::USERS)] {
        let shown = admin.get(&address).await;
        assert_eq!(shown.status, 200, "{shown}");
        assert!(!shown.to_string().contains("TN0000000"), "{shown}");
        assert!(!shown.to_string().contains("dea"), "{shown}");
    }
}

#[tokio::test]
async fn a_name_and_an_address_are_enough() {
    let demo = practice().await;
    let new = json!({ "email": "a@example.org", "givenName": "A", "familyName": "B" });
    let user: UserAnswer = told(
        &demo.signed_in_as("admin").post(path::USERS, &new).await,
        201,
    );
    assert_eq!(json!(user.status), "INVITED");
    assert_eq!((user.locale.as_str(), user.is_provider), ("en-US", false));
    let nothing = (user.credential, user.npi, user.taxonomy_code);
    assert_eq!(nothing, (None, None, None));
}

/// The address says who somebody is, so two people cannot have the same one and nobody gets another one.
#[tokio::test]
async fn an_address_belongs_to_one_user_for_good() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let user: UserAnswer = told(&admin.post(path::USERS, &testa()).await, 201);
    assert_eq!(
        refused(&admin.post(path::USERS, &testa()).await, 409),
        ["A user with the email testa.newcomer@example.org already exists."]
    );
    let change = json!({ "email": "somebody.else@example.org" });
    let answer = admin.patch(&path::user(user.id), &change).await;
    assert_eq!(
        refused(&answer, 422),
        [
            "The request body failed validation.",
            ": Unrecognized key: \"email\""
        ]
    );
}

#[tokio::test]
async fn everything_that_is_wrong_with_a_user_is_said_at_once() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let new = json!({
        "email": "nobody",
        "givenName": "",
        "credential": "x".repeat(33),
        "locale": "e",
        "status": "GONE",
    });
    let answer = refused(&admin.post(path::USERS, &new).await, 422);
    let fields: Vec<_> = answer
        .iter()
        .skip(1)
        .map(|issue| issue.split(':').next().unwrap())
        .collect();
    assert_eq!(
        fields,
        [
            "email",
            "givenName",
            "familyName",
            "credential",
            "locale",
            "status"
        ]
    );
}

#[tokio::test]
async fn a_correction_changes_what_it_names_and_nothing_else() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let user: UserAnswer = told(&admin.post(path::USERS, &testa()).await, 201);
    let address = path::user(user.id);
    let before = entries(&demo).await;
    let change = json!({ "familyName": "Oldcomer", "status": "SUSPENDED", "dea": "TN1111111" });
    let changed: UserAnswer = told(&admin.patch(&address, &change).await, 200);
    let expected = UserAnswer {
        family_name: "Oldcomer".to_owned(),
        status: changed.status,
        updated_at: changed.updated_at,
        ..user
    };
    assert_eq!(changed, expected);
    assert_eq!(json!(changed.status), "SUSPENDED");
    assert_eq!(told::<UserAnswer>(&admin.get(&address).await, 200), changed);
    let entry = only_entry_since(&demo, before).await;
    assert_eq!(entry.action, "user.updated");
    assert!(!json!(entry).to_string().contains("TN1111111"));
    assert_eq!(
        refused(&admin.patch(&address, &json!({})).await, 422)[0],
        "The request body failed validation."
    );
}

#[tokio::test]
async fn a_list_finds_who_was_asked_for_and_sorts_them() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    for (given, family, email, status, sees_patients) in [
        ("Aa", "Zzz-Second", "listed.c@example.org", "ACTIVE", true),
        (
            "Bb",
            "Zzz-First",
            "listed.b@example.org",
            "SUSPENDED",
            false,
        ),
        (
            "Ab",
            "Zzz-Second",
            "listed.a@example.org",
            "SUSPENDED",
            true,
        ),
    ] {
        let new = json!({
            "givenName": given,
            "familyName": family,
            "email": email,
            "status": status,
            "isProvider": sees_patients,
        });
        told::<UserAnswer>(&admin.post(path::USERS, &new).await, 201);
    }
    let desk = demo.signed_in_as("front-desk");
    let named = async |query: &str| {
        let address = format!("{}?{query}", path::USERS);
        column(&desk, &address, "givenName").await.join(" ")
    };
    assert_eq!(named("q=listed.").await, "Bb Aa Ab");
    assert_eq!(named("q=LISTED.&order=desc").await, "Ab Aa Bb");
    assert_eq!(named("q=listed.&sort=email").await, "Ab Bb Aa");
    assert_eq!(named("q=listed.&sort=createdAt").await, "Aa Bb Ab");
    assert_eq!(named("q=listed.&status=SUSPENDED").await, "Bb Ab");
    assert_eq!(named("q=listed.&isProvider=true").await, "Aa Ab");
    assert_eq!(named("q=listed.&isProvider=false").await, "Bb");
    assert_eq!(named("q=zzz-first").await, "Bb");
    // A list writes a name the other way round and with a comma, and somebody copies it from there.
    for name in ["Zzz-First,%20Bb", "bb%20zzz-first", "%20Bb%20"] {
        assert_eq!(named(&format!("q={name}")).await, "Bb", "{name}");
    }
    assert_eq!(named("q=Bb%20Zzz-Second").await, "");
    assert_eq!(named("q=Zzz&pageSize=1&page=2").await, "Aa");
    let everybody = listed::<UserAnswer>(&desk, path::USERS).await;
    let there = demo.rows::<User>(&Filter::default()).await.unwrap().len();
    assert_eq!((everybody.len(), there > 3), (there, true));
    // The clinician picker has somebody in it besides those who were just added.
    assert!(named("isProvider=true").await.split(' ').count() > 2);
}

/// Whoever looks after one site sees who works there, and not where else those people are.
#[tokio::test]
async fn where_everybody_works_is_in_one_list() {
    let demo = practice().await;
    let [springfield, river] = sites(&demo).await;
    let mut people = Vec::new();
    for name in ["one", "two"] {
        let new = json!({
            "email": format!("{name}.newcomer@example.org"),
            "givenName": "Testa",
            "familyName": "Newcomer",
        });
        people.push(demo.insert::<User>(&new).await.unwrap().id);
    }
    let works = async |user: Uuid, site: Uuid, main: bool, at: &str| {
        let new = json!({
            "userId": user, "facilityId": site, "isPrimary": main, "createdAt": at,
        });
        let row = demo.insert::<UserFacility>(&new).await.unwrap();
        row.id.to_string()
    };
    let first = works(people[0], river, true, "2026-08-01T09:00:00Z").await;
    let second = works(people[0], springfield, false, "2026-08-02T09:00:00Z").await;
    let third = works(people[1], river, true, "2026-08-03T09:00:00Z").await;

    let clinician = demo.signed_in_as("clinician");
    let everybody = format!("{}?pageSize=100", path::USER_FACILITIES);
    let everybody = listed::<UserFacilityAnswer>(&clinician, &everybody).await;
    let rows = demo.rows::<UserFacility>(&Filter::default()).await.unwrap();
    assert_eq!(everybody.len(), rows.len());
    let row = everybody.iter().find(|row| row.id.to_string() == first);
    let row = row.unwrap();
    assert_eq!((row.user_id, row.facility_id), (people[0], river));
    assert!(row.is_primary);

    let theirs = format!("{}?userId={}", path::USER_FACILITIES, people[0]);
    let ids = async |query: &str| column(&clinician, &format!("{theirs}{query}"), "id").await;
    assert_eq!(ids("").await, [first.clone(), second.clone()]);
    assert_eq!(ids("&order=desc").await, [second.clone(), first]);
    assert_eq!(
        ids(&format!("&facilityId={springfield}")).await,
        [second.as_str()]
    );
    let there = format!("{}?facilityId={river}&pageSize=100", path::USER_FACILITIES);
    assert!(column(&clinician, &there, "id").await.contains(&third));

    let reader = only_at(&demo, "read-only", springfield);
    assert_eq!(column(&reader, &theirs, "id").await, [second]);
    let auditor = demo.signed_in_as("auditor");
    assert_eq!(auditor.get(path::USER_FACILITIES).await.status, 403);
}
