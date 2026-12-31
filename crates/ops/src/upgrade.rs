//! Looking before an upgrade, and upgrading.
//!
//! A release only adds to the tables what the version that is running can ignore. So the migrations
//! are applied while it still works, and the containers are replaced afterwards, which takes about as
//! long as a restart. A
//! migration that takes something away breaks that version at once, and here is where that is
//! found out before it happens instead of trusted not to.

use std::time::Instant;

use crate::{
    Arguments, Check, Error, Output,
    backup::way_back,
    environment::waiting,
    installation::{Installation, MIGRATIONS},
    migrations::{self, Report},
    seconds,
};

/// How a release and a database differ, and what it takes to bring them together.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Plan {
    /// The migrations that the database does not have yet, in the order they will be applied.
    pub pending: Vec<String>,
    /// Those among them that would break the version that is running.
    pub destructive: Vec<String>,
    /// Those that only the database has. A later release has applied them, and this one does not know what
    /// they have changed.
    pub unknown: Vec<String>,
}

impl Plan {
    /// Compares what a release brings with what a database already has. What has been applied is
    /// done, however destructive it was.
    #[must_use]
    pub fn new(release: &Report, applied: &[String]) -> Self {
        let pending = || {
            release
                .0
                .iter()
                .filter(|migration| !applied.contains(&migration.name))
        };
        let destructive = pending().filter(|migration| !migration.findings.is_empty());
        let is_known = |name: &str| release.0.iter().any(|migration| migration.name == name);
        Self {
            pending: pending().map(|migration| migration.name.clone()).collect(),
            destructive: destructive
                .map(|migration| migration.name.clone())
                .collect(),
            unknown: applied
                .iter()
                .filter(|name| !is_known(name))
                .cloned()
                .collect(),
        }
    }

    /// Whether nobody can work while it is applied.
    #[must_use]
    pub fn needs_a_window(&self) -> bool {
        !self.destructive.is_empty()
    }

    /// Why it has to be done that way.
    #[must_use]
    pub fn reason(&self) -> String {
        match (self.pending.len(), self.destructive.len()) {
            (0, _) if self.unknown.is_empty() => {
                "The database schema is already current; only the images change.".to_owned()
            }
            (0, _) => "This release has nothing to apply; only the images change.".to_owned(),
            (pending, 0) => format!(
                "All {pending} pending migration(s) are additive. The running version goes on serving \
                 while they are applied, and the containers are replaced after that."
            ),
            (_, destructive) => format!(
                "{destructive} pending migration(s) contain destructive statements, so the running \
                 version cannot survive them. This upgrade needs a maintenance window and a fresh \
                 backup first."
            ),
        }
    }
}

/// What the look before an upgrade has found.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Found {
    /// Everything is as it should be.
    AllWell,
    /// Something is not. Somebody who knows of it can go on.
    Something,
    /// The upgrade takes something away, and there is no backup to bring it back from.
    NoWayBack,
}

/// What an upgrade does once it has looked.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Decision {
    /// It says what it found, and changes nothing.
    DryRun,
    /// It was told to go ahead, and refuses.
    Blocked {
        /// Whether somebody who insists can go on.
        can_be_forced: bool,
    },
    /// It goes ahead.
    Apply {
        /// Whether that is although something was found.
        overridden: bool,
    },
}

/// Decides what to do, from what was found and what the operator asked for.
///
/// Without `--apply` nothing is changed and nothing is refused, whatever was found and whether or
/// not there is a `--force`. That is what somebody types who is not sure, so it has to be the one that
/// cannot do anything, and that does not answer with how to override it.
///
/// An upgrade that takes something away always needs a `--force`. So that word says no more than that
/// somebody knows of this, and cannot stand for a backup as well.
#[must_use]
pub fn decide(found: Found, apply: bool, force: bool) -> Decision {
    match (apply, found, force) {
        (false, _, _) => Decision::DryRun,
        (true, Found::AllWell, _) => Decision::Apply { overridden: false },
        (true, Found::Something, true) => Decision::Apply { overridden: true },
        (true, Found::Something, false) => Decision::Blocked {
            can_be_forced: true,
        },
        (true, Found::NoWayBack, _) => Decision::Blocked {
            can_be_forced: false,
        },
    }
}

