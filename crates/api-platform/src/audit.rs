//! The audit trail: who did what and when, and whether anybody has changed it since.
//!
//! It is only ever read here. The entries are written along with whatever they are about, and an
//! address to add one or to take one away would make all of them worth nothing.

use std::{sync::Arc, time::Duration};

use openrunic_api_core::{
    About, AuditLog, Caller, Direction, Event, Flag, Id, Json, Method, Page, Paging, Permission,
    Problem, Query, Route, Shared, needs,
};
use openrunic_database::{
    Filter,
    audit::{self, Broken, Outcome, Reason, Tail, verify},
    tables::records::AuditEvent,
};
use openrunic_schema::{Instant, Issue};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::path;

/// How many entries one request checks at most. The trail never stops growing, and somebody is waiting for the
/// answer.
pub const CHECKED: u32 = 1_000_000;

/// How far a check of the trail goes, for a server that can take more than the usual number or less. It
/// is given to the route with [`Route::with`].
#[derive(Clone, Copy, Debug)]
pub struct Reach {
    /// How many entries are in memory at one time.
    pub at_once: u32,
    /// How many are checked at most.
    pub most: u32,
}

/// How long a check may take.
const LONGEST: Duration = Duration::from_secs(120);

/// Which entries to list.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// About this patient.
    pub patient_id: Option<Uuid>,
    /// By this person or program.
    #[schemars(length(min = 1, max = 128))]
    pub actor_id: Option<String>,
    /// That this was done, such as `patient.updated`.
    #[schemars(length(min = 1, max = 128))]
    pub action: Option<String>,
    /// To something of this kind.
    #[schemars(length(min = 1, max = 64))]
    pub target_type: Option<String>,
    /// To this very thing.
    #[schemars(length(min = 1, max = 128))]
    pub target_id: Option<String>,
    /// Whether it worked.
    #[schemars(with = "Option<String>", extend("enum" = ["success", "failure"]))]
    pub outcome: Option<Outcome>,
    /// Whether somebody looked at a chart without being part of the care team.
    pub breakglass: Option<Flag>,
    /// By somebody who was there for this, as an HL7 PurposeOfUse code such as `TREAT`.
    #[schemars(length(min = 1, max = 64))]
    pub purpose_of_use: Option<String>,
    /// From this moment on.
    pub from: Option<Instant>,
    /// Up to this moment, but not at it.
    pub to: Option<Instant>,
    /// With this number in the trail or a smaller one. Reading the trail is written down in it as well, so whoever
    /// reads it page by page gives the number of the newest entry here. Each entry is on one page then.
    pub up_to_seq: Option<i64>,
    /// What to sort by.
    #[serde(default)]
    pub sort: AuditSort,
    /// Which way. The newest come first unless something else is asked for.
    #[serde(default = "newest_first")]
    pub order: Direction,
}

const fn newest_first() -> Direction {
    Direction::Desc
}

impl Default for AuditQuery {
    fn default() -> Self {
        Self {
            paging: Paging::default(),
            patient_id: None,
            actor_id: None,
            action: None,
            target_type: None,
            target_id: None,
            outcome: None,
            breakglass: None,
            purpose_of_use: None,
            from: None,
            to: None,
            up_to_seq: None,
            sort: AuditSort::default(),
            order: newest_first(),
        }
    }
}

/// What the audit trail can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AuditSort {
    /// By when it happened.
    #[default]
    OccurredAt,
    /// By its number in the trail, which is the order it was written down in.
    Seq,
}

/// One entry of the audit trail.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEventAnswer {
    /// Its identifier.
    pub id: Uuid,
    /// Its number in the trail. It is text, because it can become larger than what many programs still
    /// count exactly.
    pub seq: String,
    /// When it happened.
    pub occurred_at: Instant,
    /// Whether it was a member of staff, a patient or a program.
    pub actor_type: String,
    /// Who it was.
    pub actor_id: String,
    /// What they were called then.
    pub actor_display: Option<String>,
    /// What was done, such as `patient.updated`.
    pub action: String,
    /// What kind of thing it was done to.
    pub target_type: String,
    /// Which one.
    pub target_id: Option<String>,
    /// Whose chart it belongs to.
    pub patient_id: Option<Uuid>,
    /// The visit it belongs to.
    pub encounter_id: Option<Uuid>,
    /// The facility it belongs to.
    pub facility_id: Option<Uuid>,
    /// What they were there for, such as treatment or payment.
    pub purpose_of_use: Option<String>,
    /// Whether they looked at a chart without being part of the care team.
    pub breakglass: bool,
    /// Whether it worked: `success` or `failure`.
    pub outcome: String,
    /// The address the request came from.
    pub source_ip: Option<String>,
    /// The program it was made with.
    pub user_agent: Option<String>,
    /// What else there is to say about it, such as the fields that were changed, a record number, an amount or the reason
    /// that somebody gave for an emergency.
    pub metadata: Option<Map<String, Value>>,
    /// The hash of the entry before it.
    pub prev_hash: String,
    /// Its own hash, which the next entry repeats.
    pub hash: String,
}

