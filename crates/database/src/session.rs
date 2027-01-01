use std::{
    collections::{BTreeMap, HashMap},
    ops::Range,
    pin::pin,
    sync::Arc,
    time::Duration,
};

use bytes::{BufMut, BytesMut};
use deadpool_postgres::{Hook, HookError, Manager, Object, Pool, Runtime};
use futures_util::TryStreamExt;
use openrunic_schema::Instant;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use tokio::{runtime::Handle, sync::OnceCell, time::timeout};
use tokio_postgres::{
    NoTls, Row,
    types::{Format, IsNull, ToSql, Type, to_sql_checked},
};
use uuid::Uuid;

use crate::{
    Error, Filter, Order,
    address::Address,
    filter::Statement,
    tables::{STAMPED, Table, registration::Patient},
};

/// How many connections one process keeps open at most.
const CONNECTIONS: usize = 10;

/// How long to wait for a connection before saying that there is none.
const PATIENCE: Duration = Duration::from_secs(5);

/// How long one statement may take, waiting for its turn included. Somebody is at the desk, and an
/// answer that takes longer than this is no better than an error.
const LIMIT: &str = "5s";

/// How long one may take that adds a whole practice. Nobody is at the desk and waits for that, and a
/// computer that is busy with something else takes its time.
const UNHURRIED: &str = "50s";

/// How long to wait for a row that somebody else is changing. This is less than a statement may take,
/// so whoever waited in vain hears that it was somebody else and not that the database is slow.
const TURN: &str = "4s";

/// How long a practice may stay open without a statement. A program that asks nothing for this long
/// has stopped or cannot be reached any more, and others may be waiting for a row that it changed.
const PAUSE: &str = "30s";

/// How long a connection may be silent before it is taken for dead. The database gives up on a
/// statement earlier than this and says so. And what is between here and there forgets a connection
/// that nobody uses without telling either side.
const SILENCE: Duration = Duration::from_secs(10);

/// How long to wait to hear that a change was kept, or that a whole practice was added. Whoever gives up
/// on the first does not know whether it was, so this is longer than it takes a database that is only
/// slow.
const LAST_WORD: Duration = Duration::from_secs(60);

/// For each table, the columns that name a row of another one.
type References = HashMap<String, Vec<Reference>>;

/// Columns that name a colleague although no foreign key holds them to it.
const COLLEAGUES: [(&str, &str); 6] = [
    ("ChargeItem", "supervisingProviderId"),
    ("ClinicalNote", "cosignerId"),
    ("FormSubmission", "completedByUserId"),
    ("Immunization", "administeredById"),
    ("Observation", "performerId"),
    ("Specimen", "collectedById"),
];

/// Columns that name something in somebody's chart although no foreign key holds them to it. What a task is about can be
/// in any table.
const SUBJECTS: [(&str, &str); 3] = [
    ("StockPosting", "immunizationId"),
    ("StockPosting", "prescriptionId"),
    ("Task", "subjectId"),
];

/// A column that names a row of another table.
#[derive(Deserialize)]
struct Reference {
    column: String,
    /// Which table that is.
    table: String,
    /// What says in SQL whose chart a row of it is in, when anything does.
    chart: Option<String>,
}

/// A database, and the connections to it.
#[derive(Clone)]
pub struct Database {
    pub(crate) pool: Pool,
    references: Arc<OnceCell<References>>,
}

