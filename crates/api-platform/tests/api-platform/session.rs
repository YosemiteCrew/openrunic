//! Who is asking, and what they may do.

use openrunic_api_core::{Actor, Principal, testing::Demo};
use openrunic_api_platform::{path, session::MeAnswer};
use openrunic_database::{
    Filter,
    tables::practice::{User, UserFacility},
};
use serde_json::{Value, json};

use crate::support::{entries, practice, told};

async fn as_told(demo: &Demo, principal: Principal) -> MeAnswer {
    told(&demo.signed_in(principal).get(path::ME).await, 200)
}

#[tokio::test]
async fn everybody_is_told_what_every_other_route_goes_by() {
    let demo = practice().await;
    for role in [
        "clinician",
        "front-desk",
        "biller",
        "admin",
        "auditor",
        "read-only",
    ] {
        let principal = demo.principal(role);
        let me = as_told(&demo, principal.clone()).await;
        assert_eq!(me.roles, principal.roles);
        assert_eq!(
            me.permissions.len(),
            principal.permissions().len(),
            "{role}"
        );
        assert!(
            me.permissions
                .iter()
                .all(|permission| principal.permissions().contains(permission)),
            "{role}"
        );
        assert_eq!(me.user_id.unwrap().to_string(), principal.subject);
    }
}

/// An app compares two answers to find out whether anything has changed.
#[tokio::test]
async fn permissions_are_in_the_order_of_their_names() {
    let demo = practice().await;
    let several = Principal {
        roles: ["biller", "clinician", "admin"].map(str::to_owned).into(),
        ..demo.principal("clinician")
    };
    let me: Value = told(&demo.signed_in(several).get(path::ME).await, 200);
    let named: Vec<&str> = me["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap())
        .collect();
    assert!(named.is_sorted(), "{named:?}");
    assert!(named.contains(&"charge.write") && named.contains(&"role.write"));
    assert_eq!(me["roles"], json!(["biller", "clinician", "admin"]));
}

#[tokio::test]
async fn only_somebody_who_works_there_is_a_user() {
    let demo = practice().await;
    let me = as_told(&demo, demo.principal("patient-portal")).await;
    assert_eq!((me.roles.len(), me.user_id), (1, None));
    assert_eq!(me.primary_facility_id, None);
    let program = Principal {
        actor: Actor::Service,
        ..demo.principal("clinician")
    };
    let me = as_told(&demo, program).await;
    assert_eq!((me.permissions.is_empty(), me.user_id), (false, None));
}

/// A screen that shows one site at a time opens there.
#[tokio::test]
async fn whoever_works_at_several_sites_is_told_which_is_the_main_one() {
    let demo = practice().await;
    let desk = demo.signed_in_as("front-desk");
    let sites: Vec<UserFacility> = demo
        .rows(&Filter::default().is("userId", desk.user))
        .await
        .unwrap();
    let main = sites.iter().find(|site| site.is_primary).unwrap();
    let me = as_told(&demo, demo.principal("front-desk")).await;
    assert_eq!(me.primary_facility_id, Some(main.facility_id));

    // Somebody new works nowhere yet, and then at a site that is not their main one.
    let new = json!({ "email": "new@example.org", "givenName": "Nova", "familyName": "Testberg" });
    let user: User = demo.insert(&new).await.unwrap();
    let principal = Principal {
        subject: user.id.to_string(),
        ..demo.principal("front-desk")
    };
    let me = as_told(&demo, principal.clone()).await;
    assert_eq!(me.primary_facility_id, None);
    let also = json!({ "userId": user.id, "facilityId": main.facility_id, "isPrimary": false });
    demo.insert::<UserFacility>(&also).await.unwrap();
    let me = as_told(&demo, principal).await;
    assert_eq!(me.primary_facility_id, None);
}

/// A name that no role has is worth nothing, whatever it is, and it does not stop anybody from finding
/// out.
#[tokio::test]
async fn a_role_that_nobody_knows_allows_nothing() {
    let demo = practice().await;
    for roles in [vec![], vec!["constructor".to_owned()]] {
        let principal = Principal {
            roles: roles.clone(),
            ..demo.principal("clinician")
        };
        let me = as_told(&demo, principal).await;
        assert_eq!((me.roles, me.permissions), (roles, vec![]));
    }
}

#[tokio::test]
async fn asking_who_one_is_leaves_no_trace() {
    let demo = practice().await;
    let before = entries(&demo).await;
    as_told(&demo, demo.principal("clinician")).await;
    assert_eq!(entries(&demo).await, before);
    assert_eq!(demo.stranger().get(path::ME).await.status, 401);
}
