//! Who gets to a route at all, and what another practice has.

use openrunic_api_core::testing::Demo;
use openrunic_api_platform::{path, routes};
use openrunic_database::{
    Filter,
    tables::{
        practice::{Facility, Role, User},
        records::{AuditEvent, TerminologyCode, ValueSet},
    },
};
use serde_json::json;
use uuid::Uuid;

use crate::support::{done_since, entries, practice, refused};

#[tokio::test]
async fn nobody_gets_past_a_route_who_should_not() {
    practice().await.check_gates().await.unwrap();
}

/// The gates above only see that something is needed, and not whether it is the right thing.
#[test]
fn a_route_needs_what_it_is_about() {
    let routes = routes();
    let needs = routes.iter().map(|route| {
        let permissions = json!(route.permissions());
        format!("{} {} {permissions}", route.method(), route.path())
    });
    let expected = [
        r#"GET /bff/v0/me []"#,
        r#"GET /bff/v0/users ["user.read"]"#,
        r#"POST /bff/v0/users ["user.write"]"#,
        r#"GET /bff/v0/users/{id} ["user.read"]"#,
        r#"PATCH /bff/v0/users/{id} ["user.write"]"#,
        r#"GET /bff/v0/user-facilities ["user.read"]"#,
        r#"GET /bff/v0/roles ["role.read"]"#,
        r#"POST /bff/v0/roles ["role.write"]"#,
        r#"GET /bff/v0/roles/{id} ["role.read"]"#,
        r#"PATCH /bff/v0/roles/{id} ["role.write"]"#,
        r#"GET /bff/v0/role-assignments ["role.read"]"#,
        r#"GET /bff/v0/users/{id}/roles ["role.read"]"#,
        r#"POST /bff/v0/users/{id}/roles ["role.write"]"#,
        r#"GET /bff/v0/facilities ["facility.read"]"#,
        r#"POST /bff/v0/facilities ["facility.write"]"#,
        r#"GET /bff/v0/facilities/{id} ["facility.read"]"#,
        r#"PATCH /bff/v0/facilities/{id} ["facility.write"]"#,
        r#"GET /bff/v0/value-sets ["terminology.read"]"#,
        r#"POST /bff/v0/value-sets ["terminology.write"]"#,
        r#"GET /bff/v0/value-sets/{id} ["terminology.read"]"#,
        r#"PATCH /bff/v0/value-sets/{id} ["terminology.write"]"#,
        r#"GET /bff/v0/terminology ["terminology.read"]"#,
        r#"POST /bff/v0/terminology ["terminology.write"]"#,
        r#"GET /bff/v0/terminology/lookup ["terminology.read"]"#,
        r#"GET /bff/v0/terminology/{id} ["terminology.read"]"#,
        r#"PATCH /bff/v0/terminology/{id} ["terminology.write"]"#,
        r#"GET /bff/v0/audit ["audit.read"]"#,
        r#"GET /bff/v0/audit/verify ["audit.read"]"#,
        r#"GET /bff/v0/audit/{id} ["audit.read"]"#,
        r#"GET /bff/v0/quality/measures ["facility.all"]"#,
        r#"GET /bff/v0/quality/measures/{id}/report ["facility.all"]"#,
    ];
    assert_eq!(needs.collect::<Vec<_>>(), expected);
}

async fn code(demo: &Demo) -> Uuid {
    let new = json!({ "system": "https://example.invalid", "code": "A", "display": "Only there" });
    demo.insert::<TerminologyCode>(&new).await.unwrap().id
}

async fn value_set(demo: &Demo) -> Uuid {
    let new = json!({ "url": "https://example.invalid/set", "definition": {} });
    demo.insert::<ValueSet>(&new).await.unwrap().id
}

/// What one practice has does not exist for the other one, whatever is done with it.
#[tokio::test]
async fn what_another_practice_has_is_not_there() {
    let (demo, elsewhere) = (practice().await, practice().await);
    let everything = Filter::default();
    let user = elsewhere.rows::<User>(&everything).await.unwrap()[0].id;
    let role = elsewhere.rows::<Role>(&everything).await.unwrap()[0].id;
    let facility = elsewhere.rows::<Facility>(&everything).await.unwrap()[0].id;
    let entry = elsewhere.rows::<AuditEvent>(&everything).await.unwrap()[0].id;
    let (code, value_set) = (code(&elsewhere).await, value_set(&elsewhere).await);
    let ours = demo.rows::<Role>(&everything).await.unwrap()[0].id;
    let admin = demo.signed_in_as("admin");
    let before = entries(&demo).await;
    let name = json!({ "name": "Mine" });
    for (address, change, sentence) in [
        (
            path::user(user),
            json!({ "givenName": "Mine" }),
            "No such user.",
        ),
        (path::role(role), name.clone(), "No such role."),
        (path::facility(facility), name.clone(), "No such facility."),
        (path::value_set(value_set), name, "No such value set."),
        (
            path::terminology_code(code),
            json!({ "display": "Mine" }),
            "No such terminology code.",
        ),
    ] {
        assert_eq!(refused(&admin.get(&address).await, 404), [sentence]);
        assert_eq!(
            refused(&admin.patch(&address, &change).await, 404),
            [sentence]
        );
    }
    let roles = path::user_roles(user);
    assert_eq!(refused(&admin.get(&roles).await, 404), ["No such user."]);
    let given = admin.post(&roles, &json!({ "roleId": ours })).await;
    assert_eq!(refused(&given, 404), ["No such user."]);
    let entry = admin.get(&path::audit_event(entry)).await;
    assert_eq!(refused(&entry, 404), ["No such audit event."]);
    let lookup = format!("{}?system=https://example.invalid&code=A", path::LOOKUP);
    assert_eq!(admin.get(&lookup).await.status, 404);
    assert_eq!(done_since(&demo, before).await, []);
}
