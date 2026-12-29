//! The programs the commands run, the installation they run them for, and what must never be shown of
//! what those programs say.

use std::{
    fs,
    io::{BufRead, BufReader, Read, pipe},
    process::{Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use openrunic_ops::redact;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::support::{Database, Folder, Installation, MIGRATIONS, PRACTICE, in_container};

#[test]
fn a_text_is_shown_without_the_secrets_in_it() {
    let texts = [
        // An address goes as a whole: the password in it is not always where one would look. The
        // addresses are in two pieces, so that nobody takes them for real ones.
        (
            concat!(
                "connection to \"postgresql:",
                "//owner:hunter2@postgres:5432/openrunic\" failed"
            ),
            "connection to \"postgresql://<redacted>\" failed",
        ),
        ("postgres://owner:p a", "postgres://<redacted> a"),
        (
            concat!("PostgreSQL:", "//owner:hunter2@db"),
            "PostgreSQL://<redacted>",
        ),
        ("password=hunter2 host=db", "password=<redacted> host=db"),
        (
            "POSTGRES_PASSWORD=hunter2\nPOSTGRES_DB=openrunic",
            "POSTGRES_PASSWORD=<redacted>\nPOSTGRES_DB=openrunic",
        ),
        ("API_SECRET=a;TOKEN=b", "API_SECRET=<redacted>"),
        (
            "ACCESS_TOKEN=a\tpassword=b",
            "ACCESS_TOKEN=<redacted>\tpassword=<redacted>",
        ),
        // What is in quotes goes with the blanks in it, and with everything when they never close.
        ("password='hunter 2' host=db", "password=<redacted> host=db"),
        (
            "password=\"it's secret\" host=db",
            "password=<redacted> host=db",
        ),
        ("password='hunter 2 host=db", "password=<redacted>"),
        (
            "{\"env\":\"TOKEN=abc\",\"a\":1}",
            "{\"env\":\"TOKEN=<redacted>\",\"a\":1}",
        ),
        ("password=", "password=<redacted>"),
        (
            "\u{e9} password=\u{e9}\u{e9} \u{e9}",
            "\u{e9} password=<redacted> \u{e9}",
        ),
        // Everything else is what somebody has to read.
        (
            "password authentication failed for user \"openrunic\", mysql://a, token: b",
            "password authentication failed for user \"openrunic\", mysql://a, token: b",
        ),
        ("", ""),
    ];
    for (text, expected) in texts {
        assert_eq!(redact(text), expected);
    }
}

#[test]
fn a_program_that_fails_is_quoted_without_the_secrets() {
    let complaint = concat!(
        "echo 'psql: error: \"postgresql:",
        "//owner:hunter2@db/openrunic\" refused' >&2; exit 2"
    );
    let installation = Installation::new("").docker("* exec -T postgres *", complaint);
    let error = installation.run(&["backup"]).stopped();
    assert_eq!(
        error,
        "psql failed: psql: error: \"postgresql://<redacted>\" refused\n"
    );
}

#[test]
fn a_database_that_does_not_answer_is_not_an_empty_one() {
    let complaint = "echo 'service \"postgres\" is not running' >&2; exit 1";
    let installation = Installation::new("").docker("* exec -T postgres *", complaint);
    installation
        .folder
        .write(&format!("{MIGRATIONS}/1_a/migration.sql"), "");
    // Nor is a good archive one that cannot be read.
    let archive = "openrunic-20260101T000000Z.dump";
    let hash = Sha256::digest("an archive");
    let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    let manifest = json!({
        "formatVersion": 1,
        "createdAt": "2026-01-01T00:00:00.000Z",
        "archive": archive,
        "archiveBytes": 10,
        "archiveSha256": hash,
        "postgresVersion": "17.2",
        "database": "openrunic",
        "appliedMigrations": [],
        "rowCounts": { "Patient": 20 },
        "totalRows": 20,
        "samplePatientId": null,
        "sampleChartDigests": {},
        "objectStores": [],
    });
    let folder = &installation.folder;
    folder.write(&format!("backups/{archive}"), "an archive");
    let described = "backups/openrunic-20260101T000000Z.manifest.json";
    folder.write(described, manifest.to_string());
    for command in [
        &["backup"][..],
        &["upgrade"],
        &["verify-backup"],
        &["restore", "--yes"],
    ] {
        let error = installation.run(command).stopped();
        assert_eq!(error, "psql failed: service \"postgres\" is not running\n");
    }
    // It also happens in the middle of a conversation, or after the last question was put.
    let installation = Installation::new("").docker("* exec -T postgres *", "read -r question");
    assert_eq!(installation.run(&["backup"]).stopped(), "psql failed: \n");
}

const NO_COMPOSE: &str = "\
Docker Compose was not found.

Install Docker Engine with the Compose plugin (docker compose), or the
standalone docker-compose binary. On most Linux distributions:

  sudo apt install docker-compose-plugin      # Debian, Ubuntu
  sudo dnf install docker-compose-plugin      # Fedora, RHEL
";

#[test]
fn docker_compose_may_be_a_program_of_its_own() {
    let database = Database::new(PRACTICE);
    // Listed, but of no use: what is left of it after the application it came with is gone.
    let installation = Installation::with(&database).docker("compose version", "exit 1");
    assert_eq!(installation.run(&["backup"]).stopped(), NO_COMPOSE);

    let same = in_container().replace("shift 6", "shift 5");
    let script =
        format!("[ \"$1\" = version ] && exit\necho \"$*\" >> \"${{0%/*}}/../calls\"\n{same}");
    installation.folder.program("docker-compose", &script);
    let said = installation.run(&["backup"]).succeeded();

    assert!(
        said.contains("  contents  9 rows across 4 tables\n"),
        "{said}"
    );
    let calls = installation.folder.read("calls");
    let start = format!(
        "-f {}/docker-compose.yml exec -T postgres ",
        installation.folder.path().display()
    );
    assert!(
        calls.lines().all(|call| call.starts_with(&start)),
        "{calls}"
    );
    assert!(
        calls.contains("exec -T postgres pg_dump -U postgres "),
        "{calls}"
    );
}

#[test]
fn the_installation_is_the_one_the_program_is_in_or_else_the_one_around_the_caller() {
    let folder = Folder::new();
    let ours = "services: { api: { environment: { OPENRUNIC_DB_APP_USER: openrunic_app } } }";
    folder.write("bin/docker", "#!/bin/sh\n");
    folder.set_mode("bin/docker", 0o755);
    folder.write("one/docker-compose.yml", ours);
    folder.write("two/docker-compose.yml", ours);
    folder.write("two/crates/deep/README", "");
    // Another application, with a service that might be called postgres too.
    folder.write("two/other/docker-compose.yml", "services: { postgres: {} }");
    folder.write("elsewhere/README", "");
    let root =
        |from: &str, command: &str| folder.run_from(from, command, &["verify-backup"]).stopped();
    let is = |root: &str| {
        format!("No backup found in ~/{root}/backups. Run `cargo ops backup` first.\n")
    };

    assert_eq!(
        root("elsewhere", "one/target/release/openrunic-ops"),
        is("one")
    );
    assert_eq!(root("two", "one/target/release/openrunic-ops"), is("one"));
    assert_eq!(root("two/crates/deep", "usr/bin/openrunic-ops"), is("two"));
    assert_eq!(root("two/other", "usr/bin/openrunic-ops"), is("two"));
    let nowhere = "There is no openrunic here. Run this from the directory the repository was cloned \
                   into.\n";
    for command in [
        &["verify-backup"][..],
        &["backup"],
        &["restore"],
        &["upgrade"],
        &["lint-migrations"],
    ] {
        let error = folder
            .run_from("elsewhere", "usr/bin/openrunic-ops", command)
            .stopped();
        assert_eq!(error, nowhere, "{command:?}");
    }
}

#[test]
fn a_program_that_is_not_there_is_named() {
    let installation = Installation::new("");
    let df = installation.folder.path().join("bin/df");
    fs::remove_file(&df).unwrap();
    let is_named = |reason: &str| {
        let said = installation.run(&["doctor"]).refused();
        // The other checks are there all the same.
        let expected = format!("\n  FAIL  Free disk space      {reason}\n        -> Free up space");
        assert!(said.contains(&expected), "{said}");
        assert!(said.contains("\n  ok    Compose file "), "{said}");
    };
    is_named("df is not installed, or is not on PATH.");
    fs::write(&df, "not a program").unwrap();
    is_named("df: Permission denied (os error 13)");
    installation
        .folder
        .program("df", "echo 'df: no such disk' >&2; exit 1");
    is_named("df failed: df: no such disk");
}

/// Starts to restore, with a `docker` that does this when it is asked to start a container, and
/// answers with the program and with what it has said until then.
fn restoring(container: &str) -> (Installation, Database, std::process::Child) {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database).docker("* run *", container);
    installation.run(&["backup"]).succeeded();
    let folder = installation.folder.path();
    let mut command = Command::new(folder.join("bin/openrunic-ops"));
    command.args(["restore", "--yes"]).current_dir(folder);
    command.env("PATH", folder.join("bin")).stdin(Stdio::null());
    let child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    (installation, database, child)
}

/// Waits until it has ended, and ends it after two minutes. One that waits for ever would keep every
/// test after it waiting.
fn end(child: &mut std::process::Child) -> ExitStatus {
    let started = Instant::now();
    loop {
        if let Some(ended) = child.try_wait().unwrap() {
            return ended;
        }
        if started.elapsed() > Duration::from_secs(120) {
            child.kill().unwrap();
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn what_containers_say_is_shown_while_they_say_it() {
    // It does not go on before somebody has read the first line, or gives up after ten seconds.
    let container = "echo first; for i in $(seq 200); do [ -e \"${0%/*}/../read\" ] && echo last \
                     && exit; sleep 0.05; done; exit 1";
    let (installation, _database, mut child) = restoring(container);
    let mut lines = BufReader::new(child.stdout.take().unwrap())
        .lines()
        .map(Result::unwrap);
    lines.find(|line| line == "first").unwrap();
    installation.folder.write("read", "");
    assert_eq!(lines.next().unwrap(), "last");
    assert!(lines.last().unwrap().starts_with("Restart the stack"));
    assert!(child.wait().unwrap().success());
}

#[test]
fn a_command_that_had_to_stop_ends_with_1_when_nobody_reads_why() {
    let (reader, writer) = pipe().unwrap();
    drop(reader);
    let mut command = Command::new(env!("CARGO_BIN_EXE_openrunic-ops"));
    command.stdout(writer.try_clone().unwrap()).stderr(writer);
    assert_eq!(command.status().unwrap().code(), Some(1));
}

#[test]
fn a_command_goes_on_when_nobody_reads_what_containers_complain_about() {
    // More than fits into a pipe, so whoever writes it waits until it is read or cannot be.
    let (_installation, _database, mut child) =
        restoring("head -c 1000000 /dev/zero >&2; echo done");
    drop(child.stderr.take());
    let ended = end(&mut child);
    assert!(ended.success(), "{ended}");
}

#[test]
fn a_restore_is_finished_when_nobody_reads_about_it_any_more() {
    // Stopped in the middle, it would leave a database behind that the API cannot use. What the
    // container says is more than fits into a pipe, so it only ends when somebody takes it away.
    let container = "head -c 1000000 /dev/zero; echo yes > \"${0%/*}/../granted\"";
    let (installation, _database, mut child) = restoring(container);
    let mut output = child.stdout.take().unwrap();
    output.read_exact(&mut [0; "Restoring".len()]).unwrap();
    drop(output);

    let ended = end(&mut child);

    assert_eq!(installation.folder.read("granted"), "yes\n");
    // Something of what it said was lost, and whoever started it has to know.
    assert_eq!(ended.code(), Some(1));
    let mut error = String::new();
    child.stderr.unwrap().read_to_string(&mut error).unwrap();
    assert!(
        error.starts_with("The output could not be written: "),
        "{error}"
    );
}