impl From<AuditEvent> for AuditEventAnswer {
    fn from(row: AuditEvent) -> Self {
        Self {
            id: row.id,
            seq: row.seq.to_string(),
            occurred_at: row.occurred_at,
            actor_type: row.actor_type,
            actor_id: row.actor_id,
            actor_display: row.actor_display,
            action: row.action,
            target_type: row.target_type,
            target_id: row.target_id,
            patient_id: row.patient_id,
            encounter_id: row.encounter_id,
            facility_id: row.facility_id,
            purpose_of_use: row.purpose_of_use,
            breakglass: row.breakglass,
            outcome: row.outcome,
            source_ip: row.source_ip,
            user_agent: row.user_agent,
            metadata: match row.metadata {
                Some(Value::Object(metadata)) => Some(metadata),
                _ => None,
            },
            prev_hash: row.prev_hash,
            hash: row.hash,
        }
    }
}

/// Where a check of the audit trail begins: after the last entry of an earlier check, or with the first one of all.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationQuery {
    /// The `tailSeq` of the earlier check.
    #[schemars(range(min = 1))]
    pub after_seq: Option<i64>,
    /// Its `tailHash`, which belongs to that number.
    #[schemars(length(min = 64, max = 64))]
    pub after_hash: Option<String>,
}

/// What a check of the audit trail found.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationAnswer {
    /// Whether every entry that was checked says what it said when it was written, and none is missing
    /// between them.
    pub valid: bool,
    /// Whether the check went on to the end of the trail. It stops at an entry that is wrong, and after
    /// the greatest number that one request checks.
    pub complete: bool,
    /// How many entries were in order.
    pub checked: usize,
    /// The number of the last one, when all of them were. A later check that ends at a lower number says
    /// that entries were taken away from the end.
    pub tail_seq: Option<String>,
    /// The hash of that one. With the two of them another check goes on from there.
    pub tail_hash: Option<String>,
    /// The number of the first one that is not.
    pub broken_at_seq: Option<String>,
    /// What is wrong with it, such as `hash-mismatch`.
    pub reason: Option<String>,
    /// Whether it was written down that somebody checked. When it was not, the answer is right all the
    /// same, and there is no trace of it.
    pub recorded: bool,
}

