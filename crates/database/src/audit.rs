//! The audit log: who did what, to whose record, in an order that cannot be changed unseen.
//!
//! Each practice has one log. Its entries are numbered from 1 without gaps, and each carries a hash
//! over what it says and over the hash of the entry before it. Change an entry, leave one out or put
//! one in, and every hash from there on is wrong.
//!
//! The hash is SHA-256 over the previous hash, a line feed, and the entry as JSON. That JSON has to
//! be the same to the last character for as long as the log is kept, so its form is fixed here and
//! by the entries that are already in the databases of practices:
//!
//! - every name in [`AuditEvent`] apart from the hashes, the identifier and the two times it was
//!   stored, with null for what is absent;
//! - names in alphabetical order at every depth, by UTF-16 unit, and before them the ones that are
//!   whole numbers from 0 to 4294967294, in the order of those numbers;
//! - no spaces, and numbers as JavaScript writes them;
//! - the number of the entry as text.

use std::cmp::Ordering;

use openrunic_schema::{Instant, json};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    Error, Filter, Order, Practice,
    filter::Statement,
    hex,
    tables::{Table, records::AuditEvent},
};

/// What the first entry carries where the others have the hash of the one before.
pub const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// The part of the space of advisory locks that belongs to the audit log.
const LOCK: i32 = 0x000a_4d17;

/// Something that happened. Its number, its hash and the practice are filled in when it is added.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// What kind of actor this was: `user`, `patient`, `system`.
    pub actor_type: String,
    /// Who it was.
    pub actor_id: String,
    /// What they are called.
    pub actor_display: Option<String>,
    /// What they did, such as `patient.updated`.
    pub action: String,
    /// What kind of thing they did it to.
    pub target_type: String,
    /// Which one.
    pub target_id: Option<String>,
    /// Whose record it is.
    pub patient_id: Option<Uuid>,
    /// Which visit it belongs to.
    pub encounter_id: Option<Uuid>,
    /// At which site.
    pub facility_id: Option<Uuid>,
    /// Why they were allowed to, as an HL7 PurposeOfUse code.
    pub purpose_of_use: Option<String>,
    /// Whether they declared an emergency to get in.
    pub breakglass: bool,
    /// Whether it was done.
    pub outcome: Outcome,
    /// Where the request came from.
    pub source_ip: Option<String>,
    /// And with what program.
    pub user_agent: Option<String>,
    /// Anything else worth knowing.
    pub metadata: Option<Map<String, Value>>,
}

/// How an attempt ended.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// It was done.
    Success,
    /// It was refused, or it did not work.
    Failure,
}

/// How far a log is known to be good: the number and the hash of the last entry that was checked.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Tail {
    /// The number of the entry.
    pub seq: i64,
    /// Its hash.
    pub hash: String,
}

impl From<AuditEvent> for Tail {
    fn from(event: AuditEvent) -> Self {
        Self {
            seq: event.seq,
            hash: event.hash,
        }
    }
}

/// Where a log stops being the one that was written.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Broken {
    /// How many entries before it are good.
    pub checked: usize,
    /// The number on the entry that is not.
    pub at_seq: i64,
    /// What is wrong with it.
    pub reason: Reason,
}

/// What is wrong with an entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    /// It is from the log of another practice.
    TenantMismatch,
    /// It does not have the number that comes next, so an entry is missing or there twice.
    SeqNotContiguous,
    /// It does not follow from the entry before it.
    PrevHashMismatch,
    /// It does not say what it said when it was written.
    HashMismatch,
}

/// Follows a log, or the part of one that comes after a tail, and answers with the new tail.
///
/// # Errors
///
/// The first entry that is not what it should be.
pub fn verify(events: &[AuditEvent], after: Option<Tail>) -> Result<Option<Tail>, Broken> {
    let practice = events.first().map(|event| event.tenant_id);
    let mut tail = after;
    for (checked, event) in events.iter().enumerate() {
        let (seq, prev_hash) = next(tail.as_ref());
        let reason = if Some(event.tenant_id) != practice {
            Reason::TenantMismatch
        } else if event.seq != seq {
            Reason::SeqNotContiguous
        } else if event.prev_hash != prev_hash {
            Reason::PrevHashMismatch
        } else if event.hash != hash(event) {
            Reason::HashMismatch
        } else {
            tail = Some(Tail {
                seq,
                hash: event.hash.clone(),
            });
            continue;
        };
        return Err(Broken {
            checked,
            at_seq: event.seq,
            reason,
        });
    }
    Ok(tail)
}

/// The number of the entry that comes after a tail, and the hash it has to carry on from.
fn next(tail: Option<&Tail>) -> (i64, &str) {
    tail.map_or((1, GENESIS), |tail| {
        (tail.seq.saturating_add(1), &tail.hash)
    })
}

