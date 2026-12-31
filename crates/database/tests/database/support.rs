use std::str::FromStr;

use openrunic_database::{
    Database, Practice,
    tables::registration::Patient,
    testing::{OWNER, address, database, discard, empty, practice},
};
use serde_json::{Value, json};
use tokio_postgres::{Client, Config, Error, NoTls, SimpleQueryMessage};
use uuid::Uuid;

/// A connection for SQL of one's own, as the application or as the owner of the tables.
pub async fn connect(role: &str) -> Client {
    connect_to(&address(role).await.unwrap()).await
}

/// The same to a database that is not the one all tests share.
pub async fn connect_to(address: &str) -> Client {
    let config = Config::from_str(address).unwrap();
    let (client, connection) = config.connect(NoTls).await.unwrap();
    tokio::spawn(connection);
    // The program writes down every moment in this zone, whichever one the server is in.
    client.batch_execute("SET timezone = 'UTC'").await.unwrap();
    client
}

/// Runs SQL, and answers with the first column of every row there was.
pub async fn ask(client: &Client, sql: &str) -> Result<Vec<Option<String>>, Error> {
    let answers = client.simple_query(sql).await?;
    let rows = answers.iter().filter_map(|answer| match answer {
        SimpleQueryMessage::Row(row) => Some(row.get(0).map(str::to_owned)),
        _ => None,
    });
    Ok(rows.collect())
}

/// The same in a transaction that says which practice it is for.
pub async fn ask_within(client: &Client, practice: Uuid, sql: &str) -> Result<Vec<String>, Error> {
    let sql = format!("BEGIN; SET LOCAL openrunic.tenant_id = '{practice}'; {sql}; COMMIT");
    let answer = ask(client, &sql).await;
    if answer.is_err() {
        client.batch_execute("ROLLBACK").await?;
    }
    Ok(answer?.into_iter().flatten().collect())
}

/// Which rights on a table a role holds.
pub async fn rights(client: &Client, role: &str, table: &str) -> String {
    let sql = format!(
        "SELECT string_agg(name, ' ' ORDER BY at) FROM unnest(
            ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE', 'TRUNCATE']) WITH ORDINALITY x(name, at)
        WHERE has_table_privilege('{role}', '\"{table}\"', name)"
    );
    ask(client, &sql)
        .await
        .unwrap()
        .remove(0)
        .unwrap_or_default()
}

/// A new database, the connection of somebody who administers it, and the name for a new role.
pub async fn new_database() -> (String, Client, String) {
    let address = empty().await.unwrap();
    let administrator = connect_to(&address).await;
    administrator.batch_execute("SET ROLE NONE").await.unwrap();
    (
        address,
        administrator,
        format!("openrunic_test_{}", Uuid::now_v7().simple()),
    )
}

/// Deletes both. A role cannot go before the last thing it has rights on.
pub async fn forget(address: &str, role: &str) {
    discard(address).await.unwrap();
    let administrator = connect(OWNER).await;
    let drop = format!("SET ROLE NONE; DROP ROLE {role}");
    administrator.batch_execute(&drop).await.unwrap();
}

/// What a patient needs to be registered with.
pub fn new_patient(mrn: &str) -> Value {
    json!({
        "mrn": mrn,
        "givenName": "Testina",
        "familyName": "Patientsson",
        "birthDate": "1994-03-02",
    })
}

/// A practice that was opened for one test, with one patient.
pub struct Opened {
    pub database: Database,
    pub id: Uuid,
    pub patient: Patient,
}

impl Opened {
    pub async fn new() -> Self {
        let database = database().await.unwrap();
        let id = practice(&database).await.unwrap();
        let open = database.practice(id).await.unwrap();
        let patient = open.insert(&new_patient("OR-100482")).await.unwrap();
        open.commit().await.unwrap();
        Self {
            database,
            id,
            patient,
        }
    }

    pub async fn open(&self) -> Practice {
        self.database.practice(self.id).await.unwrap()
    }
}
