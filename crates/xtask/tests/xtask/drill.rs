//! What each drill runs, in which order, and what ends it.
//!
//! Nothing here needs Docker or compiles anything. Programs of the test's own write down what was asked of them and end
//! as the real ones do, and a server on this machine has the pages. CI does the drills for real.

use crate::server::{Server, reply};
use crate::stand_in::stand_ins;
use crate::support::{Ran, Repository, xtask};
use std::fs;
use std::path::PathBuf;

/// In the place of docker and of cargo. It writes down how it was called, as somebody would type it. After that comes
/// the migration of a later release, if there is one just then, and in the next lines what it was given to read.
const PROGRAM: &str = r#"
here=${0%/*}
name=${0##*/}
PATH=$OUTSIDE
cd crates/database/migrations || exit 9
{
  printf '%s' "$name"
  for word in "$@"; do
    case $word in
      *' '*) printf " '%s'" "$word" ;;
      *) printf ' %s' "$word" ;;
    esac
  done
  if [ -e 99990101000000_later ]; then printf ' # %s' "$(cat 99990101000000_later/migration.sql)"; fi
  echo
  cat
} >> "$here/commands"
echo >> "$here/calls"
if [ "$(wc -l < "$here/calls")" -eq "$FAILS_AT" ]; then
  echo 'it broke' >&2
  exit 1
fi
case "$name $*" in
  'cargo ops upgrade')
    printf '%s' "$UPGRADE"
    printf '%s' "$COMPLAINT" >&2
    exit "$UPGRADE_ENDS_WITH"
    ;;
  'docker compose port api 4000')
    printf '%s' "$API_IS_AT"
    exit
    ;;
  'docker compose port web 3000')
    printf '%s' "$WEB_IS_AT"
    exit
    ;;
  'cargo ops restore --yes')
    if [ -n "$TAKES_IT_OUT" ]; then rm -r 99990101000000_later; fi
    if [ "$RESTORE_ENDS_WITH" = 'signal: 9 (SIGKILL)' ]; then kill -9 $$; fi
    exit "${RESTORE_ENDS_WITH#exit status: }"
    ;;
esac
echo "done by $name"
"#;

