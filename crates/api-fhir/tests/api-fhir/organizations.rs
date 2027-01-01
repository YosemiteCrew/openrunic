//! The practice and its sites, which most other resources name.

use openrunic_api_core::Principal;
use openrunic_database::tables::practice::{Facility, Organisation};
use serde_json::json;
use uuid::Uuid;

use crate::support::{complaints, demo, found, get, ids, sites, somebody_with_every_role};

/// It is the one kind of row that belongs to nobody but itself, so nothing else shows that this holds.
#[tokio::test]
async fn a_practice_finds_itself_and_no_other() {
    let demo = demo().await;
    let other = Uuid::now_v7();
    let practice = demo.database.practice(other).await.unwrap();
    let row = json!({
        "slug": format!("another-{other}"),
        "name": "Another practice",
        "mode": "SAAS",
        "status": "ACTIVE",
        "timezone": "UTC",
    });
    practice.insert::<Organisation>(&row).await.unwrap();
    practice.commit().await.unwrap();

    let ours = demo.signed_in_as("clinician");
    let theirs = demo.signed_in(Principal {
        practice: other,
        ..demo.principal("clinician")
    });
    for (person, own, foreign) in [
        (&ours, demo.practice, other),
        (&theirs, other, demo.practice),
    ] {
        assert_eq!(
            ids(&get(person, "/fhir/Organization").await),
            [own.to_string()]
        );
        let address = |id: Uuid| format!("/fhir/Organization/{id}");
        assert_eq!(get(person, &address(own)).await["id"], own.to_string());
        let answer = person.get(&address(foreign)).await;
        assert_eq!(answer.status, 404);
        assert_eq!(complaints(&answer), ["not-found: No such Organization."]);
    }
}

#[tokio::test]
async fn a_practice_and_its_sites_are_found_by_any_part_of_the_name() {
    let demo = demo().await;
    let person = demo.signed_in_as("clinician");
    let [springfield, riverbend] = sites(&demo).await;
    let row = json!({
        "name": "Demonstration annexe",
        "code": "QX9",
        "timezone": "UTC",
        "country": "US",
        "active": true,
        "updatedAt": "2026-08-01T10:00:00.000Z",
    });
    let annexe: Facility = demo.insert(&row).await.unwrap();
    let practice = demo.practice.to_string();
    let [annexe, riverbend, springfield] =
        [annexe.id, riverbend, springfield].map(|id| id.to_string());
    for (query, expected) in [
        ("Organization?name=runic%20DEMO", vec![&practice]),
        ("Organization?name=annexe", vec![]),
        // In the order of their names.
        ("Location", vec![&annexe, &riverbend, &springfield]),
        ("Location?name=SPRING", vec![&springfield]),
        ("Location?name=river", vec![&riverbend]),
        // The code is what stands on every sheet of paper.
        ("Location?name=qx", vec![&annexe]),
        ("Location?name=nobody", vec![]),
    ] {
        let found = ids(&get(&person, &format!("/fhir/{query}")).await);
        assert_eq!(found.iter().collect::<Vec<_>>(), expected, "{query}");
    }
}

/// A name that leads nowhere is worse than none: a program that follows it gives up on what named it.
#[tokio::test]
async fn whatever_names_the_practice_leads_to_it() {
    let demo = demo().await;
    let person = demo.signed_in(somebody_with_every_role(&demo));
    let practice = get(&person, &format!("/fhir/Organization/{}", demo.practice)).await;
    assert_eq!(practice["name"], "Runic Demo Family Practice");
    assert_eq!(practice["type"][0]["coding"][0]["code"], "prov");
    assert_eq!(practice["active"], true);
    for (kind, name) in [
        ("Location", "managingOrganization"),
        ("PractitionerRole", "organization"),
    ] {
        let all = found(&get(&person, &format!("/fhir/{kind}?_count=100")).await);
        assert!(!all.is_empty());
        for resource in all {
            let reference = resource[name]["reference"].as_str().unwrap();
            let named = get(&person, &format!("/fhir/{reference}")).await;
            assert_eq!(named, practice, "{kind}");
        }
    }
}
