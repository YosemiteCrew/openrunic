//! Taking a backup, proving that it can be restored, and restoring it, on a real database. What is
//! tried here is what somebody finds out on the worst day of the year otherwise.

use std::{
    fs::File,
    process::{Command, Stdio},
    time::{Duration, SystemTime},
};

use jiff::SignedDuration;
use openrunic_database::Database as Openrunic;
use openrunic_schema::Instant;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::support::{
    Database, Folder, Installation, MIGRATIONS, PRACTICE, Ran, address, ask, forget, in_container,
    meanwhile, one_at_a_time,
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

/// Runs `verify-backup`.
fn verify(installation: &Installation, arguments: &[&str]) -> Ran {
    let _alone = one_at_a_time();
    installation.run(&[&["verify-backup"], arguments].concat())
}

/// What is in the tables of [`PRACTICE`].
fn contents(database: &Database) -> String {
    database.ask(
        r#"TABLE "Patient" ORDER BY 1; TABLE "Appointment" ORDER BY 1; TABLE "Encounter" ORDER BY 1;
           TABLE "_prisma_migrations" ORDER BY 1;"#,
    )
}

/// How the role of the API gets its rights in a restored database. Neither of these applies a migration.
const GRANT: [&str; 2] = [
    "compose build migrate",
    "compose run --rm --no-deps -T migrate grant",
];

/// What a restore says while it does the first of these, before it touches a database.
const BUILT: &str = "
Building the image that gives the API its rights
image is built
";

/// What it says while it does the second, when all of the data is there.
fn granted(database: &Database) -> String {
    format!(
        "
Giving the API its rights in it
rights in {}
",
        database.0
    )
}

/// What a restore says about the database that was live before it, when there was one.
fn put_aside(database: &Database) -> String {
    let [old] = &database.replaced()[..] else {
        panic!("{:?}", database.replaced())
    };
    format!(
        "
The database that was replaced is still there, as {old}.
It takes up room. When nobody needs it any more:
`docker compose exec postgres dropdb -U postgres {old}`.
"
    )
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

A backup nobody has restored is a hypothesis. Run `cargo ops verify-backup`.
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

    // Named or not.
    let path = format!("backups/{name}.manifest.json");
    for arguments in [&[][..], &[path.as_str()]] {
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

    // An upgrade has to know of it, and so has whatever deletes old backups.
    let files = [".dump", ".manifest.json", ".verified"].map(|ending| format!("{name}{ending}"));
    assert_eq!(installation.folder.list("backups"), files);
}

#[test]
fn a_backup_with_a_name_of_somebody_else_is_only_looked_at() {
    // Nothing is ever written next to it. What its manifest calls the archive is no name to go by either:
    // this one is what the file would be called that says so.
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let name = take(&installation);
    change(
        &installation,
        &name,
        &json!({ "archive": "practice.verified" }),
    );
    let folder = installation.folder.path().join("backups");
    let archive = std::fs::read(folder.join(format!("{name}.dump"))).unwrap();
    std::fs::rename(
        folder.join(format!("{name}.dump")),
        folder.join("practice.verified"),
    )
    .unwrap();
    let described = folder.join("practice.manifest.json");
    std::fs::rename(folder.join(format!("{name}.manifest.json")), described).unwrap();

    verify(&installation, &["backups/practice.manifest.json"]).succeeded();

    let files = ["practice.manifest.json", "practice.verified"];
    assert_eq!(installation.folder.list("backups"), files);
    assert_eq!(
        std::fs::read(folder.join("practice.verified")).unwrap(),
        archive
    );
}

#[test]
fn a_backup_that_was_verified_where_nothing_can_be_written_is_good_all_the_same() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let name = take(&installation);
    installation.folder.set_mode("backups", 0o555);

    let said = verify(&installation, &[]).succeeded();

    installation.folder.set_mode("backups", 0o755);
    let expected = format!(
        "
  verified in 0.0s

This backup is good. That could not be written down in ~/backups/{name}.verified: \
Permission denied (os error 13)
So `cargo ops upgrade` will not know of it.
"
    );
    assert!(said.ends_with(&expected), "{said}");
}

#[test]
fn everything_that_did_not_come_back_is_named() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let name = take(&installation);
    // It was good last week.
    let verified = format!("backups/{name}.verified");
    installation.folder.write(&verified, "");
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
    assert!(!installation.folder.path().join(&verified).exists());

    // That it cannot be taken back is worse than the backup being bad.
    installation.folder.write(&verified, "");
    installation.folder.set_mode("backups", 0o555);
    let ran = verify(&installation, &[]);
    installation.folder.set_mode("backups", 0o755);
    assert!(ran.out.contains("\nThis backup is NOT restorable."));
    let expected = format!("~/{verified}: Permission denied (os error 13)\n");
    assert_eq!(ran.stopped(), expected);
}

