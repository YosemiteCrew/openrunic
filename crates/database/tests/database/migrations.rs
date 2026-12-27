//! Bringing a database up to date, from nothing and from where an earlier release left it.

use std::{fs, path::Path};

use openrunic_database::{
    Database, Migrated,
    testing::{self, APPLICATION, OWNER},
};

use crate::support::{ask, ask_within, connect_to, forget, new_database, rights};

const FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/migrations");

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

/// What a migration runs.
fn script(name: &str) -> String {
    fs::read_to_string(Path::new(FOLDER).join(name).join("migration.sql")).unwrap()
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
        let checksum = sha256(script(&name).as_bytes());
        Some(format!("{name} {checksum} 1 t t t"))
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
    // It makes a table, so it cannot be applied to a database that has it.
    let one = "20260912120000_prescription_fills";
    let unfinished = format!(
        r#"UPDATE "_prisma_migrations" SET "finished_at" = NULL WHERE "migration_name" = '{one}'"#
    );
    client.batch_execute(&unfinished).await.unwrap();
    let error = database.migrate(APPLICATION).await.unwrap_err().to_string();
    let problem = "was started by an earlier release and did not finish";
    assert_eq!(error, format!("migration {one}: {problem}"));

    // Marked as undone, it does not count as applied. Here it was, so the database objects.
    client
        .batch_execute(r#"UPDATE "_prisma_migrations" SET "rolled_back_at" = now() WHERE "finished_at" IS NULL"#)
        .await
        .unwrap();
    let error = database.migrate(APPLICATION).await.unwrap_err().to_string();
    assert!(error.contains("already exists"), "{error}");
    testing::discard(&address).await.unwrap();
}

/// The record as the releases before 0.6.0 made it, saying that everything after 0.1.0 has been applied.
const LEFT_BY_0_1_0: &str = r#"CREATE TABLE "_prisma_migrations" (
    "id" VARCHAR(36) PRIMARY KEY NOT NULL,
    "checksum" VARCHAR(64) NOT NULL,
    "finished_at" TIMESTAMPTZ,
    "migration_name" VARCHAR(255) NOT NULL,
    "logs" TEXT,
    "rolled_back_at" TIMESTAMPTZ,
    "started_at" TIMESTAMPTZ NOT NULL DEFAULT now(),
    "applied_steps_count" INTEGER NOT NULL DEFAULT 0
)"#;

/// The last migration of 0.1.0, and the one that fills in what those after it left out.
const FIRST_RELEASE: &str = "20260817000000_inventory";
const FILLS_IN: &str = "20261227120000_fill_in_old_rows";

/// What a practice had written with 0.1.0. `{p}` stands for all of an id but its last two digits, and `{p}00`
/// is the practice.
const FROM_BEFORE: &str = r#"
INSERT INTO "Organisation" ("id", "slug", "name", "updatedAt") VALUES ('{p}00', '{p}', 'Testville Clinic', now());
INSERT INTO "Facility" ("id", "tenantId", "name", "code", "updatedAt") VALUES ('{p}01', '{p}00', 'Testville', 'T', now());
INSERT INTO "User" ("id", "tenantId", "email", "givenName", "familyName", "updatedAt")
    VALUES ('{p}02', '{p}00', 'testina@example.org', 'Testina', 'Testersen', now());
INSERT INTO "Patient" ("id", "tenantId", "mrn", "givenName", "familyName", "birthDate", "updatedAt") VALUES
    ('{p}03', '{p}00', 'OR-3', 'Testina', 'Patientsson', '1994-03-02', now()),
    ('{p}04', '{p}00', 'OR-4', 'Exampla', 'Patientsson', '1996-03-02', now());
INSERT INTO "MedicationRequest"
    ("id", "tenantId", "patientId", "prescriberId", "display", "sigText", "quantity", "quantityUnit", "updatedAt")
    VALUES ('{p}05', '{p}00', '{p}03', '{p}02', 'Amoxicillin 500 mg', 'One a day', 30, 'capsule', now());
INSERT INTO "StockItem" ("id", "tenantId", "sku", "name", "unit", "updatedAt")
    VALUES ('{p}06', '{p}00', 'AMOX-500', 'Amoxicillin 500 mg', 'capsule', now());
