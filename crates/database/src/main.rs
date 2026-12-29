//! Gets the database of an installation ready, or adds the demo practice to one.
//!
//! `openrunic-database migrate` runs once whenever an installation starts, and nothing else may use
//! the database before it has succeeded. `openrunic-database grant` is for a database that was made
//! from a backup: it gives the role of the application its rights, and applies nothing.
//! `openrunic-database seed` is for somebody who wants the demo practice in a database of their own.
//! The README has the variables that they read.

use std::{env, process::ExitCode, time::Duration};

use openrunic_database::{Database, Error};
use openrunic_schema::Instant;
use tokio::time::sleep;

/// How often to try to reach the database when `OPENRUNIC_DB_WAIT_ATTEMPTS` does not say.
const ATTEMPTS: u64 = 60;

/// How long to wait before trying again.
const PAUSE: Duration = Duration::from_secs(1);

/// The role the application connects as when `OPENRUNIC_DB_APP_USER` does not say.
const APPLICATION: &str = "openrunic_app";

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    match arguments.as_slice() {
        [command] if command == "migrate" => logged(migrate().await),
        [command] if command == "grant" => logged(grant().await),
        [command] if command == "seed" => match seed().await {
            Ok(()) => ExitCode::SUCCESS,
            Err(problem) => {
                eprintln!("Error: {problem}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("usage: openrunic-database migrate | grant | seed");
            ExitCode::FAILURE
        }
    }
}

/// How a step of the stack ended. When it failed, the last line of its log says why.
fn logged(ended: Result<(), String>) -> ExitCode {
    let Err(problem) = ended else {
        return ExitCode::SUCCESS;
    };
    log(&format!("ERROR: {problem}"));
    ExitCode::FAILURE
}

/// Waits for the database, brings it up to date, and adds the demo practice if there is none at all.
async fn migrate() -> Result<(), String> {
    let (database, role) = reached().await?;

    log("applying migrations");
    let migrated = database.migrate(&role).await.map_err(text)?;
    for name in &migrated.added {
        log(&format!("applied {name}"));
    }
    log("migrations applied");

    let is_done = seed_if_empty(&database).await;
    // Last, because the demo practice takes many lines and this must not be above them.
    if !migrated.has_role {
        warn_about(&migrated.role);
    }
    is_done
}

/// Waits for the database, and gives the role of the application its rights in it.
///
/// Without that role a migration still brings the tables up to date, so it only warns. This does nothing
/// then, so it fails.
async fn grant() -> Result<(), String> {
    let (database, role) = reached().await?;
    let granted = database.grant(&role).await.map_err(text)?;
    let role = granted.role;
    if !granted.has_role {
        warn_about(&role);
        return Err(format!(
            "nobody was given any rights, because the role {role} does not exist"
        ));
    }
    // One that had some already keeps them as they are.
    log(&format!(
        "the role {role} has its rights here, and nothing else was changed"
    ));
    Ok(())
}

/// The database, as soon as it can be reached, and the role that the application connects as.
async fn reached() -> Result<(Database, String), String> {
    let database = database()?;
    log("waiting for the database");
    wait(&database).await?;
    log("database is reachable");
    let role = setting("OPENRUNIC_DB_APP_USER").unwrap_or_else(|| APPLICATION.to_owned());
    Ok((database, role))
}

/// Tries to connect until the database lets this in.
///
/// Compose starts this once the server answers. Only a connection shows that the password and the
/// name of the database are right as well, and a managed server has no Compose in front of it.
async fn wait(database: &Database) -> Result<(), String> {
    let attempts = setting("OPENRUNIC_DB_WAIT_ATTEMPTS").and_then(|number| number.parse().ok());
    let mut left = attempts.filter(|&number| number > 0).unwrap_or(ATTEMPTS);
    loop {
        left -= 1;
        match database.ping().await {
            Ok(()) => return Ok(()),
            Err(_) if left > 0 => sleep(PAUSE).await,
            Err(error) => {
                eprintln!("database never became reachable: {error}");
                return Err(
                    "the database never became reachable. Check that the postgres \
                     service is running and that the credentials in .env are correct."
                        .to_owned(),
                );
            }
        }
    }
}

/// Adds the demo practice to a database without any, unless `OPENRUNIC_SEED` is `never`.
///
/// When it cannot be told whether there is one, nothing is added: a real practice would have invented
/// patients next to it, and nothing here can be deleted.
async fn seed_if_empty(database: &Database) -> Result<(), String> {
    if setting("OPENRUNIC_SEED").as_deref() == Some("never") {
        log("seeding disabled (OPENRUNIC_SEED=never)");
        return Ok(());
    }
    match database.practices().await {
        Ok(0) => {}
        Ok(count) => {
            log(&format!(
                "database already holds {count} organisation(s); not seeding"
            ));
            return Ok(());
        }
        Err(error) => {
            eprintln!("could not count organisations: {error}");
            return Err(
                "could not read the organisation count, so it is not safe to decide \
                 whether to seed. The database was reachable a moment ago; check the compose logs \
                 for the reason above."
                    .to_owned(),
            );
        }
    }
    log("seeding the demo practice");
    // What a refusal says is how to insist, and a real practice wants the opposite.
    let without = "to start without the demo practice, set OPENRUNIC_SEED=never";
    seed().await.inspect_err(|_| log(without))?;
    log("seed complete");
    Ok(())
}

/// Adds the demo practice and says what is in it.
async fn seed() -> Result<(), String> {
    if setting("OPENRUNIC_SEED_FORCE").as_deref() != Some("1") {
        may_seed().await?;
    }
    // Every site of the practice keeps UTC, so that is the day it is there.
    let today = Instant::now().day();
    let added = database()?.demonstrate(today).await.map_err(text)?;
    let rows: usize = added.iter().map(|(_, rows)| rows).sum();
    println!("Seeded {rows} rows across {} tables", added.len());
    for (table, rows) in added {
        println!("  {table:<28} {rows}");
    }
    Ok(())
}

/// Refuses wherever there could be a real practice, so that this never does more than `migrate`
/// would have done.
///
/// Somebody may have said that this is one: with `OPENRUNIC_SEED`, with the `OPENRUNIC_ENV` that the
/// API reads, or with `NODE_ENV` on a server that has it for everything it runs. When nobody has, the
/// database still shows whether there is a practice in it.
async fn may_seed() -> Result<(), String> {
    let refuse = |reason: &str| {
        Err(format!(
            "Refusing to seed {reason}. Set OPENRUNIC_SEED_FORCE=1 if this is a demo environment."
        ))
    };
    if setting("NODE_ENV").as_deref() == Some("production") {
        return refuse("with NODE_ENV=production");
    }
    // The API is in production when this is not set. That says nothing here: whoever starts openrunic
    // to have a look at it sets nothing either.
    if let Some(mode) = setting("OPENRUNIC_ENV").filter(|mode| mode != "development") {
        return refuse(&format!("with OPENRUNIC_ENV={mode}"));
    }
    match setting("OPENRUNIC_SEED").as_deref() {
        None | Some("if-empty") => {}
        Some("never") => return refuse("with OPENRUNIC_SEED=never"),
        // Somebody who meant `never` must not be told how to get the demo practice all the same.
        Some(_) => return Err("OPENRUNIC_SEED has to be if-empty or never.".to_owned()),
    }
    match database()?.practices().await {
        Ok(0) => Ok(()),
        Ok(count) => refuse(&format!(
            "a database that already holds {count} organisation(s)"
        )),
        Err(error) => Err(format!(
            "could not read the organisation count, so it is not safe to seed: {error}"
        )),
    }
}

/// Says that the role of the application has yet to be made, and how.
fn warn_about(role: &str) {
    let name = role.replace('"', "\"\"");
    for line in [
        format!("the role {role} does not exist, so the API cannot use this database yet."),
        "Somebody who administers the server has to make it, in psql:".to_owned(),
        format!(
            "  CREATE ROLE \"{name}\" LOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE INHERIT;"
        ),
        format!("  \\password \"{name}\""),
        "Then run this again, which gives it the rights it needs.".to_owned(),
        "If the API connects as another role, set OPENRUNIC_DB_APP_USER to its name instead."
            .to_owned(),
        "docs/self-hosting.md says more about both.".to_owned(),
    ] {
        log(&format!("WARNING: {line}"));
    }
}

/// The database as the owner of its tables. `DIRECT_URL` is for one that the application reaches
/// through something else, such as a pooler.
fn database() -> Result<Database, String> {
    let Some(address) = setting("DATABASE_URL") else {
        return Err(
            "DATABASE_URL is not set. Copy .env.example to .env and fill it in, or run \
             'cargo ops setup'."
                .to_owned(),
        );
    };
    Database::at(&setting("DIRECT_URL").unwrap_or(address)).map_err(text)
}

/// A variable that has been set to something.
fn setting(name: &str) -> Option<String> {
    let value = env::var_os(name).filter(|value| !value.is_empty())?;
    Some(value.to_string_lossy().into_owned())
}

/// What an error says.
fn text(error: Error) -> String {
    error.to_string()
}

/// Says something with the time in front, for whoever reads the log of the container later.
fn log(message: &str) {
    let now = Instant::now();
    println!("{:.0}  migrate  {message}", *now);
}