/// An upgrade counts on what stands beside a backup. So it must not go on saying that this one is good.
#[test]
fn a_check_that_breaks_off_takes_back_that_a_backup_was_verified() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let name = take(&installation);
    verify(&installation, &[]).succeeded();
    let (archive, verified) = (
        format!("backups/{name}.dump"),
        format!("backups/{name}.verified"),
    );
    let files = installation.folder.path();
    let whole = std::fs::read(files.join(&archive)).unwrap();

    for (left, problem) in [
        // The list of what is in it stands at the start. So one that lost its end is only found out later.
        (
            whole.len() - 100,
            "pg_restore failed, so nothing was restored",
        ),
        (20, "the archive is not a readable custom-format dump"),
    ] {
        installation.folder.write(&archive, &whole[..left]);
        installation.folder.write(&verified, "");
        let said = verify(&installation, &[]).stopped();
        assert!(said.starts_with(problem), "{said}");
        assert!(!files.join(&verified).exists(), "{left}");
    }

    // Without a manifest that can be read nothing about the archive is known any more.
    let described = format!("backups/{name}.manifest.json");
    let whole_manifest = installation.folder.read(&described);
    let cut = &whole_manifest[..whole_manifest.len() / 2];
    for contents in ["", cut] {
        installation.folder.write(&described, contents);
        installation.folder.write(&verified, "");
        let said = verify(&installation, &[]).stopped();
        let problem = format!("~/{described} is not a backup manifest: EOF while parsing");
        assert!(said.starts_with(&problem), "{said}");
        assert!(!files.join(&verified).exists(), "{contents}");
    }
    std::fs::remove_file(files.join(&described)).unwrap();
    installation.folder.write(&verified, "");
    let gone = format!("~/{described}: No such file or directory (os error 2)\n");
    assert_eq!(verify(&installation, &[&described]).stopped(), gone);
    assert!(!files.join(&verified).exists());
    installation.folder.write(&described, &whole_manifest);

    std::fs::remove_file(files.join(&archive)).unwrap();
    installation.folder.write(&verified, "");
    let gone = format!("~/{archive}: No such file or directory (os error 2)\n");
    assert_eq!(verify(&installation, &[]).stopped(), gone);
    assert!(!files.join(&verified).exists());

    // Both have to be known then: why it broke off, and what an upgrade would still believe.
    installation.folder.write(&verified, "");
    installation.folder.set_mode("backups", 0o555);
    let ran = verify(&installation, &[]);
    installation.folder.set_mode("backups", 0o755);
    let expected = format!(
        "
This backup was verified before. That could not be taken back: ~/{verified}: Permission denied (os error 13)
So `cargo ops upgrade` would still count on it.
"
    );
    assert!(ran.out.ends_with(&expected), "{}", ran.out);
    assert_eq!(ran.stopped(), gone);

    // The next check that ends well puts it back.
    installation.folder.write(&archive, &whole);
    std::fs::remove_file(files.join(&verified)).unwrap();
    verify(&installation, &[]).succeeded();
    assert!(files.join(&verified).exists());
}

/// A file that nobody can read at the moment, a server that is down: the backup is what it was. Without the note that it is
/// good the next backup would delete it as soon as it is old.
#[test]
fn a_check_that_finds_nothing_out_leaves_that_a_backup_was_verified() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let name = take(&installation);
    verify(&installation, &[]).succeeded();
    let verified = format!("backups/{name}.verified");
    let is_verified = || installation.folder.path().join(&verified).exists();
    for ending in [".dump", ".manifest.json"] {
        let file = format!("backups/{name}{ending}");
        installation.folder.set_mode(&file, 0o000);
        let said = verify(&installation, &[]).stopped();
        installation.folder.set_mode(&file, 0o600);
        assert_eq!(said, format!("~/{file}: Permission denied (os error 13)\n"));
        assert!(is_verified(), "{ending}");
    }

    let down = "echo 'service \"postgres\" is not running' >&2; exit 1";
    let installation = installation.docker("* exec -T postgres *", down);
    let said = verify(&installation, &[]).stopped();
    assert_eq!(said, "psql failed: service \"postgres\" is not running\n");
    assert!(installation.folder.path().join(&verified).exists(), "down");
}

