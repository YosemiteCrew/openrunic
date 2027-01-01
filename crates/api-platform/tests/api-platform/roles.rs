//! Roles, and who is given one. Giving a role is how somebody could end up with more than they should
//! have, so every condition for it has a test of its own here.

use openrunic_api_core::testing::Demo;
use openrunic_api_platform::{
    path,
    roles::{RoleAnswer, RoleAssignmentAnswer},
};
use openrunic_database::{
    Filter,
    tables::practice::{Permission, Role, RoleAssignment, RolePermission, User},
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    column, done_since, entries, listed, only_at, only_entry_since, practice, refused, sites, told,
};

/// A user whom nobody has given a role yet.
async fn newcomer(demo: &Demo) -> Uuid {
    let new = json!({
        "email": format!("{}@example.org", Uuid::new_v4()),
        "givenName": "Testa",
        "familyName": "Newcomer",
    });
    demo.insert::<User>(&new).await.unwrap().id
}

/// How many roles a user has.
async fn held(demo: &Demo, user: Uuid) -> usize {
    let theirs = Filter::default().is("userId", user);
    demo.rows::<RoleAssignment>(&theirs).await.unwrap().len()
}

async fn role(demo: &Demo, key: &str) -> Uuid {
    let new = json!({ "key": key, "name": key });
    demo.insert::<Role>(&new).await.unwrap().id
}

#[tokio::test]
async fn a_role_is_added_and_its_key_is_for_good() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let new = json!({
        "key": "triage-nurse",
        "name": "Triage nurse",
        "description": "Decides who is seen first",
        "isSystem": true,
    });
    let before = entries(&demo).await;
    let answer = admin.post(path::ROLES, &new).await;
    let added: Value = told(&answer, 201);
    let role: RoleAnswer = answer.json().unwrap();
    assert_eq!(answer.header("location"), path::role(role.id));
    assert_eq!(
        added,
        json!({
            "id": role.id,
            "key": "triage-nurse",
            "name": "Triage nurse",
            "description": "Decides who is seen first",
            "isSystem": true,
            "permissions": [],
            "createdAt": role.created_at,
            "updatedAt": role.updated_at,
        })
    );
    let entry = only_entry_since(&demo, before).await;
    assert_eq!(entry.action, "role.created");
    assert_eq!(entry.metadata.unwrap()["key"], "triage-nurse");
    assert_eq!(
        refused(&admin.post(path::ROLES, &new).await, 409),
        ["A role with the key triage-nurse already exists."]
    );

    let address = path::role(role.id);
    let change = json!({ "name": "Triage", "description": "Decides who is seen next" });
    let changed: RoleAnswer = told(&admin.patch(&address, &change).await, 200);
    let expected = RoleAnswer {
        name: "Triage".to_owned(),
        description: Some("Decides who is seen next".to_owned()),
        updated_at: changed.updated_at,
        ..role
    };
    assert_eq!(changed, expected);
    let read: RoleAnswer = told(&demo.signed_in_as("read-only").get(&address).await, 200);
    assert_eq!(read, changed);
    let renamed = admin.patch(&address, &json!({ "key": "nurse" })).await;
    assert_eq!(refused(&renamed, 422)[1..], [": Unrecognized key: \"key\""]);
}

#[tokio::test]
async fn a_key_is_a_word_in_small_letters() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    for key in [
        "Triage",
        "triage nurse",
        "1st",
        "-nurse",
        "",
        &"x".repeat(65),
    ] {
        let answer = admin
            .post(path::ROLES, &json!({ "key": key, "name": "Triage" }))
            .await;
        let issues = refused(&answer, 422);
        assert!(
            issues[1..].iter().all(|issue| issue.starts_with("key: ")),
            "{issues:?}"
        );
        assert!(issues.len() > 1, "{key}");
    }
    let new = json!({ "key": "nurse-2", "name": "Nurse" });
    let role: RoleAnswer = told(&admin.post(path::ROLES, &new).await, 201);
    assert_eq!((role.is_system, role.description), (false, None));
}

