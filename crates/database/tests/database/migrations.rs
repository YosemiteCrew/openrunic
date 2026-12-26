//! Bringing a database up to date, from nothing and from where an earlier release left it.

use std::{fs, path::Path};

use openrunic_database::{
    Database, Migrated,
    testing::{self, APPLICATION, OWNER},
};

use tokio_postgres::Client;

use crate::support::ask;

const FOLDER: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../packages/database/prisma/migrations"
);

/// The name of every migration in the folder, in order.
fn folder() -> Vec<String> {
    let entries = fs::read_dir(FOLDER).unwrap().map(|entry| entry.unwrap());
    let folders = entries.filter(|entry| entry.path().is_dir());
    let mut names: Vec<_> = folders
        .map(|entry| entry.file_name().into_string().unwrap())
        .collect();
    names.sort_unstable();
    names
}

async fn connect(address: &str) -> Client {
    let config: tokio_postgres::Config = address.parse().unwrap();
    let (client, connection) = config.connect(tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    client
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
    let recorded = ask(&connect(&address).await, ledger).await.unwrap();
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
    let (database, client) = (Database::at(&address).unwrap(), connect(&address).await);
    // In the way of the second migration, after much of it has run.
    client
        .batch_execute(r#"CREATE TABLE "TerminologyCode" ()"#)
        .await
        .unwrap();
    let names = folder();
    let error = database.migrate(APPLICATION).await.unwrap_err().to_string();
    let expected = format!("migration {}: the database refused: ", names[1]);
    assert!(error.starts_with(&expected), "{error}");

    let tables = "SELECT relname FROM pg_class WHERE relnamespace = 'public'::regnamespace
        AND relkind = 'r' AND relname IN ('Patient', 'TerminologyCode')";
    let left = ask(&client, tables).await.unwrap();
    assert_eq!(left, [Some("TerminologyCode".to_owned())]);

    client
        .batch_execute(r#"DROP TABLE "TerminologyCode""#)
        .await
        .unwrap();
    assert_eq!(
        database.migrate(APPLICATION).await.unwrap().added,
        names[1..]
    );
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn a_migration_that_was_left_half_done_is_for_somebody_to_look_at() {
    let address = testing::empty().await.unwrap();
    let (database, client) = (Database::at(&address).unwrap(), connect(&address).await);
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

/// Which rights on a table a role holds.
async fn rights(client: &Client, role: &str, table: &str) -> String {
    let sql = format!(
        "SELECT string_agg(name, ' ' ORDER BY at) FROM unnest(
            ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE', 'TRUNCATE']) WITH ORDINALITY x(name, at)
        WHERE has_table_privilege('{role}', '\"{table}\"', name)"
    );
    ask(client, &sql)
        .await
        .unwrap()
        .remove(0)
        .unwrap_or_default()
}

/// A new database, the connection of somebody who administers it, and the name for a new role.
async fn new() -> (String, Client, String) {
    let address = testing::empty().await.unwrap();
    let administrator = connect(&address).await;
    administrator.batch_execute("SET ROLE NONE").await.unwrap();
    (
        address,
        administrator,
        format!("openrunic_test_{}", uuid::Uuid::now_v7().simple()),
    )
}

/// Deletes both. A role cannot go before the last thing it has rights on.
async fn forget(address: &str, role: &str) {
    testing::discard(address).await.unwrap();
    let administrator = connect(&testing::address(OWNER).await.unwrap()).await;
    let drop = format!("SET ROLE NONE; DROP ROLE {role}");
    administrator.batch_execute(&drop).await.unwrap();
}

#[tokio::test]
async fn a_role_that_was_made_late_gets_its_rights_the_next_time() {
    let (address, administrator, role) = new().await;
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
    let (address, administrator, role) = new().await;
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
    let (address, administrator, role) = new().await;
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
    let (address, administrator, role) = new().await;
    let database = Database::at(&address).unwrap();
    database.migrate(&role).await.unwrap();
    for attribute in ["SUPERUSER", "BYPASSRLS"] {
        let create = format!("DROP ROLE IF EXISTS {role}; CREATE ROLE {role} {attribute}");
        administrator.batch_execute(&create).await.unwrap();
        let refused = database.migrate(&role).await.unwrap_err().to_string();
        assert!(
            refused.contains("is not held to any policy"),
            "{attribute}: {refused}"
        );
    }
    forget(&address, &role).await;

    let address = testing::empty().await.unwrap();
    let database = Database::at(&address).unwrap();
    database.migrate(APPLICATION).await.unwrap();
    let refused = database.migrate(OWNER).await.unwrap_err().to_string();
    assert!(refused.contains("owns tables"), "{refused}");
    testing::discard(&address).await.unwrap();
}