/// The name of the check that there is a way back.
const AT_RISK: &str = "data at risk";

/// Everything that is looked at before the first migration is applied. A run that stops in the
/// middle leaves tables that fit neither release, so it is better not to start.
fn preflight(installation: &Installation) -> Result<(Plan, [Check; 6]), Error> {
    let release = migrations::read(&installation.root.join(MIGRATIONS))?;
    let settings = &installation.settings;
    // A database that does not answer ends it here. Nothing below could be said without one.
    let mut session = installation.session(&settings.database)?;
    let applied = session.applied_migrations()?;
    let counts = session.row_counts()?;
    let (is_safe, backup) = way_back(&settings.backups)?;
    let waiting = waiting(&installation.root)?;

    let plan = Plan::new(&migrations::lint(&release), &applied);
    let rows: u64 = counts.values().sum();
    let list = |names: &[String]| names.join(", ");
    let checks = [
        Check {
            name: "database reachable",
            is_ok: true,
            detail: format!("{} migration(s) already applied", applied.len()),
            fix: None,
        },
        Check {
            name: "pending migrations",
            is_ok: true,
            detail: match plan.pending.as_slice() {
                [] => "none".to_owned(),
                pending => format!("{}: {}", pending.len(), list(pending)),
            },
            fix: None,
        },
        Check {
            name: "migration safety",
            is_ok: !plan.needs_a_window(),
            detail: match plan.destructive.as_slice() {
                [] => "every pending migration is additive".to_owned(),
                destructive => format!("destructive: {}", list(destructive)),
            },
            fix: Some(
                "Follow \"When the plan is destructive\" under Upgrades in docs/ops-runbook.md.",
            ),
        },
        // The way back from a release is in RELEASING.md. It is not an upgrade to the one before.
        Check {
            name: "later release",
            is_ok: plan.unknown.is_empty(),
            detail: match plan.unknown.as_slice() {
                [] => "none has changed this database".to_owned(),
                unknown => format!("one has applied {}", list(unknown)),
            },
            fix: Some(
                "Check that release out. This one can only go on when that one has removed and \
                 narrowed nothing, which its notes say.",
            ),
        },
        // It does not take the backup itself. One that was taken by what is about to change the
        // database is one that nobody has verified. An empty database has nothing to go back to, and
        // asking for a backup of it would only teach people that this check means nothing.
        Check {
            name: AT_RISK,
            is_ok: rows == 0 || is_safe,
            detail: format!("{rows} rows across {} tables; {backup}", counts.len()),
            fix: Some(
                "Run `cargo ops backup`, then `cargo ops verify-backup`. A backup nobody \
                 has restored is a hypothesis.",
            ),
        },
        // The new containers would end at once without these, and by then the old ones are gone.
        Check {
            name: "settings",
            is_ok: waiting.is_empty(),
            detail: match waiting.as_slice() {
                [] => "this release has all it needs".to_owned(),
                waiting => format!("without a value: {}", list(waiting)),
            },
            fix: Some(
                "Run `cargo ops setup`. It makes those that it can, says what to do about a password \
                 that the database knows, and leaves the others in .env as they are.",
            ),
        },
    ];
    Ok((plan, checks))
}

/// Whether an upgrade that did not work has taken something away. It can end before its first migration, for example when
/// its image cannot be built. When the database does not answer, nobody knows, and it may have.
fn has_taken_away(installation: &Installation, plan: &Plan) -> bool {
    let session = installation.session(&installation.settings.database);
    let applied = session.and_then(|mut session| session.applied_migrations());
    applied.map_or(true, |applied| {
        plan.destructive.iter().any(|name| applied.contains(name))
    })
}

