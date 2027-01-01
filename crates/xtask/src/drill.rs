//! `drill`: does with an installation what an operator does, and looks at what comes of it.
//!
//! Two jobs of CI install for real, with the demo practice, and each of these is a step after that. It runs what an
//! operator types, `cargo ops` and `docker compose`, in the order in which the documents say it. The log names each
//! command before it runs, and the first one that does not end as it should ends the drill.
//!
//! Whoever wants to see a database come back has to lose it first. So this runs on a runner and nowhere else, where
//! nobody needs the installation afterwards.

use crate::Failure;
use crate::curl::{self, Answer};
use openrunic_ci::{program, runner};
use serde_json::Value;
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use std::{fs, io};

/// What a drill does with the installation in this folder.
type Drill = fn(&Path) -> Result<(), Failure>;

/// Each of them with its name, in the order in which CI does them.
const DRILLS: [(&str, Drill); 8] = [
    ("first-patients", first_patients),
    ("upgrade-without-backup", upgrade_without_backup),
    ("upgrade-with-backup", upgrade_with_backup),
    ("lost-database", lost_database),
    ("sign-in", sign_in),
    ("later-release", later_release),
    ("earlier-release", earlier_release),
    ("only-this-computer", only_this_computer),
];

/// Where the staff app answers.
const STAFF_APP: &str = "http://localhost:3000";

/// Two people of the demo practice. These are names and no credentials: the API takes them only as long as nobody has
/// configured a way to sign in, and the staff app only with the setting in docs/demo.md.
///
/// They are constants because a word right behind `Bearer` or `token=` is what a secret scanner looks for, and one that
/// has learnt to pass over this file would be worse than none.
const FRONT_DESK: &str = "dev-frontdesk-a";
const BILLER: &str = "dev-biller-a";

/// Loses the database with all that is in it, whoever is connected to it.
const LOSE: &str = "DROP DATABASE openrunic WITH (FORCE);";

/// The migration of a later release. A page reads what it takes away.
const LATER: &str = "ALTER TABLE \"Patient\" RENAME COLUMN \"familyName\" TO \"later\";\n";

/// Without these four migrations the database is what 0.5.0 leaves. Nothing builds on them, so they can be taken out
/// by themselves, also when there are later ones.
const EARLIER: &str = r#"ALTER TABLE "DiagnosticReport" DROP COLUMN "reviewNote";
ALTER TABLE "Statement" DROP COLUMN "asked";
ALTER TABLE "PaymentAllocation" DROP COLUMN "reversesAllocationId";
DROP INDEX "PaymentAllocation_tenantId_paymentId_patientId_id_key";
DELETE FROM "_prisma_migrations"
 WHERE "migration_name" IN ('20261227120000_fill_in_old_rows', '20261229220000_statement_asked',
                            '20261230140000_allocation_reversals', '20270101100000_review_note');
"#;

/// Does the drill that is named.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let Some((_, drill)) = DRILLS.iter().find(|(name, _)| arguments == [*name]) else {
        let names = DRILLS.map(|(name, _)| name).join(" | ");
        let usage = format!("usage: cargo xtask drill {names}");
        return Err(Failure::CouldNotRun(usage));
    };
    // GitHub sets this on each of its runners, and nobody does who has patients in this installation.
    if runner::given("GITHUB_ACTIONS").as_deref() != Some("true") {
        let why = "a drill may destroy the database of the installation in this folder. It is for a \
                   runner, where GITHUB_ACTIONS is true.";
        return Err(Failure::CouldNotRun(why.to_owned()));
    }
    drill(root)
        .inspect_err(|(Failure::Found(what) | Failure::CouldNotRun(what))| runner::error(what))
}

/// The API has the patients of the demo practice.
fn first_patients(_root: &Path) -> Result<(), Failure> {
    let token = format!("Authorization: Bearer {FRONT_DESK}");
    let patients = "http://localhost:4000/bff/v0/patients?pageSize=1";
    let Answer { status, body } = visit(patients, &[("header", &token)])?;
    let body: Value = serde_json::from_str(&body).unwrap_or_default();
    let patients = body.get("data").and_then(Value::as_array);
    let is_there = status == 200 && patients.is_some_and(|patients| !patients.is_empty());
    let otherwise = format!("The API gave nobody of the demo practice. It answered {status}.");
    check(is_there, &otherwise)
}