impl Database {
    /// Reads an address such as `postgresql://user:password@host:5432/openrunic`.
    ///
    /// Nothing is opened yet. The first question does that, so a process can start before its
    /// database has.
    ///
    /// # Errors
    ///
    /// [`Error::Address`], when this is not an address or it asks for something that is not there.
    pub fn at(address: &str) -> Result<Self, Error> {
        let Address { mut config, tls } = Address::read(address)?;
        let patience = config.get_connect_timeout().copied().unwrap_or(PATIENCE);
        // A server can have two addresses, of which one never answers. This leaves time for the other.
        config.connect_timeout(patience / 2);
        let manager = match tls {
            None => Manager::new(config, NoTls),
            Some(tls) => Manager::new(config, tls),
        };
        let pool = Pool::builder(manager)
            .max_size(CONNECTIONS)
            .wait_timeout(Some(PATIENCE))
            .create_timeout(Some(patience))
            .pre_recycle(Hook::sync_fn(|_, used| {
                let is_dead = used.last_used() >= SILENCE;
                if is_dead {
                    return Err(HookError::message("nobody used it for too long"));
                }
                Ok(())
            }))
            .runtime(Runtime::Tokio1)
            .build()
            .map_err(|error| Error::Unavailable(error.to_string()))?;
        Ok(Self {
            pool,
            references: Arc::default(),
        })
    }

    /// Whether the database answers.
    ///
    /// # Errors
    ///
    /// When it does not, and why.
    pub async fn ping(&self) -> Result<(), Error> {
        let connection = self.pool.get().await?;
        let answer = within(SILENCE, connection.batch_execute("SELECT 1")).await;
        if answer.is_err() {
            drop(Object::take(connection));
        }
        answer
    }

    /// Opens one practice's part of the database.
    ///
    /// # Errors
    ///
    /// When there is no connection to be had.
    pub async fn practice(&self, id: Uuid) -> Result<Practice, Error> {
        self.open(id, LIMIT, SILENCE).await
    }

    /// The same for somebody who adds everything in it, and has time.
    pub(crate) async fn new_practice(&self, id: Uuid) -> Result<Practice, Error> {
        self.open(id, UNHURRIED, LAST_WORD).await
    }

    async fn open(&self, id: Uuid, limit: &str, silence: Duration) -> Result<Practice, Error> {
        let practice = Practice {
            id,
            connection: Arc::new(self.pool.get().await?),
            references: Arc::clone(&self.references),
            runtime: Handle::current(),
            silence,
            is_over: false,
        };
        // `LOCAL` is what makes this safe on a connection that others use next: Postgres forgets the
        // setting when the transaction ends. An identifier has nothing in it that needs quoting. The
        // last two are the same on every server, whatever its own settings say: where the tables
        // are, and the zone of a moment that the database fills in.
        let start = format!(
            "BEGIN;
            SET LOCAL openrunic.tenant_id = '{id}';
            SET LOCAL statement_timeout = '{limit}';
            SET LOCAL lock_timeout = '{TURN}';
            SET LOCAL idle_in_transaction_session_timeout = '{PAUSE}';
            SET LOCAL search_path = public;
            SET LOCAL timezone = 'UTC'"
        );
        within(silence, practice.connection.batch_execute(&start)).await?;
        Ok(practice)
    }

    /// How many practices there are.
    ///
    /// This is for the owner of the tables. The policies show a connection one practice at most, and
    /// they bind the owner too, so for this question they are taken off the owner. That is never
    /// committed, and nobody else can use the table until it has been undone. A superuser is bound by
    /// none of them, so nobody has to wait for that one.
    ///
    /// # Errors
    ///
    /// When it cannot be told, for example because this is not the owner. A number that a policy has
    /// made smaller is never the answer.
    pub async fn practices(&self) -> Result<u64, Error> {
        let mut owner = self.pool.get().await?;
        let start = format!(
            r#"SET LOCAL statement_timeout = '{LIMIT}';
            SET LOCAL search_path = public;
            DO $$ BEGIN
                IF row_security_active('"Organisation"') THEN
                    ALTER TABLE "Organisation" NO FORCE ROW LEVEL SECURITY;
                END IF;
            END $$"#
        );
        let count = async {
            let question = owner.transaction().await?;
            question.batch_execute(&start).await?;
            let count = r#"SELECT count(*)::text FROM "Organisation""#;
            let count = question.query_one(count, &[]).await?;
            question.rollback().await?;
            Ok(count)
        };
        let count = within(SILENCE, count).await?;
        Ok(serde_json::from_str(count.try_get(0)?)?)
    }
}

