//! Who does what at the practice, and where.

use openrunic_api_core::{Principal, permission::ROLES_ARE_NOT_ENFORCED, testing::Demo};
use openrunic_database::{
    Filter,
    tables::practice::{Role, RoleAssignment, User, UserFacility},
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{complaints, copy, demo, get, ids, sites, somebody_with_every_role};

/// Somebody new with this specialty.
async fn colleague(demo: &Demo, specialty: Option<&str>) -> Uuid {
    let clinician = Filter::default().is("id", demo.signed_in_as("clinician").user);
    let clinician: User = demo.rows(&clinician).await.unwrap().remove(0);
    let changes = json!({
        "email": format!("{}@example.org", Uuid::now_v7()),
        "npi": null,
        "dea": null,
        "taxonomyCode": specialty,
        "status": "ACTIVE",
        "updatedAt": "2026-08-01T10:00:00.000Z",
    });
    copy(demo, &clinician, changes).await.id
}

async fn works_at(demo: &Demo, user: Uuid, site: Uuid, since: &str) {
    let row = json!({ "userId": user, "facilityId": site, "createdAt": since, "updatedAt": since });
    demo.insert::<UserFacility>(&row).await.unwrap();
}

/// Gives somebody a role, at one site or at all of them.
async fn give(demo: &Demo, user: Uuid, role: Uuid, site: Option<Uuid>) -> Uuid {
    let row = json!({
        "userId": user,
        "roleId": role,
        "facilityId": site,
        "updatedAt": "2026-08-01T10:00:00.000Z",
    });
    demo.insert::<RoleAssignment>(&row).await.unwrap().id
}

/// A role that has not changed for long.
async fn role(demo: &Demo) -> Role {
    let row = json!({
        "key": "nurse",
        "name": "Nurse",
        "isSystem": false,
        "updatedAt": "2026-08-01T10:00:00.000Z",
    });
    demo.insert(&row).await.unwrap()
}

fn places(role: &Value) -> Option<Vec<String>> {
    let places = role.get("location")?.as_array().unwrap();
    let place = |place: &Value| place["reference"].as_str().unwrap().to_owned();
    Some(places.iter().map(place).collect())
}

/// A program that finds a role reads from it where somebody can be reached.
#[tokio::test]
async fn a_role_is_held_where_it_was_given_and_its_holder_works() {
    let demo = demo().await;
    let [first, second] = sites(&demo).await;
    let nurse = role(&demo).await;
    let user = colleague(&demo, Some("207Q00000X")).await;
    works_at(&demo, user, second, "2026-08-02T10:00:00.000Z").await;
    works_at(&demo, user, first, "2026-08-01T10:00:00.000Z").await;
    let nowhere = colleague(&demo, None).await;
    let everywhere = give(&demo, user, nurse.id, None).await;
    let at_one = give(&demo, user, nurse.id, Some(second)).await;
    let elsewhere = give(&demo, nowhere, nurse.id, Some(first)).await;

    let person = demo.signed_in(somebody_with_every_role(&demo));
    let read = async |id: Uuid| get(&person, &format!("/fhir/PractitionerRole/{id}")).await;
    let resource = read(everywhere).await;
    let practitioner = format!("Practitioner/{user}");
    assert_eq!(resource["practitioner"]["reference"], practitioner);
    let practice = format!("Organization/{}", demo.practice);
    assert_eq!(resource["organization"]["reference"], practice);
    assert_eq!(resource["code"][0]["coding"][0]["code"], "nurse");
    let specialty = &resource["specialty"][0]["coding"][0];
    assert_eq!(specialty["code"], "207Q00000X");
    assert_eq!(specialty["system"], "http://nucc.org/provider-taxonomy");
    assert_eq!(resource["active"], true);
    // In the order in which they began to work there.
    let [first, second] = [first, second].map(|site| format!("Location/{site}"));
    assert_eq!(places(&resource), Some(vec![first, second.clone()]));
    assert_eq!(places(&read(at_one).await), Some(vec![second]));
    // An empty list would say that they can be reached nowhere, and all that is known is that two lists
    // disagree.
    let resource = read(elsewhere).await;
    assert_eq!(places(&resource), None);
    assert_eq!(resource.get("specialty"), None);
}

/// Where a colleague works stands in another table than the role, and it is as much about a site as the
/// role is.
#[tokio::test]
async fn somebody_at_one_site_is_not_told_who_works_at_the_others() {
    let demo = demo().await;
    let [first, second] = sites(&demo).await;
    let nurse = role(&demo).await;
    let user = colleague(&demo, None).await;
    works_at(&demo, user, first, "2026-08-01T10:00:00.000Z").await;
    works_at(&demo, user, second, "2026-08-02T10:00:00.000Z").await;
    let everywhere = give(&demo, user, nurse.id, None).await;
    let at_the_other = give(&demo, user, nurse.id, Some(second)).await;
    let out_of_sight = colleague(&demo, None).await;
    works_at(&demo, out_of_sight, second, "2026-08-02T10:00:00.000Z").await;
    let out_of_sight = give(&demo, out_of_sight, nurse.id, None).await;

    let person = demo.signed_in(Principal {
        roles: vec!["read-only".to_owned()],
        facilities: vec![first],
        ..demo.principal("clinician")
    });
    let address = |id: Uuid| format!("/fhir/PractitionerRole/{id}");
    let resource = get(&person, &address(everywhere)).await;
    assert_eq!(places(&resource), Some(vec![format!("Location/{first}")]));
    assert_eq!(places(&get(&person, &address(out_of_sight)).await), None);
    let found = get(
        &person,
        &format!("/fhir/PractitionerRole?practitioner={user}"),
    )
    .await;
    assert_eq!(ids(&found), [everywhere.to_string()]);
    let answer = person.get(&address(at_the_other)).await;
    assert_eq!(answer.status, 404);
    assert_eq!(
        complaints(&answer),
        ["not-found: No such PractitionerRole."]
    );
}

/// A program looks for a specialist and not for a colleague whose number it knows.
#[tokio::test]
async fn roles_are_found_by_the_specialty_of_whoever_has_them() {
    let demo = demo().await;
    let nurse = role(&demo).await;
    // Nobody in the demo practice has either of them.
    let [heart, skin] = ["207RC0000X", "207N00000X"];
    let [one, two, three, without] = [
        colleague(&demo, Some(heart)).await,
        colleague(&demo, Some(heart)).await,
        colleague(&demo, Some(skin)).await,
        colleague(&demo, None).await,
    ];
    let mut roles = Vec::new();
    for user in [one, two, three, without] {
        roles.push(give(&demo, user, nurse.id, None).await.to_string());
    }

    let person = demo.signed_in(somebody_with_every_role(&demo));
    let found = async |query: &str| {
        let address = format!("/fhir/PractitionerRole?_count=100&{query}");
        ids(&get(&person, &address).await)
    };
    assert_eq!(found(&format!("specialty={heart}")).await, roles[..2]);
    assert_eq!(found(&format!("specialty={skin}")).await, roles[2..3]);
    assert_eq!(
        found(&format!("specialty={heart},{skin}")).await,
        roles[..3]
    );
    let list = "http://nucc.org/provider-taxonomy";
    let elsewhere = format!("specialty=http://example.org/another-list|{heart},{list}|{skin}");
    assert_eq!(found(&elsewhere).await, roles[2..3]);
    let what = format!("specialty={list}|{heart}");
    let who = format!("practitioner=Practitioner/{two}");
    for both in [format!("{what}&{who}"), format!("{who}&{what}")] {
        assert_eq!(found(&both).await, roles[1..2], "{both}");
    }
    let neither = format!("specialty={list}|{skin}&practitioner={two}");
    for query in [
        &neither,
        "specialty=000000000X",
        "specialty=http://example.org/another-list|207RC0000X",
        "specialty=|207RC0000X",
    ] {
        assert!(found(query).await.is_empty(), "{query}");
    }
    // The list alone stands for everybody with a specialty of it.
    let somebodys = found(&format!("specialty={list}|")).await;
    assert!(roles[..3].iter().all(|role| somebodys.contains(role)));
    assert!(!somebodys.contains(&roles[3]));

    let refused = person
        .get(&format!(
            "/fhir/PractitionerRole?practitioner=Patient/{one}"
        ))
        .await;
    assert_eq!(refused.status, 400);
    let expected = ["invalid at practitioner: expected Practitioner/{id} or a bare id"];
    assert_eq!(complaints(&refused), expected);
}

/// Somebody who leaves changes, and their roles do not. A program that asks what is new would go on
/// sending patients to them.
#[tokio::test]
async fn a_role_changed_when_it_did_or_its_holder_or_where_they_work() {
    let demo = demo().await;
    let [first, _] = sites(&demo).await;
    let nurse = role(&demo).await;
    let user = colleague(&demo, None).await;
    let assignment = give(&demo, user, nurse.id, None).await;
    let person = demo.signed_in(somebody_with_every_role(&demo));
    let changed = async || {
        let address = format!("/fhir/PractitionerRole/{assignment}");
        get(&person, &address).await["meta"]["lastUpdated"].clone()
    };
    assert_eq!(changed().await, "2026-08-01T10:00:00.000Z");

    works_at(&demo, user, first, "2026-08-03T10:00:00.000Z").await;
    assert_eq!(changed().await, "2026-08-03T10:00:00.000Z");
    let practice = demo.open().await.unwrap();
    let change = json!({ "status": "DEACTIVATED", "updatedAt": "2026-08-04T10:00:00.000Z" });
    let whose = Filter::default().is("id", user);
    practice.update::<User>(&whose, &change).await.unwrap();
    practice.commit().await.unwrap();
    assert_eq!(changed().await, "2026-08-04T10:00:00.000Z");
    let practice = demo.open().await.unwrap();
    let change = json!({ "key": "head-nurse", "updatedAt": "2026-08-05T10:00:00.000Z" });
    let which = Filter::default().is("id", nurse.id);
    practice.update::<Role>(&which, &change).await.unwrap();
    practice.commit().await.unwrap();
    assert_eq!(changed().await, "2026-08-05T10:00:00.000Z");
    let practice = demo.open().await.unwrap();
    let change = json!({ "updatedAt": "2026-08-06T10:00:00.000Z" });
    let which = Filter::default().is("id", assignment);
    practice
        .update::<RoleAssignment>(&which, &change)
        .await
        .unwrap();
    practice.commit().await.unwrap();
    assert_eq!(changed().await, "2026-08-06T10:00:00.000Z");
}

#[tokio::test]
async fn who_holds_which_role_is_not_for_everybody_who_may_look_up_a_colleague() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    get(&clinician, "/fhir/Practitioner").await;
    let answer = clinician.get("/fhir/PractitionerRole").await;
    assert_eq!(answer.status, 403);
    let expected = ["forbidden: This role does not hold the role.read permission."];
    assert_eq!(complaints(&answer), expected);

    // Whoever reads them is told that they decide nothing.
    let statement = get(&clinician, "/fhir/metadata").await;
    let resources = statement["rest"][0]["resource"].as_array().unwrap();
    let roles = resources
        .iter()
        .find(|one| one["type"] == "PractitionerRole");
    assert_eq!(roles.unwrap()["documentation"], ROLES_ARE_NOT_ENFORCED);
}