/// From the backup to the upgrade, with what a full disk or a copy that broke off leaves of one that was good.
#[test]
fn an_upgrade_counts_on_a_verified_backup_only_while_it_is_whole() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let name = take(&installation);
    let counts_on_it = || {
        let said = installation.run(&["upgrade"]).succeeded();
        said.contains(" h ago and verified\n")
    };
    assert!(!counts_on_it(), "nobody has verified it yet");
    verify(&installation, &[]).succeeded();
    assert!(counts_on_it());

    for ending in [".dump", ".manifest.json"] {
        let path = format!("backups/{name}{ending}");
        let whole = std::fs::read(installation.folder.path().join(&path)).unwrap();
        installation.folder.write(&path, "");
        assert!(!counts_on_it(), "{ending}");
        assert_eq!(verify(&installation, &[]).code, Some(1), "{ending}");
        assert!(!counts_on_it(), "{ending}");

        // That it is whole again does not mean that somebody has verified it again.
        installation.folder.write(&path, whole);
        assert!(!counts_on_it(), "{ending}");
        verify(&installation, &[]).succeeded();
        assert!(counts_on_it(), "{ending}");
    }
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
///
/// It is `psql` whose end the command sees, as if nobody stood in between. Whoever looks at the lines can still
/// be waiting for the next one then.
fn psql_after(case: &str) -> String {
    format!(
        "lines=\"${{0%/*}}/../lines.$$\"; mkfifo \"$lines\"; exec 3<&0; \
         ( exec >\"$lines\" 2>/dev/null; rm \"$lines\"; \
         while IFS= read -r line; do case \"$line\" in {case} ;; esac; printf '%s\\n' \"$line\"; done \
         ) <&3 & exec <\"$lines\" 3<&-; {}",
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
        // An old one goes, with everything there is of it.
        ("openrunic-20260101T000000Z.dump", days(30) + hour),
        ("openrunic-20260101T000000Z.manifest.json", days(400)),
        ("openrunic-20260101T000000Z.verified", days(400)),
        // Not one that is not old enough yet, whichever of its files is the younger one,
        ("openrunic-20260102T000000Z.dump", days(30) - hour),
        ("openrunic-20260102T000000Z.manifest.json", days(400)),
        ("openrunic-20260102T000000Z.verified", days(400)),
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
        said.contains("  took      0.0s\n  pruned    3 file(s) past the retention window\n\n"),
        "{said}"
    );
    let left = folder.list("backups");
    let gone = |name: &&str| !left.iter().any(|file| file == name);
    let gone: Vec<_> = files.iter().map(|(name, _)| *name).filter(gone).collect();
    assert_eq!(
        gone,
        [
            "openrunic-20260101T000000Z.dump",
            "openrunic-20260101T000000Z.manifest.json",
            "openrunic-20260101T000000Z.verified"
        ]
    );
    assert_eq!(left.len(), files.len() - 3 + 2);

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
fn the_newest_backup_that_somebody_has_verified_is_never_deleted() {
    // Nobody has verified the new one, and it may be a bad one. That is found out later, or never.
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let folder = &installation.folder;
    // The month of each, and what there is of it.
    let backup = |month: u32, endings: &[&str]| {
        let name = format!("openrunic-20260{month}01T000000Z");
        installation.has_backup(&name, endings);
        for ending in endings {
            let file = folder.path().join(format!("backups/{name}{ending}"));
            let file = File::options().write(true).open(file).unwrap();
            file.set_modified(SystemTime::UNIX_EPOCH).unwrap();
        }
    };
    let cut = |month: u32, ending: &str| {
        let path = format!("backups/openrunic-20260{month}01T000000Z{ending}");
        let file = File::options()
            .write(true)
            .open(folder.path().join(path))
            .unwrap();
        file.set_len(9).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH).unwrap();
    };
    let left = || {
        let files = folder.list("backups");
        let months = files
            .iter()
            .filter_map(|name| name.strip_prefix("openrunic-20260"));
        // The new one is of another month, whenever this runs.
        let months: String = months
            .filter_map(|rest| rest.split_once("01T000000Z"))
            .map(|(month, _)| month)
            .collect();
        std::fs::remove_dir_all(folder.path().join("backups")).unwrap();
        months
    };
    let (whole, verified) = (
        &[".dump", ".manifest.json"],
        &[".dump", ".manifest.json", ".verified"],
    );

    // Of those that nobody has verified the newest stays, and what is left of one that broke off is not a
    // backup.
    backup(1, whole);
    backup(2, whole);
    backup(3, &[".dump"]);
    backup(4, &[".manifest.json"]);
    installation.run(&["backup"]).succeeded();
    assert_eq!(left(), "22");

    // One that is known to be good is worth more than a newer one,
    backup(1, verified);
    backup(2, verified);
    backup(3, whole);
    // and that it was looked at yesterday does not make an old one young.
    let marker = folder
        .path()
        .join("backups/openrunic-20260101T000000Z.verified");
    File::options()
        .write(true)
        .open(marker)
        .unwrap()
        .set_modified(SystemTime::now())
        .unwrap();
    let said = installation.run(&["backup"]).succeeded();
    assert!(
        said.contains("\n  pruned    5 file(s) past the retention window\n"),
        "{said}"
    );
    assert_eq!(left(), "222");

    // and there is nothing to keep the old ones for when a young one is known to be good.
    backup(1, verified);
    let young = *Instant::now() - SignedDuration::from_hours(48);
    let young = young
        .strftime("backups/openrunic-%Y%m%dT%H%M%SZ")
        .to_string();
    let name = young.strip_prefix("backups/").unwrap();
    installation.has_backup(name, verified);
    installation.run(&["backup"]).succeeded();
    assert!(folder.path().join(format!("{young}.verified")).exists());
    assert_eq!(left(), "");

    // One of which a part is lost was good once and is not any more. So the last one that still is what somebody has
    // verified stays, whether the newer ones are old or young.
    for ending in [".dump", ".manifest.json"] {
        backup(1, verified);
        backup(2, verified);
        backup(3, verified);
        cut(3, ending);
        let said = installation.run(&["backup"]).succeeded();
        assert!(!said.contains("doubtful"), "{said}");
        assert_eq!(left(), "222", "{ending}");
        backup(1, verified);
        backup(2, verified);
        installation.has_backup(name, verified);
        folder.write(&format!("{young}{ending}"), "");
        installation.run(&["backup"]).succeeded();
        assert_eq!(left(), "222", "{ending}");
    }
    // When none is, there may still be something in the newest.
    backup(1, verified);
    backup(2, verified);
    cut(1, ".dump");
    cut(2, ".dump");
    installation.run(&["backup"]).succeeded();
    assert_eq!(left(), "222");

    // One from a time when the clock was ahead is not the newest, and nobody can say how old it is.
    for endings in [&whole[..], verified] {
        backup(1, endings);
        backup(2, endings);
        let ahead = "openrunic-20990101T000000Z";
        installation.has_backup(ahead, endings);
        for ending in endings {
            let file = folder.path().join(format!("backups/{ahead}{ending}"));
            let file = File::options().write(true).open(file).unwrap();
            file.set_modified(SystemTime::UNIX_EPOCH).unwrap();
        }
        installation.run(&["backup"]).succeeded();
        let files = folder.list("backups");
        let ahead = files.iter().filter(|name| name.starts_with(ahead));
        assert_eq!(ahead.count(), endings.len());
        assert_eq!(left(), "2".repeat(endings.len()));
    }
}