/// Says what an upgrade would do, and does it when told to.
pub(crate) fn upgrade(arguments: &Arguments, output: &mut Output) -> Result<bool, Error> {
    let installation = Installation::open()?;
    output.line("Upgrade pre-flight\n");
    let (plan, checks) = preflight(&installation)?;
    for check in &checks {
        output.line(check.line("WARN", 22));
    }
    let path = if plan.needs_a_window() {
        "maintenance-window"
    } else {
        "no window needed"
    };
    output.line(format_args!("\n  path: {path}\n  {}", plan.reason()));
    if plan.needs_a_window() {
        output.line(
            "\n  Destructive migrations cannot be applied under live traffic. The\
             \n  procedure is in docs/ops-runbook.md, \"When the plan is destructive\".\
             \n  In short: stop the web and api containers, take and verify a backup,\
             \n  apply, start them again.",
        );
    }

    let failed: Vec<_> = checks.iter().filter(|check| !check.is_ok).collect();
    if !failed.is_empty() {
        output.line("");
    }
    for check in &failed {
        output.line(format_args!("  {} did not pass.", check.name));
        if let Some(fix) = check.fix {
            output.line(format_args!("    {fix}"));
        }
    }
    let (apply, force) = (arguments.has("--apply"), arguments.has("--force"));
    let is_at_risk = failed.iter().any(|check| check.name == AT_RISK);
    let found = if failed.is_empty() {
        Found::AllWell
    } else if plan.needs_a_window() && is_at_risk {
        Found::NoWayBack
    } else {
        Found::Something
    };
    match decide(found, apply, force) {
        Decision::DryRun => {
            output.line("\n  Dry run. Nothing has been applied.");
            output.line(if failed.is_empty() {
                "  Re-run with --apply to perform the upgrade."
            } else {
                "  Clear the failures above, then re-run with --apply."
            });
            return Ok(true);
        }
        Decision::Blocked {
            can_be_forced: true,
        } => {
            output.line("\n  Nothing has been applied. Re-run with --apply --force to override.");
            return Ok(false);
        }
        Decision::Blocked {
            can_be_forced: false,
        } => {
            output.line(
                "\n  Nothing has been applied, and --force does not change that. This upgrade takes\
                 \n  something away, and only a good backup of today could bring that back.",
            );
            return Ok(false);
        }
        Decision::Apply { overridden: true } => {
            output.line("\n  --force given: continuing anyway.");
        }
        Decision::Apply { overridden: false } => {}
    }

    output.line("\nApplying");
    let started = Instant::now();
    // The tables first and the containers after them. In this order the version that is running
    // never misses anything: it only does not know what is new.
    if !installation.migrate(output)? {
        output.line(
            "\nMigrations failed. No container has been replaced. Those that were applied before the\n\
             one that failed stay in the database.",
        );
        output.line(if !plan.needs_a_window() {
            "They only add, so the version before can go on. Check that one out again, and start it with\n\
             `docker compose up --detach` the next time. `docker compose start` would repeat this step."
        } else if has_taken_away(&installation, &plan) {
            "This upgrade takes something away that the version before may still read. So do not start\n\
             that one again before you have gone back as RELEASING.md says, under \"Rolling back a release\"."
        } else {
            "Nothing has been taken away yet, so the version before can go on. Check that one out and\n\
             run `docker compose up --detach --build`."
        });
        return Ok(false);
    }
    if !installation.up(&["--detach", "--build", "--wait", "api", "web"], output)? {
        output.line(
            "\nThe new containers did not become healthy, and they have taken the place of the\n\
             previous ones. `docker compose logs api web` says why. How to go back to the\n\
             release before is in RELEASING.md, under \"Rolling back a release\".",
        );
        return Ok(false);
    }
    output.line(format_args!(
        "\nUpgrade complete in {}.",
        seconds(started.elapsed())
    ));
    Ok(true)
}