/// One practice's rows, in one transaction. This is the only way to a row.
///
/// Two things keep one practice from another, and either is enough. Every statement names the
/// practice, and the database itself shows a connection nothing but the rows of the practice it
/// opened with.
///
/// Nothing is kept until [`commit`](Self::commit). Letting go of it earlier, because something
/// failed or because whoever asked has gone, undoes everything. So does the database when it is asked
/// nothing for half a minute, because others may be waiting for a row that was changed here.
pub struct Practice {
    id: Uuid,
    connection: Arc<Object>,
    references: Arc<OnceCell<References>>,
    runtime: Handle,
    /// How long it may say nothing before it is taken for dead.
    silence: Duration,
    is_over: bool,
}

impl Practice {
    /// Which practice this is.
    #[must_use]
    pub fn id(&self) -> Uuid {
        self.id
    }

    /// The first row that matches, in the order of their ids.
    ///
    /// # Errors
    ///
    /// When the database refuses or cannot be reached.
    pub async fn find<T: Table>(&self, filter: &Filter) -> Result<Option<T>, Error> {
        Ok(self.list(filter, &[], 0..1).await?.pop())
    }

    /// The same row as [`find`](Self::find) gives, and nobody else can change it until this
    /// transaction is over.
    ///
    /// Whoever wants to change it at the same time waits, and then sees what was made of it. So what
    /// was decided from the row is still right when the change is written.
    ///
    /// # Errors
    ///
    /// When the database refuses or cannot be reached. [`Error::busy`] tells whether the wait was too
    /// long.
    pub async fn hold<T: Table>(&self, filter: &Filter) -> Result<Option<T>, Error> {
        let mut statement = self.about::<T>("SELECT to_json(t)::text FROM ");
        statement.filter(filter).part(&[], 0..1).push(" FOR UPDATE");
        match self.rows(&statement).await {
            // One row is found at once, so the time went by in the queue for it. The database counts the
            // time to wait anew for everybody who is served before.
            Err(error) if error.is_late() => Err(Error::Busy),
            rows => Ok(rows?.pop()),
        }
    }

    /// Part of the rows that match: `0..50` for the first fifty.
    ///
    /// # Errors
    ///
    /// When the database refuses or cannot be reached.
    pub async fn list<T: Table>(
        &self,
        filter: &Filter,
        order: &[Order],
        range: Range<u32>,
    ) -> Result<Vec<T>, Error> {
        // The rows come first and their JSON after that. In one step, Postgres would write every row
        // that matches as JSON before it put them in order and left most of them out.
        let mut statement = self.about::<T>("SELECT to_json(t)::text FROM (SELECT * FROM ");
        statement.filter(filter).part(order, range).push(") AS t");
        self.rows(&statement).await
    }

    /// Reads every row that matches, in no order, and keeps none of them. For what only a program can tell of a row, when
    /// nobody knows how many there are.
    ///
    /// # Errors
    ///
    /// When the database refuses or cannot be reached, and with the first error of `seen`.
    pub async fn each<T: Table, E: From<Error>>(
        &self,
        filter: &Filter,
        mut seen: impl FnMut(T) -> Result<(), E>,
    ) -> Result<(), E> {
        let mut statement = self.about::<T>("SELECT to_json(t)::text FROM ");
        statement.filter(filter);
        let values = statement.values.iter();
        let values = values.map(|value| (value.as_deref().map(Text), Type::UNKNOWN));
        let rows = self.connection.query_typed_raw(&statement.sql, values);
        // The database waits with the next ones until these are read.
        let mut rows = pin!(within(self.silence, rows).await?);
        while let Some(row) = within(self.silence, rows.try_next()).await? {
            seen(json(&row)?)?;
        }
        Ok(())
    }

