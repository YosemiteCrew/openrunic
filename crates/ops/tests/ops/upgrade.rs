//! Whether a release can be put in while people work, and that nothing is ever put in by somebody who
//! only wanted to look. A mistake here does not crash: it turns the safe command into the other one.

use std::fs;

use openrunic_ops::{
    migrations::{Migration, lint},
    upgrade::{Decision, Plan, decide},
};

use crate::support::{Database, Installation, MIGRATIONS, PRACTICE};

const MAKES: &str = r#"CREATE TABLE "Encounter" ("id" TEXT NOT NULL, "note" TEXT);"#;
const ADDS: &str = r#"ALTER TABLE "Encounter" ADD COLUMN "summary" TEXT;"#;
const DROPS: &str = r#"ALTER TABLE "Encounter" DROP COLUMN "note";"#;

/// The plan for a release with these migrations, on a database that has those.
fn plan(release: &[(&str, &str)], applied: &[&str]) -> Plan {
    let migration = |(name, sql): &(&str, &str)| Migration {
        name: (*name).to_owned(),
        sql: (*sql).to_owned(),
    };
    let release: Vec<_> = release.iter().map(migration).collect();
    let applied: Vec<_> = applied.iter().map(|&name| name.to_owned()).collect();
    Plan::new(&lint(&release), &applied)
}

#[test]
fn a_release_that_only_adds_is_put_in_while_people_work() {
    let current = "The database schema is already current; only the images change.";
    let two = "All 2 pending migration(s) are additive. The running version can serve throughout: \
               migrations apply first, containers are replaced after.";
    let release = [("1_a", MAKES), ("2_b", ADDS), ("3_c", "")];
    let plans = [
        (&["1_a", "2_b", "3_c"][..], &[][..], current),
        (&["1_a"], &["2_b", "3_c"], two),
        // They need not have been applied in the order they have now,
        (&["3_c"], &["1_a", "2_b"], two),
        // and one that only a later release knows is not pending.
        (&["1_a", "2_b", "3_c", "4_d"], &[], current),
    ];
    for (applied, pending, reason) in plans {
        let plan = plan(&release, applied);
        assert_eq!(plan.pending, pending);
        assert_eq!(plan.destructive, [""; 0]);
        assert!(!plan.needs_a_window());
        assert_eq!(plan.reason(), reason);
    }
    // A new installation has none, and everything is new to it.
    let plan = plan(&release, &[]);
    assert_eq!(plan.pending, ["1_a", "2_b", "3_c"]);
    assert!(!plan.needs_a_window());
}

#[test]
fn a_release_that_takes_something_away_needs_everybody_to_stop() {
    let release = [
        ("1_a", MAKES),
        ("2_b", DROPS),
        ("3_c", ADDS),
        ("4_d", "DROP TABLE \"Encounter\""),
    ];
    let plan = plan(&release, &["1_a"]);
    assert_eq!(plan.pending, ["2_b", "3_c", "4_d"]);
    // All of them, because each is something to look into.
    assert_eq!(plan.destructive, ["2_b", "4_d"]);
    assert!(plan.needs_a_window());
    let expected = "2 pending migration(s) contain destructive statements, so the running version \
                    cannot survive them. This upgrade needs a maintenance window and a fresh backup \
                    first.";
    assert_eq!(plan.reason(), expected);
}

#[test]
fn what_was_taken_away_long_ago_holds_nothing_up() {
    let release = [("1_a", MAKES), ("2_b", DROPS), ("3_c", ADDS)];
    let plan = plan(&release, &["1_a", "2_b"]);
    assert_eq!(plan.pending, ["3_c"]);
    assert!(!plan.needs_a_window());
}

#[test]
fn nothing_is_applied_or_refused_unless_it_was_asked_for() {
    let (apply, force) = (true, true);
    let decisions = [
        // Whatever was found, and even with an override: there is nothing to override.
        ((true, !apply, !force), Decision::DryRun),
        ((true, !apply, force), Decision::DryRun),
        ((false, !apply, !force), Decision::DryRun),
        ((false, !apply, force), Decision::DryRun),
        ((false, apply, !force), Decision::Blocked),
        ((false, apply, force), Decision::Apply { overridden: true }),
        ((true, apply, !force), Decision::Apply { overridden: false }),
        // Saying that somebody overrode something here would be untrue.
        ((true, apply, force), Decision::Apply { overridden: false }),
    ];
    for ((is_all_well, apply, force), expected) in decisions {
        let decision = decide(is_all_well, apply, force);
        assert_eq!(decision, expected, "{is_all_well} {apply} {force}");
    }
}