#[tokio::test]
async fn a_list_of_roles_tells_those_that_came_with_the_software_from_the_others() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    for (key, name, is_system) in [("zz-a", "Second", false), ("zz-b", "First", true)] {
        let new = json!({ "key": key, "name": name, "isSystem": is_system });
        told::<RoleAnswer>(&admin.post(path::ROLES, &new).await, 201);
    }
    let keys = async |query: &str| {
        let address = format!("{}?pageSize=100&{query}", path::ROLES);
        column(&admin, &address, "key").await
    };
    let all = keys("").await;
    assert_eq!(
        all.len(),
        demo.rows::<Role>(&Filter::default()).await.unwrap().len()
    );
    assert_eq!(all[all.len() - 2..], ["zz-a", "zz-b"]);
    assert_eq!(keys("order=desc").await[0], "zz-b");
    let system = keys("isSystem=true").await;
    assert!(system.contains(&"zz-b".to_owned()) && !system.contains(&"zz-a".to_owned()));
    assert!(keys("isSystem=false").await.contains(&"zz-a".to_owned()));
    let by_name = keys("sort=name").await;
    let place = |key: &str| by_name.iter().position(|other| other == key).unwrap();
    assert!(place("zz-b") < place("zz-a"));
    assert_eq!(keys("sort=createdAt&order=desc").await[0], "zz-b");
}

#[tokio::test]
async fn a_role_is_given_and_that_is_written_down() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let [springfield, _] = sites(&demo).await;
    let (user, role) = (newcomer(&demo).await, role(&demo, "nurse").await);
    let address = path::user_roles(user);
    let before = entries(&demo).await;
    let answer = admin.post(&address, &json!({ "roleId": role })).await;
    let added: Value = told(&answer, 201);
    let given: RoleAssignmentAnswer = answer.json().unwrap();
    assert_eq!(answer.header("location"), address);
    assert_eq!(
        added,
        json!({
            "id": given.id,
            "userId": user,
            "roleId": role,
            "facilityId": null,
            "createdAt": given.created_at,
            "updatedAt": given.updated_at,
        })
    );
    let entry = only_entry_since(&demo, before).await;
    assert_eq!(entry.action, "role.assignment.created");
    assert_eq!(entry.actor_id, admin.user.to_string());
    assert_eq!(entry.target_id, Some(given.id.to_string()));
    assert_eq!(entry.metadata.unwrap()["roleId"], json!(role));

    // For one facility it is another matter, with an entry that says at which.
    let before = entries(&demo).await;
    let new = json!({ "roleId": role, "facilityId": springfield });
    let there: RoleAssignmentAnswer = told(&admin.post(&address, &new).await, 201);
    assert_eq!(there.facility_id, Some(springfield));
    let entry = only_entry_since(&demo, before).await;
    assert_eq!(entry.facility_id, Some(springfield));
    assert_eq!(entry.metadata.unwrap()["facilityId"], json!(springfield));
}

/// The same role twice would have to be taken away twice, and nobody would think of the second one.
#[tokio::test]
async fn the_same_role_is_not_given_twice() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let [springfield, river] = sites(&demo).await;
    let (user, role) = (newcomer(&demo).await, role(&demo, "nurse").await);
    let address = path::user_roles(user);
    let everywhere = json!({ "roleId": role });
    let there = |site: Uuid| json!({ "roleId": role, "facilityId": site });
    for new in [&everywhere, &there(springfield), &there(river)] {
        told::<RoleAssignmentAnswer>(&admin.post(&address, new).await, 201);
    }
    let before = entries(&demo).await;
    assert_eq!(
        refused(&admin.post(&address, &everywhere).await, 409),
        ["That user already holds this role across the organisation."]
    );
    assert_eq!(
        refused(&admin.post(&address, &there(river)).await, 409),
        ["That user already holds this role at that facility."]
    );
    // Somebody else may have it, and this user may have another one.
    let other = path::user_roles(newcomer(&demo).await);
    told::<RoleAssignmentAnswer>(&admin.post(&other, &everywhere).await, 201);
    let another = json!({ "roleId": self::role(&demo, "biller-2").await });
    told::<RoleAssignmentAnswer>(&admin.post(&address, &another).await, 201);
    assert_eq!(held(&demo, user).await, 4);
    assert_eq!(done_since(&demo, before).await.len(), 2);
}

/// The table does not stop the second one, because to Postgres two empty facilities are different.
#[tokio::test]
async fn two_requests_for_the_same_role_wait_for_each_other() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let role = role(&demo, "nurse").await;
    for _ in 0..5 {
        let address = path::user_roles(newcomer(&demo).await);
        let new = json!({ "roleId": role });
        let (one, other) = tokio::join!(admin.post(&address, &new), admin.post(&address, &new));
        let mut statuses = [one.status, other.status];
        statuses.sort_unstable();
        assert_eq!(statuses, [201, 409], "{one} {other}");
    }
}