    /// How many rows match.
    ///
    /// # Errors
    ///
    /// When the database refuses or cannot be reached.
    pub async fn count<T: Table>(&self, filter: &Filter) -> Result<u64, Error> {
        let mut statement = self.about::<T>("SELECT count(*)::text FROM ");
        statement.filter(filter);
        Ok(self.rows(&statement).await?.pop().unwrap_or_default())
    }

    /// What a column holds in the rows that match, each value once and in no order.
    ///
    /// For a question such as "which of these patients have an open visit", where the visits
    /// themselves do not matter.
    ///
    /// # Errors
    ///
    /// When the database refuses or cannot be reached.
    pub async fn values<T: Table, V: DeserializeOwned>(
        &self,
        column: &'static str,
        filter: &Filter,
    ) -> Result<Vec<V>, Error> {
        let mut select = Statement::new("SELECT DISTINCT to_json(".to_owned());
        select.name(column).push(")::text FROM ");
        let mut statement = self.about::<T>(&select.sql);
        statement.filter(filter);
        self.rows(&statement).await
    }

    /// Adds a row, and answers with it as the database has it.
    ///
    /// The row can be anything whose fields are named like the columns. What is left out gets the
    /// value the database has for it. The practice is filled in here, and so are the identifier and
    /// every time that is now when nothing else is said.
    ///
    /// A moment has to be an [`Instant`]. The columns have no zone, and Postgres drops the one that
    /// comes with a text instead of converting it.
    ///
    /// # Errors
    ///
    /// When the database refuses the row or cannot be reached. [`Error::taken`] tells whether there
    /// is such a row already, and [`Error::dangling`] whether it names one that is not there.
    pub async fn insert<T: Table>(&self, row: &impl Serialize) -> Result<T, Error> {
        self.insert_in_chart(row, None, &[]).await
    }

    /// The same for a row in the chart of this patient. Whatever it names has to be in that chart as well,
    /// or in none, but for the columns in `elsewhere`.
    ///
    /// A foreign key knows nothing about patients, so nothing else keeps a claim from naming the visit of
    /// somebody else. A row that is in no chart is compared with none.
    ///
    /// # Errors
    ///
    /// As for [`insert`](Self::insert). [`Error::dangling`] names what leads into another chart as well.
    pub async fn insert_in_chart<T: Table>(
        &self,
        row: &impl Serialize,
        chart: Option<Uuid>,
        elsewhere: &[&str],
    ) -> Result<T, Error> {
        let row = fields(row)?;
        self.check_references::<T>(&row, chart, elsewhere).await?;
        self.add(T::NAME, T::PRACTICE, &row).await
    }

    /// The same for a table that is only known by name.
    pub(crate) async fn add<T: DeserializeOwned>(
        &self,
        table: &str,
        practice: &str,
        row: &impl Serialize,
    ) -> Result<T, Error> {
        let mut row = fields(row)?;
        row.entry("id")
            .or_insert_with(|| Uuid::now_v7().to_string().into());
        let now = Value::from(Instant::now().to_string());
        let stamped = STAMPED.iter().filter(|(of, _)| *of == table);
        // The database would fill these in as well, but by its own clock. If that is a little ahead of the
        // one here, a refund would seem to be older than the payment.
        for column in stamped
            .map(|(_, column)| *column)
            .chain(["createdAt", "updatedAt"])
        {
            row.entry(column).or_insert_with(|| now.clone());
        }
        row.insert(practice.to_owned(), self.id.to_string().into());

        let columns: Vec<_> = row.keys().cloned().collect();
        let mut statement = adding(table, &columns, vec![row.into()]);
        statement.push(" RETURNING to_json(t)::text");
        let mut rows = self.rows(&statement).await?;
        rows.pop()
            .ok_or_else(|| Error::Unavailable("the new row did not come back".to_owned()))
    }