/// A disk can fail to answer once. That says nothing about the backup, and it may be the last one that somebody has verified.
#[test]
fn a_verified_backup_that_cannot_be_read_now_is_not_deleted() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let folder = &installation.folder;
    let of = |month: u32, ending: &str| format!("backups/openrunic-20260{month}01T000000Z{ending}");
    let endings = [".dump", ".manifest.json", ".verified"];
    for ending in [".dump", ".manifest.json"] {
        for month in 1..=3 {
            installation.has_backup(&format!("openrunic-20260{month}01T000000Z"), &endings);
            for ending in endings {
                let file = folder.path().join(of(month, ending));
                let file = File::options().write(true).open(file).unwrap();
                file.set_modified(SystemTime::UNIX_EPOCH).unwrap();
            }
        }
        let unreadable = of(3, ending);
        folder.set_mode(&unreadable, 0o000);
        let said = installation.run(&["backup"]).succeeded();
        folder.set_mode(&unreadable, 0o600);

        let expected = format!(
            "\n  doubtful  nobody can tell now whether a verified backup is whole, so it stays: ~/{unreadable}: \
             Permission denied"
        );
        assert!(said.contains(&expected), "{said}");
        // The one before it is whole, so that one stays too, and nothing is left of the first.
        assert!(said.contains("\n  pruned    3 file(s) "), "{said}");
        let left = folder.list("backups");
        let stays = |month: &str| {
            let of_it = format!("openrunic-20260{month}01T000000Z");
            left.iter().filter(|name| name.starts_with(&of_it)).count()
        };
        assert_eq!(["1", "2", "3"].map(stays), [0, 3, 3], "{left:?}");
        std::fs::remove_dir_all(folder.path().join("backups")).unwrap();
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

/// Made anew it would be on the disk of the database, and the one it was meant for has only old ones.
#[test]
fn a_folder_on_another_disk_that_is_not_there_is_not_made() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let disk = Folder::new();
    let folder = disk.path().join("openrunic");
    let environment = format!(
        "POSTGRES_USER=postgres\nPOSTGRES_DB={}\nOPENRUNIC_BACKUP_DIR=\"{}\"\n",
        database.0,
        folder.display()
    );
    installation.folder.write(".env", environment);

    let error = installation.run(&["backup"]).stopped();

    let expected = " is not there, so no backup was taken. When that folder is on another disk, see whether the \
                    disk is mounted. When this is the first backup, make the folder and try again.\n";
    assert!(error.ends_with(expected), "{error}");
    assert!(!folder.exists());
    assert_eq!(installation.calls(), [""; 0]);
    std::fs::write(&folder, "no folder").unwrap();
    let error = installation.run(&["backup"]).stopped();
    assert!(error.ends_with(expected), "{error}");
    std::fs::remove_file(&folder).unwrap();
    std::fs::create_dir(&folder).unwrap();
    installation.run(&["backup"]).succeeded();
    assert_eq!(folder.read_dir().unwrap().count(), 2);

    // Not being allowed to look is not the same as finding none, and to mount the disk would not help.
    disk.set_mode("", 0o000);
    let error = installation.run(&["backup"]).stopped();
    disk.set_mode("", 0o755);
    let expected = format!("{}: Permission denied (os error 13)\n", folder.display());
    assert_eq!(error, expected);
}

