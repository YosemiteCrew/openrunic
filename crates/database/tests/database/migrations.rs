//! Bringing a database up to date, from nothing and from where an earlier release left it.

use std::{fs, path::Path};

use openrunic_database::{
    Database, Migrated,
    testing::{self, APPLICATION, OWNER},
};

use crate::support::{ask, connect_to, forget, new_database, rights};

const FOLDER: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../packages/database/prisma/migrations"
);

/// The name of every migration in the folder, in order.
pub fn folder() -> Vec<String> {
    let entries = fs::read_dir(FOLDER).unwrap().map(|entry| entry.unwrap());
    let folders = entries.filter(|entry| entry.path().is_dir());
    let mut names: Vec<_> = folders
        .map(|entry| entry.file_name().into_string().unwrap())
        .collect();
    names.sort_unstable();
    names
}

#[tokio::test]
async fn a_new_database_gets_every_migration_once() {
    let address = testing::empty().await.unwrap();
    let database = Database::at(&address).unwrap();
    let migrated = database.migrate(APPLICATION).await.unwrap();
    assert_eq!(migrated.added, folder());
    assert!(migrated.has_role);
    assert_eq!(database.migrate(APPLICATION).await.unwrap().added, [""; 0]);

    // The record is the one earlier releases keep, so they can go on from here.
    let ledger = r#"SELECT concat_ws(' ', "migration_name", "checksum", "applied_steps_count",
            "finished_at" >= "started_at", "rolled_back_at" IS NULL, "logs" IS NULL)
        FROM "_prisma_migrations" ORDER BY "started_at""#;
    let recorded = ask(&connect_to(&address).await, ledger).await.unwrap();
    let expected = folder().into_iter().map(|name| {
        let script = fs::read(Path::new(FOLDER).join(&name).join("migration.sql")).unwrap();
        Some(format!("{name} {} 1 t t t", sha256(&script)))
    });
    assert_eq!(recorded, expected.collect::<Vec<_>>());
    testing::discard(&address).await.unwrap();
}