    /// Adds many rows to a table that is only known by name, all with the same columns in one step.
    ///
    /// Only the practice and when they were changed is filled in.
    pub(crate) async fn add_all(
        &self,
        table: &str,
        practice: &str,
        rows: impl IntoIterator<Item = impl Serialize>,
    ) -> Result<(), Error> {
        let now = Value::from(Instant::now().to_string());
        let mut alike: BTreeMap<Vec<String>, Vec<Value>> = BTreeMap::new();
        for row in rows {
            let mut row = fields(&row)?;
            row.entry("updatedAt").or_insert_with(|| now.clone());
            row.insert(practice.to_owned(), self.id.to_string().into());
            let columns = row.keys().cloned().collect();
            alike.entry(columns).or_default().push(row.into());
        }
        for (columns, rows) in alike {
            self.rows::<Value>(&adding(table, &columns, rows)).await?;
        }
        Ok(())
    }

    /// Changes every row that matches, and answers with those rows as they are now.
    ///
    /// Only the fields that are given change, and a field that is given as null is emptied. The
    /// practice stays the same whatever is given for it.
    ///
    /// # Errors
    ///
    /// When the database refuses the change or cannot be reached, as for [`insert`](Self::insert).
    pub async fn update<T: Table>(
        &self,
        filter: &Filter,
        change: &impl Serialize,
    ) -> Result<Vec<T>, Error> {
        self.update_in_chart(filter, change, None, &[], &[]).await
    }

    /// The same for rows that are in the chart of this patient afterwards, see
    /// [`insert_in_chart`](Self::insert_in_chart). Only what changes is compared, so a row from before can
    /// still be changed, whatever it names. In `known` the change says what the row says already, and that is not
    /// compared either.
    ///
    /// # Errors
    ///
    /// As for [`insert_in_chart`](Self::insert_in_chart).
    pub async fn update_in_chart<T: Table>(
        &self,
        filter: &Filter,
        change: &impl Serialize,
        chart: Option<Uuid>,
        elsewhere: &[&str],
        known: &[&str],
    ) -> Result<Vec<T>, Error> {
        let mut change = fields(change)?;
        change.remove(T::PRACTICE);
        let mut new = change.clone();
        new.retain(|name, _| !known.contains(&name.as_str()));
        self.check_references::<T>(&new, chart, elsewhere).await?;
        change
            .entry("updatedAt")
            .or_insert_with(|| Instant::now().to_string().into());

        let mut statement = Statement::new("UPDATE ".to_owned());
        statement
            .name(T::NAME)
            .push(" AS t SET (")
            .names(change.keys())
            .push(") = (SELECT ");
        statement
            .names(change.keys())
            .push(" FROM jsonb_populate_record(NULL::")
            .name(T::NAME);
        statement
            .push(", ")
            .value(Some(Value::Object(change).to_string()))
            .push("))");
        self.only::<T>(&mut statement)
            .filter(filter)
            .push(" RETURNING to_json(t)::text");
        self.rows(&statement).await
    }

    /// Refuses a row that names one which this practice does not have, or one in another chart than this.
    ///
    /// Postgres would look for it among everybody's rows, because a foreign key does not know about
    /// practices.
    async fn check_references<T: Table>(
        &self,
        row: &Map<String, Value>,
        chart: Option<Uuid>,
        elsewhere: &[&str],
    ) -> Result<(), Error> {
        let references = self
            .references
            .get_or_try_init(|| self.references())
            .await?;
        let mut missing = Statement::default();
        for reference in references.get(T::NAME).into_iter().flatten() {
            let column = &reference.column;
            let Some(Value::String(id)) = row.get(column) else {
                continue;
            };
            let first = missing.sql.is_empty();
            missing
                .push(if first {
                    "SELECT to_json("
                } else {
                    " UNION ALL SELECT to_json("
                })
                .value(Some(column.clone()))
                .push("::text)::text WHERE NOT EXISTS (SELECT FROM ")
                .name(&reference.table)
                .push(" WHERE \"id\" = ")
                .value(Some(id.clone()))
                .push(" AND \"tenantId\" = ")
                .value(Some(self.id.to_string()));
            let chart = chart.filter(|_| !elsewhere.contains(&column.as_str()));
            if let Some((chart, theirs)) = chart.zip(reference.chart.as_ref()) {
                missing
                    .push(" AND coalesce(")
                    .push(theirs)
                    .push(" = ")
                    .value(Some(chart.to_string()))
                    .push(", true)");
            }
            missing.push(")");
        }
        if missing.sql.is_empty() {
            return Ok(());
        }
        let missing: Vec<String> = self.rows(&missing).await?;
        if missing.is_empty() {
            Ok(())
        } else {
            Err(Error::Dangling(missing))
        }
    }