/// The hash an entry has to have.
#[must_use]
pub fn hash(event: &AuditEvent) -> String {
    let says = canonical(&serde_json::json!({
        "action": event.action,
        "actorDisplay": event.actor_display,
        "actorId": event.actor_id,
        "actorType": event.actor_type,
        "breakglass": event.breakglass,
        "encounterId": event.encounter_id,
        "facilityId": event.facility_id,
        "metadata": event.metadata,
        "occurredAt": event.occurred_at,
        "outcome": event.outcome,
        "patientId": event.patient_id,
        "purposeOfUse": event.purpose_of_use,
        "seq": event.seq.to_string(),
        "sourceIp": event.source_ip,
        "targetId": event.target_id,
        "targetType": event.target_type,
        "tenantId": event.tenant_id,
        "userAgent": event.user_agent,
    }));
    let digest = Sha256::new()
        .chain_update(&event.prev_hash)
        .chain_update("\n")
        .chain_update(says)
        .finalize();
    hex(&digest)
}

/// A value as the one JSON text that every writer of it agrees on.
fn canonical(value: &Value) -> Vec<u8> {
    // A value has text for names everywhere, which is the only thing that can fail.
    json::write(&sorted(value)).unwrap_or_default()
}

fn sorted(value: &Value) -> Value {
    match value {
        Value::Array(items) => items.iter().map(sorted).collect(),
        Value::Object(fields) => {
            let mut fields: Vec<_> = fields.iter().collect();
            fields.sort_by(|(a, _), (b, _)| in_order(a, b));
            let fields = fields
                .into_iter()
                .map(|(name, value)| (name.clone(), sorted(value)));
            Value::Object(fields.collect())
        }
        other => other.clone(),
    }
}

fn in_order(a: &str, b: &str) -> Ordering {
    match (position(a), position(b)) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => a.encode_utf16().cmp(b.encode_utf16()),
    }
}

/// A name that is a whole number, which goes before the others whatever order they were added in.
fn position(name: &str) -> Option<u32> {
    let number = name.parse::<u32>().ok()?;
    (number != u32::MAX && number.to_string() == name).then_some(number)
}

impl Practice {
    /// Adds entries to the audit log of this practice, in the same transaction as what they are
    /// about. Either everything is kept or nothing.
    ///
    /// Whoever adds some waits for the others who are doing so, because an entry can only be hashed
    /// once the one before it is certain. So this is the last thing to do before
    /// [`commit`](Self::commit), with all of them at once.
    ///
    /// # Errors
    ///
    /// When the database refuses an entry or cannot be reached.
    pub async fn record<'a>(
        &self,
        entries: impl IntoIterator<Item = &'a Entry>,
    ) -> Result<Vec<AuditEvent>, Error> {
        let entries: Vec<_> = entries.into_iter().collect();
        if entries.is_empty() {
            return Ok(Vec::new());
        }
        let mut lock = Statement::new(format!("SELECT (pg_advisory_xact_lock({LOCK}, hashtext("));
        lock.value(Some(self.id().to_string()))
            .push(")) IS NULL)::text");
        self.rows::<Value>(&lock).await?;

        let all = Filter::default();
        let last: Option<AuditEvent> = self.list(&all, &[Order::Falling("seq")], 0..1).await?.pop();
        let new = entries
            .into_iter()
            .map(|entry| (entry, Uuid::now_v7(), Instant::now()));
        self.follow(last.map(Tail::from), new).await
    }

    /// Adds the entries that come after a tail, each with its identifier and with when it was
    /// written.
    pub(crate) async fn follow<'a>(
        &self,
        mut tail: Option<Tail>,
        entries: impl IntoIterator<Item = (&'a Entry, Uuid, Instant)>,
    ) -> Result<Vec<AuditEvent>, Error> {
        let events: Vec<_> = entries
            .into_iter()
            .map(|(entry, id, at)| {
                let event = event(self.id(), tail.as_ref(), entry, id, at);
                tail = Some(event.clone().into());
                event
            })
            .collect();
        self.add_all(AuditEvent::NAME, AuditEvent::PRACTICE, &events)
            .await?;
        Ok(events)
    }
}

/// The entry that comes after a tail.
fn event(practice: Uuid, tail: Option<&Tail>, entry: &Entry, id: Uuid, at: Instant) -> AuditEvent {
    let (seq, prev_hash) = next(tail);
    let mut event = AuditEvent {
        id,
        tenant_id: practice,
        seq,
        occurred_at: at,
        actor_type: entry.actor_type.clone(),
        actor_id: entry.actor_id.clone(),
        actor_display: entry.actor_display.clone(),
        action: entry.action.clone(),
        target_type: entry.target_type.clone(),
        target_id: entry.target_id.clone(),
        patient_id: entry.patient_id,
        encounter_id: entry.encounter_id,
        facility_id: entry.facility_id,
        purpose_of_use: entry.purpose_of_use.clone(),
        breakglass: entry.breakglass,
        outcome: match entry.outcome {
            Outcome::Success => "success".to_owned(),
            Outcome::Failure => "failure".to_owned(),
        },
        source_ip: entry.source_ip.clone(),
        user_agent: entry.user_agent.clone(),
        metadata: entry.metadata.clone().map(Value::Object),
        prev_hash: prev_hash.to_owned(),
        hash: String::new(),
        created_at: at,
        updated_at: at,
    };
    event.hash = hash(&event);
    event
}