#[tokio::test]
async fn nothing_is_given_that_this_practice_does_not_have() {
    let (demo, elsewhere) = (practice().await, practice().await);
    let admin = demo.signed_in_as("admin");
    let (user, role) = (newcomer(&demo).await, role(&demo, "nurse").await);
    let address = path::user_roles(user);
    let [their_site, _] = sites(&elsewhere).await;
    let their_role = self::role(&elsewhere, "nurse").await;
    let their_user = newcomer(&elsewhere).await;
    let before = entries(&demo).await;
    for user in [their_user, Uuid::now_v7()] {
        let answer = admin
            .post(&path::user_roles(user), &json!({ "roleId": role }))
            .await;
        assert_eq!(refused(&answer, 404), ["No such user."]);
    }
    for role in [their_role, Uuid::now_v7()] {
        let answer = admin.post(&address, &json!({ "roleId": role })).await;
        assert_eq!(
            refused(&answer, 422),
            [
                "The request body failed validation.",
                "roleId: no such role in this organisation"
            ]
        );
    }
    for site in [their_site, Uuid::now_v7()] {
        let new = json!({ "roleId": role, "facilityId": site });
        assert_eq!(
            refused(&admin.post(&address, &new).await, 422),
            [
                "The request body failed validation.",
                "facilityId: no such facility in this organisation"
            ]
        );
    }
    assert_eq!(held(&demo, user).await, 0);
    assert_eq!(done_since(&demo, before).await, []);
}

/// Nobody gives themselves a role, or takes on somebody else's work, without the permission to give roles.
#[tokio::test]
async fn only_an_administrator_gives_a_role() {
    let demo = practice().await;
    let more = role(&demo, "head-of-everything").await;
    for role in [
        "clinician",
        "front-desk",
        "biller",
        "auditor",
        "read-only",
        "patient-portal",
    ] {
        let person = demo.signed_in_as(role);
        let had = held(&demo, person.user).await;
        let answer = person
            .post(&path::user_roles(person.user), &json!({ "roleId": more }))
            .await;
        assert_eq!(answer.status, 403, "{role}: {answer}");
        assert_eq!(held(&demo, person.user).await, had, "{role}");
    }
}

/// There is no way to rewrite what was given. An entry about it would then say something else than the
/// row.
#[tokio::test]
async fn what_was_given_cannot_be_rewritten() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let address = path::user_roles(newcomer(&demo).await);
    let answer = admin.patch(&address, &json!({ "facilityId": null })).await;
    assert!([404, 405].contains(&answer.status), "{answer}");
}

#[tokio::test]
async fn the_roles_of_a_user_are_listed() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let [springfield, river] = sites(&demo).await;
    let (user, somebody_else) = (newcomer(&demo).await, newcomer(&demo).await);
    let (nurse, biller) = (role(&demo, "nurse").await, role(&demo, "biller-2").await);
    let give = async |user: Uuid, role: Uuid, site: Option<Uuid>, at: &str| {
        let new = json!({ "userId": user, "roleId": role, "facilityId": site, "createdAt": at });
        demo.insert::<RoleAssignment>(&new)
            .await
            .unwrap()
            .id
            .to_string()
    };
    let first = give(user, nurse, None, "2026-08-01T09:00:00Z").await;
    let second = give(user, nurse, Some(springfield), "2026-08-02T09:00:00Z").await;
    let third = give(user, biller, Some(springfield), "2026-08-03T09:00:00Z").await;
    let last = give(user, nurse, Some(river), "2026-08-04T09:00:00Z").await;
    give(somebody_else, nurse, None, "2026-08-01T09:00:00Z").await;
    let ids = async |query: &str| {
        let address = format!("{}?{query}", path::user_roles(user));
        column(&admin, &address, "id").await
    };
    let all = [&first, &second, &third, &last].map(Clone::clone);
    assert_eq!(ids("").await, all);
    let backwards = ids("sort=createdAt&order=desc").await;
    assert_eq!(
        backwards,
        [&last, &third, &second, &first].map(Clone::clone)
    );
    assert_eq!(ids(&format!("roleId={biller}")).await, [third.as_str()]);
    let here = format!("roleId={nurse}&facilityId={springfield}");
    assert_eq!(ids(&here).await, [second.as_str()]);

    // Whoever works at one facility sees what holds there, and not who may do what at the other one.
    let reader = only_at(&demo, "read-only", springfield);
    let address = path::user_roles(user);
    let seen = column(&reader, &address, "id").await;
    assert_eq!(seen, [first, second, third]);
    let there = format!("{address}?facilityId={river}");
    assert_eq!(
        refused(&reader.get(&there).await, 403),
        ["This principal has no grant for that facility."]
    );
}