INSERT INTO "StockLot"
    ("id", "tenantId", "itemId", "facilityId", "lotNumber", "receivedOn", "status", "updatedAt") VALUES
    ('{p}10', '{p}00', '{p}06', '{p}01', 'never changed', '2026-08-01', 'AVAILABLE', now()),
    ('{p}11', '{p}00', '{p}06', '{p}01', 'released later', '2026-08-01', 'QUARANTINED', now()),
    ('{p}12', '{p}00', '{p}06', '{p}01', 'recalled later', '2026-08-01', 'AVAILABLE', now());
INSERT INTO "StockPosting" ("id", "tenantId", "kind", "facilityId", "occurredOn", "postedById", "patientId",
    "prescriptionId", "updatedAt") VALUES
    ('{p}20', '{p}00', 'DISPENSE', '{p}01', '2026-08-02', '{p}02', '{p}03', '{p}05', now()),
    ('{p}21', '{p}00', 'DISPENSE', '{p}01', '2026-08-03', '{p}02', '{p}03', '{p}05', now()),
    -- Nothing left the shelf.
    ('{p}22', '{p}00', 'DISPENSE', '{p}01', '2026-08-04', '{p}02', '{p}03', '{p}05', now()),
    -- The prescription of somebody else, and none.
    ('{p}23', '{p}00', 'DISPENSE', '{p}01', '2026-08-05', '{p}02', '{p}04', '{p}05', now()),
    ('{p}24', '{p}00', 'DISPENSE', '{p}01', '2026-08-06', '{p}02', '{p}03', NULL, now()),
    -- It came back, and somebody put an entry right.
    ('{p}25', '{p}00', 'PATIENT_RETURN', '{p}01', '2026-08-07', '{p}02', '{p}03', '{p}05', now()),
    ('{p}27', '{p}00', 'CORRECTION', '{p}01', '2026-08-08', '{p}02', '{p}03', '{p}05', now());
INSERT INTO "StockMovement" ("id", "tenantId", "postingId", "lotId", "itemId", "facilityId", "kind", "quantity",
    "occurredOn", "actorId", "lotSeq", "updatedAt")
    SELECT gen_random_uuid(), "tenantId", "id", '{p}10', '{p}06', "facilityId",
        CASE WHEN "kind" = 'PATIENT_RETURN' THEN 'RETURN' ELSE 'DISPENSE' END::"StockMovementKind", 30, "occurredOn",
        "postedById", row_number() OVER (), now()
    FROM "StockPosting" WHERE "tenantId" = '{p}00' AND "id" <> '{p}22';
INSERT INTO "MessageThread" ("id", "tenantId", "subject", "patientId", "updatedAt") VALUES
    ('{p}30', '{p}00', 'Your results', '{p}03', now()), ('{p}31', '{p}00', 'The rota', NULL, now());
INSERT INTO "Message" ("id", "tenantId", "threadId", "body", "updatedAt") VALUES
    ('{p}40', '{p}00', '{p}30', 'They are normal.', now()), ('{p}41', '{p}00', '{p}30', 'Thank you.', now()),
    ('{p}42', '{p}00', '{p}31', 'Who is in on Friday?', now());
INSERT INTO "Statement" ("id", "tenantId", "patientId", "balanceCents", "status", "deliveredAt", "updatedAt") VALUES
    ('{p}50', '{p}00', '{p}03', 1400, 'DRAFT', NULL, now()),
    ('{p}51', '{p}00', '{p}03', 1500, 'SENT', '2026-08-05 10:00', now()),
    ('{p}52', '{p}00', '{p}03', 1600, 'GENERATED', NULL, now()),
    ('{p}53', '{p}00', '{p}03', 1700, 'GENERATED', NULL, now()),
    ('{p}55', '{p}00', '{p}03', 1900, 'GENERATED', NULL, now());
