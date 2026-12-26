//! Taking a backup, proving that it can be restored, and restoring it, on a real database. What is
//! tried here is what somebody finds out on the worst day of the year otherwise.

use std::{
    env,
    fs::File,
    time::{Duration, SystemTime},
};

use jiff::{SignedDuration, Timestamp};
use openrunic_database::Database as Openrunic;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::support::{
    Database, Installation, MIGRATIONS, PRACTICE, Ran, address, ask, in_container,
};

/// Takes a backup and answers with its name, which its two files start with.
fn take(installation: &Installation) -> String {
    installation.run(&["backup"]).succeeded();
    let files = installation.folder.list("backups");
    files.last().unwrap().split('.').next().unwrap().to_owned()
}

fn manifest(installation: &Installation, name: &str) -> Value {
    let manifest = installation
        .folder
        .read(&format!("backups/{name}.manifest.json"));
    serde_json::from_str(&manifest).unwrap()
}

/// Writes other values into the manifest of a backup.
fn change(installation: &Installation, name: &str, fields: &Value) {
    let mut manifest = manifest(installation, name);
    for (field, value) in fields.as_object().unwrap() {
        manifest[field] = value.clone();
    }
    let path = format!("backups/{name}.manifest.json");
    installation.folder.write(&path, manifest.to_string());
}

/// Runs `verify-backup`. It always restores into the same database, so only one test at a time can.
fn verify(installation: &Installation, arguments: &[&str]) -> Ran {
    let lock = File::create(env::temp_dir().join("openrunic-ops-verify.lock")).unwrap();
    lock.lock().unwrap();
    let ran = installation.run(&[&["verify-backup"], arguments].concat());
    ask(
        "postgres",
        "DROP DATABASE IF EXISTS openrunic_verify WITH (FORCE)",
    );
    ran
}

/// What is in the tables of [`PRACTICE`].
fn contents(database: &Database) -> String {
    database.ask(
        r#"TABLE "Patient" ORDER BY 1; TABLE "Appointment" ORDER BY 1; TABLE "Encounter" ORDER BY 1;
           TABLE "_prisma_migrations" ORDER BY 1;"#,
    )
}

const MIGRATE: &str = "compose up --build --exit-code-from migrate migrate";

/// What `docker` does to ask something in a database, next to what a command asks there.
fn meanwhile(database: &Database, statement: &str) -> String {
    let psql = in_container().replace("shift 6; exec ", "");
    let statement = statement.replace('"', "\\\"");
    let asks = format!(
        "psql -U postgres -d {} -qc \"{statement}\" </dev/null >&2",
        database.0
    );
    psql.replace("\"$@\"", &asks)
}

#[test]
fn a_backup_says_what_is_in_it() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);

    let said = installation.run(&["backup"]).succeeded();

    let files = installation.folder.list("backups");
    let [archive, described] = files.as_slice() else {
        panic!("{files:?}")
    };
    let name = archive.strip_suffix(".dump").unwrap();
    assert_eq!(*described, format!("{name}.manifest.json"));
    let expected = format!(
        "\
Taking a backup
  archive   ~/backups/{name}.dump (0.0 MB)
  manifest  ~/backups/{name}.manifest.json
  contents  9 rows across 4 tables
  took      0.0s

A backup nobody has restored is a hypothesis. Run `openrunic-ops verify-backup`.
"
    );
    assert_eq!(said, expected);

    let created = manifest(&installation, name)["createdAt"]
        .as_str()
        .unwrap()
        .to_owned();
    // openrunic-20260813T121500Z is 2026-08-13T12:15:00.000Z.
    let moment = created.replace(['-', ':'], "");
    assert_eq!(
        name,
        format!("openrunic-{}Z", moment.split('.').next().unwrap())
    );
    let archive = std::fs::read(installation.folder.path().join("backups").join(archive)).unwrap();
    assert!(archive.starts_with(b"PGDMP"));
    let digest = |row: &str| database.ask(&format!("SELECT md5('{row}')"));
    let patient = "0198f000-0000-7000-8000-000000000002";
    let expected = format!(
        r#"{{
  "formatVersion": 1,
  "createdAt": "{created}",
  "archive": "{name}.dump",
  "archiveBytes": {bytes},
  "archiveSha256": "{hash}",
  "postgresVersion": "{version}",
  "database": "{database}",
  "appliedMigrations": [
    "20260101000000_init",
    "20260102000000_add"
  ],
  "rowCounts": {{
    "Appointment": 1,
    "Encounter": 3,
    "Patient": 2,
    "_prisma_migrations": 3
  }},
  "totalRows": 9,
  "samplePatientId": "{patient}",
  "sampleChartDigests": {{
    "Appointment": "{nothing}",
    "Encounter": "{visits}"
  }},
  "objectStores": []
}}
"#,
        bytes = archive.len(),
        hash = Sha256::digest(&archive)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>(),
        version = database.ask("SHOW server_version"),
        database = database.0,
        nothing = digest("empty"),
        visits = digest(&format!(
            "(2,{patient},\"First visit\")|(3,{patient},Follow-up)"
        )),
    );
    assert_eq!(
        installation
            .folder
            .read(&format!("backups/{name}.manifest.json")),
        expected
    );
}