    /// Whether this asks for a row by its number, or for what belongs to a patient or to something in somebody's chart, such
    /// as a visit. How many there are of those says something about one patient.
    ///
    /// # Errors
    ///
    /// When the database cannot be asked which columns name such a thing.
    pub async fn names_a_record<T: Table>(&self, filter: &Filter) -> Result<bool, Error> {
        let references = self
            .references
            .get_or_try_init(|| self.references())
            .await?;
        let held = references.get(T::NAME).into_iter().flatten();
        let held = held.filter(|other| other.chart.is_some() || other.table == Patient::NAME);
        let subjects = SUBJECTS.iter().filter(|(table, _)| *table == T::NAME);
        let mut columns = held
            .map(|reference| reference.column.as_str())
            .chain(subjects.map(|(_, column)| *column))
            .chain(["id"]);
        Ok(columns.any(|column| filter.names(column).next().is_some()))
    }

    /// Which columns name a row of another table. The practice itself is not one of them, because it
    /// is always filled in here. The line of a claim is in the chart that the claim is in.
    async fn references(&self) -> Result<References, Error> {
        let question = r#"SELECT json_build_array(own.relname, json_build_object(
                'column', ours.attname, 'table', other.relname, 'chart', CASE
                    WHEN EXISTS (
                        SELECT FROM pg_attribute
                        WHERE attrelid = other.oid AND attname = 'patientId' AND NOT attisdropped
                    ) THEN '"patientId"'
                    WHEN other.relname = 'ClaimLine' THEN
                        '(SELECT "patientId" FROM "Claim" WHERE "id" = "ClaimLine"."claimId")'
                END))::text
            FROM pg_constraint c
            JOIN pg_class own ON own.oid = c.conrelid
            JOIN pg_class other ON other.oid = c.confrelid
            CROSS JOIN LATERAL unnest(c.conkey, c.confkey) AS pair(ours, theirs)
            JOIN pg_attribute ours ON ours.attrelid = own.oid AND ours.attnum = pair.ours
            JOIN pg_attribute theirs ON theirs.attrelid = other.oid AND theirs.attnum = pair.theirs
            WHERE c.contype = 'f' AND theirs.attname = 'id' AND other.relname <> 'Organisation'
            AND own.relnamespace = 'public'::regnamespace"#;
        let mut references = References::new();
        let found: Vec<(String, Reference)> =
            self.rows(&Statement::new(question.to_owned())).await?;
        let colleagues = COLLEAGUES.map(|(table, column)| {
            let reference = Reference {
                column: column.to_owned(),
                table: "User".to_owned(),
                chart: None,
            };
            (table.to_owned(), reference)
        });
        for (table, reference) in found.into_iter().chain(colleagues) {
            references.entry(table).or_default().push(reference);
        }
        Ok(references)
    }

    /// Keeps everything that was done.
    ///
    /// # Errors
    ///
    /// When the database cannot, or when something that was asked of it before has failed. Then
    /// nothing is kept. When the connection breaks before the answer is here, or the database says
    /// nothing for a minute, it is not known whether anything was.
    pub async fn commit(mut self) -> Result<(), Error> {
        // After a statement that failed, Postgres answers COMMIT by undoing everything and calls
        // that a success. Any other statement it refuses, so one goes first.
        let commit = self.connection.batch_execute("SELECT 1; COMMIT");
        within(LAST_WORD, commit).await?;
        self.is_over = true;
        Ok(())
    }

    /// A statement about the rows of this practice.
    fn about<T: Table>(&self, sql: &str) -> Statement {
        let mut statement = Statement::new(sql.to_owned());
        statement.name(T::NAME).push(" AS t");
        self.only::<T>(&mut statement);
        statement
    }

    fn only<'a, T: Table>(&self, statement: &'a mut Statement) -> &'a mut Statement {
        statement
            .push(" WHERE ")
            .name(T::PRACTICE)
            .push(" = ")
            .value(Some(self.id.to_string()))
    }

    /// Runs a statement that answers with JSON.
    pub(crate) async fn rows<T: DeserializeOwned>(
        &self,
        statement: &Statement,
    ) -> Result<Vec<T>, Error> {
        let values: Vec<_> = statement
            .values
            .iter()
            .map(|value| value.as_deref().map(Text))
            .collect();
        let values: Vec<_> = values
            .iter()
            .map(|value| (value as &(dyn ToSql + Sync), Type::UNKNOWN))
            .collect();
        let rows = self.connection.query_typed(&statement.sql, &values);
        let rows = within(self.silence, rows).await?;
        rows.iter().map(json).collect()
    }
}

