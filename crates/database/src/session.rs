use std::{ops::Range, sync::Arc, time::Duration};

use bytes::{BufMut, BytesMut};
use deadpool_postgres::{Manager, Object, Pool, Runtime};
use openrunic_schema::Instant;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use tokio::runtime::Handle;
use tokio_postgres::{
    NoTls,
    types::{Format, IsNull, ToSql, Type, to_sql_checked},
};
use uuid::Uuid;

use crate::{Error, Filter, Order, address::Address, filter::Statement, tables::Table};

/// How many connections one process keeps open at most.
const CONNECTIONS: usize = 10;

/// How long to wait for a connection before saying that there is none.
const PATIENCE: Duration = Duration::from_secs(5);

/// How long one statement may take, waiting for its turn included. Somebody is at the desk, and an
/// answer that takes longer than this is no better than an error.
const LIMIT: &str = "5s";

/// A database, and the connections to it.
#[derive(Clone)]
pub struct Database {
    pub(crate) pool: Pool,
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
        let Address { config, tls } = Address::read(address)?;
        let manager = match tls {
            None => Manager::new(config, NoTls),
            Some(tls) => Manager::new(config, tls),
        };
        let pool = Pool::builder(manager)
            .max_size(CONNECTIONS)
            .wait_timeout(Some(PATIENCE))
            .create_timeout(Some(PATIENCE))
            .recycle_timeout(Some(PATIENCE))
            .runtime(Runtime::Tokio1)
            .build()
            .map_err(|error| Error::Unavailable(error.to_string()))?;
        Ok(Self { pool })
    }

    /// Whether the database answers.
    ///
    /// # Errors
    ///
    /// When it does not, and why.
    pub async fn ping(&self) -> Result<(), Error> {
        Ok(self.pool.get().await?.batch_execute("SELECT 1").await?)
    }

    /// Opens one practice's part of the database.
    ///
    /// # Errors
    ///
    /// When there is no connection to be had.
    pub async fn practice(&self, id: Uuid) -> Result<Practice, Error> {
        let practice = Practice {
            id,
            connection: Arc::new(self.pool.get().await?),
            runtime: Handle::current(),
            is_over: false,
        };
        // `LOCAL` is what makes this safe on a connection that others use next: Postgres forgets the
        // setting when the transaction ends. An identifier has nothing in it that needs quoting.
        let start = format!(
            "BEGIN; SET LOCAL openrunic.tenant_id = '{id}'; SET LOCAL statement_timeout = '{LIMIT}'"
        );
        practice.connection.batch_execute(&start).await?;
        Ok(practice)
    }
}

/// One practice's rows, in one transaction. This is the only way to a row.
///
/// Two things keep one practice from another, and either is enough. Every statement names the
/// practice, and the database itself shows a connection nothing but the rows of the practice it
/// opened with.
///
/// Nothing is kept until [`commit`](Self::commit). Letting go of it earlier, because something
/// failed or because whoever asked has gone, undoes everything.
pub struct Practice {
    id: Uuid,
    connection: Arc<Object>,
    runtime: Handle,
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
        let mut statement = self.about::<T>("SELECT to_json(t)::text FROM ");
        statement.filter(filter).part(order, range);
        self.rows(&statement).await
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

    /// Adds a row, and answers with it as the database has it.
    ///
    /// The row can be anything whose fields are named like the columns. What is left out gets the
    /// value the database has for it. The practice is filled in here, and so are the identifier and
    /// the time of the change when they are not given.
    ///
    /// A moment has to be an [`Instant`]. The columns have no zone, and Postgres drops the one that
    /// comes with a text instead of converting it.
    ///
    /// # Errors
    ///
    /// When the database refuses the row or cannot be reached. [`Error::taken`] tells whether there
    /// is such a row already.
    pub async fn insert<T: Table>(&self, row: &impl Serialize) -> Result<T, Error> {
        self.add(T::NAME, T::PRACTICE, row).await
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
        row.entry("updatedAt")
            .or_insert_with(|| Instant::now().to_string().into());
        row.insert(practice.to_owned(), self.id.to_string().into());

        let mut statement = Statement::new("INSERT INTO ".to_owned());
        statement
            .name(table)
            .push(" AS t (")
            .names(row.keys())
            .push(") SELECT ")
            .names(row.keys());
        statement
            .push(" FROM jsonb_populate_record(NULL::")
            .name(table)
            .push(", ");
        statement
            .value(Some(Value::Object(row).to_string()))
            .push(") RETURNING to_json(t)::text");
        let mut rows = self.rows(&statement).await?;
        rows.pop()
            .ok_or_else(|| Error::Unavailable("the new row did not come back".to_owned()))
    }

    /// Changes every row that matches, and answers with those rows as they are now.
    ///
    /// Only the fields that are given change, and a field that is given as null is emptied.
    ///
    /// # Errors
    ///
    /// When the database refuses the change or cannot be reached.
    pub async fn update<T: Table>(
        &self,
        filter: &Filter,
        change: &impl Serialize,
    ) -> Result<Vec<T>, Error> {
        let mut change = fields(change)?;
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

    /// Keeps everything that was done.
    ///
    /// # Errors
    ///
    /// When the database cannot, or when something that was asked of it before has failed. Then
    /// nothing is kept.
    pub async fn commit(mut self) -> Result<(), Error> {
        // After a statement that failed, Postgres answers COMMIT by undoing everything and calls
        // that a success. Any other statement it refuses, so one goes first.
        self.connection.batch_execute("SELECT 1; COMMIT").await?;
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
        let rows = self.connection.query_typed(&statement.sql, &values).await?;
        rows.iter()
            .map(|row| Ok(serde_json::from_str(row.try_get(0)?)?))
            .collect()
    }
}

impl Drop for Practice {
    fn drop(&mut self) {
        if !self.is_over {
            // The connection goes back to the others once this is done with it, and not before.
            let connection = Arc::clone(&self.connection);
            self.runtime
                .spawn(async move { connection.batch_execute("ROLLBACK").await });
        }
    }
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