-- One order in each state that has its result, and what else there can be for one.
INSERT INTO "ServiceRequest"
    ("id", "tenantId", "patientId", "orderedById", "status", "code", "codeSystem", "display", "updatedAt")
    SELECT id::uuid, '{p}00', '{p}03', '{p}02', status::"ServiceRequestStatus", '24323-8', 'http://loinc.org', 'Panel',
        '2026-08-02 10:00'
    FROM (VALUES
        ('{p}60', 'SIGNED'), ('{p}61', 'TRANSMITTED'), ('{p}62', 'IN_PROGRESS'), ('{p}63', 'RESULTED'),
        ('{p}64', 'DRAFT'), ('{p}65', 'PENDED'), ('{p}66', 'COMPLETED'), ('{p}67', 'CANCELLED'),
        ('{p}68', 'ENTERED_IN_ERROR'), ('{p}70', 'SIGNED'), ('{p}71', 'SIGNED'), ('{p}72', 'SIGNED'),
        ('{p}73', 'SIGNED'), ('{p}74', 'SIGNED'), ('{p}75', 'IN_PROGRESS'), ('{p}76', 'RESULTED'), ('{p}77', 'SIGNED')
    ) AS orders (id, status);
INSERT INTO "DiagnosticReport"
    ("id", "tenantId", "patientId", "serviceRequestId", "status", "code", "display", "updatedAt")
    SELECT gen_random_uuid(), '{p}00', patient::uuid, id::uuid, status::"DiagnosticReportStatus", '24323-8', 'Panel', now()
    FROM (VALUES
        ('{p}03', '{p}60', 'FINAL'), ('{p}03', '{p}61', 'AMENDED'), ('{p}03', '{p}62', 'CORRECTED'),
        ('{p}03', '{p}63', 'FINAL'), ('{p}03', '{p}64', 'FINAL'), ('{p}03', '{p}65', 'FINAL'),
        ('{p}03', '{p}66', 'FINAL'), ('{p}03', '{p}67', 'FINAL'), ('{p}03', '{p}68', 'FINAL'),
        -- The final one is not the only one.
        ('{p}03', '{p}70', 'PRELIMINARY'), ('{p}03', '{p}70', 'APPENDED'), ('{p}03', '{p}70', 'REGISTERED'),
        ('{p}03', '{p}71', 'PARTIAL'),
        -- They were taken back, and this one is about somebody else.
        ('{p}03', '{p}72', 'CANCELLED'), ('{p}03', '{p}73', 'ENTERED_IN_ERROR'), ('{p}04', '{p}74', 'FINAL'),
        -- There is nothing new for these, and nothing at all for the last order.
        ('{p}03', '{p}75', 'REGISTERED'), ('{p}03', '{p}76', 'PRELIMINARY'), ('{p}03', NULL, 'FINAL')
    ) AS reports (patient, id, status)"#;

/// What it wrote with the releases after that. These knew of the new columns and tables.
const SINCE: &str = r#"
INSERT INTO "StockLot"
    ("id", "tenantId", "itemId", "facilityId", "lotNumber", "receivedOn", "status", "updatedAt")
    VALUES ('{p}13', '{p}00', '{p}06', '{p}01', 'came later', '2026-10-01', 'AVAILABLE', now());
INSERT INTO "StockLotStatusChange" ("id", "tenantId", "lotId", "status", "effectiveOn", "lotSeq", "updatedAt") VALUES
    (gen_random_uuid(), '{p}00', '{p}11', 'AVAILABLE', '2026-10-10', 1, now()),
    (gen_random_uuid(), '{p}00', '{p}12', 'RECALLED', '2026-10-11', 1, now()),
    (gen_random_uuid(), '{p}00', '{p}13', 'AVAILABLE', '2026-10-01', 1, now()),
    (gen_random_uuid(), '{p}00', '{p}13', 'QUARANTINED', '2026-10-12', 2, now()),
    (gen_random_uuid(), '{p}00', '{p}13', 'AVAILABLE', '2026-10-13', 3, now());
INSERT INTO "StockPosting" ("id", "tenantId", "kind", "facilityId", "occurredOn", "postedById", "patientId",
    "prescriptionId", "updatedAt")
    VALUES ('{p}26', '{p}00', 'DISPENSE', '{p}01', '2026-10-02', '{p}02', '{p}03', '{p}05', now());
INSERT INTO "StockMovement" ("id", "tenantId", "postingId", "lotId", "itemId", "facilityId", "kind", "quantity",
    "occurredOn", "actorId", "lotSeq", "updatedAt")
    VALUES (gen_random_uuid(), '{p}00', '{p}26', '{p}13', '{p}06', '{p}01', 'DISPENSE', 30, '2026-10-02', '{p}02', 1, now());
INSERT INTO "PrescriptionFill"
    ("id", "tenantId", "patientId", "prescriptionId", "stockPostingId", "filledOn", "updatedAt")
    VALUES (gen_random_uuid(), '{p}00', '{p}03', '{p}05', '{p}26', '2026-10-02', now());