#[test]
fn a_backup_is_never_written_over_another_one() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let folder = &installation.folder;
    // Whichever second it is taken in, there is one already.
    let now = Instant::now();
    let names: Vec<_> = (0..3600)
        .map(|second| *now + SignedDuration::from_secs(second))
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
This will replace the live database with the backup taken at {taken}.
What was written after that is not in it. The database of now is kept beside it
under another name, until somebody drops it.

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
    let mut asides = Vec::new();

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
{BUILT}{aside}
  restored 9 rows in 0.0s
  manifest recorded 9 rows
{granted}
Restart the stack so the API reconnects: `docker compose restart api`.
",
            database = database.0,
            aside = put_aside(&database),
            granted = granted(&database),
        );
        assert_eq!(said, expected);
        assert_eq!(contents(&database), before);
        assert_eq!(database.ask("SELECT to_regclass('\"Later\"') IS NULL"), "t");
        assert_eq!(installation.started(), GRANT);
        // What was replaced can still be looked into. Two within a second would have the same name.
        for old in database.replaced() {
            asides.push(ask(&old, "SELECT to_regclass('\"Later\"') IS NOT NULL"));
            forget(&old);
        }
    }
    assert_eq!(asides, ["t", "f", "f"]);
    assert_eq!(database.beside("restored"), [""; 0]);
}

#[test]
fn a_database_that_is_gone_comes_back_under_its_name() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let before = contents(&database);
    take(&installation);
    forget(&database.0);

    let said = installation.run(&["restore", "--yes"]).succeeded();

    // There is nothing to say about one that was replaced.
    let expected = format!(
        "  into database {}\n{BUILT}\n  restored 9 rows in",
        database.0
    );
    assert!(said.contains(&expected), "{said}");
    assert_eq!(contents(&database), before);
    assert_eq!(database.replaced(), [""; 0]);
}

#[test]
fn a_restore_that_cannot_take_the_place_of_the_live_database_leaves_it_in_use() {
    // The live one has its other name already when this goes wrong.
    let database = Database::new(PRACTICE);
    let named = format!("*'RENAME TO \"{}\"'*)", database.0);
    let taking_over = format!("{named} echo 'SELECT 1/0;'");
    let installation = Installation::with(&database);
    take(&installation);
    database.ask(r#"DELETE FROM "Encounter""#);
    let before = contents(&database);
    let installation = installation.docker("* psql *", &psql_after(&taking_over));

    let ran = installation.run(&["restore", "--yes"]);

    let expected = "\n  Nothing was replaced. The live database is as it was.\n";
    assert!(ran.out.ends_with(expected), "{}", ran.out);
    let error = ran.stopped();
    assert!(
        error.starts_with("psql failed: ERROR:  division by zero"),
        "{error}"
    );
    // Everybody can connect to it again, and nothing takes up room.
    assert_eq!(contents(&database), before);
    assert_eq!(database.replaced(), [""; 0]);
    assert_eq!(database.beside("restored"), [""; 0]);
    assert_eq!(installation.started(), GRANT[..1]);
}

#[test]
fn a_restore_that_breaks_off_when_it_counts_has_said_where_the_old_database_is() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let before = contents(&database);
    take(&installation);
    database.ask(r#"DELETE FROM "Encounter""#);
    let counting = psql_after("*xpath*) echo 'SELECT 1/0;'");
    let installation = installation.docker("* psql *", &counting);

    let ran = installation.run(&["restore", "--yes"]);

    assert!(ran.out.ends_with(&put_aside(&database)), "{}", ran.out);
    ran.stopped();
    assert_eq!(contents(&database), before);
}

#[test]
fn whoever_is_still_connected_is_no_obstacle() {
    let database = Database::new(PRACTICE);
    // Capitals are where a name and what the server makes of it part, and no name can be longer than this.
    let live = Database(format!("{:_<63}", format!("{}_Live", database.0)));
    let name = &live.0;
    ask("postgres", &format!("CREATE DATABASE \"{name}\""));
    live.ask(PRACTICE);
    let installation = Installation::with(&live);
    let environment = format!("POSTGRES_USER=postgres\nPOSTGRES_DB=\"{name}\"\n");
    installation.folder.write(".env", environment);
    take(&installation);

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let connected = Openrunic::at(&address(name)).unwrap();
    runtime.block_on(connected.ping()).unwrap();
    // The API is back a moment after it was sent away.
    let comes_back = format!(
        "'BEGIN;') if {}; then echo got in; else echo stayed out; fi >\"${{0%/*}}/../api\"",
        meanwhile(&live, "SELECT 1")
    );
    let installation = installation.docker("* psql *", &psql_after(&comes_back));
    let said = installation.run(&["restore", "--yes"]).succeeded();

    assert!(said.contains("\n  restored 9 rows in 0.0s\n"), "{said}");
    assert_eq!(live.replaced().len(), 1);
    assert_eq!(installation.folder.read("api"), "stayed out\n");
}

/// Whoever has tried a restore plans with that time. To build the image can take many minutes, and only the first time.
#[test]
fn how_long_a_restore_took_is_without_the_image() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let backup = format!("backups/{}.manifest.json", take(&installation));
    let other = Database(format!("{}_copy", database.0));
    let installation = installation.docker("* build migrate", "sleep 2; echo image is built");

    let folder = installation.folder.path();
    let mut restore = Command::new(folder.join("bin/openrunic-ops"));
    restore.args(["restore", &backup, "--into", &other.0]);
    restore.env("PATH", folder.join("bin")).current_dir(folder);
    let started = std::time::Instant::now();
    let output = restore.stdin(Stdio::null()).output().unwrap();
    let whole = started.elapsed().as_secs_f64();

    let said = String::from_utf8(output.stdout).unwrap();
    let (_, rest) = said.split_once("  restored 9 rows in ").expect(&said);
    let took: f64 = rest.split_once('s').unwrap().0.parse().unwrap();
    // It is rounded to a tenth.
    assert!(took + 2.0 <= whole + 0.1, "{took} of {whole}: {said}");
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
    // It does not take the place of the live one, so it does not matter which release this is.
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
{BUILT}
  restored 9 rows in 0.0s
  manifest recorded 9 rows
{granted}",
            other = other.0,
            granted = granted(&other),
        );
        assert_eq!(said, expected);
        assert_eq!(contents(&other), before);
        assert_eq!(contents(&database), live);
        assert_eq!(installation.started(), GRANT);
    }
}