/// An installation with these migrations, whose database has had the first two.
fn installation(database: &Database, release: &[(&str, &str)]) -> Installation {
    let installation = Installation::with(database);
    for (name, sql) in release {
        let path = format!("{MIGRATIONS}/{name}/migration.sql");
        installation.folder.write(&path, sql);
    }
    installation
}

const RELEASE: [(&str, &str); 3] = [
    ("20260101000000_init", MAKES),
    ("20260102000000_add", ADDS),
    (
        "20260104000000_index",
        "CREATE INDEX ON \"Encounter\" (\"id\");",
    ),
];

const RISK: &str = "
  data at risk did not pass.
    Run `openrunic-ops backup`, then `openrunic-ops verify-backup`. A backup nobody has restored is a hypothesis.
";

#[test]
fn somebody_who_only_looks_is_told_everything_and_nothing_happens() {
    let database = Database::new(PRACTICE);
    let installation = installation(&database, &RELEASE);
    let looks = |backup: &str| {
        format!(
            "\
Upgrade pre-flight

  ok    database reachable     2 migration(s) already applied
  ok    pending migrations     1: 20260104000000_index
  ok    migration safety       every pending migration is additive
  {backup}

  path: zero-downtime
  All 1 pending migration(s) are additive. The running version can serve throughout: migrations apply first, containers are replaced after.
"
        )
    };

    let at_risk =
        looks("WARN  data at risk           9 rows across 4 tables; no backup in ~/backups");
    let dry = "
  Dry run. Nothing has been applied.
  Clear the failures above, then re-run with --apply.
";
    for arguments in [&["upgrade"][..], &["upgrade", "--force"]] {
        let said = installation.run(arguments).succeeded();
        assert_eq!(said, format!("{at_risk}{RISK}{dry}"));
    }

    // The newest is named, because that is the one there is to go back to.
    for name in ["20260202T000000Z", "20260101T000000Z"] {
        let path = format!("backups/openrunic-{name}.manifest.json");
        installation.folder.write(&path, "{}");
    }
    let safe = looks(
        "ok    data at risk           9 rows across 4 tables; \
         newest backup ~/backups/openrunic-20260202T000000Z.manifest.json",
    );
    let dry = "
  Dry run. Nothing has been applied.
  Re-run with --apply to perform the upgrade.
";
    assert_eq!(
        installation.run(&["upgrade"]).succeeded(),
        format!("{safe}{dry}")
    );
    assert_eq!(installation.started(), [""; 0]);
}

#[test]
fn data_without_a_backup_is_only_put_at_risk_by_somebody_who_insists() {
    let database = Database::new(PRACTICE);
    let installation = installation(&database, &RELEASE[..2]);

    let said = installation.run(&["upgrade", "--apply"]).refused();
    let refusal = "\n  Nothing has been applied. Re-run with --apply --force to override.\n";
    assert!(
        said.contains("\n  ok    pending migrations     none\n"),
        "{said}"
    );
    assert!(said.ends_with(&format!("{RISK}{refusal}")), "{said}");
    assert_eq!(installation.started(), [""; 0]);

    let said = installation
        .run(&["upgrade", "--force", "--apply"])
        .succeeded();
    let expected = format!(
        "{RISK}
  --force given: continuing anyway.

Applying
containers are up
containers are up

Upgrade complete in 0.0s.
"
    );
    assert!(said.ends_with(&expected), "{said}");
    // The tables first, so that whatever is running never misses one.
    let expected = [
        "compose up --build --exit-code-from migrate migrate",
        "compose up --detach --build --wait api web",
    ];
    assert_eq!(installation.started(), expected);
}

