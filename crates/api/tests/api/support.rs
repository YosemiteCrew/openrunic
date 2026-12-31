//! Who is who in a practice, and everything that is written down in it.

use std::{
    collections::hash_map::RandomState,
    hash::BuildHasher,
    str::FromStr,
    sync::{Arc, LazyLock},
};

use openrunic_api::Api;
use openrunic_api_core::{
    Log, Principal, Route,
    permission::ROLES,
    settings::{Settings, Variables},
    testing::Demo,
};
use openrunic_database::{
    Filter,
    tables::{
        care::{CarePlan, Device, Goal},
        clinical::Procedure,
        practice::{Facility, User},
    },
    testing::{APPLICATION, address, demo},
};
use openrunic_schema::Instant;
use serde_json::json;
use tokio_postgres::{Client, Config, NoTls, SimpleQueryMessage};
use uuid::Uuid;

/// Adaeze Okafor.
pub const OKAFOR: &str = "a.okafor@demo.invalid";

/// Boris Testberg.
pub const TESTBERG: &str = "b.testberg@demo.invalid";

/// What confirmations are signed with here. It is made anew for every run.
static SECRET: LazyLock<String> =
    LazyLock::new(|| format!("{:032x}", RandomState::new().hash_one(())));

/// The settings of an installation that has an assistant.
pub fn with_an_assistant(name: &str) -> Option<String> {
    let value = match name {
        "OPENRUNIC_AGENT_BASE_URL" => "http://model:8000/v1".to_owned(),
        "OPENRUNIC_AGENT_MODEL" => "a-local-model".to_owned(),
        "OPENRUNIC_AGENT_APPROVAL_SECRET" => SECRET.clone(),
        _ => return None,
    };
    Some(value)
}

/// The routes of an installation with these settings that somebody works on. No database is asked for them.
pub async fn routes_of(source: impl Fn(&str) -> Option<String>) -> Vec<Route> {
    let source = |name: &str| {
        source(name).or_else(|| match name {
            "OPENRUNIC_ENV" => Some("development".to_owned()),
            "DATABASE_URL" => Some("postgres://nowhere.invalid/".to_owned()),
            _ => None,
        })
    };
    let mut variables = Variables::new(source);
    let settings = Settings::read(&mut variables);
    variables.finish().unwrap();
    let silent: Log = Arc::new(|_| ());
    Api::new(&settings, source, &silent).await.unwrap().routes
}

/// Somebody of a copy of the demo practice who holds every role that staff can have and may go to every site. So
/// whatever is refused to them is not refused because of what they may do.
pub async fn everything(api: &Demo, practice: Uuid, email: &str) -> Principal {
    let there = api.database.practice(practice).await.unwrap();
    let known = Filter::default().is("email", email);
    let users = there.values::<User, Uuid>("id", &known).await.unwrap();
    let all = Filter::default();
    let sites = there.values::<Facility, Uuid>("id", &all).await.unwrap();
    let roles = ROLES.into_iter().filter(|role| *role != "patient-portal");
    Principal {
        subject: users[0].to_string(),
        practice,
        roles: roles.map(str::to_owned).collect(),
        facilities: sites,
        ..api.principal("clinician")
    }
}

/// A second practice in the same database, a copy of the demo practice like the first one.
pub async fn another_practice(api: &Demo) -> Uuid {
    demo(&api.database).await.unwrap()
}

/// Four records of a patient that no route writes, and that other programs can read all the same.
pub async fn what_no_route_writes(api: &Demo, patient: &str) {
    let done = json!({
        "patientId": patient, "code": "w", "codeSystem": "w", "display": "w", "status": "COMPLETED",
        "performedStart": Instant::now(), "recordedAt": Instant::now(),
    });
    api.insert::<Procedure>(&done).await.unwrap();
    let plan =
        json!({ "patientId": patient, "status": "ACTIVE", "intent": "PLAN", "narrative": "w" });
    api.insert::<CarePlan>(&plan).await.unwrap();
    let goal = json!({ "patientId": patient, "lifecycleStatus": "ACTIVE", "description": "w" });
    api.insert::<Goal>(&goal).await.unwrap();
    let device = json!({ "patientId": patient, "status": "ACTIVE", "typeText": "w" });
    api.insert::<Device>(&device).await.unwrap();
}

/// Everything that is written down in some practices, except who has read it, as one number that is another one
/// when a single letter has changed.
pub struct Books {
    database: Client,
    practices: Vec<Uuid>,
    question: String,
}

impl Books {
    pub async fn of(practices: &[Uuid]) -> Self {
        let address = address(APPLICATION).await.unwrap();
        let config = Config::from_str(&address).unwrap();
        let (database, connection) = config.connect(NoTls).await.unwrap();
        tokio::spawn(connection);
        let tables = "SELECT table_name FROM information_schema.columns
             WHERE column_name = 'tenantId' AND table_schema = 'public' AND table_name <> 'AuditEvent'";
        let tables = first_column(&database, tables).await;
        assert!(tables.len() > 50, "the tables of a practice: {tables:?}");
        let every_row = tables
            .iter()
            .map(|table| format!("SELECT '{table}' || t::text AS row FROM \"{table}\" AS t"));
        let every_row = every_row.collect::<Vec<_>>().join(" UNION ALL ");
        let question = format!(
            "SELECT md5(string_agg(md5(row), '' ORDER BY md5(row))) FROM ({every_row}) AS r"
        );
        Self {
            database,
            practices: practices.to_vec(),
            question,
        }
    }

    pub async fn read(&self) -> Vec<String> {
        let mut read = Vec::new();
        for practice in &self.practices {
            let question = format!(
                "BEGIN; SET LOCAL openrunic.tenant_id = '{practice}'; {}; COMMIT",
                self.question
            );
            read.extend(first_column(&self.database, &question).await);
        }
        assert_eq!(read.len(), self.practices.len());
        read
    }
}

async fn first_column(database: &Client, question: &str) -> Vec<String> {
    let answers = database.simple_query(question).await.unwrap();
    let rows = answers.iter().filter_map(|answer| match answer {
        SimpleQueryMessage::Row(row) => row.get(0).map(str::to_owned),
        _ => None,
    });
    rows.collect()
}