#[test]
fn the_newest_backup_is_the_one_that_is_meant() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let folder = &installation.folder;
    let missing = "No backup found in ~/backups. Run `cargo ops backup` first.\n";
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

    // With a clock that is wrong, or was, the last name is not that of the newest. Whoever names one gets that one.
    let ahead = "backups/openrunic-20990101T000000Z.manifest.json";
    folder.write(ahead, "{}");
    let expected = "By its name ~/backups/openrunic-20990101T000000Z.manifest.json is the newest backup, and that \
                    is after now. So the clock of this computer is wrong, or it was. Set it right, and move that \
                    backup to another folder. As long as it is here, say which one is meant by naming its \
                    manifest.\n";
    for command in [&["restore", "--yes"][..], &["verify-backup"]] {
        assert_eq!(installation.run(command).stopped(), expected);
        let named = [command, &[ahead]].concat();
        let error = installation.run(&named).stopped();
        assert!(
            error.contains("20990101T000000Z.manifest.json declares"),
            "{error}"
        );
    }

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

    // What came back is all there is now, so it is made ready for the API all the same. Nobody is told to start it.
    let said = installation.run(&["restore", "--yes"]).refused();
    let warning = "
  restored 9 rows in 0.0s
  manifest recorded 10 rows

  WARNING: the row count does not match the manifest. Find out what is missing before
  anybody works with this, or restore another backup.
";
    let ready = granted(&database);
    let aside = put_aside(&database);
    let expected = format!("{aside}{warning}{ready}");
    assert!(said.ends_with(&expected), "{said}");
    assert_eq!(ways_on(&said), [""; 0]);
    assert_eq!(installation.started(), GRANT);
    // Two within a second would have the same name.
    forget(&database.replaced()[0]);

    let other = Database(format!("{}_copy", database.0));
    let said = installation.run(&["restore", "--into", &other.0]).refused();
    let ready = granted(&other);
    assert!(said.ends_with(&format!("{warning}{ready}")), "{said}");

    // From an earlier release it is no better.
    goes_further(&installation, 1);
    let said = installation.run(&["restore", "--yes"]).refused();
    assert!(said.ends_with(&not_yet(EARLIER)), "{said}");
    assert_eq!(ways_on(&said), [""; 0]);
}

#[test]
fn a_restore_that_breaks_off_leaves_the_live_database_as_it_was() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let name = take(&installation);
    database.ask(r#"DELETE FROM "Encounter""#);
    let before = contents(&database);
    // It was cut off when it was written already, so its hash is the right one. The list of what is
    // in it is at the start, and can be read.
    let archive = format!("backups/{name}.dump");
    let whole = std::fs::read(installation.folder.path().join(&archive)).unwrap();
    let cut = &whole[..whole.len() - 200];
    installation.folder.write(&archive, cut);
    let hash = Sha256::digest(cut);
    let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    change(&installation, &name, &json!({ "archiveSha256": hash }));

    let ran = installation.run(&["restore", "--yes"]);

    let expected = "\n  Nothing was replaced. The live database is as it was.\n";
    assert!(ran.out.ends_with(expected), "{}", ran.out);
    let error = ran.stopped();
    let expected = "pg_restore failed, so nothing was restored: pg_restore: error: ";
    assert!(error.starts_with(expected), "{error}");
    assert_eq!(contents(&database), before);
    assert_eq!(installation.started(), GRANT[..1]);
    // What there was of it is gone, because it would only take up room.
    assert_eq!(database.replaced(), [""; 0]);
    assert_eq!(database.beside("restored"), [""; 0]);
}

/// What a restore says when the backup is from an earlier release.
const EARLIER: &str = "
This release has 1 migration(s) that the backup does not have, and none was applied.
To go back to the release that the backup is from, check that out and run
`docker compose up --detach --build`. To go on with this one, run `cargo ops upgrade`.
";