#[test]
fn a_good_backup_passes_every_check() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let name = take(&installation);
    let taken = manifest(&installation, &name)["createdAt"]
        .as_str()
        .unwrap()
        .to_owned();

    // Named or not, and with a flag that means nothing here in front of it.
    let path = format!("backups/{name}.manifest.json");
    for arguments in [&[][..], &[path.as_str()], &["--quietly", &path]] {
        let said = verify(&installation, arguments).succeeded();
        let expected = format!(
            "\
Verifying ~/{path}
  taken {taken}

Restoring into a scratch database (the live one is not touched)

  ok    archive checksum       matches the manifest
  ok    archive readable       11 objects in the table of contents
  ok    row counts             4 tables, 9 rows, all matching
  ok    migration history      2 applied migration(s)
  ok    sample patient chart   2 tables digest-identical for patient 0198f000-0000-7000-8000-000000000002

  verified in 0.0s
"
        );
        assert_eq!(said, expected);
    }
}

#[test]
fn everything_that_did_not_come_back_is_named() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let name = take(&installation);
    // The same as if the archive had lost it.
    let recorded = manifest(&installation, &name);
    let mut digests = recorded["sampleChartDigests"].clone();
    digests["Allergy"] = json!("0");
    digests["Encounter"] = json!("0");
    let counts = json!({ "Allergy": 2, "Appointment": 1, "Encounter": 4 });
    let fields = json!({
        "archiveSha256": "0",
        "appliedMigrations": ["20260101000000_init"],
        "rowCounts": counts,
        "sampleChartDigests": digests,
    });
    change(&installation, &name, &fields);

    let said = verify(&installation, &[]).refused();

    let (_, checks) = said.split_once("(the live one is not touched)\n").unwrap();
    let expected = "
  FAIL  archive checksum       DOES NOT match the manifest - the archive has changed since it was written
  ok    archive readable       11 objects in the table of contents
  FAIL  row counts             mismatched: Allergy expected 2 got 0; Encounter expected 4 got 3
  FAIL  migration history      2 applied migration(s)
  FAIL  sample patient chart   differing tables: Allergy, Encounter

  verified in 0.0s

This backup is NOT restorable. Do not rely on it. Take a new one and
verify that instead; if it fails too, the problem is the database, not
the backup.
";
    assert_eq!(checks, expected);
}

#[test]
fn an_archive_with_nothing_in_it_is_not_a_backup() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let name = take(&installation);
    let nothing = Database::new("").dump();
    installation
        .folder
        .write(&format!("backups/{name}.dump"), nothing);

    let said = verify(&installation, &[]).refused();

    let expected = "\n  FAIL  archive readable       0 objects in the table of contents\n";
    assert!(said.contains(expected), "{said}");
}

