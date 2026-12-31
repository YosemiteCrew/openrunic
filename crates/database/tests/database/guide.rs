//! What the guide has somebody write into an empty database who begins with a practice of their own.

use openrunic_database::{
    Database, Filter, Practice,
    tables::{
        Table,
        practice::{Facility, Organisation, Role, RoleAssignment, User, UserFacility},
        registration::Payer,
    },
    testing,
};
use uuid::Uuid;

/// The scripts for it in the guide, in their order.
fn scripts() -> Vec<&'static str> {
    let guide = include_str!("../../../../docs/self-hosting.md");
    let (_, part) = guide
        .split_once("\n### Begin with a practice of your own\n")
        .unwrap();
    let (part, _) = part.split_once("\n---\n").unwrap();
    let scripts = part.split("```sql\n").skip(1);
    scripts
        .map(|rest| rest.split_once("```").unwrap().0)
        .collect()
}

#[tokio::test]
async fn a_practice_of_ones_own_has_everything_it_begins_with() {
    let address = testing::empty().await.unwrap();
    let database = Database::at(&address).unwrap();
    database.migrate(testing::APPLICATION).await.unwrap();
    let [practice, payer] = scripts()[..] else {
        panic!("the guide has other scripts now")
    };
    let made = testing::administer(&address, practice).await.unwrap();
    let ids: Vec<Uuid> = made.concat().iter().map(|id| id.parse().unwrap()).collect();
    let [tenant, sub, site] = ids[..] else {
        panic!("{made:?}")
    };
    assert!(
        testing::administer(&address, payer)
            .await
            .unwrap()
            .is_empty()
    );

    let practice = database.practice(tenant).await.unwrap();
    let only = Filter::default();
    async fn one<T: Table>(practice: &Practice, filter: &Filter) -> T {
        let mut rows: Vec<T> = practice.list(filter, &[], 0..9).await.unwrap();
        assert_eq!(rows.len(), 1);
        rows.remove(0)
    }
    let itself: Organisation = one(&practice, &only).await;
    let (there, first): (Facility, User) =
        (one(&practice, &only).await, one(&practice, &only).await);
    assert_eq!((itself.id, there.id, first.id), (tenant, site, sub));
    let works: UserFacility = one(&practice, &only).await;
    assert_eq!((works.user_id, works.facility_id), (sub, site));
    // What somebody may do is what their sign-in server says, and these are called as it calls them.
    let roles: Vec<Role> = practice.list(&only, &[], 0..99).await.unwrap();
    let mut keys: Vec<_> = roles.iter().map(|role| role.key.as_str()).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "admin",
            "auditor",
            "biller",
            "clinician",
            "front-desk",
            "read-only",
            "stock-keeper"
        ]
    );
    let given: RoleAssignment = one(&practice, &only).await;
    let role = roles.iter().find(|role| role.id == given.role_id).unwrap();
    assert_eq!(
        (role.key.as_str(), given.user_id, given.facility_id),
        ("admin", sub, None)
    );
    let payer: Payer = one(&practice, &only).await;
    assert_eq!(payer.x12_payer_id.as_deref(), Some("PMH01"));
    drop(practice);
    testing::discard(&address).await.unwrap();
}