#[test]
fn a_restore_does_not_apply_what_somebody_goes_back_from() {
    let database = Database::new(PRACTICE);
    // What prepares the database has the migrations of the release, and the last one drops a column.
    let drops = r#"ALTER TABLE "Encounter" DROP COLUMN "note""#;
    let installation = Installation::with(&database).docker("* up *", &meanwhile(&database, drops));
    let path = format!("{MIGRATIONS}/20260103000000_drop/migration.sql");
    installation.folder.write(&path, drops);
    let before = contents(&database);
    take(&installation);
    database.ask(drops);

    // It is all there, and yet a script must not take it for something this release can use.
    let said = installation.run(&["restore", "--yes"]).earlier();

    assert_eq!(contents(&database), before);
    assert_eq!(installation.started(), GRANT);
    let expected = format!(
        "{aside}
  restored 9 rows in 0.0s
  manifest recorded 9 rows
{granted}{EARLIER}",
        aside = put_aside(&database),
        granted = granted(&database),
    );
    assert!(said.ends_with(&expected), "{said}");
}

/// What a restore says when the backup is from a later release.
const LATER: &str = "
The backup has 1 migration(s) that this release does not know, so it is from a later one.
Go on with that one: check it out and run `docker compose up --detach --build`. This one
can only go on when that one has removed and narrowed nothing, which its notes say.
";

/// What it says when the backup is from a release that went another way.
const BESIDE: &str = "
The backup has 1 migration(s) that this release does not know, and lacks 2 that it has.
So neither of the two follows the other, and this one cannot go on with the backup. Check
out the release that it is from, and run `docker compose up --detach --build`.
";

/// The same, when somebody has to see to something else first. Then it says which release the backup is from, and no
/// command that starts one.
fn not_yet(next: &str) -> String {
    let found = next.lines().nth(1).unwrap();
    let first =
        "See to what stands above first. How to go on after that is in docs/self-hosting.md.";
    format!("\n{found}\n{first}\n")
}

/// Gives the release as many migrations as this says, which no backup of before has.
fn goes_further(installation: &Installation, migrations: usize) {
    for migration in ["20260103000000_drop", "20260104000000_add"]
        .iter()
        .take(migrations)
    {
        let path = format!("{MIGRATIONS}/{migration}/migration.sql");
        installation.folder.write(&path, "");
    }
}

/// The commands in what was said that go on with the database.
fn ways_on(said: &str) -> Vec<&str> {
    let all = [
        "docker compose restart",
        "cargo ops upgrade",
        "docker compose up",
    ];
    let mut all = Vec::from(all);
    all.retain(|command| said.contains(command));
    all
}

#[test]
fn a_backup_of_a_later_release_is_not_taken_for_one_that_this_release_can_use() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let before = contents(&database);
    let name = take(&installation);
    // Somebody has gone back to the release before the last migration, and there is still a backup from after it.
    let last = format!("{MIGRATIONS}/20260102000000_add");
    std::fs::remove_dir_all(installation.folder.path().join(last)).unwrap();

    let said = installation.run(&["restore", "--yes"]).later();
    assert_eq!(contents(&database), before);
    let granted = granted(&database);
    assert!(said.ends_with(&format!("{granted}{LATER}")), "{said}");
    assert_eq!(ways_on(&said), ["docker compose up"]);
    forget(&database.replaced()[0]);

    // When it lacks some of this release as well, an upgrade would put them on top of what nobody here knows.
    goes_further(&installation, 2);
    let said = installation.run(&["restore", "--yes"]).later();
    assert!(said.ends_with(&format!("{granted}{BESIDE}")), "{said}");
    assert_eq!(ways_on(&said), ["docker compose up"]);
    forget(&database.replaced()[0]);

    // And a restore that has lost something is none, whoever could go on with the rest.
    change(&installation, &name, &json!({ "totalRows": 10 }));
    let said = installation.run(&["restore", "--yes"]).refused();
    let expected = format!("{granted}{}", not_yet(BESIDE));
    assert!(said.ends_with(&expected), "{said}");
    assert_eq!(ways_on(&said), [""; 0]);
}