#[test]
fn a_backup_taken_while_people_work_is_a_good_one() {
    let database = Database::new(PRACTICE);
    // One visit is written before the rows are counted, and another before the archive is made.
    let visit = r#"INSERT INTO "Encounter" SELECT max(id) + 1,
                   '0198f000-0000-7000-8000-000000000002' FROM "Encounter""#;
    let write = meanwhile(&database, visit);
    let before_counting = psql_after(&format!("*'SELECT relname, '*) {write}"));
    let installation = Installation::with(&database)
        .docker("* psql *", &before_counting)
        .docker("* pg_dump *", &format!("{write}; {}", in_container()));

    let name = take(&installation);

    assert_eq!(database.ask(r#"SELECT count(*) FROM "Encounter""#), "5");
    assert_eq!(manifest(&installation, &name)["rowCounts"]["Encounter"], 3);
    let installation = installation.docker("* psql *", &in_container());
    let said = verify(&installation, &[]).succeeded();
    assert!(
        said.contains("  ok    row counts             4 tables, 9 rows, all matching\n"),
        "{said}"
    );
}

#[test]
fn a_connection_that_ends_while_the_archive_is_written_does_no_harm() {
    // Writing it can take an hour, and a server may not wait that long for somebody who says nothing.
    let database = Database::new(PRACTICE);
    let ends = "SELECT pg_terminate_backend(pid) FROM pg_stat_activity
                 WHERE datname = current_database() AND pid <> pg_backend_pid()";
    let dumps = in_container().replace("shift 6; exec ", "shift 6; ");
    let dumps = format!("{dumps} && {}", meanwhile(&database, ends));
    let installation = Installation::with(&database).docker("* pg_dump *", &dumps);

    take(&installation);

    verify(&installation, &[]).succeeded();
}

#[test]
fn what_somebody_set_up_for_psql_does_not_get_into_a_backup() {
    let database = Database::new(PRACTICE);
    let file = format!("/tmp/{}.psqlrc", database.0);
    let run = in_container().replace("shift 6; exec ", "");
    let prepare = run.replace(
        "\"$@\"",
        &format!("sh -c 'echo \"\\timing on\" >{file}' </dev/null"),
    );
    let uses_it = run.replace("exec -i", &format!("exec -i -e PSQLRC={file}"));
    let installation =
        Installation::with(&database).docker("* psql *", &format!("shift 6; {prepare}; {uses_it}"));

    let said = installation.run(&["backup"]).succeeded();

    assert!(
        said.contains("  contents  9 rows across 4 tables\n"),
        "{said}"
    );
}

#[test]
fn a_practice_that_has_seen_nobody_yet_has_no_sample() {
    let database = Database::new(PRACTICE);
    database.ask(r#"TRUNCATE "Encounter"; DROP TABLE "_prisma_migrations""#);
    let installation = Installation::with(&database);

    let name = take(&installation);

    let manifest = manifest(&installation, &name);
    assert_eq!(manifest["samplePatientId"], Value::Null);
    assert_eq!(manifest["sampleChartDigests"], json!({}));
    assert_eq!(manifest["appliedMigrations"], json!([]));
    let said = verify(&installation, &[]).succeeded();
    let expected = "
  ok    archive checksum       matches the manifest
  ok    archive readable       9 objects in the table of contents
  ok    row counts             3 tables, 3 rows, all matching
  ok    migration history      0 applied migration(s)

  verified in 0.0s
";
    assert!(said.ends_with(expected), "{said}");
}

#[test]
fn what_postgres_cannot_read_ends_a_backup() {
    // To take any of these for a practice without visits or without migrations would make a backup
    // that looks good and has nothing to compare.
    let visits = r#"CREATE TABLE "Encounter" ("patientId" TEXT);"#;
    let tables = [
        (
            r#"CREATE TABLE "Patient" (id INT)"#.to_owned(),
            "psql failed: ERROR:  relation \"Encounter\" does not exist\n",
        ),
        (
            format!(r#"{visits} INSERT INTO "Encounter" VALUES ('7')"#),
            "the identifier of a patient is not a UUID: 7\n",
        ),
        (
            format!(r#"{visits} INSERT INTO "Encounter" VALUES (NULL)"#),
            "psql gave an answer that cannot be read: \n",
        ),
        (
            format!(r#"{visits} CREATE TABLE "_prisma_migrations" (id INT)"#),
            "psql failed: ERROR:  column \"migration_name\" does not exist\n",
        ),
    ];
    for (tables, expected) in tables {
        let database = Database::new(&tables);
        let installation = Installation::with(&database);
        let error = installation.run(&["backup"]).stopped();
        assert!(error.starts_with(expected), "{error}");
        let files = installation.folder.list("backups");
        assert!(
            !files.iter().any(|name| name.ends_with(".json")),
            "{files:?}"
        );
    }
}

#[test]
fn a_count_that_is_no_number_ends_a_backup() {
    let database = Database::new(PRACTICE);
    let counting_badly = psql_after(r#"*::bigint) line="SELECT relname, 'many'""#);
    let installation = Installation::with(&database).docker("* psql *", &counting_badly);

    let error = installation.run(&["backup"]).stopped();

    let expected = "psql gave an answer that cannot be read: many\n";
    assert!(error.starts_with(expected), "{error}");
}

/// What `docker` does to pass on to `psql` every line it is asked, after a look at each with this
/// `case` of the shell.
fn psql_after(case: &str) -> String {
    format!(
        "while IFS= read -r line; do case \"$line\" in {case} ;; esac; printf '%s\\n' \"$line\"; \
         done | {{ {}; }}",
        in_container()
    )
}

#[test]
fn old_backups_are_deleted_after_a_new_one() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let folder = &installation.folder;
    let days = |days: u64| Duration::from_secs(days * 24 * 60 * 60);
    let hour = Duration::from_secs(60 * 60);
    let files = [
        // Two old ones go.
        ("openrunic-20260101T000000Z.dump", days(30) + hour),
        ("openrunic-20260101T000000Z.manifest.json", days(400)),
        // Not one that is not old enough yet,
        ("openrunic-20260102T000000Z.dump", days(30) - hour),
        // and nothing this command did not write, however old it is.
        ("openrunic-before-the-move.dump", days(400)),
        ("openrunic-20260101T000000Z.dump.gpg", days(400)),
        ("openrunic-20260101T000000Z", days(400)),
        ("notes.txt", days(400)),
    ];
    let write = || {
        for (name, age) in files {
            let path = folder.write(&format!("backups/{name}"), "");
            let file = File::options().write(true).open(path).unwrap();
            file.set_modified(SystemTime::now() - age).unwrap();
        }
    };

    write();
    let said = installation.run(&["backup"]).succeeded();

    assert!(
        said.contains("  took      0.0s\n  pruned    2 file(s) past the retention window\n\n"),
        "{said}"
    );
    let left = folder.list("backups");
    let gone = |name: &&str| !left.iter().any(|file| file == name);
    let gone: Vec<_> = files.iter().map(|(name, _)| *name).filter(gone).collect();
    assert_eq!(
        gone,
        [
            "openrunic-20260101T000000Z.dump",
            "openrunic-20260101T000000Z.manifest.json"
        ]
    );
    assert_eq!(left.len(), files.len() - 2 + 2);

    // With 0, or a number nobody can read, nothing is ever too old.
    let environment = folder.read(".env");
    for days in ["0", "a month"] {
        // Two backups of the same second would have the same name.
        std::fs::remove_dir_all(folder.path().join("backups")).unwrap();
        write();
        folder.write(
            ".env",
            format!("{environment}OPENRUNIC_BACKUP_RETAIN_DAYS={days}\n"),
        );
        let said = installation.run(&["backup"]).succeeded();
        assert!(!said.contains("pruned"), "{said}");
        assert_eq!(folder.list("backups").len(), files.len() + 2);
    }
}

#[test]
fn a_backup_that_failed_deletes_nothing() {
    let database = Database::new(PRACTICE);
    let complaint = "echo 'pg_dump: error: server closed the connection' >&2; echo half; exit 1";
    let installation = Installation::with(&database).docker("* pg_dump *", complaint);
    let old = "backups/openrunic-20260101T000000Z.manifest.json";
    let path = installation.folder.write(old, "");
    let file = File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH).unwrap();

    let error = installation.run(&["backup"]).stopped();

    assert_eq!(
        error,
        "pg_dump failed: pg_dump: error: server closed the connection\n"
    );
    // The half that was written is gone. Somebody could take it for a backup, and it takes up room
    // that the disk may have run out of.
    let old = ["openrunic-20260101T000000Z.manifest.json"];
    assert_eq!(installation.folder.list("backups"), old);
}

#[test]
fn a_full_disk_leaves_no_half_of_a_backup() {
    // So many tables that their manifest has more than four kilobytes, which is where the disk ends.
    let tables = (10..80).map(|table| format!("CREATE TABLE \"{}{table}\" ();", "t".repeat(60)));
    let database = Database::new(&[PRACTICE.to_owned(), tables.collect()].concat());
    // When coverage is measured, the program writes down what it ran, and that would not fit either.
    let full = "trap '' XFSZ; ulimit -f 4; export LLVM_PROFILE_FILE=/dev/null; PATH=${0%/*}; \
                exec \"$PATH/openrunic-ops\" \"$@\"";
    for (dump, too_large) in [
        ("head -c 10000 /dev/zero", ".dump"),
        ("echo tiny", ".manifest.json"),
    ] {
        let installation = Installation::with(&database).docker("* pg_dump *", dump);
        let folder = &installation.folder;
        installation.run(&["--help"]).succeeded();
        folder.program("on-a-full-disk", full);

        let ran = folder.run_from("", "bin/on-a-full-disk", &["backup"]);

        let error = ran.stopped();
        let reason = format!("{too_large}: File too large (os error 27)\n");
        assert!(error.ends_with(&reason), "{error}");
        assert_eq!(folder.list("backups"), [""; 0]);
    }
}

#[test]
fn a_backup_is_never_written_over_another_one() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let folder = &installation.folder;
    // Whichever second it is taken in, there is one already.
    let now = Timestamp::now();
    let names: Vec<_> = (0..3600)
        .map(|second| now + SignedDuration::from_secs(second))
        .map(|moment| moment.strftime("openrunic-%Y%m%dT%H%M%SZ.dump").to_string())
        .collect();
    for name in &names {
        folder.write(&format!("backups/{name}"), "whole");
    }

    let error = installation.run(&["backup"]).stopped();

    assert!(
        error.ends_with(".dump: File exists (os error 17)\n"),
        "{error}"
    );
    assert_eq!(folder.list("backups"), names);
    for name in &names {
        assert_eq!(folder.read(&format!("backups/{name}")), "whole");
    }
}

#[test]
fn replacing_the_live_database_has_to_be_confirmed() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let name = take(&installation);
    let taken = manifest(&installation, &name)["createdAt"]
        .as_str()
        .unwrap()
        .to_owned();
    database.ask(r#"DELETE FROM "Encounter""#);
    let before = contents(&database);
    installation.calls();

    let path = format!("backups/{name}.manifest.json");
    for arguments in [
        &["restore"][..],
        &["restore", &path],
        &["restore", "--into", &database.0],
    ] {
        let expected = format!(
            "\
This will DESTROY the current contents of the live database and replace
them with the backup taken at {taken}.

Re-run with --yes when that is what you want, or use --into <database>
to restore alongside the live one instead.
"
        );
        assert_eq!(installation.run(arguments).refused(), expected);
    }
    assert_eq!(installation.calls(), [""; 0]);
    assert_eq!(contents(&database), before);
}

#[test]
fn a_restore_brings_back_exactly_what_was_there() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let before = contents(&database);
    let name = take(&installation);
    database.ask(r#"DELETE FROM "Encounter"; CREATE TABLE "Later" (id INT); DROP TABLE "Patient""#);
    installation.calls();

    // Wherever the word is, and whether or not the backup is named.
    let path = format!("backups/{name}.manifest.json");
    for arguments in [
        &["restore", "--yes"][..],
        &["restore", "--yes", &path],
        &["restore", &path, "--yes"],
    ] {
        let said = installation.run(arguments).succeeded();
        let expected = format!(
            "\
Restoring ~/backups/{name}.dump
  into database {database}

  restored 9 rows in 0.0s
  manifest recorded 9 rows

Preparing the database for the API
containers are up

Restart the stack so the API reconnects: `docker compose restart api`.
",
            database = database.0
        );
        assert_eq!(said, expected);
        assert_eq!(contents(&database), before);
        assert_eq!(database.ask("SELECT to_regclass('\"Later\"') IS NULL"), "t");
        assert_eq!(installation.started(), [MIGRATE]);
    }
}

#[test]
fn whoever_is_still_connected_is_no_obstacle() {
    let database = Database::new(PRACTICE);
    // Capitals are where a name and what the server makes of it part.
    let name = format!("{}_Live", database.0);
    ask("postgres", &format!("CREATE DATABASE \"{name}\""));
    ask(&name, PRACTICE);
    let environment = format!("POSTGRES_USER=postgres\nPOSTGRES_DB=\"{name}\"\n");
    let installation =
        Installation::new(&environment).docker("* exec -T postgres *", &in_container());
    take(&installation);

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let connected = Openrunic::at(&address(&name)).unwrap();
    runtime.block_on(connected.ping()).unwrap();
    let said = installation.run(&["restore", "--yes"]);
    ask(
        "postgres",
        &format!("DROP DATABASE \"{name}\" WITH (FORCE)"),
    );

    assert!(said.succeeded().contains("\n  restored 9 rows in 0.0s\n"));
}

#[test]
fn a_restore_next_to_the_live_database_leaves_that_alone() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let before = contents(&database);
    let name = take(&installation);
    database.ask(r#"DELETE FROM "Encounter""#);
    let live = contents(&database);
    let other = Database(format!("{}_copy", database.0));
    // The API does not use that one, so it does not matter which release this is.
    std::fs::remove_dir_all(installation.folder.path().join(MIGRATIONS)).unwrap();
    installation.calls();

    // With the flag first, the name after it must not be taken for the backup.
    let path = format!("backups/{name}.manifest.json");
    for arguments in [
        ["restore", "--into", &other.0, &path],
        ["restore", &path, "--into", &other.0],
    ] {
        let said = installation.run(&arguments).succeeded();
        let expected = format!(
            "\
Restoring ~/backups/{name}.dump
  into database {other}

  restored 9 rows in 0.0s
  manifest recorded 9 rows
",
            other = other.0
        );
        assert_eq!(said, expected);
        assert_eq!(contents(&other), before);
        assert_eq!(contents(&database), live);
        assert_eq!(installation.started(), [""; 0]);
    }
}

#[test]
fn the_newest_backup_is_the_one_that_is_meant() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let folder = &installation.folder;
    let missing = "No backup found in ~/backups. Run `openrunic-ops backup` first.\n";
    assert_eq!(installation.run(&["verify-backup"]).stopped(), missing);
    // These are not the names it gives.
    for name in [
        "zzz.manifest.json",
        "openrunic-last.manifest.json",
        "openrunic-20990101T000000Z.dump",
    ] {
        folder.write(&format!("backups/{name}"), "{}");
    }
    assert_eq!(installation.run(&["restore", "--yes"]).stopped(), missing);

    for name in ["20260101T000000Z", "20260303T000000Z", "20260202T000000Z"] {
        folder.write(&format!("backups/openrunic-{name}.manifest.json"), "{}");
    }
    let error = installation.run(&["restore", "--yes"]).stopped();
    assert!(
        error.starts_with("~/backups/openrunic-20260303T000000Z.manifest.json declares"),
        "{error}"
    );

    // Not being allowed to look is not the same as finding none.
    folder.set_mode("backups", 0o000);
    let error = installation.run(&["verify-backup"]).stopped();
    folder.set_mode("backups", 0o755);
    assert!(error.starts_with("~/backups: Permission denied"), "{error}");
}

#[test]
fn a_restore_that_cannot_work_never_gets_to_the_live_data() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let folder = &installation.folder;
    let name = take(&installation);
    let archive = format!("backups/{name}.dump");
    let before = contents(&database);
    let restore = |arguments: &[&str]| {
        let error = installation
            .run(&[&["restore", "--yes"], arguments].concat())
            .stopped();
        assert_eq!(contents(&database), before);
        assert_eq!(installation.started(), [""; 0]);
        error
    };

    // A flag that lost its name does not come to mean the live database.
    let plain = "database name must be a plain Postgres identifier (letters, digits and underscore, \
                 starting with a letter or underscore). Got: ";
    let long = "n".repeat(64);
    for into in [
        &["--into"][..],
        &["--into", "a\"; DROP DATABASE postgres; --"],
        &["--into", "7a"],
        &["--into", "a-b"],
        &["--into", &long],
    ] {
        let name = into.get(1).copied().unwrap_or_default();
        assert_eq!(restore(into), format!("{plain}{name}\n"));
    }

    // Whether the API can use what comes back depends on the release, and that is not here.
    let folder_of_the_release = folder.path().join(MIGRATIONS);
    std::fs::rename(&folder_of_the_release, folder.path().join("elsewhere")).unwrap();
    let error = restore(&[]);
    let expected = format!("~/{MIGRATIONS}: No such file or directory (os error 2)\n");
    assert_eq!(error, expected);
    std::fs::rename(folder.path().join("elsewhere"), &folder_of_the_release).unwrap();

    // It was damaged on the way here,
    let whole = std::fs::read(folder.path().join(&archive)).unwrap();
    folder.write(&archive, &whole[..whole.len() / 2]);
    let changed = format!(
        "~/{archive} has changed since its manifest was written, so nothing was restored from it. \
         Use another backup.\n"
    );
    assert_eq!(restore(&[]), changed);
    // is something else,
    folder.write(&archive, "not an archive");
    let hash = Sha256::digest("not an archive");
    let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    change(&installation, &name, &json!({ "archiveSha256": hash }));
    let error = restore(&[]);
    let expected = "the archive is not a readable custom-format dump: pg_restore: error: ";
    assert!(error.starts_with(expected), "{error}");
    // or is not there at all.
    std::fs::remove_file(folder.path().join(&archive)).unwrap();
    assert_eq!(
        restore(&[]),
        format!("~/{archive}: No such file or directory (os error 2)\n")
    );
}

#[test]
fn a_restore_that_lost_something_says_so() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let name = take(&installation);
    change(&installation, &name, &json!({ "totalRows": 10 }));

    // What came back is all there is now, so it is made ready for the API all the same.
    let said = installation.run(&["restore", "--yes"]).refused();
    let warning = "
  restored 9 rows in 0.0s
  manifest recorded 10 rows

  WARNING: the row count does not match the manifest.
";
    let ready = "
Preparing the database for the API
containers are up

Restart the stack so the API reconnects: `docker compose restart api`.
";
    assert!(said.ends_with(&format!("{warning}{ready}")), "{said}");
    assert_eq!(installation.started(), [MIGRATE]);

    let other = Database(format!("{}_copy", database.0));
    let said = installation.run(&["restore", "--into", &other.0]).refused();
    assert!(said.ends_with(warning), "{said}");
}

#[test]
fn a_restore_that_breaks_off_says_what_is_left() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let name = take(&installation);
    // It was cut off when it was written already, so its hash is the right one. The list of what is
    // in it is at the start, and can be read.
    let archive = format!("backups/{name}.dump");
    let whole = std::fs::read(installation.folder.path().join(&archive)).unwrap();
    let cut = &whole[..whole.len() - 200];
    installation.folder.write(&archive, cut);
    let hash = Sha256::digest(cut);
    let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    change(&installation, &name, &json!({ "archiveSha256": hash }));

    let error = installation.run(&["restore", "--yes"]).stopped();

    let expected = "pg_restore failed and left the database empty: pg_restore: error: ";
    assert!(error.starts_with(expected), "{error}");
    let tables = "SELECT count(*) FROM pg_tables WHERE schemaname = 'public'";
    assert_eq!(database.ask(tables), "0");
    assert_eq!(installation.started(), [""; 0]);
}

