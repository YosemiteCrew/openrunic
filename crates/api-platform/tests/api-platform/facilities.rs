//! The places where a practice sees patients.

use openrunic_api_platform::{facilities::FacilityAnswer, path};
use openrunic_database::{Filter, tables::practice::Facility};
use serde_json::{Value, json};

use crate::support::{
    column, entries, listed, only_at, only_entry_since, practice, refused, sites, told,
};

fn annex() -> Value {
    json!({
        "name": "Example Annex",
        "code": "ANX",
        "npi": "1999999992",
        "posCode": "11",
        "timezone": "America/Chicago",
        "addressLine1": "1 Example Way",
        "addressLine2": "Floor 2",
        "city": "Testville",
        "state": "IL",
        "postalCode": "62701",
        "country": "CA",
        "phone": "+1 555 0100",
        "active": false,
    })
}

#[tokio::test]
async fn a_facility_is_added_with_all_that_is_known_about_it() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let before = entries(&demo).await;
    let answer = admin.post(path::FACILITIES, &annex()).await;
    let added: Value = told(&answer, 201);
    let facility: FacilityAnswer = answer.json().unwrap();
    assert_eq!(answer.header("location"), path::facility(facility.id));
    assert_eq!(
        added,
        json!({
            "id": facility.id,
            "name": "Example Annex",
            "code": "ANX",
            "npi": "1999999992",
            "posCode": "11",
            "timezone": "America/Chicago",
            "address": {
                "line1": "1 Example Way",
                "line2": "Floor 2",
                "city": "Testville",
                "state": "IL",
                "postalCode": "62701",
                "country": "CA",
            },
            "phone": "+1 555 0100",
            "active": false,
            "createdAt": facility.created_at,
            "updatedAt": facility.updated_at,
        })
    );
    let entry = only_entry_since(&demo, before).await;
    assert_eq!(entry.action, "facility.created");
    let noted = entry.metadata.unwrap();
    assert_eq!(
        (&noted["code"], &noted["active"]),
        (&json!("ANX"), &json!(false))
    );
    assert_eq!(
        refused(&admin.post(path::FACILITIES, &annex()).await, 409),
        ["A facility with the code ANX already exists."]
    );
}

#[tokio::test]
async fn a_name_and_a_code_are_enough() {
    let demo = practice().await;
    let new = json!({ "name": "Third Place", "code": "TP" });
    let answer = demo
        .signed_in_as("admin")
        .post(path::FACILITIES, &new)
        .await;
    let facility: FacilityAnswer = told(&answer, 201);
    assert_eq!(facility.timezone, "UTC");
    assert_eq!(
        (facility.active, facility.address.country.as_str()),
        (true, "US")
    );
    assert_eq!((facility.npi, facility.address.city), (None, None));
}

/// The day of a visit is the day it is at the facility. In a time zone that nobody knows there is none.
#[tokio::test]
async fn a_facility_is_in_a_time_zone_that_exists() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let [springfield, _] = sites(&demo).await;
    let refusal = "timezone: must be an IANA time zone name, such as America/New_York";
    for zone in ["Europe/Springfield", "CEST-ish", "America/New York"] {
        let new = json!({ "name": "Third Place", "code": "TP", "timezone": zone });
        let answer = admin.post(path::FACILITIES, &new).await;
        assert_eq!(refused(&answer, 422)[1..], [refusal], "{zone}");
        let change = json!({ "timezone": zone });
        let answer = admin.patch(&path::facility(springfield), &change).await;
        assert_eq!(refused(&answer, 422)[1..], [refusal], "{zone}");
    }
    let change = json!({ "timezone": "Europe/Vienna" });
    let answer = admin.patch(&path::facility(springfield), &change).await;
    assert_eq!(
        told::<FacilityAnswer>(&answer, 200).timezone,
        "Europe/Vienna"
    );
}