#[test]
fn a_restore_touches_nothing_before_it_has_built_what_it_needs() {
    let database = Database::new(PRACTICE);
    let fails = "echo build failed; echo why >&2; exit 1";
    let installation = Installation::with(&database).docker("* build migrate", fails);
    take(&installation);
    database.ask(r#"DELETE FROM "Encounter""#);
    let before = contents(&database);
    installation.calls();

    let other = Database(format!("{}_copy", database.0));
    for arguments in [&["restore", "--yes"][..], &["restore", "--into", &other.0]] {
        let ran = installation.run(arguments);

        assert_eq!((ran.code, ran.err.as_str()), (Some(1), "why\n"));
        let expected = "
Building the image that gives the API its rights
build failed

Nothing was restored, and nothing replaced: that image could not be built.
The output above says why.
";
        assert!(ran.out.ends_with(expected), "{}", ran.out);
        assert_eq!(installation.started(), GRANT[..1]);
    }
    assert_eq!(contents(&database), before);
    assert_eq!(database.replaced(), [""; 0]);
    let is_there = format!(
        "SELECT count(*) FROM pg_database WHERE datname = '{}'",
        other.0
    );
    assert_eq!(database.ask(&is_there), "0");
}

/// Somebody can have checked out the next release and not installed it yet. The stack starts with whatever has the tag
/// of its own, and applies all that is in it.
#[test]
fn a_restore_leaves_the_image_alone_that_the_stack_starts_with() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database)
        .docker("* build migrate", "echo \"built as $OPENRUNIC_IMAGE_TAG\"")
        .docker("* run *", "echo \"rights from $OPENRUNIC_IMAGE_TAG\"");
    let environment = format!(
        "POSTGRES_USER=postgres\nPOSTGRES_DB={}\nOPENRUNIC_IMAGE_TAG=local\n",
        database.0
    );
    installation.folder.write(".env", environment);
    take(&installation);
    let other = Database(format!("{}_copy", database.0));
    for arguments in [&["restore", "--yes"][..], &["restore", "--into", &other.0]] {
        let said = installation.run(arguments).succeeded();
        for expected in ["\nbuilt as restore\n", "\nrights from restore\n"] {
            assert!(said.contains(expected), "{said}");
        }
    }
    forget(&database.replaced()[0]);
}

#[test]
fn a_restored_database_the_api_cannot_use_yet_is_no_success() {
    let database = Database::new(PRACTICE);
    // Whichever release somebody goes on with later, they have to know that the tables are of another one.
    for next in ["", EARLIER, LATER, BESIDE] {
        let fails = "echo grant failed; echo why >&2; exit 1";
        let installation = Installation::with(&database).docker("* run *", fails);
        let ahead = match next {
            EARLIER => 1,
            BESIDE => 2,
            _ => 0,
        };
        goes_further(&installation, ahead);
        if [LATER, BESIDE].contains(&next) {
            let last = format!("{MIGRATIONS}/20260102000000_add");
            std::fs::remove_dir_all(installation.folder.path().join(last)).unwrap();
        }
        take(&installation);

        let ran = installation.run(&["restore", "--yes"]);

        assert_eq!((ran.code, ran.err.as_str()), (Some(1), "why\n"));
        let expected = format!(
            "
Giving the API its rights in it
grant failed

The data is back, but the API cannot use it yet: giving it its rights failed.
The output above says why. Then run
`OPENRUNIC_IMAGE_TAG=restore POSTGRES_DB={} docker compose run --rm --no-deps migrate grant`.
{}",
            database.0,
            if next.is_empty() {
                String::new()
            } else {
                not_yet(next)
            }
        );
        assert!(ran.out.ends_with(&expected), "{}", ran.out);
        assert_eq!(ways_on(&ran.out), [""; 0]);
        forget(&database.replaced()[0]);
    }
}

#[test]
fn a_practice_that_uses_the_name_for_verifying_is_not_overwritten() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    let verified = format!("backups/{}.verified", take(&installation));
    let verified = installation.folder.write(&verified, "");
    let environment = "POSTGRES_USER=postgres\nPOSTGRES_DB=openrunic_verify\n";
    installation.folder.write(".env", environment);
    installation.calls();

    let error = verify(&installation, &[]).stopped();

    let expected = "A backup is verified in a database called openrunic_verify, which is the one \
                    openrunic is using. Give it another name with POSTGRES_DB.\n";
    assert_eq!(error, expected);
    assert_eq!(installation.calls(), [""; 0]);
    // Nothing was found out about the backup.
    assert!(verified.exists());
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
    // single table, until it is given its rights in this one as well.
    let database = Database::new("");
    let role = format!("{}_role", database.0);
    ask("postgres", &format!("CREATE ROLE {role} LOGIN"));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let practice = Openrunic::at(&address(&database.0)).unwrap();
    runtime.block_on(async {
        practice.migrate(&role).await.unwrap();
        practice.seed().await.unwrap();
    });
    let record = || database.ask(r#"SELECT count(*) FROM "_prisma_migrations""#);
    let (before, applied) = (rights(&database, &role), record());
    assert!(before.contains("Patient|"), "{before}");
    let installation = Installation::with(&database);
    take(&installation);
    verify(&installation, &[]).succeeded();

    // The backup can be from this release, or from before it had its last migration.
    for later in [None, Some("20990101000000_later")] {
        if let Some(name) = later {
            let path = format!("{MIGRATIONS}/{name}/migration.sql");
            installation.folder.write(&path, "SELECT 1;");
        }
        let ran = installation.run(&["restore", "--yes"]);
        if later.is_some() {
            ran.earlier();
        } else {
            ran.succeeded();
        }

        assert_eq!(installation.started(), GRANT);
        assert_eq!(rights(&database, &role), "");
        let restored = Openrunic::at(&address(&database.0)).unwrap();
        runtime.block_on(restored.grant(&role)).unwrap();
        assert_eq!(rights(&database, &role), before);
        assert_eq!(record(), applied);
        forget(&database.replaced()[0]);
    }
    drop(database);
    ask("postgres", &format!("DROP ROLE {role}"));
}