#[test]
fn a_restore_does_not_apply_what_somebody_goes_back_from() {
    let database = Database::new(PRACTICE);
    // What prepares the database has the migrations of the release, and the last one drops a column.
    let drops = r#"ALTER TABLE "Encounter" DROP COLUMN "note""#;
    let installation = Installation::with(&database).docker("* up *", &meanwhile(&database, drops));
    for (name, sql) in [
        ("20260101000000_init", ""),
        ("20260102000000_add", ""),
        ("20260103000000_drop", drops),
    ] {
        let path = format!("{MIGRATIONS}/{name}/migration.sql");
        installation.folder.write(&path, sql);
    }
    let before = contents(&database);
    take(&installation);
    database.ask(drops);

    let said = installation.run(&["restore", "--yes"]).refused();

    assert_eq!(contents(&database), before);
    assert_eq!(installation.started(), [""; 0]);
    let expected = "
  manifest recorded 9 rows

The data is back, but the API cannot use it yet. This release has 1 migration(s)
that the backup does not have, and none was applied. To go on with this release,
run `openrunic-ops upgrade`. To go back to an earlier one, check that out and run
`docker compose up --detach --build`.
";
    assert!(said.ends_with(expected), "{said}");
}

#[test]
fn a_restored_database_the_api_cannot_use_yet_is_no_success() {
    let database = Database::new(PRACTICE);
    let fails = "echo migrate failed; echo why >&2; exit 1";
    let installation = Installation::with(&database).docker("* up *", fails);
    take(&installation);

    let ran = installation.run(&["restore", "--yes"]);

    assert_eq!((ran.code, ran.err.as_str()), (Some(1), "why\n"));
    let expected = "
Preparing the database for the API
migrate failed

The data is back, but the API cannot use it yet: preparing the database
failed. The output above says why. Then run `docker compose up --build migrate`.
";
    assert!(ran.out.ends_with(expected), "{}", ran.out);
}