/// What a row says that is one column of JSON.
fn json<T: DeserializeOwned>(row: &Row) -> Result<T, Error> {
    // An empty column is empty as JSON too, instead of `null`.
    let json: Option<&str> = row.try_get(0)?;
    Ok(serde_json::from_str(json.unwrap_or("null"))?)
}

impl Drop for Practice {
    fn drop(&mut self) {
        if !self.is_over {
            // The connection goes back to the others once this is done with it, and not before. One
            // that does not answer is closed, which makes room for another.
            let connection = Arc::clone(&self.connection);
            self.runtime.spawn(async move {
                let undone = within(SILENCE, connection.batch_execute("ROLLBACK")).await;
                if undone.is_err()
                    && let Some(connection) = Arc::into_inner(connection)
                {
                    drop(Object::take(connection));
                }
            });
        }
    }
}

/// What the database answers, or an error when it says nothing at all for this long.
async fn within<T>(
    limit: Duration,
    answer: impl Future<Output = Result<T, tokio_postgres::Error>>,
) -> Result<T, Error> {
    match timeout(limit, answer).await {
        Ok(answer) => Ok(answer?),
        Err(_) => Err(Error::Unavailable("it does not answer".to_owned())),
    }
}

/// The statement that adds rows which have these columns.
fn adding(table: &str, columns: &[String], rows: Vec<Value>) -> Statement {
    let mut statement = Statement::new("INSERT INTO ".to_owned());
    statement.name(table).push(" AS t (").names(columns);
    statement.push(") SELECT ").names(columns);
    statement
        .push(" FROM jsonb_populate_recordset(NULL::")
        .name(table)
        .push(", ")
        .value(Some(Value::from(rows).to_string()))
        .push(")");
    statement
}

/// The fields of a row that is being written.
fn fields(row: &impl Serialize) -> Result<Map<String, Value>, Error> {
    match serde_json::to_value(row)? {
        Value::Object(fields) => Ok(fields),
        _ => Err(serde::ser::Error::custom("not a row")),
    }
    .map_err(Error::Unreadable)
}

/// A value sent as text, for Postgres to turn into what the column holds.
#[derive(Debug)]
struct Text<'a>(&'a str);

impl ToSql for Text<'_> {
    fn to_sql(
        &self,
        _: &Type,
        out: &mut BytesMut,
    ) -> Result<IsNull, Box<dyn std::error::Error + Sync + Send>> {
        out.put_slice(self.0.as_bytes());
        Ok(IsNull::No)
    }

    fn accepts(_: &Type) -> bool {
        true
    }

    fn encode_format(&self, _: &Type) -> Format {
        Format::Text
    }

    to_sql_checked!();
}