-- To send a statement is no notice any more, and to send a notice counts one. The last is of a database where
-- nothing was left out, so it began at 0.
UPDATE "Statement" SET "status" = 'SENT', "deliveredAt" = now() WHERE "id" IN ('{p}52', '{p}53', '{p}55');
UPDATE "Statement" SET "dunningCycle" = 2, "lastNoticeAt" = '2026-10-03 10:00' WHERE "id" = '{p}53';
UPDATE "Statement" SET "dunningCycle" = 1, "lastNoticeAt" = '2026-10-04 10:00' WHERE "id" = '{p}55';
-- Somebody brought this one from another system, and said that the patient has been reminded once.
INSERT INTO "Statement" ("id", "tenantId", "patientId", "balanceCents", "status", "dunningCycle", "updatedAt")
    VALUES ('{p}54', '{p}00', '{p}03', 1800, 'GENERATED', 1, now())"#;

/// Everything the migrations of today were to fill in, one line for each row.
const FILLED_IN: &str = r#"
SELECT line FROM (
    SELECT concat_ws(' ', 'fill', right("stockPostingId"::text, 2), "filledOn", right("patientId"::text, 2),
        right("prescriptionId"::text, 2)) AS line FROM "PrescriptionFill"
    UNION ALL SELECT concat_ws(' ', 'lot', right("lotId"::text, 2), "effectiveOn", "lotSeq", "status")
        FROM "StockLotStatusChange"
    UNION ALL SELECT concat_ws(' ', 'message', right("id"::text, 2), coalesce(right("patientId"::text, 2), 'nobody'))
        FROM "Message"
    UNION ALL SELECT concat_ws(' ', 'statement', right("id"::text, 2), "dunningCycle",
        coalesce("lastNoticeAt"::text, 'never')) FROM "Statement"
    UNION ALL SELECT concat_ws(' ', 'order', right("id"::text, 2), "status",
        CASE WHEN "updatedAt" > '2026-08-03' THEN 'just now' END) FROM "ServiceRequest"
) AS lines ORDER BY line COLLATE "C""#;