#[test]
fn a_practice_that_uses_the_name_for_verifying_is_not_overwritten() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    take(&installation);
    let environment = "POSTGRES_USER=postgres\nPOSTGRES_DB=openrunic_verify\n";
    installation.folder.write(".env", environment);
    installation.calls();

    let error = verify(&installation, &[]).stopped();

    let expected = "A backup is verified in a database called openrunic_verify, which is the one \
                    openrunic is using. Give it another name with POSTGRES_DB.\n";
    assert_eq!(error, expected);
    assert_eq!(installation.calls(), [""; 0]);
}

/// Every table a role may use, and how.
fn rights(database: &Database, role: &str) -> String {
    database.ask(&format!(
        "SELECT table_name, string_agg(privilege_type, ' ' ORDER BY privilege_type)
           FROM information_schema.role_table_grants
          WHERE grantee = '{role}' GROUP BY table_name ORDER BY table_name"
    ))
}

#[test]
fn the_api_can_use_a_restored_database_like_the_one_before() {
    // An archive says nothing of roles. So after a restore the one the API connects as may not read a
    // single table, until the step that prepares a database has been there.
    let database = Database::new("");
    let role = format!("{}_role", database.0);
    ask("postgres", &format!("CREATE ROLE {role} LOGIN"));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let prepare = || {
        let database = Openrunic::at(&address(&database.0)).unwrap();
        runtime.block_on(async {
            let migrated = database.migrate(&role).await.unwrap();
            if !migrated.added.is_empty() {
                database.seed().await.unwrap();
            }
        });
    };
    prepare();
    let before = rights(&database, &role);
    assert!(before.contains("Patient|"), "{before}");
    let installation = Installation::with(&database);
    take(&installation);
    verify(&installation, &[]).succeeded();

    installation.run(&["restore", "--yes"]).succeeded();

    assert_eq!(installation.started(), [MIGRATE]);
    assert_eq!(rights(&database, &role), "");
    prepare();
    assert_eq!(rights(&database, &role), before);
    drop(database);
    ask("postgres", &format!("DROP ROLE {role}"));
}
