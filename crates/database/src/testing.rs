//! A real database for tests, with every migration in it.
//!
//! `DATABASE_URL` names the administrator of a Postgres that is kept for tests. The README has the
//! commands that start one.
//!
//! There the first test makes a database, which later runs use again until a migration is added or
//! it has grown to a gigabyte. Tests run at the same time in it, and none can see another's rows,
//! because each has a practice of its own. That is the isolation the application relies on, so a
//! hole in it shows here.
//!
//! Without the address a test fails and says so. One that was skipped would look like one that
//! passed.

use std::env;

use deadpool_postgres::Object;
use openrunic_schema::Day;
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::sync::OnceCell;
use tokio_postgres::{SimpleQueryMessage, SimpleQueryRow};
use uuid::Uuid;

use crate::{Database, Error, day, demo, hex, migrate::MIGRATIONS, tables::practice::Organisation};

/// The role the application connects as.
pub const APPLICATION: &str = "openrunic_app";

/// The role that owns the tables.
pub const OWNER: &str = "openrunic_test_owner";

/// What the name of every database made here starts with.
const PREFIX: &str = "openrunic_test_";

/// Every test leaves its practice behind. From this many bytes on the database is made anew.
const FULL: i64 = 1 << 30;

/// The number of the lock that makes one test process wait for another to finish preparing.
const LOCK: i64 = 0x006f_7065_6e72;

/// The database as the application has it.
///
/// # Errors
///
/// When there is no Postgres for tests, or it cannot be prepared.
pub async fn database() -> Result<Database, Error> {
    Database::at(&address(APPLICATION).await?)
}

/// A new practice with nothing in it but itself.
///
/// # Errors
///
/// When the database refuses it.
pub async fn practice(database: &Database) -> Result<Uuid, Error> {
    let id = Uuid::now_v7();
    let practice = database.practice(id).await?;
    let row = json!({ "slug": id, "name": "Testville Clinic" });
    practice.insert::<Organisation>(&row).await?;
    practice.commit().await?;
    Ok(id)
}

/// A copy of the demo practice, for one test to do with what it likes. The people in it have the
/// same names and numbers in every copy, and identifiers of their own.
///
/// # Errors
///
/// When the database refuses it.
pub async fn demo(database: &Database) -> Result<Uuid, Error> {
    let (id, rows) = copied(demo::ROWS);
    demo::add(database, id, &rows).await?;
    Ok(id)
}

/// The same in the middle of the clinic day that is given, as [`Database::demonstrate`] has it. On 12
/// August 2026 it is the day the tests of the screens know.
///
/// # Errors
///
/// When the database refuses it.
pub async fn demonstration(database: &Database, today: Day) -> Result<Uuid, Error> {
    let (id, rows) = copied(&day::rows());
    day::add(database, id, &rows, today).await?;
    Ok(id)
}

/// Rows of the demo practice for another one, and which one that is.
fn copied(rows: &str) -> (Uuid, String) {
    // The identifiers in it all end alike, so another ending makes others of them.
    let (all, own) = (demo::PRACTICE.to_string(), Uuid::new_v4().to_string());
    let rows = rows.replace(&all[19..], &own[19..]);
    let rows = rows.replace("runic-demo-practice", &own);
    let id = Uuid::try_parse(&format!("{}{}", &all[..19], &own[19..])).unwrap_or_default();
    (id, rows)
}

/// The address of the database, for [`APPLICATION`] or for [`OWNER`].
///
/// # Errors
///
/// When there is no Postgres for tests, or it cannot be prepared.
pub async fn address(role: &str) -> Result<String, Error> {
    static NAME: OnceCell<String> = OnceCell::const_new();
    let name = NAME.get_or_try_init(prepare).await?;
    Ok(format!("{}&options=-c%20role%3D{role}", server(name)?))
}

/// The address of a new database without any tables, for its [`OWNER`]. [`discard`] it afterwards.
///
/// # Errors
///
/// When there is no Postgres for tests, or it refuses to make one.
pub async fn empty() -> Result<String, Error> {
    let name = format!("{PREFIX}{}", Uuid::now_v7().simple());
    // The owner is made along with the database that all tests share.
    address(OWNER).await?;
    let create = format!("CREATE DATABASE {name} OWNER {OWNER}");
    administrator().await?.batch_execute(&create).await?;
    Ok(format!("{}&options=-c%20role%3D{OWNER}", server(&name)?))
}