pub(crate) fn routes() -> Vec<Route> {
    vec![
        Route::new(
            Method::GET,
            path::AUDIT,
            needs(Permission::AuditRead, list),
            About {
                operation: "listAuditEvents",
                tag: "audit",
                summary: "Query the audit log.",
                description: "Newest first by default. `from` is inclusive and `to` exclusive on \
                    `occurredAt`. `seq` is a decimal string, not a number. Reading this log is itself \
                    an access to patient data and is itself audited, so the log grows between two \
                    pages. To read on without meeting an event twice, sort by `seq` and give the `seq` \
                    of the first event as `upToSeq`, which is inclusive.",
                answers: &[(200, "One page of audit events.")],
            },
        ),
        Route::new(
            Method::GET,
            path::VERIFICATION,
            needs(Permission::AuditRead, check),
            About {
                operation: "verifyAuditChain",
                tag: "audit",
                summary: "Verify this organisation's audit chain.",
                description: "Walks the chain from its genesis event and reports whether it is intact, \
                    how many events were checked, and where the first break is. Any edit or deletion of \
                    a past row invalidates every hash after it, so the reported sequence number is \
                    where tampering began rather than where it was noticed. One request checks \
                    1,000,000 events at most, and `complete` says whether it came to the end. The next \
                    one goes on from there with `tailSeq` as `afterSeq` and `tailHash` as `afterHash`. \
                    Keep the two: a later check from there says when that event or one after it is gone \
                    or was changed. The checks and quality reports of an organisation are made one \
                    after the other.",
                answers: &[(200, "The verification report.")],
            },
        )
        .with(Arc::new(Reach {
            at_once: 10_000,
            most: CHECKED,
        }))
        .says(409, "Another check or quality report of this organisation is still being made.")
        .may_take(LONGEST),
        Route::new(
            Method::GET,
            path::audit_event("{id}"),
            needs(Permission::AuditRead, read),
            About {
                operation: "readAuditEvent",
                tag: "audit",
                summary: "Read one audit event.",
                description: "",
                answers: &[(200, "The audit event.")],
            },
        )
        .id_is("Audit event id (UUIDv7)."),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<AuditQuery>,
) -> Result<Json<Page<AuditEventAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("actorId", query.actor_id)
        .maybe_is("action", query.action)
        .maybe_is("targetType", query.target_type)
        .maybe_is("targetId", query.target_id)
        .maybe_is("outcome", query.outcome)
        .maybe_is("breakglass", query.breakglass)
        .maybe_is("purposeOfUse", query.purpose_of_use)
        .within("occurredAt", query.from, query.to)
        // The range ends before its second number.
        .within(
            "seq",
            None::<i64>,
            query.up_to_seq.map(|seq| seq.saturating_add(1)),
        );
    let order = query.order.of(match query.sort {
        AuditSort::OccurredAt => "occurredAt",
        AuditSort::Seq => "seq",
    });
    let mut log = caller.audit_log()?;
    let page = log.list(&filter, &[order], query.paging).await?;
    Ok(Json(page.map(AuditEventAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<AuditEventAnswer>, Problem> {
    Ok(Json(caller.audit_log()?.read(id).await?.into()))
}

/// Checks the trail, and writes down that somebody did.
///
/// A trail that was changed is a finding and not a mistake of whoever asked, so the answer is 200 either
/// way. And the finding is told even when it cannot be written down: a trail that somebody has broken so
/// far that nothing can be added to it is the one that most needs to be reported.
async fn check(
    caller: &mut Caller,
    Query(query): Query<VerificationQuery>,
    reach: Shared<Reach>,
) -> Result<Json<VerificationAnswer>, Problem> {
    let after = match (query.after_seq, query.after_hash) {
        (None, None) => None,
        (Some(seq), Some(hash)) => Some(Tail { seq, hash }),
        (seq, _) => {
            let missing = if seq.is_none() {
                "afterSeq"
            } else {
                "afterHash"
            };
            let missing = Issue {
                path: missing.to_owned(),
                message: "is missing".to_owned(),
            };
            let sentence = "`afterSeq` and `afterHash` are given together or not at all.";
            return Err(Problem::validation(sentence, vec![missing]));
        }
    };
    // It has a connection to the database for as long as it takes, and there are only a few for everybody.
    caller.take_turn(caller.principal().practice).await?;
    let (checked, end) = walk(&mut caller.audit_log()?, &reach, after).await?;
    // With exactly as many entries as one request checks, nobody has looked whether there are more.
    let complete = end.is_ok() && checked < reach.most as usize;
    let mut found = VerificationAnswer {
        valid: end.is_ok(),
        complete,
        checked,
        tail_seq: None,
        tail_hash: None,
        broken_at_seq: None,
        reason: None,
        recorded: false,
    };
    let mut metadata = match end {
        Ok(tail) => {
            let tail = tail.map(|tail| (tail.seq.to_string(), tail.hash));
            (found.tail_seq, found.tail_hash) = tail.unzip();
            json!({
                "valid": true,
                "complete": complete,
                "checked": checked,
                "tailSeq": found.tail_seq,
            })
        }
        Err(broken) => {
            let reason = json!(broken.reason);
            found.broken_at_seq = Some(broken.at_seq.to_string());
            found.reason = reason.as_str().map(str::to_owned);
            json!({
                "valid": false,
                "checked": checked,
                "brokenAtSeq": found.broken_at_seq,
                "reason": reason,
            })
        }
    };
    // What stands before that was not looked at.
    if let (Some(seq), Some(metadata)) = (query.after_seq, metadata.as_object_mut()) {
        metadata.insert("afterSeq".to_owned(), json!(seq.to_string()));
    }
    let event = Event {
        action: "audit.verified",
        target: "AuditChain",
        id: String::new(),
        chart: None,
        facility: None,
        metadata,
    };
    let trail = caller.trail();
    match trail.note(event).await {
        Ok(()) => found.recorded = true,
        Err(why) => trail.tell(
            "nobody could write down that the audit trail was checked",
            &why,
        ),
    }
    Ok(Json(found))
}

/// Goes through the trail, one part after the other. It says how many entries are in order, and which is
/// the last of them or what is wrong with the next one.
///
/// When it goes on after an entry, that one has to be there still and to say what it said.
async fn walk(
    log: &mut AuditLog<'_>,
    reach: &Reach,
    after: Option<Tail>,
) -> Result<(usize, Result<Option<Tail>, Broken>), Problem> {
    let Reach { at_once, most } = *reach;
    if let Some(Tail { seq, hash }) = &after {
        let there = log.chain_after(seq.saturating_sub(1), 1).await?;
        let there = there.first().filter(|entry| entry.seq == *seq);
        let reason = match there {
            None => Some(Reason::SeqNotContiguous),
            // Whoever changes what it says may leave the hash that stands beside it as it was.
            Some(entry) if [&entry.hash, &audit::hash(entry)] != [hash, hash] => {
                Some(Reason::HashMismatch)
            }
            Some(_) => None,
        };
        if let Some(reason) = reason {
            let broken = Broken {
                checked: 0,
                at_seq: *seq,
                reason,
            };
            return Ok((0, Err(broken)));
        }
    }
    let (mut checked, mut tail) = (0, after);
    for from in (0..most).step_by(at_once as usize) {
        let part = at_once.min(most - from);
        let entries = match &tail {
            // An entry with a number below the first one belongs to this part, and is wrong.
            None => log.chain(0..part).await?,
            Some(Tail { seq, .. }) => log.chain_after(*seq, part).await?,
        };
        if entries.is_empty() {
            break;
        }
        match verify(&entries, tail) {
            Ok(last) => tail = last,
            Err(broken) => return Ok((checked + broken.checked, Err(broken))),
        }
        checked += entries.len();
    }
    Ok((checked, Ok(tail)))
}
