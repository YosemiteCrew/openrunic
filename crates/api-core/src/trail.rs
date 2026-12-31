//! What is written down about a request: who did what, to whose record.
//!
//! A route seldom has to think of it. Reading a row, changing one and opening a chart leave their
//! entries by themselves. What is left is something that is not a row, such as a document that was put
//! together or a refusal with a reason of its own. That is an [`Event`].

use std::{collections::HashSet, error::Error, sync::Arc};

use openrunic_database::{
    Database,
    audit::{Entry, Outcome},
};
use openrunic_schema::Instant;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{
    Permission, Principal, Problem,
    caller::Aim,
    relationship::Reader,
    server::{Log, reasons},
};

/// How many rows one entry names. Whoever reads more leaves an entry with the first of them and how
/// many there were.
const NAMED: usize = 500;

/// Something that a route has to have written down.
///
/// Every field has to be filled in. A disclosure report looks for the chart, so an event that belongs
/// to one and does not name it is one nobody finds.
#[derive(Clone, Debug)]
pub struct Event {
    /// What was done, such as `ccd.generated`.
    pub action: &'static str,
    /// What kind of thing it was done to.
    pub target: &'static str,
    /// Which one. Empty for something that there is only one of.
    pub id: String,
    /// Whose chart it belongs to.
    pub chart: Option<Uuid>,
    /// At which site.
    pub facility: Option<Uuid>,
    /// Whatever else somebody needs to know who looks at this later, as an object.
    pub metadata: Value,
}

/// A request, from the moment it was known who is asking.
pub(crate) struct Asked {
    pub principal: Principal,
    pub permissions: std::collections::BTreeSet<Permission>,
    pub id: String,
    pub method: String,
    pub path: String,
    pub at: Instant,
    pub log: Log,
}

impl Asked {
    /// Whether this came through the interface for other programs. It speaks of a row at a site
    /// without a grant as if there were none, where our own says that the grant is missing.
    pub fn is_fhir(&self) -> bool {
        is_fhir(&self.path)
    }

    /// Whether rows of every site are within reach. Somebody in their own chart may read all of it,
    /// wherever it was written. To change something at a site they need a grant like everybody else.
    pub fn reaches_every_site(&self, aim: Aim) -> bool {
        self.permissions.contains(&Permission::FacilityAll)
            || (aim != Aim::Change && self.principal.own_chart.is_some())
    }

    /// Whether rows of this site are within reach.
    pub fn reaches(&self, site: Uuid, aim: Aim) -> bool {
        self.reaches_every_site(aim) || self.principal.facilities.contains(&site)
    }

    /// Whoever is asking, as the question about a chart needs it.
    pub fn reader(&self) -> Reader<'_> {
        let every_site = self.permissions.contains(&Permission::FacilityAll);
        Reader {
            user: Uuid::try_parse(&self.principal.subject).ok(),
            own_chart: self.principal.own_chart,
            sites: (!every_site).then_some(self.principal.facilities.as_slice()),
            now: self.at,
        }
    }

    /// An entry about this request.
    pub fn entry(&self, event: Event, outcome: Outcome) -> Entry {
        let request = json!({ "requestId": self.id, "method": self.method, "path": self.path });
        let mut metadata = object(request);
        metadata.extend(object(event.metadata));
        Entry {
            actor_type: self.principal.actor.name().to_owned(),
            actor_id: self.principal.subject.clone(),
            actor_display: self.principal.name.clone(),
            action: event.action.to_owned(),
            target_type: event.target.to_owned(),
            target_id: Some(event.id).filter(|id| !id.is_empty()),
            patient_id: event.chart,
            encounter_id: None,
            facility_id: event.facility,
            purpose_of_use: Some(self.principal.purpose_of_use.clone()),
            breakglass: false,
            outcome,
            source_ip: None,
            user_agent: None,
            metadata: Some(metadata),
        }
    }
}

/// Whether a path belongs to the interface for other programs.
pub(crate) fn is_fhir(path: &str) -> bool {
    path.strip_prefix("/fhir")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(object) => object,
        _ => Map::new(),
    }
}

/// One row that somebody was shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shown {
    pub table: &'static str,
    pub id: Uuid,
    pub chart: Option<Uuid>,
}

/// The one entry about everything a request was shown, or none when that was nothing. A row that a route came across more
/// than once is one row all the same.
pub(crate) fn shown(asked: &Asked, rows: &[Shown]) -> Option<Entry> {
    let mut known = HashSet::new();
    let is_new = |row: &&Shown| known.insert((row.table, row.id));
    let rows: Vec<_> = rows.iter().filter(is_new).copied().collect();
    if rows.is_empty() {
        return None;
    }
    let named: Vec<_> = rows.iter().take(NAMED).collect();
    let targets = named.iter().map(|row| match row.chart {
        None => json!({ "type": row.table, "id": row.id }),
        Some(chart) => json!({ "type": row.table, "id": row.id, "patientId": chart }),
    });
    let mut metadata = Map::new();
    let mut say = |name: &str, what: Value| {
        metadata.insert(name.to_owned(), what);
    };
    say("targets", targets.collect());
    say("targetCount", json!(rows.len()));
    if rows.len() > named.len() {
        say("truncated", json!(rows.len() - named.len()));
    }
    let first = rows.iter().find_map(|row| row.chart);
    let same = |row: &Shown| row.chart.is_none() || row.chart == first;
    let chart = first.filter(|_| rows.iter().all(same));
    if chart.is_none() && first.is_some() {
        let mut charts: Vec<Uuid> = Vec::new();
        for chart in named.iter().filter_map(|row| row.chart) {
            if !charts.contains(&chart) {
                charts.push(chart);
            }
        }
        say("patientIds", json!(charts));
    }
    let event = Event {
        action: "phi.read",
        target: "Request",
        id: asked.id.clone(),
        chart,
        facility: None,
        metadata: metadata.into(),
    };
    Some(asked.entry(event, Outcome::Success))
}

/// The way to the audit trail for something that goes on after the request was answered, such as a
/// stream. It can be cloned and taken along.
#[derive(Clone)]
pub struct Trail {
    pub(crate) asked: Arc<Asked>,
    pub(crate) database: Database,
}

impl Trail {
    /// Writes an event down at once, by itself.
    ///
    /// # Errors
    ///
    /// When the database does not take it. Then whatever it is about must not go on.
    pub async fn note(&self, event: Event) -> Result<(), Problem> {
        self.write(&[self.asked.entry(event, Outcome::Success)])
            .await
    }

    /// Writes down that something was refused or did not work.
    ///
    /// # Errors
    ///
    /// When the database does not take it.
    pub async fn note_failure(&self, event: Event) -> Result<(), Problem> {
        self.write(&[self.asked.entry(event, Outcome::Failure)])
            .await
    }

    /// Writes into the log of the server what did not work after the answer had begun, and why.
    ///
    /// Before that an error is returned, and what is behind it gets there by itself.
    pub fn tell(&self, what: &str, why: &(dyn Error + 'static)) {
        let Asked { id, path, log, .. } = &*self.asked;
        log(&format!("{id} {path}: {what}: {}", reasons(why)));
    }

    pub(crate) async fn write(&self, entries: &[Entry]) -> Result<(), Problem> {
        let practice = self
            .database
            .practice(self.asked.principal.practice)
            .await?;
        practice.record(entries).await?;
        Ok(practice.commit().await?)
    }
}
