use std::str::FromStr;

use openrunic_database::{
    Database, Practice,
    tables::registration::Patient,
    testing::{address, database, practice},
};
use serde_json::{Value, json};
use tokio_postgres::{Client, Config, Error, NoTls, SimpleQueryMessage};
use uuid::Uuid;

/// A connection for SQL of one's own, as the application or as the owner of the tables.
pub async fn connect(role: &str) -> Client {
    let config = Config::from_str(&address(role).await.unwrap()).unwrap();
    let (client, connection) = config.connect(NoTls).await.unwrap();
    tokio::spawn(connection);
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
