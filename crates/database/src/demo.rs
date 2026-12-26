//! A practice to look around in, with invented people in it.
//!
//! `seed/demo.jsonl` has one row on each line, under the name of its table. A row comes after
//! everything it points at, because that is the order they are added in. The practice itself is on
//! none of them, and neither is what follows from the rest, such as the hashes of the audit log.
//!
//! What to know before changing it:
//!
//! - **Nobody in it is real, and nobody could be taken for real.** The names say so ("Testina
//!   Patientsson"), the mail addresses end in `.invalid`, the telephone numbers start with `+1555`,
//!   and the identifiers are from ranges that are never given out.
//! - **The codes for procedures are invented as well**, under an address that cannot exist. The real
//!   ones belong to a publisher who decides who may pass them on, so they must never be put here.
//!   The LOINC, ICD-10-CM, CVX and `RxNorm` codes are real, and `THIRD-PARTY-NOTICES.md` has what
//!   their owners ask for in return.
//! - **Today is Monday 17 August 2026.** The schedule, the results that wait to be looked at and the
//!   vaccine that is about to expire are all arranged around that day.
//! - **Every demo sign-in is one of the users in it**, found by mail address. One that has no user
//!   here is refused without a word about why.

use serde::Deserialize;
use serde_json::{Map, Value};
use uuid::{Uuid, uuid};

use crate::{
    Database, Error,
    audit::{Entry, Tail},
    tables::{Table, practice::Organisation, records::AuditEvent},
};
use openrunic_schema::Instant;

/// Which practice this is. It is written down because nobody can look it up: a connection that has
/// not said which practice it is for sees none.
pub const PRACTICE: Uuid = uuid!("019f7285-d001-7000-8b30-557a9fc4e90e");

pub(crate) const ROWS: &str = include_str!("../seed/demo.jsonl");

/// An entry of the audit log, from when it is said to have been made.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Past {
    id: Uuid,
    occurred_at: Instant,
    #[serde(flatten)]
    entry: Entry,
}

impl Database {
    /// Adds the demo practice, and answers with how many rows each table got.
    ///
    /// # Errors
    ///
    /// When the database refuses a row, as it does when the practice is there already. Then nothing
    /// is added.
    pub async fn seed(&self) -> Result<Vec<(String, usize)>, Error> {
        add(self, PRACTICE, ROWS).await
    }
}

/// Adds the rows to a practice that is new.
pub(crate) async fn add(
    database: &Database,
    id: Uuid,
    rows: &str,
) -> Result<Vec<(String, usize)>, Error> {
    let practice = database.practice(id).await?;
    let mut added: Vec<(String, usize)> = Vec::new();
    let mut tail = None;
    for line in rows.lines() {
        for (table, row) in serde_json::from_str::<Map<String, Value>>(line)? {
            if table == AuditEvent::NAME {
                let past: Past = serde_json::from_value(row)?;
                let (id, at) = (past.id, past.occurred_at);
                let event = practice.follow(tail.as_ref(), &past.entry, id, at).await?;
                tail = Some(Tail::from(event));
            } else {
                let is_practice = table == Organisation::NAME;
                let column = if is_practice {
                    Organisation::PRACTICE
                } else {
                    "tenantId"
                };
                practice.add::<Value>(&table, column, &row).await?;
            }
            match added.last_mut() {
                Some((last, count)) if *last == table => *count += 1,
                _ => added.push((table, 1)),
            }
        }
    }
    practice.commit().await?;
    Ok(added)
}
