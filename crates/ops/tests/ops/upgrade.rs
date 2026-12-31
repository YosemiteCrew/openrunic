//! Whether a release can be put in while people work, and that nothing is ever put in by somebody who
//! only wanted to look. A mistake here does not crash: it turns the safe command into the other one.

use std::{fs, process::Command};

use jiff::SignedDuration;
use openrunic_ops::{
    migrations::{Migration, lint},
    upgrade::{Decision, Found, Plan, decide},
};
use openrunic_schema::Instant;

use crate::support::{
    Database, Folder, Installation, MIGRATIONS, PRACTICE, meanwhile, one_at_a_time,
};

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
    let nothing = "This release has nothing to apply; only the images change.";
    let two = "All 2 pending migration(s) are additive. The running version goes on serving while \
               they are applied, and the containers are replaced after that.";
    let release = [("1_a", MAKES), ("2_b", ADDS), ("3_c", "")];
    let plans = [
        (&["1_a", "2_b", "3_c"][..], &[][..], current),
        (&["1_a"], &["2_b", "3_c"], two),
        // They need not have been applied in the order they have now,
        (&["3_c"], &["1_a", "2_b"], two),
        // and one that only a later release knows is not pending.
        (&["1_a", "2_b", "3_c", "4_d"], &[], nothing),
        (&["3_c", "4_d"], &["1_a", "2_b"], two),
    ];
    for (applied, pending, reason) in plans {
        let plan = plan(&release, applied);
        assert_eq!(plan.pending, pending);
        assert_eq!(plan.destructive, [""; 0]);
        let later = applied.iter().filter(|name| **name == "4_d");
        assert_eq!(plan.unknown, later.copied().collect::<Vec<_>>());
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
    let blocked = |can_be_forced| Decision::Blocked { can_be_forced };
    let decisions = [
        // Whatever was found, and even with an override: there is nothing to override.
        ((Found::AllWell, !apply, !force), Decision::DryRun),
        ((Found::AllWell, !apply, force), Decision::DryRun),
        ((Found::Something, !apply, !force), Decision::DryRun),
        ((Found::Something, !apply, force), Decision::DryRun),
        ((Found::NoWayBack, !apply, !force), Decision::DryRun),
        ((Found::NoWayBack, !apply, force), Decision::DryRun),
        ((Found::Something, apply, !force), blocked(true)),
        (
            (Found::Something, apply, force),
            Decision::Apply { overridden: true },
        ),
        // Whoever has to insist for one reason has said nothing about the other.
        ((Found::NoWayBack, apply, !force), blocked(false)),
        ((Found::NoWayBack, apply, force), blocked(false)),
        (
            (Found::AllWell, apply, !force),
            Decision::Apply { overridden: false },
        ),
        // Saying that somebody overrode something here would be untrue.
        (
            (Found::AllWell, apply, force),
            Decision::Apply { overridden: false },
        ),
    ];
    for ((found, apply, force), expected) in decisions {
        let decision = decide(found, apply, force);
        assert_eq!(decision, expected, "{found:?} {apply} {force}");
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

/// Puts these files of a backup there that was taken half an hour longer ago than so many hours, and answers
/// with the path of its manifest.
fn backed_up(installation: &Installation, hours: i64, endings: &[&str]) -> String {
    let taken = *Instant::now() - SignedDuration::from_mins(60 * hours + 30);
    let name = taken.strftime("openrunic-%Y%m%dT%H%M%SZ").to_string();
    installation.has_backup(&name, endings);
    format!("~/backups/{name}.manifest.json")
}

const WHOLE: [&str; 3] = [".dump", ".manifest.json", ".verified"];

const RISK: &str = "
  data at risk did not pass.
    Run `cargo ops backup`, then `cargo ops verify-backup`. A backup nobody has restored is a hypothesis.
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
  ok    later release          none has changed this database
  {backup}
  ok    settings               this release has all it needs

  path: no window needed
  All 1 pending migration(s) are additive. The running version goes on serving while they are applied, and the containers are replaced after that.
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

    // The newest is named, because that is the one there is to go back to. It has to be whole, somebody has to
    // have verified it, and what was written since then must not be more than the work of a day.
    let folder = installation.folder.path().join("backups");
    let bad = [
        (24, &WHOLE[..], "that is more than a day ago"),
        (3, &WHOLE[1..], "its archive is gone"),
        (3, &WHOLE[..2], "nobody has verified it"),
    ];
    for (hours, endings, problem) in bad {
        backed_up(&installation, hours + 1, &WHOLE);
        let newest = backed_up(&installation, hours, endings);
        let at_risk = looks(&format!(
            "WARN  data at risk           9 rows across 4 tables; newest backup {newest}, \
             taken {hours} h ago but {problem}"
        ));
        let said = installation.run(&["upgrade"]).succeeded();
        assert_eq!(said, format!("{at_risk}{RISK}{dry}"));
        fs::remove_dir_all(&folder).unwrap();
    }

    // Once the clock was ahead. Everything that was taken since has an earlier name.
    backed_up(&installation, 1, &WHOLE);
    let newest = backed_up(&installation, -5, &WHOLE);
    let at_risk = looks(&format!(
        "WARN  data at risk           9 rows across 4 tables; newest backup {newest}, \
         and that is after now, so the clock is wrong or was. Once it is right, move this one to another \
         folder, because no other one counts as long as it is here"
    ));
    let said = installation.run(&["upgrade"]).succeeded();
    assert_eq!(said, format!("{at_risk}{RISK}{dry}"));
    fs::remove_dir_all(&folder).unwrap();

    backed_up(&installation, 24, &[".manifest.json"]);
    let newest = backed_up(&installation, 23, &WHOLE);
    let safe = looks(&format!(
        "ok    data at risk           9 rows across 4 tables; newest backup {newest}, \
         taken 23 h ago and verified"
    ));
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
  ok    later release          none has changed this database
  ok    data at risk           0 rows across 1 tables; no backup in ~/backups
  ok    settings               this release has all it needs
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
  ok    later release          none has changed this database
  ok    data at risk           0 rows across 1 tables; no backup in ~/backups
  ok    settings               this release has all it needs

  path: maintenance-window
  1 pending migration(s) contain destructive statements, so the running version cannot survive them. This upgrade needs a maintenance window and a fresh backup first.

  Destructive migrations cannot be applied under live traffic. The
  procedure is in docs/ops-runbook.md, \"When the plan is destructive\".
  In short: stop the web and api containers, take and verify a backup,
  apply, start them again.

  migration safety did not pass.
    Follow \"When the plan is destructive\" under Upgrades in docs/ops-runbook.md.

  Nothing has been applied. Re-run with --apply --force to override.
";
    let said = installation.run(&["upgrade", "--apply"]).refused();
    assert!(said.ends_with(expected), "{said}");
    assert_eq!(installation.started(), [""; 0]);

    assert!(page("docs/ops-runbook.md").contains("\n### When the plan is destructive\n"));
}

/// A page of the repository.
fn page(path: &str) -> String {
    fs::read_to_string(format!("{}/../../{path}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

#[test]
fn the_way_through_a_maintenance_window_is_the_same_everywhere_and_works() {
    // Nobody writes between the backup and the change, and a step that fails is the last one. Somebody will
    // paste this at night.
    let steps = [
        "docker compose stop web api",
        "cargo ops backup",
        "cargo ops verify-backup",
        "cargo ops upgrade --apply --force",
    ];
    let expected = format!("\n```bash\n{}\n```\n", steps.join(" &&\n  "));
    for path in ["docs/ops-runbook.md", "docs/self-hosting.md"] {
        assert!(page(path).contains(&expected), "{path}\n{expected}");
    }

    let database = Database::new(PRACTICE);
    let drops = [RELEASE[0], RELEASE[1], ("20260105000000_drop", DROPS)];
    let installation = installation(&database, &drops);
    for step in steps {
        let arguments = step.strip_prefix("cargo ops ");
        let arguments: Vec<_> = arguments
            .into_iter()
            .flat_map(|step| step.split(' '))
            .collect();
        if !arguments.is_empty() {
            // The database that a backup is verified in has the same name for every test.
            let _alone = one_at_a_time();
            installation.run(&arguments).succeeded();
        }
    }
    let expected = [
        "compose up --build --exit-code-from migrate migrate",
        "compose up --detach --build --wait api web",
    ];
    assert_eq!(installation.started(), expected);
}

/// One step deletes the live database, and another one would put in the old release once more and say that it is the new.
#[test]
fn no_step_of_a_block_runs_after_one_that_failed() {
    let blocks = [
        ("docs/ops-runbook.md", "\n### Restore drill\n", 5),
        (
            "docs/ops-runbook.md",
            "\n### When the plan is destructive\n",
            4,
        ),
        ("docs/self-hosting.md", "\n### Restore\n", 2),
        ("docs/self-hosting.md", "\n## Upgrades\n", 4),
        (
            "docs/self-hosting.md",
            "\n**Some upgrades cannot work that way.**",
            4,
        ),
    ];
    for (path, part, steps) in blocks {
        let page = page(path);
        let (_, part) = page.split_once(part).unwrap();
        let block = part.split("```").nth(1).unwrap();
        let block = block.strip_prefix("bash\n").unwrap();
        // Runs all of it, and the step with this number fails.
        let run = |fails: usize| {
            let folder = Folder::new();
            let program = format!(
                "log=\"${{0%/*}}/../log\"\necho \"${{0##*/}} $*\" >> \"$log\"\n\
                 steps=0; while read -r _; do steps=$((steps + 1)); done < \"$log\"\n\
                 [ $steps -ne {fails} ]"
            );
            for name in ["cargo", "docker", "git"] {
                folder.program(name, &program);
            }
            let mut shell = Command::new("/bin/sh");
            shell.args(["-c", block]).current_dir(folder.path());
            shell.env("PATH", folder.path().join("bin"));
            shell.output().unwrap();
            let ran = folder.read("log");
            ran.lines().map(str::to_owned).collect::<Vec<_>>()
        };
        let all = run(0);
        assert_eq!(all.len(), steps, "{path}: {all:?}");
        for fails in 1..steps {
            assert_eq!(run(fails), all[..fails], "{path}");
        }
    }
}

#[test]
fn whoever_goes_back_builds_the_release_they_go_back_to() {
    // The images have the same names in every release. Without `--build` the bad one would start again.
    let releasing = page("RELEASING.md");
    let (_, operators) = releasing.split_once("\n**For operators.**").unwrap();
    let steps = operators.split("```").nth(1).unwrap();
    let steps: Vec<_> = steps.lines().skip(1).collect();
    let expected = [
        "docker compose stop web api &&",
        // By the release somebody goes back from, because an older one does not give the API its rights. And
        // by its name, because the newest backup can be from after the upgrade.
        "  { cargo ops restore backups/openrunic-<before the upgrade>.manifest.json --yes || [ $? -eq 3 ]; } &&",
        "  git checkout api-v<previous> &&",
        "  docker compose up --detach --build --wait",
    ];
    assert_eq!(steps, expected);
}

#[test]
fn what_the_guides_say_to_run_goes_by_how_the_restore_ended() {
    // Each step waits for the one before it. What a restore that fails says to run is only in the release that
    // somebody goes back from. And no release is started on what another one has left.
    let stop = "docker compose stop web api";
    let back = [
        "git checkout api-v0.5.0",
        "docker compose up --detach --build --wait",
    ];
    let guides = [
        (
            "RELEASING.md",
            "\n**For operators.**",
            &[stop][..],
            &back[..],
            &back[..],
        ),
        (
            "docs/self-hosting.md",
            "\n### Restore\n",
            &[],
            &["docker compose restart api"],
            &[],
        ),
        (
            "docs/ops-runbook.md",
            "\n`cargo ops restore --yes` restores",
            &[],
            &["docker compose restart api"],
            &[],
        ),
    ];
    for (path, part, first, then, earlier) in guides {
        let page = page(path);
        let (_, part) = page.split_once(part).unwrap();
        let mut blocks = part.split("```bash\n").skip(1);
        let steps = blocks
            .find_map(|block| {
                let (block, _) = block.split_once("```").unwrap();
                let (_, restore) = block.split_once("cargo ops restore")?;
                // In the drill something else comes before it.
                Some(if first.is_empty() {
                    format!("cargo ops restore{restore}")
                } else {
                    block.replace("<before the upgrade>", "20260101T000000Z")
                })
            })
            .unwrap()
            .replace("<previous>", "0.5.0");
        for (code, after) in [(0, then), (3, earlier), (4, &[]), (1, &[])] {
            let folder = Folder::new();
            let log = "echo \"${0##*/} $*\" >> \"${0%/*}/../log\"";
            folder.program("docker", log);
            folder.program("git", log);
            folder.program("cargo", &format!("{log}\nexit {code}"));
            let mut shell = Command::new("/bin/sh");
            shell.args(["-c", &steps]).current_dir(folder.path());
            shell.env("PATH", folder.path().join("bin"));
            shell.output().unwrap();
            let ran = folder.read("log");
            let ran: Vec<_> = ran
                .lines()
                .filter(|line| !line.starts_with("cargo ops restore "))
                .collect();
            assert_eq!(ran, [first, after].concat(), "{path} after {code}");
        }
    }
}

#[test]
fn a_release_is_not_put_in_after_a_later_one_unless_somebody_insists() {
    let database = Database::new(PRACTICE);
    let installation = installation(&database, &RELEASE[..1]);
    let last = format!("{MIGRATIONS}/20260102000000_add");
    fs::remove_dir_all(installation.folder.path().join(last)).unwrap();
    backed_up(&installation, 0, &WHOLE);

    let said = installation.run(&["upgrade", "--apply"]).refused();
    let line = "\n  WARN  later release          one has applied 20260102000000_add\n";
    assert!(said.contains(line), "{said}");
    let expected = "
  path: no window needed
  This release has nothing to apply; only the images change.

  later release did not pass.
    Check that release out. This one can only go on when that one has removed and narrowed nothing, which its notes say.

  Nothing has been applied. Re-run with --apply --force to override.
";
    assert!(said.ends_with(expected), "{said}");
    assert_eq!(installation.started(), [""; 0]);

    let said = installation
        .run(&["upgrade", "--apply", "--force"])
        .succeeded();
    assert!(said.ends_with("\nUpgrade complete in 0.0s.\n"), "{said}");
}

#[test]
fn what_takes_something_away_is_never_applied_without_a_way_back() {
    // `--force` is always needed for such a release, so it cannot also mean that nobody wants a backup.
    let database = Database::new(PRACTICE);
    let drops = [RELEASE[0], RELEASE[1], ("20260105000000_drop", DROPS)];
    let installation = installation(&database, &drops);
    // Everything that did not pass, in the order in which it was looked at.
    let expected = format!(
        "
  migration safety did not pass.
    Follow \"When the plan is destructive\" under Upgrades in docs/ops-runbook.md.{RISK}
  Nothing has been applied, and --force does not change that. This upgrade takes
  something away, and only a good backup of today could bring that back.
"
    );
    for arguments in [
        &["upgrade", "--apply"][..],
        &["upgrade", "--apply", "--force"],
    ] {
        let said = installation.run(arguments).refused();
        assert!(said.ends_with(&expected), "{said}");
    }
    assert_eq!(installation.started(), [""; 0]);

    // With one, whoever knows of the rest can go on.
    backed_up(&installation, 0, &WHOLE);
    let said = installation.run(&["upgrade", "--apply"]).refused();
    assert!(
        said.ends_with("\n  Nothing has been applied. Re-run with --apply --force to override.\n")
    );
    let goes_on = ["upgrade", "--apply", "--force"];
    let said = installation.run(&goes_on).succeeded();
    assert!(said.ends_with("\nUpgrade complete in 0.0s.\n"), "{said}");

    // The guides have everything stopped for it. Whoever starts the old version on what is left of the tables gives
    // people something that fails while they work.
    let fails = |after: &str| {
        let applies = meanwhile(&database, after);
        format!("{applies}; echo cannot migrate; exit 1")
    };
    let failed = "
Migrations failed. No container has been replaced. Those that were applied before the
one that failed stay in the database.
";
    // Without a network its image cannot be built, and then nothing is different from before.
    let installation = installation.docker("* up * migrate", "echo cannot migrate; exit 1");
    let said = installation.run(&goes_on).refused();
    let expected = format!(
        "{failed}Nothing has been taken away yet, so the version before can go on. Check that one out and
run `docker compose up --detach --build`.
"
    );
    assert!(said.ends_with(&expected), "{said}");

    let harmful = format!(
        "{failed}This upgrade takes something away that the version before may still read. So do not start
that one again before you have gone back as RELEASING.md says, under \"Rolling back a release\".
"
    );
    let drops = r#"INSERT INTO "_prisma_migrations" VALUES ('20260105000000_drop', now())"#;
    let installation = installation.docker("* up * migrate", &fails(drops));
    let said = installation.run(&goes_on).refused();
    assert!(said.ends_with(&harmful), "{said}");

    // Nobody knows when the database is gone as well.
    database.ask(r#"DELETE FROM "_prisma_migrations" WHERE migration_name LIKE '%drop'"#);
    let hides = r#"ALTER TABLE "_prisma_migrations" RENAME COLUMN finished_at TO other"#;
    let installation = installation.docker("* up * migrate", &fails(hides));
    let said = installation.run(&goes_on).refused();
    assert!(said.ends_with(&harmful), "{said}");
}

/// It was whole when somebody verified it. Then a disk ran full, or a copy of it broke off. The note that it is good is
/// still there and says nothing about that.
#[test]
fn a_backup_that_has_changed_since_it_was_verified_is_no_way_back() {
    let database = Database::new(PRACTICE);
    let drops = [RELEASE[0], RELEASE[1], ("20260105000000_drop", DROPS)];
    let installation = installation(&database, &drops);
    let newest = backed_up(&installation, 3, &WHOLE);
    let name = newest.strip_prefix("~/backups/").unwrap();
    let name = name.strip_suffix(".manifest.json").unwrap();
    let said_of_it = |said: &str| {
        let line = said.lines().find(|line| line.contains(" data at risk "));
        let (_, said) = line.unwrap().split_once(", taken 3 h ago ").unwrap();
        said.to_owned()
    };
    let ways = [&["upgrade"][..], &["upgrade", "--apply", "--force"]];
    let other = "but its archive has changed since it was written".to_owned();
    let unreadable = format!("but it cannot be read: {newest} is not a backup manifest: EOF");
    for (ending, contents, problem) in [
        (".dump", "", &other),
        (".dump", "everything there was in another one", &other),
        (".manifest.json", "", &unreadable),
        (".manifest.json", "{\"formatVersion\": 1, ", &unreadable),
    ] {
        let path = format!("backups/{name}{ending}");
        installation.folder.write(&path, contents);

        // Whoever only looks is told, and nothing else is different for them.
        let said = installation.run(ways[0]).succeeded();
        assert!(said_of_it(&said).starts_with(problem), "{said}");
        assert!(said.contains(RISK), "{said}");
        let said = installation.run(ways[1]).refused();
        assert!(said_of_it(&said).starts_with(problem), "{said}");
        let expected = "only a good backup of today could bring that back.\n";
        assert!(said.ends_with(expected), "{said}");
        assert_eq!(installation.started(), [""; 0]);

        installation.has_backup(name, &[ending]);
        let said = installation.run(ways[0]).succeeded();
        assert_eq!(said_of_it(&said), "and verified");
    }
    installation.run(ways[1]).succeeded();
}

#[test]
fn a_release_that_waits_for_a_setting_does_not_replace_the_one_that_runs() {
    // Its containers would end at once, and by then the others are gone.
    let database = Database::new(r#"CREATE TABLE "Patient" (id INT)"#);
    let installation = installation(&database, &RELEASE);
    let environment = installation.folder.read(".env");
    let example = format!(
        "{environment}API_SECRET=generate-me\nOPENRUNIC_DB_APP_USER=openrunic_app\nWEB_PORT=3000\n"
    );
    installation.folder.write(".env.example", example);
    let advice = "
    Run `cargo ops setup`. It makes those that it can, says what to do about a password that the \
                  database knows, and leaves the others in .env as they are.
";
    // Whether it is not there at all or has only the word that stands for one.
    let environments = [
        (String::new(), "API_SECRET, OPENRUNIC_DB_APP_USER"),
        (
            "OPENRUNIC_DB_APP_USER=mine\nAPI_SECRET=generate-me\nPOSTGRES_PASSWORD=generate-me\n"
                .to_owned(),
            "API_SECRET",
        ),
    ];
    for (more, names) in environments {
        let before = format!("{environment}{more}");
        installation.folder.write(".env", &before);

        let said = installation.run(&["upgrade", "--apply"]).refused();

        let line = format!("\n  WARN  settings               without a value: {names}\n");
        assert!(said.contains(&line), "{said}");
        let expected = format!(
            "
  settings did not pass.{advice}
  Nothing has been applied. Re-run with --apply --force to override.
"
        );
        assert!(said.ends_with(&expected), "{said}");
        // Somebody who only looks does not want the file to be different afterwards.
        assert_eq!(installation.folder.read(".env"), before);
    }
    assert_eq!(installation.started(), [""; 0]);

    // Setup does not make up what the database knows, so it is no help with that.
    let example = installation.folder.read(".env.example");
    let example = format!("{example}POSTGRES_PASSWORD=generate-me\n");
    installation.folder.write(".env.example", example);
    installation.folder.write(".env", environment);
    let said = installation.run(&["upgrade", "--apply"]).refused();
    assert!(
        said.contains(" without a value: API_SECRET, OPENRUNIC_DB_APP_USER, POSTGRES_PASSWORD\n"),
        "{said}"
    );
    assert!(said.contains(advice), "{said}");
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

Migrations failed. No container has been replaced. Those that were applied before the
one that failed stay in the database.
They only add, so the version before can go on. Check that one out again, and start it with
`docker compose up --detach` the next time. `docker compose start` would repeat this step.
";
    assert!(said.ends_with(expected), "{said}");
    // The containers are not replaced by some that expect tables which are not there.
    assert_eq!(installation.started().len(), 1);
    // The stack has a name of its own for the image, and would try the same again with its next start.
    let tag = "echo \"tried as $OPENRUNIC_IMAGE_TAG\"; exit 1";
    let environment = installation.folder.read(".env");
    installation
        .folder
        .write(".env", format!("{environment}OPENRUNIC_IMAGE_TAG=local\n"));
    let installation = installation.docker(migrate, tag);
    let said = installation.run(&["upgrade", "--apply"]).refused();
    assert!(said.contains("\ntried as upgrade\n"), "{said}");

    let installation = installation.docker(migrate, "echo migrated").docker(
        "* up * api web",
        "echo \"unhealthy$OPENRUNIC_IMAGE_TAG\"; exit 1",
    );
    let said = installation.run(&["upgrade", "--apply"]).refused();
    let expected = "
Applying
migrated
unhealthy

The new containers did not become healthy, and they have taken the place of the
previous ones. `docker compose logs api web` says why. How to go back to the
release before is in RELEASING.md, under \"Rolling back a release\".
";
    assert!(said.ends_with(expected), "{said}");
    assert!(page("RELEASING.md").contains("\n## Rolling back a release\n"));
}

#[test]
fn a_release_without_its_migrations_is_not_put_in() {
    let database = Database::new(PRACTICE);
    let installation = Installation::with(&database);
    fs::remove_dir_all(installation.folder.path().join(MIGRATIONS)).unwrap();
    let error = installation.run(&["upgrade", "--apply"]).stopped();
    let expected = "~/crates/database/migrations: No such file or directory (os error 2)\n";
    assert_eq!(error, expected);
}