/// The real one, which finds the server of the test where the installation would be.
const CURL: &str = r#"
here=${0%/*}
PATH=$OUTSIDE
echo "curl $*" >> "$here/commands"
exec curl "$@" --connect-to "localhost:3000:$SERVER" --connect-to "localhost:4000:$SERVER"
"#;

const LOST_DATABASE: &str = r"docker compose exec -T postgres psql -U openrunic -d postgres -v ON_ERROR_STOP=1 -c 'DROP DATABASE openrunic WITH (FORCE);'
cargo ops restore --yes
docker compose restart api
docker compose up --detach --wait --no-deps api web
";

const LATER_RELEASE: &str = r#"docker compose exec -T postgres psql -U openrunic -d openrunic -v ON_ERROR_STOP=1 # ALTER TABLE "Patient" RENAME COLUMN "familyName" TO "later";
ALTER TABLE "Patient" RENAME COLUMN "familyName" TO "later";
docker compose stop web api # ALTER TABLE "Patient" RENAME COLUMN "familyName" TO "later";
cargo ops restore --yes # ALTER TABLE "Patient" RENAME COLUMN "familyName" TO "later";
docker compose up --detach --build --wait
"#;

const EARLIER_RELEASE: &str = r#"docker compose exec -T postgres psql -U openrunic -d openrunic -v ON_ERROR_STOP=1
ALTER TABLE "DiagnosticReport" DROP COLUMN "reviewNote";
ALTER TABLE "Statement" DROP COLUMN "asked";
ALTER TABLE "PaymentAllocation" DROP COLUMN "reversesAllocationId";
DROP INDEX "PaymentAllocation_tenantId_paymentId_patientId_id_key";
DELETE FROM "_prisma_migrations"
 WHERE "migration_name" IN ('20261227120000_fill_in_old_rows', '20261229220000_statement_asked',
                            '20261230140000_allocation_reversals', '20270101100000_review_note');
cargo ops backup
cargo ops verify-backup
docker compose exec -T postgres psql -U openrunic -d postgres -v ON_ERROR_STOP=1 -c 'DROP DATABASE openrunic WITH (FORCE);'
cargo ops restore --yes
cargo ops upgrade --apply
"#;

/// The drills that restore something: how that has to end, and all that is run.
const RESTORING: [(&str, &str, &str); 3] = [
    ("lost-database", "exit status: 0", LOST_DATABASE),
    ("later-release", "exit status: 3", LATER_RELEASE),
    ("earlier-release", "exit status: 3", EARLIER_RELEASE),
];

/// What `cargo ops upgrade` says of an installation that has patients and no backup.
const AT_RISK: &str = "Upgrade pre-flight

  ok    database reachable     27 migration(s) already applied
  ok    pending migrations     none
  ok    migration safety       every pending migration is additive
  ok    later release          none has changed this database
  WARN  data at risk           1471 rows across 65 tables; no backup in /openrunic/backups
  ok    settings               this release has all it needs

  path: no window needed
  The database schema is already current; only the images change.

  data at risk did not pass.
    Run `cargo ops backup`, then `cargo ops verify-backup`. A backup nobody has restored is a hypothesis.

  Dry run. Nothing has been applied.
  Clear the failures above, then re-run with --apply.
";

/// And of one that has a backup which was restored once.
const CLEARED: &str = "Upgrade pre-flight

  ok    database reachable     27 migration(s) already applied
  ok    pending migrations     none
  ok    migration safety       every pending migration is additive
  ok    later release          none has changed this database
  ok    data at risk           1470 rows across 65 tables; newest backup /openrunic/backups/a.manifest.json, taken 0 h ago and verified
  ok    settings               this release has all it needs

  path: no window needed
  The database schema is already current; only the images change.

  Dry run. Nothing has been applied.
  Re-run with --apply to perform the upgrade.
";

/// The folder of an installation, as far as a drill can see of one.
struct Installation(Repository);

impl Installation {
    fn new() -> Self {
        let programs = [
            ("docker", PROGRAM),
            ("cargo", PROGRAM),
            ("curl", CURL),
            ("git", "PATH=$OUTSIDE\nexec git \"$@\""),
        ];
        let made = stand_ins(&programs);
        Self(made.with("crates/database/migrations/migration_lock.toml", ""))
    }

    /// Starts a drill as a step does, with these variables besides those of a runner on which all goes well.
    fn drill(&self, arguments: &[&str], variables: &[(&str, &str)]) -> Ran {
        for of_the_last_one in ["commands", "calls"] {
            let _ = fs::remove_file(self.0.path().join(of_the_last_one));
        }
        let here = self.0.path().to_str().unwrap();
        let runner = [
            ("GITHUB_ACTIONS", "true"),
            ("RUNNER_TEMP", here),
            // The real docker and the real cargo are out of reach.
            ("PATH", here),
            ("OUTSIDE", &std::env::var("PATH").unwrap()),
            ("FAILS_AT", "0"),
            ("UPGRADE_ENDS_WITH", "0"),
        ];
        // Not where the commands have to be run.
        let elsewhere = self.0.path().join("crates");
        let arguments = [&["drill"], arguments].concat();
        xtask(&elsewhere, &arguments, &[&runner, variables].concat())
    }

    /// Does the same with a server in the place of the API and the staff app.
    fn visit(&self, name: &str, server: &Server) -> Ran {
        let place = server.address.strip_prefix("http://").unwrap();
        self.drill(&[name], &[("SERVER", place)])
    }

    /// Everything that the last drill has run, one after the other.
    fn commands(&self) -> String {
        fs::read_to_string(self.0.path().join("commands")).unwrap_or_default()
    }

    fn later_release(&self) -> PathBuf {
        let migrations = self.0.path().join("crates/database/migrations");
        migrations.join("99990101000000_later")
    }
}

fn is_a_command(line: &str) -> bool {
    line.starts_with("docker ") || line.starts_with("cargo ")
}

/// How a drill says what is wrong: for the page of the run, and at the end of the log.
fn assert_wrong(ran: &Ran, why: &str) {
    assert_eq!(
        (ran.code, ran.err.as_str()),
        (Some(1), &*format!("{why}\n"))
    );
    let error = format!("\n::error::{why}\n");
    assert!(ran.out.ends_with(&error), "{}", ran.out);
}

#[test]
fn a_drill_runs_what_an_operator_types_and_in_that_order() {
    let installation = Installation::new();
    for (name, ends_with, commands) in RESTORING {
        let ran = installation.drill(&[name], &[("RESTORE_ENDS_WITH", ends_with)]);
        assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{name}");
        assert_eq!(installation.commands(), commands);
        assert!(!installation.later_release().exists());
    }
}

#[test]
fn the_log_names_each_command_before_what_it_says() {
    let installation = Installation::new();
    let ends_with = ("RESTORE_ENDS_WITH", "exit status: 3");
    let ran = installation.drill(&["earlier-release"], &[ends_with]);
    let log = r#"$ docker compose exec -T postgres psql -U openrunic -d openrunic -v ON_ERROR_STOP=1
ALTER TABLE "DiagnosticReport" DROP COLUMN "reviewNote";
ALTER TABLE "Statement" DROP COLUMN "asked";
ALTER TABLE "PaymentAllocation" DROP COLUMN "reversesAllocationId";
DROP INDEX "PaymentAllocation_tenantId_paymentId_patientId_id_key";
DELETE FROM "_prisma_migrations"
 WHERE "migration_name" IN ('20261227120000_fill_in_old_rows', '20261229220000_statement_asked',
                            '20261230140000_allocation_reversals', '20270101100000_review_note');
done by docker
$ cargo ops backup
done by cargo
$ cargo ops verify-backup
done by cargo
$ docker compose exec -T postgres psql -U openrunic -d postgres -v ON_ERROR_STOP=1
DROP DATABASE openrunic WITH (FORCE);
done by docker
$ cargo ops restore --yes
$ cargo ops upgrade --apply
done by cargo
"#;
    assert_eq!(ran.out, log);
}

#[test]
fn nothing_is_run_after_what_has_failed() {
    let installation = Installation::new();
    for (name, ends_with, commands) in RESTORING {
        let number = commands.lines().filter(|line| is_a_command(line)).count();
        for last in 1..=number {
            let ran = installation.drill(
                &[name],
                &[
                    ("RESTORE_ENDS_WITH", ends_with),
                    ("FAILS_AT", &last.to_string()),
                ],
            );
            assert!(matches!(ran.code, Some(1 | 2)), "{name} {last}: {ran:?}");
            assert!(ran.out.contains("\n::error::"), "{}", ran.out);
            assert!(!installation.later_release().exists());
            let mut begun = 0;
            let first: String = commands
                .split_inclusive('\n')
                .take_while(|line| {
                    begun += usize::from(is_a_command(line));
                    begun <= last
                })
                .collect();
            assert_eq!(installation.commands(), first);
        }
    }
}

#[test]
fn a_restore_ends_as_it_has_to_and_in_no_other_way() {
    let installation = Installation::new();
    for (name, expected, commands) in RESTORING {
        let last = commands.find("cargo ops restore").unwrap();
        for ends_with in [
            "exit status: 0",
            "exit status: 1",
            "exit status: 2",
            "exit status: 3",
            "exit status: 4",
            "exit status: 101",
            "signal: 9 (SIGKILL)",
        ] {
            let ran = installation.drill(&[name], &[("RESTORE_ENDS_WITH", ends_with)]);
            if ends_with == expected {
                assert_eq!(ran.code, Some(0), "{name}: {ends_with}");
                continue;
            }
            let expected = expected.strip_prefix("exit status: ").unwrap();
            let why =
                format!("cargo ops restore did not end with {expected} but with {ends_with}.");
            assert_wrong(&ran, &why);
            let run = installation.commands();
            assert_eq!(run[..last], commands[..last]);
            assert_eq!(run[last..].lines().count(), 1, "{run}");
            assert!(!installation.later_release().exists());
        }
    }
}

#[test]
fn a_migration_that_was_there_before_stays() {
    let mine = "crates/database/migrations/99990101000000_later/migration.sql";
    let installation = Installation(Installation::new().0.with(mine, "SELECT 1;"));
    let ran = installation.drill(&["later-release"], &[]);
    assert_eq!(ran.code, Some(2));
    assert!(ran.err.contains("_later: File exists"), "{}", ran.err);
    assert_eq!(installation.commands(), "");
    let kept = fs::read_to_string(installation.0.path().join(mine)).unwrap();
    assert_eq!(kept, "SELECT 1;");
}

/// The release before would otherwise be built with it.
#[test]
fn a_migration_that_cannot_be_taken_out_ends_the_drill() {
    let installation = Installation::new();
    let ran = installation.drill(
        &["later-release"],
        &[
            ("RESTORE_ENDS_WITH", "exit status: 3"),
            ("TAKES_IT_OUT", "yes"),
        ],
    );
    assert_eq!(ran.code, Some(2));
    assert!(ran.err.contains("_later: No such file"), "{}", ran.err);
    assert!(!installation.commands().contains("--build"));
}

#[test]
fn an_upgrade_is_cleared_with_a_backup_and_not_without_one() {
    let installation = Installation::new();
    let upgrade = |name: &str, said: &str, complaint: &str, ends_with: &str| {
        let ran = installation.drill(
            &[name],
            &[
                ("UPGRADE", said),
                ("COMPLAINT", complaint),
                ("UPGRADE_ENDS_WITH", ends_with),
            ],
        );
        assert_eq!(installation.commands(), "cargo ops upgrade\n");
        ran
    };
    let without = "upgrade-without-backup";
    let with = "upgrade-with-backup";
    for (name, said) in [(without, AT_RISK), (with, CLEARED)] {
        // Whichever way it says so, all of it is in the log.
        for (out, err) in [(said, ""), ("", said)] {
            let ran = upgrade(name, out, err, "0");
            assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{name}");
            let log: Vec<_> = ran.out.lines().filter(|line| !line.is_empty()).collect();
            let all: Vec<_> = said.lines().filter(|line| !line.is_empty()).collect();
            assert_eq!(log, [&["$ cargo ops upgrade"], &all[..]].concat());
        }

        let failed = "cargo ops upgrade did not succeed, and without --apply it only has to look.";
        assert_wrong(&upgrade(name, said, "", "1"), failed);
        let applied = "cargo ops upgrade began to apply something without --apply.";
        let ran = upgrade(name, &format!("{said}Applying\n"), "", "0");
        assert_wrong(&ran, applied);
        assert_wrong(&upgrade(name, said, "Applying", "0"), applied);
        // This is not the beginning of a line, and only says what would come next.
        let ran = upgrade(
            name,
            &format!("{said}  Applying takes a minute.\n"),
            "",
            "0",
        );
        assert_eq!(ran.code, Some(0));

        let looked = "Dry run. Nothing has been applied.";
        let why = format!("cargo ops upgrade did not say: {looked}");
        assert_wrong(&upgrade(name, "", "", "0"), &why);
        assert_wrong(&upgrade(name, &said.replace(looked, ""), "", "0"), &why);
    }
    assert_wrong(
        &upgrade(without, CLEARED, "", "0"),
        "cargo ops upgrade did not say: data at risk did not pass",
    );
    assert_wrong(
        &upgrade(with, AT_RISK, "", "0"),
        "cargo ops upgrade still found something after a backup and its proof.",
    );
    let next = "Re-run with --apply to perform the upgrade.";
    assert_wrong(
        &upgrade(with, &CLEARED.replace(next, ""), "", "0"),
        &format!("cargo ops upgrade did not say: {next}"),
    );
}

#[test]
fn a_new_installation_that_others_can_reach_is_noticed() {
    let installation = Installation::new();
    let published = |api: &str, web: &str| {
        let places = [("API_IS_AT", api), ("WEB_IS_AT", web)];
        installation.drill(&["only-this-computer"], &places)
    };
    let (api, web) = ("127.0.0.1:4000", "127.0.0.1:3000");
    let ran = published(api, web);
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""));
    let both = "docker compose port api 4000\ndocker compose port web 3000\n";
    assert_eq!(installation.commands(), both);

    for place in ["0.0.0.0:4000", "192.168.1.20:4000", ""] {
        let why = format!("The api of a new installation is open to others: {place}");
        assert_wrong(&published(place, web), &why);
    }
    let everywhere = "0.0.0.0:3000";
    let why = format!("The web of a new installation is open to others: {everywhere}");
    assert_wrong(&published(api, everywhere), &why);
}

/// What the API and the staff app answer with the demo practice in them.
fn demo_practice(asked: &str) -> String {
    let says = |line: &str| asked.lines().any(|said| said == line);
    match asked.lines().next().unwrap() {
        "GET /bff/v0/patients?pageSize=1 HTTP/1.1"
            if says("Host: localhost:4000") && says("Authorization: Bearer dev-frontdesk-a") =>
        {
            reply(200, "", r#"{"data":[{"familyName":"Patientsson"}]}"#)
        }
        "POST /sign-in HTTP/1.1"
            if says("Host: localhost:3000")
                && says("Origin: http://localhost:3000")
                && says("Content-Type: application/x-www-form-urlencoded")
                && says("token=dev-biller-a") =>
        {
            let cookie = "openrunic_session=sealed; Path=/; Max-Age=900; HttpOnly; SameSite=Lax";
            reply(303, &format!("Location: /\r\nSet-Cookie: {cookie}"), "")
        }
        "GET /patients HTTP/1.1" | "GET /billing/payments HTTP/1.1"
            if says("Host: localhost:3000") =>
        {
            if says("Cookie: openrunic_session=sealed") {
                reply(200, "", "<a href=\"/patients/1\">Patientsson, Tess</a>")
            } else {
                reply(303, "Location: /sign-in", "")
            }
        }
        _ => reply(403, "", ""),
    }
}

/// The same, with another answer at one address.
fn demo_practice_except(address: &'static str, answer: String) -> Server {
    Server::start(move |asked| {
        let is_there = asked.split(' ').nth(1) == Some(address);
        if is_there {
            answer.clone()
        } else {
            demo_practice(asked)
        }
    })
}

#[test]
fn somebody_signs_in_and_reads_patients_and_payments() {
    let server = Server::start(demo_practice);
    let installation = Installation::new();
    let ran = installation.visit("sign-in", &server);
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{}", ran.out);
    let log = "http://localhost:3000/sign-in answered 303.\n\
               http://localhost:3000/patients answered 200.\n\
               http://localhost:3000/billing/payments answered 200.\n";
    assert_eq!(ran.out, log);
}

#[test]
fn the_api_has_a_patient() {
    let server = Server::start(demo_practice);
    let ran = Installation::new().visit("first-patients", &server);
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{}", ran.out);
    let log = "http://localhost:4000/bff/v0/patients?pageSize=1 answered 200.\n";
    assert_eq!(ran.out, log);
}

/// Any program on a machine can read the arguments of another. And an app that takes a question and never answers it
/// would hold the job until its hour is up.
#[test]
fn curl_is_started_with_a_minute_to_wait_and_without_who_signs_in() {
    let server = Server::start(demo_practice);
    let installation = Installation::new();
    for (name, times) in [("sign-in", 3), ("first-patients", 1)] {
        assert_eq!(installation.visit(name, &server).code, Some(0));
        let started = installation.commands();
        let limited = started.matches(" --max-time 60 ").count();
        assert_eq!(limited, times, "{started}");
        assert!(!started.contains("dev-"), "{started}");
    }
}

#[test]
fn whoever_does_not_get_in_reads_nothing() {
    let installation = Installation::new();
    for status in [200, 302, 400, 403, 500] {
        let cookie = "Location: /\r\nSet-Cookie: openrunic_session=sealed";
        let server = demo_practice_except("/sign-in", reply(status, cookie, ""));
        let ran = installation.visit("sign-in", &server);
        let why = format!("Nobody can sign in. The staff app answered {status}.");
        assert_wrong(&ran, &why);
        assert_eq!(server.asked().len(), 1);
    }
}

/// The app says that somebody is in, and the browser knows nothing of it. What it knew before does not help.
#[test]
fn whoever_has_no_cookie_is_not_in() {
    let installation = Installation::new();
    let server = Server::start(demo_practice);
    assert_eq!(installation.visit("sign-in", &server).code, Some(0));
    let server = demo_practice_except("/sign-in", reply(303, "Location: /", ""));
    let ran = installation.visit("sign-in", &server);
    let page = "http://localhost:3000/patients";
    let why = format!("Nobody of the demo practice is on {page}. It answered 303.");
    assert_wrong(&ran, &why);
}

#[test]
fn signing_in_needs_a_place_for_the_cookies() {
    let installation = Installation::new();
    let ran = installation.drill(&["sign-in"], &[("RUNNER_TEMP", "")]);
    assert_eq!(ran.code, Some(2));
    let why = "RUNNER_TEMP is not set.\n";
    assert_eq!(ran.err, format!("drill could not run: {why}"));
    assert_eq!(ran.out, format!("::error::{why}"));
    assert_eq!(installation.commands(), "");
}

#[test]
fn a_page_without_a_patient_is_noticed() {
    let is_there = "<a href=\"/patients/1\">Patientsson, Tess</a>";
    let searches = "<input placeholder=\"Patientsson, Tess, OR-100482\">";
    let elsewhere = "Location: http://localhost:3000/patients?all";
    let installation = Installation::new();
    for address in ["/patients", "/billing/payments"] {
        for (status, header, body) in [
            (200, "", searches),
            (200, "", ""),
            (303, elsewhere, is_there),
            (403, "", is_there),
            (500, "", is_there),
        ] {
            let server = demo_practice_except(address, reply(status, header, body));
            let ran = installation.visit("sign-in", &server);
            let page = format!("http://localhost:3000{address}");
            let why = format!("Nobody of the demo practice is on {page}. It answered {status}.");
            assert_wrong(&ran, &why);
        }
    }
}

#[test]
fn an_api_without_a_patient_is_noticed() {
    let some = r#"{"data":[{"familyName":"Patientsson"}]}"#;
    let installation = Installation::new();
    for (status, body) in [
        (200, r#"{"data":[]}"#),
        (200, r#"{"data":{"familyName":"Patientsson"}}"#),
        (200, r#"{"data":1}"#),
        (200, r#"{"data":null}"#),
        (200, r#"{"patients":[1]}"#),
        (200, "[1]"),
        (200, "<html></html>"),
        (200, ""),
        (302, some),
        (401, some),
        (500, some),
    ] {
        let answer = reply(status, "", body);
        let server = demo_practice_except("/bff/v0/patients?pageSize=1", answer);
        let ran = installation.visit("first-patients", &server);
        let why = format!("The API gave nobody of the demo practice. It answered {status}.");
        assert_wrong(&ran, &why);
    }
}

#[test]
fn an_installation_that_does_not_answer_is_noticed() {
    let installation = Installation::new();
    for (name, address) in [
        ("first-patients", "/bff/v0/patients?pageSize=1"),
        ("sign-in", "/sign-in"),
        ("sign-in", "/patients"),
        ("sign-in", "/billing/payments"),
    ] {
        let server = demo_practice_except(address, String::new());
        let ran = installation.visit(name, &server);
        assert_eq!(ran.code, Some(2), "{address}");
        let why = ran.err.strip_prefix("drill could not run: ").unwrap();
        assert!(why.starts_with("curl: ("), "{why}");
        assert!(ran.out.ends_with(&format!("::error::{why}")), "{}", ran.out);
    }
}

#[test]
fn a_program_that_is_not_there_ends_a_drill() {
    for (name, missing, commands) in [
        ("first-patients", "curl", ""),
        ("upgrade-without-backup", "cargo", ""),
        ("upgrade-with-backup", "cargo", ""),
        ("lost-database", "docker", ""),
        (
            "lost-database",
            "cargo",
            LOST_DATABASE.lines().next().unwrap(),
        ),
        ("sign-in", "curl", ""),
        ("later-release", "docker", ""),
        ("earlier-release", "docker", ""),
        ("only-this-computer", "docker", ""),
    ] {
        let installation = Installation::new();
        fs::remove_file(installation.0.path().join(missing)).unwrap();
        let ran = installation.drill(&[name], &[]);
        assert_eq!(ran.code, Some(2), "{name}");
        let why = format!("drill could not run: {missing} did not start: ");
        assert!(ran.err.starts_with(&why), "{}", ran.err);
        assert_eq!(installation.commands().trim_end(), commands);
        assert!(!installation.later_release().exists());
    }
}

/// Whoever types this by mistake has patients in that database.
#[test]
fn only_a_runner_does_a_drill() {
    let installation = Installation::new();
    for name in [
        "first-patients",
        "upgrade-without-backup",
        "upgrade-with-backup",
        "lost-database",
        "sign-in",
        "later-release",
        "earlier-release",
        "only-this-computer",
    ] {
        for is_one in ["", "false"] {
            let ran = installation.drill(&[name], &[("GITHUB_ACTIONS", is_one)]);
            assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""));
            assert!(ran.err.contains("GITHUB_ACTIONS is true"), "{}", ran.err);
            assert_eq!(installation.commands(), "");
        }
    }
}

#[test]
fn a_drill_has_to_be_named() {
    let installation = Installation::new();
    for arguments in [
        &[][..],
        &["no-such-drill"],
        &["sign-in", "lost-database"],
        &[""],
    ] {
        let ran = installation.drill(arguments, &[]);
        assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""));
        let usage = "drill could not run: usage: cargo xtask drill first-patients | \
                     upgrade-without-backup | upgrade-with-backup | lost-database | sign-in | \
                     later-release | earlier-release | only-this-computer\n";
        assert_eq!(ran.err, usage);
        assert_eq!(installation.commands(), "");
    }
}