#[tokio::test]
async fn a_correction_changes_what_it_names_and_not_the_code() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let facility: FacilityAnswer = told(&admin.post(path::FACILITIES, &annex()).await, 201);
    let address = path::facility(facility.id);
    let before = entries(&demo).await;
    let change = json!({ "name": "Annex", "addressLine2": "Floor 3", "active": true });
    let changed: FacilityAnswer = told(&admin.patch(&address, &change).await, 200);
    let mut expected = FacilityAnswer {
        name: "Annex".to_owned(),
        active: true,
        updated_at: changed.updated_at,
        ..facility
    };
    expected.address.line2 = Some("Floor 3".to_owned());
    assert_eq!(changed, expected);
    assert_eq!(
        only_entry_since(&demo, before).await.action,
        "facility.updated"
    );
    let answer = admin.patch(&address, &json!({ "code": "NEW" })).await;
    assert_eq!(refused(&answer, 422)[1..], [": Unrecognized key: \"code\""]);
    assert_eq!(
        told::<FacilityAnswer>(&admin.get(&address).await, 200),
        changed
    );
}

/// Everybody has to be able to say where somebody was seen, so the list has every facility in it, also
/// for those who work at one only.
#[tokio::test]
async fn a_list_finds_what_was_asked_for_and_sorts_it() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    for (name, code, active) in [("Zz Second", "QQ-1", true), ("Zz First", "QQ-2", false)] {
        let new = json!({ "name": name, "code": code, "active": active });
        told::<FacilityAnswer>(&admin.post(path::FACILITIES, &new).await, 201);
    }
    let [springfield, river] = sites(&demo).await;
    let desk = only_at(&demo, "front-desk", springfield);
    let codes = async |query: &str| {
        let address = format!("{}?{query}", path::FACILITIES);
        column(&desk, &address, "code").await.join(" ")
    };
    assert_eq!(codes("q=zz").await, "QQ-2 QQ-1");
    assert_eq!(codes("q=qq-1").await, "QQ-1");
    assert_eq!(codes("q=zz&order=desc").await, "QQ-1 QQ-2");
    assert_eq!(codes("q=zz&sort=code").await, "QQ-1 QQ-2");
    assert_eq!(codes("q=zz&sort=createdAt&order=desc").await, "QQ-2 QQ-1");
    assert_eq!(codes("q=zz&active=true").await, "QQ-1");
    assert_eq!(codes("q=zz&active=false").await, "QQ-2");
    let there = demo
        .rows::<Facility>(&Filter::default())
        .await
        .unwrap()
        .len();
    assert_eq!(
        listed::<FacilityAnswer>(&desk, path::FACILITIES)
            .await
            .len(),
        there
    );
    let other: FacilityAnswer = told(&desk.get(&path::facility(river)).await, 200);
    assert_eq!(other.code, "RIV");
}

/// Two people have the same form open. Whoever is second is told so, instead of taking back what the first one has
/// written without knowing it.
#[tokio::test]
async fn whoever_has_read_an_older_facility_does_not_write_over_the_newer_one() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let [springfield, _] = sites(&demo).await;
    let address = path::facility(springfield);
    let read: FacilityAnswer = told(&admin.get(&address).await, 200);
    let as_read = format!("{address}?unchangedSince={}", read.updated_at);

    let first = json!({ "phone": "+1 555 0101" });
    let changed: FacilityAnswer = told(&admin.patch(&as_read, &first).await, 200);
    let second = json!({ "phone": "+1 555 0102" });
    assert_eq!(
        refused(&admin.patch(&as_read, &second).await, 409),
        ["Somebody has changed this facility since it was read. Read it again first."]
    );
    let kept: FacilityAnswer = told(&admin.get(&address).await, 200);
    assert_eq!(kept.phone, changed.phone);

    let read_again = format!("{address}?unchangedSince={}", kept.updated_at);
    told::<FacilityAnswer>(&admin.patch(&read_again, &second).await, 200);
    told::<FacilityAnswer>(&admin.patch(&address, &first).await, 200);
}