/// The list of the staff says who has which role, and must not leave out a grant or show one of a site that is
/// none of the reader's business.
#[tokio::test]
async fn every_role_that_was_given_is_in_one_list() {
    let demo = practice().await;
    let [springfield, river] = sites(&demo).await;
    let (user, somebody_else) = (newcomer(&demo).await, newcomer(&demo).await);
    let nurse = role(&demo, "nurse").await;
    let mut given = Vec::new();
    for (user, site) in [
        (user, Some(springfield)),
        (user, Some(river)),
        (somebody_else, None),
    ] {
        let new = json!({ "userId": user, "roleId": nurse, "facilityId": site });
        given.push(
            demo.insert::<RoleAssignment>(&new)
                .await
                .unwrap()
                .id
                .to_string(),
        );
    }
    let admin = demo.signed_in_as("admin");
    let everything = demo
        .rows::<RoleAssignment>(&Filter::default())
        .await
        .unwrap();
    let all = format!("{}?pageSize=100", path::ROLE_ASSIGNMENTS);
    let all = listed::<RoleAssignmentAnswer>(&admin, &all).await;
    assert_eq!(all.len(), everything.len());

    let nurses = format!("{}?roleId={nurse}", path::ROLE_ASSIGNMENTS);
    assert_eq!(column(&admin, &nurses, "id").await, given);
    let at_the_river = format!("{nurses}&facilityId={river}");
    assert_eq!(column(&admin, &at_the_river, "id").await, given[1..2]);
    let reader = only_at(&demo, "read-only", springfield);
    let seen = column(&reader, &nurses, "id").await;
    assert_eq!(seen, [given[0].clone(), given[2].clone()]);

    let clinician = demo.signed_in_as("clinician");
    assert_eq!(clinician.get(path::USERS).await.status, 200);
    assert_eq!(clinician.get(path::ROLE_ASSIGNMENTS).await.status, 403);
}

/// One practice may let its billers read charts and another one may not. So this is what the rows say, and
/// each role has its own.
#[tokio::test]
async fn a_role_says_what_the_practice_wrote_down_that_it_allows() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let (nurse, porter) = (role(&demo, "nurse").await, role(&demo, "porter").await);
    let mut known = Vec::new();
    for (key, description) in [("test.b", Some("Do this.")), ("test.a", None)] {
        let new = json!({ "key": key, "description": description });
        known.push(demo.insert::<Permission>(&new).await.unwrap().id);
    }
    for (role, permission) in [(nurse, known[0]), (nurse, known[1]), (porter, known[0])] {
        let new = json!({ "roleId": role, "permissionId": permission });
        demo.insert::<RolePermission>(&new).await.unwrap();
    }
    let this = json!({ "key": "test.b", "description": "Do this." });
    let that = json!({ "key": "test.a", "description": null });
    let everyone = format!("{}?pageSize=100", path::ROLES);
    let everyone = listed::<Value>(&admin, &everyone).await;
    let listed = |id: Uuid| {
        let role = everyone.iter().find(|role| role["id"] == json!(id));
        role.unwrap()["permissions"].clone()
    };
    assert_eq!(listed(nurse), json!([that, this]));
    assert_eq!(listed(porter), json!([this]));

    let change = json!({ "name": "Night nurse" });
    let read: Value = told(&admin.get(&path::role(nurse)).await, 200);
    let changed: Value = told(&admin.patch(&path::role(nurse), &change).await, 200);
    assert_eq!(read["permissions"], json!([that, this]));
    assert_eq!(changed["permissions"], json!([that, this]));
}

/// An empty list would say that somebody has no roles, and not that there is nobody.
#[tokio::test]
async fn nobody_has_no_list_of_roles() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let nobody = admin.get(&path::user_roles(Uuid::now_v7())).await;
    assert_eq!(refused(&nobody, 404), ["No such user."]);
    let without_any = path::user_roles(newcomer(&demo).await);
    let page = listed::<RoleAssignmentAnswer>(&admin, &without_any).await;
    assert_eq!(page.len(), 0);
}