fn sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[tokio::test]
async fn the_tables_are_in_public_whatever_the_server_would_choose() {
    let address = testing::empty().await.unwrap();
    let client = connect_to(&address).await;
    client.batch_execute("CREATE SCHEMA other").await.unwrap();
    let chosen = format!("{address}%20-c%20search_path%3Dother,public");
    let database = Database::at(&chosen).unwrap();
    database.migrate(APPLICATION).await.unwrap();
    let schemas = "SELECT DISTINCT schemaname FROM pg_tables
        WHERE schemaname IN ('other', 'public')";
    let schemas = ask(&client, schemas).await.unwrap();
    assert_eq!(schemas, [Some("public".to_owned())]);
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn two_that_migrate_at_once_take_turns() {
    let address = testing::empty().await.unwrap();
    let (one, other) = (
        Database::at(&address).unwrap(),
        Database::at(&address).unwrap(),
    );
    let (one, other) = tokio::join!(one.migrate(APPLICATION), other.migrate(APPLICATION));
    let mut applied = [one.unwrap().added, other.unwrap().added];
    applied.sort_unstable();
    assert_eq!(applied[0], [""; 0]);
    assert_eq!(applied[1], folder());
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn a_migration_that_fails_leaves_nothing_behind_and_can_be_tried_again() {
    let address = testing::empty().await.unwrap();
    let (database, client) = (Database::at(&address).unwrap(), connect_to(&address).await);
    // In the way of the second migration, after much of it has run.
    client
        .batch_execute(r#"CREATE VIEW "TerminologyCode" AS SELECT 1"#)
        .await
        .unwrap();
    let names = folder();
    let error = database.migrate(APPLICATION).await.unwrap_err().to_string();
    let expected = format!("migration {}: the database refused: ", names[1]);
    assert!(error.starts_with(&expected), "{error}");

    let tables = "SELECT relname FROM pg_class WHERE relnamespace = 'public'::regnamespace
        AND relname IN ('Patient', 'TerminologyCode')";
    let left = ask(&client, tables).await.unwrap();
    assert_eq!(left, [Some("TerminologyCode".to_owned())]);

    client
        .batch_execute(r#"DROP VIEW "TerminologyCode""#)
        .await
        .unwrap();
    assert_eq!(
        database.migrate(APPLICATION).await.unwrap().added,
        names[1..]
    );
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn the_database_of_another_program_is_left_as_it_is() {
    let address = testing::empty().await.unwrap();
    let (database, client) = (Database::at(&address).unwrap(), connect_to(&address).await);
    client
        .batch_execute("CREATE TABLE theirs ()")
        .await
        .unwrap();
    let error = database.migrate(APPLICATION).await.unwrap_err().to_string();
    let expected = "the database refused: it has tables, and no record that openrunic made them; \
                    openrunic needs a database of its own (P0001)";
    assert_eq!(error, expected);

    let tables = "SELECT tablename FROM pg_tables WHERE schemaname = 'public'";
    let tables = ask(&client, tables).await.unwrap();
    assert_eq!(tables, [Some("theirs".to_owned())]);
    assert_eq!(rights(&client, APPLICATION, "theirs").await, "");
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn a_migration_that_was_left_half_done_is_for_somebody_to_look_at() {
    let address = testing::empty().await.unwrap();
    let (database, client) = (Database::at(&address).unwrap(), connect_to(&address).await);
    database.migrate(APPLICATION).await.unwrap();
    let last = folder().pop().unwrap();
    let unfinished = format!(
        r#"UPDATE "_prisma_migrations" SET "finished_at" = NULL WHERE "migration_name" = '{last}'"#
    );
    client.batch_execute(&unfinished).await.unwrap();
    let error = database.migrate(APPLICATION).await.unwrap_err().to_string();
    let problem = "was started by an earlier release and did not finish";
    assert_eq!(error, format!("migration {last}: {problem}"));

    // Marked as undone, it does not count as applied. Here it was, so the database objects.
    client
        .batch_execute(r#"UPDATE "_prisma_migrations" SET "rolled_back_at" = now() WHERE "finished_at" IS NULL"#)
        .await
        .unwrap();
    let error = database.migrate(APPLICATION).await.unwrap_err().to_string();
    assert!(error.contains("already exists"), "{error}");
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn a_role_that_was_made_late_gets_its_rights_the_next_time() {
    let (address, administrator, role) = new_database().await;
    let database = Database::at(&address).unwrap();
    let migrated = database.migrate(&role).await.unwrap();
    assert!(!migrated.has_role);

    let create = format!("CREATE ROLE {role}");
    administrator.batch_execute(&create).await.unwrap();
    let migrated = database.migrate(&role).await.unwrap();
    assert_eq!(
        migrated,
        Migrated {
            added: Vec::new(),
            role: role.clone(),
            has_role: true
        }
    );
    let everything = "SELECT INSERT UPDATE DELETE";
    assert_eq!(rights(&administrator, &role, "Patient").await, everything);
    for ledger in [
        "AuditEvent",
        "PrescriptionFill",
        "StockLotStatusChange",
        "StockMovement",
    ] {
        assert_eq!(
            rights(&administrator, &role, ledger).await,
            "SELECT INSERT",
            "{ledger}"
        );
    }
    assert_eq!(
        rights(&administrator, &role, "_prisma_migrations").await,
        ""
    );

    // And on what a later migration makes.
    let create = format!(r#"SET ROLE {OWNER}; CREATE TABLE "Later" (); SET ROLE NONE"#);
    administrator.batch_execute(&create).await.unwrap();
    assert_eq!(rights(&administrator, &role, "Later").await, everything);
    forget(&address, &role).await;
}

#[tokio::test]
async fn a_role_with_another_name_has_the_same_rights() {
    let (address, administrator, role) = new_database().await;
    administrator
        .batch_execute(&format!("CREATE ROLE {role}"))
        .await
        .unwrap();
    // As the address of an earlier release says it.
    let named = format!("{address}%20-c%20openrunic.app_role%3D{role}");
    let migrated = Database::at(&named)
        .unwrap()
        .migrate(APPLICATION)
        .await
        .unwrap();
    assert!(migrated.has_role);
    assert_eq!(migrated.role, role);
    let everything = "SELECT INSERT UPDATE DELETE";
    assert_eq!(rights(&administrator, &role, "Patient").await, everything);
    assert_eq!(
        rights(&administrator, &role, "StockMovement").await,
        "SELECT INSERT"
    );
    assert_eq!(rights(&administrator, APPLICATION, "Patient").await, "");
    forget(&address, &role).await;
}

#[tokio::test]
async fn what_an_operator_took_away_is_not_given_back() {
    let (address, administrator, role) = new_database().await;
    let database = Database::at(&address).unwrap();
    administrator
        .batch_execute(&format!("CREATE ROLE {role}"))
        .await
        .unwrap();
    database.migrate(&role).await.unwrap();
    let stricter = format!(r#"REVOKE DELETE ON "Patient" FROM {role}"#);
    administrator.batch_execute(&stricter).await.unwrap();
    database.migrate(&role).await.unwrap();
    assert_eq!(
        rights(&administrator, &role, "Patient").await,
        "SELECT INSERT UPDATE"
    );
    forget(&address, &role).await;
}

#[tokio::test]
async fn a_role_that_no_policy_would_hold_is_refused() {
    let (address, administrator, role) = new_database().await;
    let database = Database::at(&address).unwrap();
    database.migrate(&role).await.unwrap();
    let member = format!("IN ROLE {OWNER}");
    for (attribute, problem) in [
        ("SUPERUSER", "is not held to any policy"),
        ("BYPASSRLS", "is not held to any policy"),
        (&member, "belongs to a role that does"),
    ] {
        let create = format!("DROP ROLE IF EXISTS {role}; CREATE ROLE {role} {attribute}");
        administrator.batch_execute(&create).await.unwrap();
        let refused = database.migrate(&role).await.unwrap_err().to_string();
        assert!(refused.contains(problem), "{attribute}: {refused}");
    }
    forget(&address, &role).await;

    let address = testing::empty().await.unwrap();
    let database = Database::at(&address).unwrap();
    database.migrate(APPLICATION).await.unwrap();
    let refused = database.migrate(OWNER).await.unwrap_err().to_string();
    assert!(refused.contains("owns tables"), "{refused}");
    testing::discard(&address).await.unwrap();
}