/// A new installation answers the computer that it runs on and no other. Whoever can open its pages can be any of the
/// people of the demo practice.
fn only_this_computer(root: &Path) -> Result<(), Failure> {
    for (container, port) in [("api", 4000), ("web", 3000)] {
        let line = format!("docker compose port {container} {port}");
        let answer = program::ask(&mut command(root, &line))?;
        let place = answer.said.trim();
        println!("{place}");
        check(
            answer.is_good && place == format!("127.0.0.1:{port}"),
            &format!("The {container} of a new installation is open to others: {place}"),
        )?;
    }
    Ok(())
}

/// An upgrade is not cleared as long as there is no backup.
fn upgrade_without_backup(root: &Path) -> Result<(), Failure> {
    let said = look_at_an_upgrade(root)?;
    says(&said, "data at risk did not pass")
}

/// It is cleared once there is one. A check that can never be passed is worth as little as one that can never fail.
fn upgrade_with_backup(root: &Path) -> Result<(), Failure> {
    let said = look_at_an_upgrade(root)?;
    check(
        !said.contains("did not pass"),
        "cargo ops upgrade still found something after a backup and its proof.",
    )?;
    says(&said, "Re-run with --apply to perform the upgrade.")
}

/// Without --apply an upgrade says what it found, changes nothing and succeeds, whatever it found. An operator can type
/// it at any time only as long as that is so.
fn look_at_an_upgrade(root: &Path) -> Result<String, Failure> {
    let answer = program::ask(&mut command(root, "cargo ops upgrade"))?;
    let said = format!("{}\n{}", answer.said, answer.complained);
    println!("{}", said.trim_end());
    check(
        answer.is_good,
        "cargo ops upgrade did not succeed, and without --apply it only has to look.",
    )?;
    check(
        !said.lines().any(|line| line.starts_with("Applying")),
        "cargo ops upgrade began to apply something without --apply.",
    )?;
    says(&said, "Dry run. Nothing has been applied.")?;
    Ok(said)
}

/// `cargo ops upgrade` has to have said this.
fn says(said: &str, words: &str) -> Result<(), Failure> {
    let otherwise = format!("cargo ops upgrade did not say: {words}");
    check(said.contains(words), &otherwise)
}

/// Loses the database, and gets it back.
fn lost_database(root: &Path) -> Result<(), Failure> {
    lose_the_database(root)?;
    restore(root, 0)?;
    operate(root, "docker compose restart api")?;
    // Without `migrate`, which would give the API its rights if the restore had not.
    operate(root, "docker compose up --detach --wait --no-deps api web")
}

/// Goes the way for operators under "Rolling back a release" in RELEASING.md. The later release is this one with
/// another migration. To take that out again is to check out the one before it.
fn later_release(root: &Path) -> Result<(), Failure> {
    let migration = root.join("crates/database/migrations/99990101000000_later");
    let why = |error: io::Error| Failure::CouldNotRun(format!("{}: {error}", migration.display()));
    // One that is there already is somebody else's.
    fs::create_dir(&migration).map_err(why)?;
    let restored = fs::write(migration.join("migration.sql"), LATER)
        .map_err(why)
        .and_then(|()| use_the_later_release_and_restore(root));
    let taken_out = fs::remove_dir_all(&migration).map_err(why);
    restored.and(taken_out)?;
    operate(root, "docker compose up --detach --build --wait")
}

fn use_the_later_release_and_restore(root: &Path) -> Result<(), Failure> {
    tell_the_database(root, LATER)?;
    operate(root, "docker compose stop web api")?;
    restore(root, 3)
}

/// Goes on with what an earlier release has left: a backup of it is restored, and upgraded to this one.
fn earlier_release(root: &Path) -> Result<(), Failure> {
    tell_the_database(root, EARLIER)?;
    operate(root, "cargo ops backup")?;
    operate(root, "cargo ops verify-backup")?;
    lose_the_database(root)?;
    restore(root, 3)?;
    operate(root, "cargo ops upgrade --apply")
}