/// Runs a script in one of these databases as whoever administers the server does, who sees every practice in it. What
/// it answers with, row by row.
///
/// # Errors
///
/// When the database refuses it.
pub async fn administer(address: &str, script: &str) -> Result<Vec<Vec<String>>, Error> {
    let database = Database::at(&server(name_in(address))?)?;
    let answered = database.pool.get().await?.simple_query(script).await?;
    let rows = answered.iter().filter_map(|message| match message {
        SimpleQueryMessage::Row(row) => Some(row),
        _ => None,
    });
    let values = |row: &SimpleQueryRow| -> Vec<String> {
        let values = (0..row.len()).filter_map(|at| row.get(at));
        values.map(str::to_owned).collect()
    };
    Ok(rows.map(values).collect())
}

/// Deletes a database that [`empty`] made.
///
/// # Errors
///
/// When the database refuses.
pub async fn discard(address: &str) -> Result<(), Error> {
    let drop = format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", name_in(address));
    Ok(administrator().await?.batch_execute(&drop).await?)
}

/// Deletes a database that has more than this many bytes, unless somebody is connected to it.
///
/// # Errors
///
/// When there is no Postgres for tests, or it does not answer.
pub async fn discard_above(address: &str, bytes: i64) -> Result<(), Error> {
    drop_above(&administrator().await?, name_in(address), bytes).await
}

/// The name of the database in an address that was made here.
fn name_in(address: &str) -> &str {
    let mut parts = address.split(['/', '?']);
    parts
        .find(|part| part.starts_with(PREFIX))
        .unwrap_or(PREFIX)
}

async fn drop_above(
    administrator: &deadpool_postgres::ClientWrapper,
    name: &str,
    bytes: i64,
) -> Result<(), Error> {
    let above = "SELECT FROM pg_database WHERE datname = $1 AND pg_database_size(oid) > $2";
    if !administrator
        .query(above, &[&name, &bytes])
        .await?
        .is_empty()
    {
        // It is refused while somebody is connected. Then it goes another time.
        let _ = administrator
            .batch_execute(&format!("DROP DATABASE {name}"))
            .await;
    }
    Ok(())
}

/// The address of one database on the server that is kept for tests. With many tests at once,
/// connecting can take longer than anybody would wait for it otherwise.
fn server(name: &str) -> Result<String, Error> {
    let address = env::var("DATABASE_URL").map_err(|_| {
        let problem = "is missing. These tests need a Postgres of their own: set DATABASE_URL as \
                       crates/database/README.md describes";
        Error::Address(problem.to_owned())
    })?;
    let (address, _) = address.split_once('?').unwrap_or((&address, ""));
    let server = address
        .rsplit_once('/')
        .map_or(address, |(server, _)| server);
    Ok(format!("{server}/{name}?connect_timeout=60"))
}

/// A connection of its own, so that what it holds is let go of when it closes.
async fn administrator() -> Result<deadpool_postgres::ClientWrapper, Error> {
    let database = Database::at(&server("postgres")?)?;
    Ok(Object::take(database.pool.get().await?))
}

/// Makes the roles and the database when they are not there yet, and answers with its name.
async fn prepare() -> Result<String, Error> {
    let mut history = Sha256::new();
    for (name, script) in MIGRATIONS {
        history.update(name);
        history.update(script);
    }
    let name = format!("{PREFIX}{}", &hex(&history.finalize())[..12]);

    let administrator = administrator().await?;
    let mut start = format!("SELECT pg_advisory_lock({LOCK});");
    for role in [APPLICATION, OWNER] {
        start.push_str(&format!(
            "DO $$ BEGIN
                IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = '{role}') THEN
                    CREATE ROLE {role} NOLOGIN NOSUPERUSER NOBYPASSRLS;
                END IF;
            END $$;"
        ));
    }
    administrator.batch_execute(&start).await?;
    drop_above(&administrator, &name, FULL).await?;

    let known = format!(r"SELECT datname FROM pg_database WHERE starts_with(datname, '{PREFIX}')");
    let known = administrator.query(&known, &[]).await?;
    let known: Vec<String> = known
        .iter()
        .map(|row| row.try_get(0))
        .collect::<Result<_, _>>()?;
    if !known.contains(&name) {
        for outdated in known {
            // Somebody may still be connected to it. Then it goes another time.
            let _ = administrator
                .batch_execute(&format!("DROP DATABASE {outdated}"))
                .await;
        }
        let create = format!("CREATE DATABASE {name} OWNER {OWNER}");
        administrator.batch_execute(&create).await?;
    }
    let owner = format!("{}&options=-c%20role%3D{OWNER}", server(&name)?);
    Database::at(&owner)?.migrate(APPLICATION).await?;
    Ok(name)
}