#[test]
fn an_empty_database_has_nothing_to_lose() {
    let database = Database::new(r#"CREATE TABLE "Patient" (id INT)"#);
    let installation = installation(&database, &RELEASE);
    let said = installation.run(&["upgrade", "--apply"]).succeeded();
    let expected = "
  ok    database reachable     0 migration(s) already applied
  ok    pending migrations     3: 20260101000000_init, 20260102000000_add, 20260104000000_index
  ok    migration safety       every pending migration is additive
  ok    data at risk           0 rows across 1 tables; no backup in ~/backups
";
    assert!(said.contains(expected), "{said}");
    // Nothing was overridden, so nothing says so.
    assert!(
        !said.contains("did not pass") && !said.contains("--force"),
        "{said}"
    );
}

#[test]
fn a_release_that_breaks_the_running_version_says_how_to_go_about_it() {
    let database = Database::new(r#"CREATE TABLE "Patient" (id INT)"#);
    let drops = [RELEASE[0], ("20260105000000_drop", DROPS)];
    let installation = installation(&database, &drops);
    let expected = "
  WARN  migration safety       destructive: 20260105000000_drop
  ok    data at risk           0 rows across 1 tables; no backup in ~/backups

  path: maintenance-window
  1 pending migration(s) contain destructive statements, so the running version cannot survive them. This upgrade needs a maintenance window and a fresh backup first.

  Destructive migrations cannot be applied under live traffic. The
  procedure is in docs/ops-runbook.md, \"When the plan is destructive\".
  In short: take and verify a backup, stop the web and api containers,
  apply, restart.

  migration safety did not pass.
    Follow \"When the plan is destructive\" under Upgrades in docs/ops-runbook.md.

  Nothing has been applied. Re-run with --apply --force to override.
";
    let said = installation.run(&["upgrade", "--apply"]).refused();
    assert!(said.ends_with(expected), "{said}");
    assert_eq!(installation.started(), [""; 0]);

    let runbook = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/ops-runbook.md");
    let runbook = std::fs::read_to_string(runbook).unwrap();
    assert!(runbook.contains("\n### When the plan is destructive\n"));
}

#[test]
fn everything_that_did_not_pass_is_listed_in_the_order_it_was_checked() {
    let database = Database::new(PRACTICE);
    let drops = [RELEASE[0], RELEASE[1], ("20260105000000_drop", DROPS)];
    let expected = format!(
        "
  migration safety did not pass.
    Follow \"When the plan is destructive\" under Upgrades in docs/ops-runbook.md.{RISK}
  Nothing has been applied. Re-run with --apply --force to override.
"
    );
    let said = installation(&database, &drops)
        .run(&["upgrade", "--apply"])
        .refused();
    assert!(said.ends_with(&expected), "{said}");
}

#[test]
fn an_upgrade_that_fails_says_what_is_running_now() {
    let database = Database::new(r#"CREATE TABLE "Patient" (id INT)"#);
    let installation = installation(&database, &RELEASE);
    let migrate = "* up * migrate";
    let installation = installation.docker(migrate, "echo cannot migrate; exit 1");

    let said = installation.run(&["upgrade", "--apply"]).refused();
    let expected = "
Applying
cannot migrate

Migrations failed. The previous containers are still running and still
serving. Nothing has been replaced.
";
    assert!(said.ends_with(expected), "{said}");
    // The containers are not replaced by some that expect tables which are not there.
    assert_eq!(installation.started().len(), 1);

    let installation = installation
        .docker(migrate, "echo migrated")
        .docker("* up * api web", "echo unhealthy; exit 1");
    let said = installation.run(&["upgrade", "--apply"]).refused();
    let expected = "
Applying
migrated
unhealthy

The new containers did not become healthy. `docker compose logs api`.
";
    assert!(said.ends_with(expected), "{said}");
}

#[test]
fn a_release_without_its_migrations_is_not_put_in() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    fs::remove_dir_all(installation.folder.path().join(MIGRATIONS)).unwrap();
    let error = installation.run(&["upgrade", "--apply"]).stopped();
    let expected =
        "~/packages/database/prisma/migrations: No such file or directory (os error 2)\n";
    assert_eq!(error, expected);
}