fn lose_the_database(root: &Path) -> Result<(), Failure> {
    let mut psql = psql(root, "postgres");
    println!("{LOSE}");
    Ok(program::run(psql.args(["-c", LOSE]))?)
}

fn tell_the_database(root: &Path, sql: &str) -> Result<(), Failure> {
    let mut psql = psql(root, "openrunic");
    print!("{sql}");
    let said = program::feed(&mut psql, sql.as_bytes()).map_err(Failure::CouldNotRun)?;
    println!("{}", String::from_utf8_lossy(&said).trim_end());
    Ok(())
}

/// `psql` in this database, as its owner. It stops at the first thing that does not work.
fn psql(root: &Path, database: &str) -> Command {
    let psql = format!(
        "docker compose exec -T postgres psql -U openrunic -d {database} -v ON_ERROR_STOP=1"
    );
    command(root, &psql)
}

/// Restores the last backup, which has to end with this and with nothing else. 0 says that this release can go on with
/// it, and 3 that this release has migrations which the backup does not have. Whatever goes wrong ends with another
/// number.
fn restore(root: &Path, expected: i32) -> Result<(), Failure> {
    let ended = command(root, "cargo ops restore --yes").status();
    let ended =
        ended.map_err(|error| Failure::CouldNotRun(format!("cargo did not start: {error}")))?;
    check(
        ended.code() == Some(expected),
        &format!("cargo ops restore did not end with {expected} but with {ended}."),
    )
}

/// Runs what an operator types, which has to succeed.
fn operate(root: &Path, line: &str) -> Result<(), Failure> {
    Ok(program::run(&mut command(root, line))?)
}

/// What an operator types, in the folder of the installation. What it says does not always tell which command it was,
/// so the log names it first.
fn command(root: &Path, line: &str) -> Command {
    println!("$ {line}");
    let mut words = line.split(' ');
    let mut command = Command::new(words.next().unwrap_or_default());
    command.args(words).current_dir(root);
    command
}

/// Somebody can work: they sign in to the staff app, and read patients and payments. That the containers are healthy
/// means that they answer, and not that.
fn sign_in(_root: &Path) -> Result<(), Failure> {
    // curl writes this file anew, also when it got no cookie, so the one of an earlier drill lets nobody in.
    let cookies = format!("{}/cookies", runner::needed("RUNNER_TEMP")?);
    // As a browser sends the form. The app takes one only from a page of its own, and answers with where to go next.
    let origin = format!("Origin: {STAFF_APP}");
    let token = format!("token={BILLER}");
    let form = [
        ("header", origin.as_str()),
        ("data-urlencode", &token),
        ("cookie-jar", &cookies),
    ];
    let Answer { status, .. } = visit(&format!("{STAFF_APP}/sign-in"), &form)?;
    let otherwise = format!("Nobody can sign in. The staff app answered {status}.");
    check(status == 303, &otherwise)?;
    for page in ["patients", "billing/payments"] {
        let page = format!("{STAFF_APP}/{page}");
        let Answer { status, body } = visit(&page, &[("cookie", &cookies)])?;
        // Somebody of the demo practice, as both pages list them. The bracket belongs to it: the field that searches
        // for patients has the same name as an example, and is there without any patient.
        let is_there = status == 200 && body.contains("Patientsson, Tess<");
        let otherwise = format!("Nobody of the demo practice is on {page}. It answered {status}.");
        check(is_there, &otherwise)?;
    }
    Ok(())
}

/// What the installation answers at an address. One that sends on to another is looked at and not followed: that is how
/// the staff app says that somebody has signed in, or has to.
fn visit(address: &str, settings: &[(&str, &str)]) -> Result<Answer, Failure> {
    let settings = [&[("no-location", "")], settings].concat();
    let answer = curl::get(address, &settings, Duration::from_mins(1));
    let answer = answer.map_err(Failure::CouldNotRun)?;
    println!("{address} answered {}.", answer.status);
    Ok(answer)
}

/// Goes on when this is so, and says otherwise what is wrong.
fn check(is_so: bool, otherwise: &str) -> Result<(), Failure> {
    is_so
        .then_some(())
        .ok_or_else(|| Failure::Found(otherwise.to_owned()))
}