#[tokio::test]
async fn old_rows_are_brought_to_where_the_ones_of_today_are() {
    let address = testing::empty().await.unwrap();
    let (database, client) = (Database::at(&address).unwrap(), connect_to(&address).await);
    // The owner here is no superuser. That is how it is on a managed Postgres.
    let applied = |names: &[String]| {
        let lines = names
            .iter()
            .map(|name| format!("(gen_random_uuid(), '-', now(), '{name}')"));
        let columns = r#""_prisma_migrations" ("id", "checksum", "finished_at", "migration_name")"#;
        format!(
            "INSERT INTO {columns} VALUES {}",
            lines.collect::<Vec<_>>().join(", ")
        )
    };
    let later: Vec<_> = folder()
        .into_iter()
        .filter(|name| name.as_str() > FIRST_RELEASE)
        .collect();
    let record = format!("{LEFT_BY_0_1_0}; {}", applied(&later));
    client.batch_execute(&record).await.unwrap();
    // The rights of the role are for the tables of today.
    let nobody = "openrunic_nobody_yet";
    let first = database.migrate(nobody).await.unwrap().added;
    assert_eq!(first.last(), Some(&FIRST_RELEASE));
    let practices = ["1", "2"].map(|which| format!("00000000-0000-4000-8000-000000000{which}"));
    let practices = practices.map(|start| (format!("{start}00").parse().unwrap(), start));
    for (practice, start) in &practices {
        let rows = FROM_BEFORE.replace("{p}", start);
        ask_within(&client, *practice, &rows).await.unwrap();
    }

    // The releases until 0.5.0 have been here, and the practice went on.
    let forget =
        |names: &str| format!(r#"DELETE FROM "_prisma_migrations" WHERE "migration_name" {names}"#);
    let since = forget(&format!(
        "> '{FIRST_RELEASE}' AND \"migration_name\" < '{FILLS_IN}'"
    ));
    client.batch_execute(&since).await.unwrap();
    assert_eq!(
        database.migrate(nobody).await.unwrap().added.len(),
        later.len() - 1
    );
    for (practice, start) in &practices {
        let gaps = ask_within(&client, *practice, FILLED_IN).await.unwrap();
        let expected = [
            "message 40 nobody",
            "message 41 nobody",
            "message 42 nobody",
            "order 60 SIGNED",
            "order 61 TRANSMITTED",
            "order 62 IN_PROGRESS",
            "order 63 RESULTED",
            "order 64 DRAFT",
            "order 65 PENDED",
            "order 66 COMPLETED",
            "order 67 CANCELLED",
            "order 68 ENTERED_IN_ERROR",
            "order 70 SIGNED",
            "order 71 SIGNED",
            "order 72 SIGNED",
            "order 73 SIGNED",
            "order 74 SIGNED",
            "order 75 IN_PROGRESS",
            "order 76 RESULTED",
            "order 77 SIGNED",
            "statement 50 1 never",
            "statement 51 1 never",
            "statement 52 1 never",
            "statement 53 1 never",
            "statement 55 1 never",
        ];
        assert_eq!(gaps, expected);
        let rows = SINCE.replace("{p}", start);
        ask_within(&client, *practice, &rows).await.unwrap();
    }

    let expected = [
        "fill 20 2026-08-02 03 05",
        "fill 21 2026-08-03 03 05",
        "fill 26 2026-10-02 03 05",
        "lot 10 2026-08-01 0 AVAILABLE",
        // What was released had been set aside.
        "lot 11 2026-08-01 0 QUARANTINED",
        "lot 11 2026-10-10 1 AVAILABLE",
        "lot 12 2026-10-11 1 RECALLED",
        "lot 13 2026-10-01 1 AVAILABLE",
        "lot 13 2026-10-12 2 QUARANTINED",
        "lot 13 2026-10-13 3 AVAILABLE",
        "message 40 03",
        "message 41 03",
        "message 42 nobody",
        "order 60 RESULTED just now",
        "order 61 RESULTED just now",
        "order 62 RESULTED just now",
        "order 63 RESULTED",
        "order 64 DRAFT",
        "order 65 PENDED",
        "order 66 COMPLETED",
        "order 67 CANCELLED",
        "order 68 ENTERED_IN_ERROR",
        "order 70 RESULTED just now",
        "order 71 IN_PROGRESS just now",
        "order 72 SIGNED",
        "order 73 SIGNED",
        "order 74 SIGNED",
        "order 75 IN_PROGRESS",
        "order 76 RESULTED",
        "order 77 SIGNED",
        "statement 50 0 never",
        "statement 51 1 2026-08-05 10:00:00",
        "statement 52 0 never",
        "statement 53 2 2026-10-03 10:00:00",
        "statement 54 1 never",
        "statement 55 1 2026-10-04 10:00:00",
    ];
    // The second time there is nothing left to do.
    for _ in 0..2 {
        client
            .batch_execute(&forget(&format!("= '{FILLS_IN}'")))
            .await
            .unwrap();
        assert_eq!(database.migrate(nobody).await.unwrap().added, [FILLS_IN]);
        for (practice, _) in &practices {
            assert_eq!(
                ask_within(&client, *practice, FILLED_IN).await.unwrap(),
                expected
            );
        }
    }

    // Afterwards the owner is held to every policy again, and nobody is meant.
    assert_eq!(
        ask(&client, r#"SELECT "id" FROM "Organisation""#)
            .await
            .unwrap(),
        []
    );
    testing::discard(&address).await.unwrap();
}

#[test]
fn a_migration_that_changes_rows_says_whose() {
    // For an owner who is held to the policies, a change for nobody in particular finds no row and reports success.
    let changes = ["UPDATE \"", "INSERT INTO \"", "DELETE FROM \""];
    let says_nothing = |name: &String| {
        let script = script(name);
        let mut lines = script.lines().map(str::trim_start);
        lines.any(|line| changes.iter().any(|change| line.starts_with(change)))
            && !script.contains("set_config('openrunic.tenant_id'")
    };
    let expected = [
        "20260821000000_collections_workflow",
        "20260823120000_lot_status_history",
        // The table it changes came with the same release, so nobody had a row in it.
        "20260903040000_care_team_patient_and_restrict",
        "20260912120000_prescription_fills",
        "20260918000000_message_patient_compartment",
    ];
    assert_eq!(
        folder()
            .into_iter()
            .filter(says_nothing)
            .collect::<Vec<_>>(),
        expected
    );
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
