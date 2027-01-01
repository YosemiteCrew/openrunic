//! Everything a practice has, or everything about its patients, for another program.
//!
//! FHIR calls this a bulk export. A program asks for one, is told where to look for it, and finds a list of files
//! there: one for each kind of resource, with a resource on each line. An export is ready here before the
//! program hears where it is, and it stays in the memory of this server until newer ones need its place. After
//! that, or once the server has been started anew, the program has to ask for another.
//!
//! One is made at a time. Each needs a connection to the database and a good part of the memory for as long as it
//! takes, and there has to be enough of both for everybody else.
//!
//! No other request hands over every chart at once. So it takes the permission for all sites, a token that is
//! not for one patient, and for each kind of resource whatever a search for it takes. Who looks after whom is
//! not asked, because nobody looks after everybody. What was handed over is written down twice: when an
//! export is made, and when a file of it is fetched.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use openrunic_api_core::{
    Caller, Described, Event, Method, Paging, Permission, Problem, Purpose, Response, Route,
    Shared,
    axum::{
        body::Bytes,
        extract::{FromRequestParts, Path},
        http::{StatusCode, header::CONTENT_LOCATION, request::Parts},
        response::IntoResponse,
    },
    content,
    limits::Chart,
    needs,
    openapi::Operation,
    scope::{Interaction, grant_but_for_a_condition, granted},
};
use openrunic_database::Filter;
use openrunic_fhir::{Issue, IssueCode, Severity, operation_outcome};
use openrunic_schema::{Instant, has_format, json};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use url::form_urlencoded;
use uuid::Uuid;

use crate::{
    here::Here,
    path,
    resource::{Records, Served},
    search::refuse,
    serve::permits,
};

/// How many rows are read at a time.
pub const AT_A_TIME: u32 = 500;

/// How many resources of a kind an export has at most, because all of them are in the memory of this server
/// until they have been fetched. A program that gets fewer than there are is told.
pub const AT_MOST: usize = 50_000;

/// How many bytes of resources there is room for, in the exports that are kept and the one that is being made. It
/// is a quarter of the memory that a server usually has, because everybody's work has to fit in there as well.
pub const ROOM: usize = 256 * MIB;

/// How many bytes are a mebibyte.
const MIB: usize = 1024 * 1024;

/// How many exports are kept. The oldest makes room for the next.
const KEPT: usize = 8;

/// How many reasons for what is missing the audit trail has of each kind. It names as many records of a request.
const NAMED: usize = 500;

/// How long it may take to go through everything.
const LONGEST: Duration = Duration::from_secs(10 * 60);

/// How long a change can be under way before others see it.
const UNDER_WAY: Duration = Duration::from_secs(5 * 60);

/// What an export gives besides resources: what is missing from it, and why.
const OUTCOME: &str = "OperationOutcome";

/// Which parameters it takes.
const KINDS: &str = "_type";
const SINCE: &str = "_since";

/// The operations that the capability statement names: with which kind of resource, or with none when it
/// is one of the server as a whole, then what it is called and where it is defined.
pub(crate) const OPERATIONS: &[(Option<&str>, &str, &str)] = &[
    (
        None,
        "export",
        "http://hl7.org/fhir/uv/bulkdata/OperationDefinition/export",
    ),
    (
        Some("Patient"),
        "export",
        "http://hl7.org/fhir/uv/bulkdata/OperationDefinition/patient-export",
    ),
];

/// Where an export is asked for, looked at, fetched and given up.
///
/// It is of these kinds of resource, reads so many rows at a time, and has at most so many of a kind and so many
/// bytes. What a server gives it are [`RESOURCES`](crate::RESOURCES), [`AT_A_TIME`], [`AT_MOST`] and [`ROOM`].
#[must_use]
pub fn routes(
    resources: &'static [Served],
    at_a_time: u32,
    at_most: usize,
    room: usize,
) -> Vec<Route> {
    let exports = Arc::new(Exports {
        resources,
        at_a_time,
        at_most,
        room,
        turn: Uuid::now_v7(),
        kept: Mutex::default(),
    });
    let all = Permission::FacilityAll;
    let status = path::export_status("{id}");
    let file = path::export_file("{id}", "{kind}");
    let everything = Route::unlisted(Method::GET, path::EXPORT, needs(all, everything));
    let patients = Route::unlisted(Method::GET, path::PATIENT_EXPORT, needs(all, patients));
    let routes = [
        everything.may_take(LONGEST),
        patients.may_take(LONGEST),
        Route::unlisted(Method::GET, status.clone(), needs(all, look_at)),
        Route::unlisted(Method::GET, file, needs(all, fetch)),
        Route::unlisted(Method::DELETE, status, needs(all, give_up)),
    ];
    let routes = routes.into_iter();
    routes
        .map(|route| route.with(Arc::clone(&exports)))
        .collect()
}

/// What an export has, and where to fetch it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    /// Whatever had changed by then is in it. The next export asks for what has changed since.
    pub transaction_time: Instant,
    /// The address it was asked for at.
    pub request: String,
    /// Whether the files are only for somebody with a token. They always are.
    pub requires_access_token: bool,
    /// A file for each kind of resource. A kind that there is nothing of has none.
    pub output: Vec<File>,
    /// What is missing from it and why. Without any it is complete.
    pub error: Vec<File>,
}

/// One file of an export.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct File {
    /// Which kind of resource is in it.
    #[serde(rename = "type")]
    pub kind: String,
    /// Where it is fetched.
    pub url: String,
    /// How many there are, each on a line of its own.
    pub count: usize,
}

/// What an export is of.
#[derive(Clone, Copy)]
enum Level {
    Practice,
    Patients,
}

impl Level {
    /// Where it is asked for.
    const fn address(self) -> &'static str {
        match self {
            Self::Practice => path::EXPORT,
            Self::Patients => path::PATIENT_EXPORT,
        }
    }

    /// Whether this kind of resource is part of it.
    ///
    /// FHIR has a list of what belongs to a patient. It is what belongs to a chart here, and the record of
    /// who did what to it. A patient who signs in is not shown that one, which is why it says of itself that it
    /// is for the staff.
    fn has(self, served: &Served) -> bool {
        match self {
            Self::Practice => true,
            Self::Patients => {
                served.kind == "Provenance" || !matches!(served.chart, Chart::Shared | Chart::Staff)
            }
        }
    }
}

/// How somebody asked for an export.
struct Asked {
    here: Here,
    /// The address, as it was sent, without the server.
    address: String,
    /// What was sent after the question mark.
    query: String,
    /// Whether they do something else in the meantime and come back for it.
    comes_back: bool,
}

impl Described for Asked {
    fn describe(_: &mut Operation) {}
}

impl<S: Send + Sync> FromRequestParts<S> for Asked {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Problem> {
        let here = Here::from_request_parts(parts, state).await?;
        let address = parts.uri.path_and_query().map(ToString::to_string);
        let mut preferences = parts.headers.get_all("prefer").iter();
        Ok(Self {
            here,
            address: address.unwrap_or_default(),
            query: parts.uri.query().unwrap_or_default().to_owned(),
            comes_back: preferences.any(|preference| {
                let preference = preference.to_str();
                preference.is_ok_and(|preference| preference.contains("respond-async"))
            }),
        })
    }
}

/// What an export is narrowed to.
struct Wanted {
    /// Kinds of resource, or none for all of them.
    kinds: Vec<String>,
    /// Only what has changed since then.
    since: Option<Instant>,
}

impl Wanted {
    /// Reads what was sent after the question mark. As with a search, nothing in it is ignored.
    fn read(query: &str) -> Result<Self, Problem> {
        let sent: Vec<(String, String)> = form_urlencoded::parse(query.as_bytes())
            .into_owned()
            .collect();
        let all = |name| {
            let sent = sent.iter().filter(move |(other, _)| other == name);
            sent.map(|(_, value)| value.as_str())
        };
        let is_known = |name: &str| [KINDS, SINCE].contains(&name);
        let unknown = "not a supported search parameter";
        refuse(&sent, "not-supported", unknown, |name, _| !is_known(name))?;
        // A list of kinds may come in several parts, and there is only one moment.
        let is_twice = all(SINCE).count() > 1;
        refuse(&sent, "not-supported", "sent more than once", |name, _| {
            name == SINCE && is_twice
        })?;
        let kinds: Vec<_> = all(KINDS)
            .flat_map(|kinds| kinds.split(',').map(str::trim))
            .filter(|kind| !kind.is_empty())
            .map(str::to_owned)
            .collect();
        // Whoever asks for kinds and names none has made a mistake, and all of them is not what they meant.
        refuse(&sent, "invalid", "present but empty", |name, value| {
            value.is_empty() || name == KINDS && kinds.is_empty()
        })?;
        let since = all(SINCE).next().map(|text| {
            let is_one = has_format("date-time", text.trim());
            let moment = text.trim().parse().ok().filter(|_| is_one);
            moment.ok_or_else(|| {
                Problem::malformed("_since is not an instant.")
                    .at(SINCE, format!("could not read {text} as an instant"))
            })
        });
        Ok(Self {
            kinds,
            since: since.transpose()?,
        })
    }
}

/// Several names in a sentence.
fn list(names: Vec<impl AsRef<str>>) -> String {
    let names: Vec<_> = names.iter().map(AsRef::as_ref).collect();
    names.join(", ")
}

/// Resources, each on a line of its own.
#[derive(Default)]
struct Lines {
    text: Vec<u8>,
    count: usize,
}

impl Lines {
    fn add(&mut self, resource: &Value) -> Result<(), Problem> {
        if self.count > 0 {
            self.text.push(b'\n');
        }
        self.text.append(&mut json::write(resource)?);
        self.count += 1;
        Ok(())
    }
}

/// What an export has of one kind of resource.
struct Collected {
    kind: &'static str,
    lines: Lines,
    /// How many rows the practice has.
    total: u64,
    /// Whether there were more than an export may have.
    is_cut: bool,
    /// Why rows that cannot be a resource are none.
    withheld: Vec<String>,
}

impl Collected {
    /// Whether something is missing that a program would take to be there.
    fn is_short(&self) -> bool {
        self.is_cut || !self.withheld.is_empty()
    }

    /// What is missing and why, for the program.
    fn outcome(&self, exports: &Exports) -> Value {
        let issue = |code, diagnostics| Issue {
            severity: Severity::Warning,
            code,
            diagnostics,
            expression: vec![self.kind.to_owned()],
        };
        let mut issues = Vec::new();
        if self.is_cut {
            let (kind, total) = (self.kind, self.total);
            let (at_most, room) = (exports.at_most, exports.room / MIB);
            let said = format!(
                "This server exports at most {at_most} resources of a type and {room} MiB in one job, and there \
                 are {total} of {kind}. None of the others is in this export, whether it has changed or not. \
                 Fewer types at a time leave more room for each."
            );
            issues.push(issue(IssueCode::TooCostly, said));
        }
        let withheld = self.withheld.iter();
        issues.extend(withheld.map(|reason| issue(IssueCode::Incomplete, reason.clone())));
        operation_outcome(&issues)
    }

    /// The same for the audit trail.
    fn shortfall(&self) -> Map<String, Value> {
        let mut said = Map::from_iter([
            ("type".to_owned(), self.kind.into()),
            ("exported".to_owned(), self.lines.count.into()),
            ("total".to_owned(), self.total.into()),
        ]);
        if !self.withheld.is_empty() {
            let named = self.withheld.iter().take(NAMED);
            said.insert("withheld".to_owned(), named.cloned().collect());
        }
        if self.withheld.len() > NAMED {
            said.insert("withheldCount".to_owned(), self.withheld.len().into());
        }
        said
    }
}

/// Says that a kind is missing because the scope for it has a condition.
fn not_without_its_condition(kind: &str) -> Value {
    let said = format!(
        "No {kind} is in this export. The scope for it is limited by a condition, and this server does not support \
         that yet."
    );
    operation_outcome(&[Issue {
        severity: Severity::Warning,
        code: IssueCode::NotSupported,
        diagnostics: said,
        expression: vec![kind.to_owned()],
    }])
}

/// Whether a resource has changed since then. One that does not say when it did may have, and a program is
/// better off with a resource that it has already than without one.
fn has_changed(resource: &Value, since: Instant) -> bool {
    let changed = resource.pointer("/meta/lastUpdated");
    let changed = changed.and_then(Value::as_str);
    let changed = changed.and_then(|changed| changed.parse::<Instant>().ok());
    changed.is_none_or(|changed| changed >= since)
}

/// An export, for as long as it is kept.
struct Export {
    id: Uuid,
    /// Whose it is.
    practice: Uuid,
    subject: String,
    level: Level,
    /// Which kinds of resource it has something of, or says something about.
    about: Vec<&'static str>,
    transaction_time: Instant,
    /// The address it was asked for at.
    request: String,
    files: Vec<Written>,
}

impl Export {
    /// How many bytes its files have.
    fn size(&self) -> usize {
        self.files.iter().map(|file| file.text.len()).sum()
    }
}

/// One file of it.
struct Written {
    kind: &'static str,
    text: Bytes,
    count: usize,
}

/// The exports that have been made, and how big one may be.
struct Exports {
    resources: &'static [Served],
    at_a_time: u32,
    at_most: usize,
    room: usize,
    /// What whoever makes one takes a turn with.
    turn: Uuid,
    kept: Mutex<VecDeque<Arc<Export>>>,
}

impl Exports {
    /// Which kinds of resource this caller may have of it: those that they could search for.
    fn open_to(&self, caller: &Caller, level: Level) -> Vec<&'static Served> {
        self.where_scopes(caller, level, |scopes, kind| {
            granted(scopes, kind, Interaction::Search).is_some()
        })
    }

    /// The kinds that would be open to them if their scope had no condition.
    fn left_out(&self, caller: &Caller, level: Level) -> Vec<&'static Served> {
        self.where_scopes(caller, level, |scopes, kind| {
            grant_but_for_a_condition(scopes, kind, Interaction::Search)
        })
    }

    /// The kinds that there are at a level and that the role of whoever asks may see, where their scopes say so.
    fn where_scopes(
        &self,
        caller: &Caller,
        level: Level,
        say: impl Fn(&[String], &str) -> bool,
    ) -> Vec<&'static Served> {
        let scopes = &caller.principal().scopes;
        let is_one = |served: &&Served| {
            level.has(served) && caller.may(served.needs) && say(scopes, served.kind)
        };
        self.resources.iter().filter(is_one).collect()
    }

    /// The same without those that nobody asked for, in the order in which they are served.
    fn wanted(
        &self,
        caller: &mut Caller,
        level: Level,
        kinds: &[String],
    ) -> Result<Vec<&'static Served>, Problem> {
        let is_served = |kind: &&String| self.resources.iter().any(|served| served.kind == **kind);
        let unknown = kinds.iter().filter(|kind| !is_served(kind));
        let issues: Vec<_> = unknown
            .map(|kind| openrunic_schema::Issue {
                path: KINDS.to_owned(),
                message: format!("unsupported type {kind}"),
            })
            .collect();
        if !issues.is_empty() {
            let refused = Problem::malformed("This server does not export that.");
            return Err(refused.with(issues).coded("not-supported"));
        }
        let mut open = self.open_to(caller, level);
        let is_open = |kind: &&String| open.iter().any(|served| served.kind == **kind);
        let closed: Vec<_> = kinds.iter().filter(|kind| !is_open(kind)).collect();
        if !closed.is_empty() {
            let why = json!({ "reason": "bulk export of a type without a grant", "types": closed });
            let detail = format!(
                "This request may not export {}. A type is exportable only where the token holds a search \
                 scope for it, the role holds its permission, and - at the patient level - the type is in \
                 the Patient compartment.",
                list(closed)
            );
            return Err(caller.turn_away(why, &detail));
        }
        if !kinds.is_empty() {
            open.retain(|served| kinds.iter().any(|kind| kind == served.kind));
        }
        Ok(open)
    }

    /// Reads all there is of a kind of resource, or all that has changed since then, until there is no more room
    /// beside what has been made of the export already.
    ///
    /// Each page goes on below the last row of the one before. So nothing is left out and nothing comes twice,
    /// whatever others change while this goes on. What they add has a higher identifier and is in the next export.
    async fn collect(
        &self,
        served: &Served,
        since: Option<Instant>,
        made: usize,
        records: &mut Records<'_>,
    ) -> Result<Collected, Problem> {
        let mut collected = Collected {
            kind: served.kind,
            lines: Lines::default(),
            total: 0,
            is_cut: false,
            withheld: Vec::new(),
        };
        let page = Paging {
            page_size: self.at_a_time,
            ..Paging::default()
        };
        let mut left = Filter::default();
        let (mut looked_at, mut read) = (0, 0);
        loop {
            let found = served.find(records, left, page).await?;
            collected.total = read + found.total;
            // A row that cannot be a resource has been read all the same.
            let rows = (found.resources.len() + found.withheld.len()) as u64;
            read += rows;
            // The reasons come first, because this ends in the middle of a page when an export may have no more.
            let reasons = found.withheld.into_iter().map(|issue| issue.diagnostics);
            collected.withheld.extend(reasons);
            if collected.withheld.len() > self.at_most {
                collected.is_cut = true;
                return Ok(collected);
            }
            for resource in &found.resources {
                if looked_at == self.at_most || !self.fits(made + collected.lines.text.len()) {
                    collected.is_cut = true;
                    return Ok(collected);
                }
                looked_at += 1;
                if since.is_none_or(|since| has_changed(resource, since)) {
                    collected.lines.add(resource)?;
                }
            }
            // Only the last page has room left on it. How many there are is no sign of the end, because others can
            // have taken some away before they were counted.
            if rows < u64::from(self.at_a_time) {
                return Ok(collected);
            }
            left = Filter::default().within("id", None::<Uuid>, found.last);
        }
    }

    fn kept(&self) -> MutexGuard<'_, VecDeque<Arc<Export>>> {
        // Nothing here is ever half done, so what somebody left who stopped in the middle is as good as any.
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether there is room for another resource beside this many bytes of the export that is being made. The
    /// oldest of those that are kept make room for it, and once all of them are gone there is no more.
    fn fits(&self, made: usize) -> bool {
        let mut kept = self.kept();
        while made + kept.iter().map(|export| export.size()).sum::<usize>() >= self.room {
            if kept.pop_front().is_none() {
                return false;
            }
        }
        true
    }

    fn keep(&self, export: Export) {
        let mut kept = self.kept();
        kept.push_back(Arc::new(export));
        while kept.len() > KEPT {
            kept.pop_front();
        }
    }

    /// The export that somebody asks for at this address.
    ///
    /// Knowing what it is called is not enough. It has to be theirs, and they have to be allowed now what
    /// they were allowed then: a token that was made for less gets no more because of an older one.
    fn find(&self, caller: &mut Caller, id: &str) -> Result<Arc<Export>, Problem> {
        check(caller)?;
        let who = caller.principal();
        let id = Uuid::try_parse(id).ok();
        let is_theirs = |export: &&Arc<Export>| {
            Some(export.id) == id
                && export.practice == who.practice
                && export.subject == who.subject
        };
        let export = self.kept().iter().find(is_theirs).cloned();
        let export = export.ok_or_else(|| {
            Problem::not_found(
                "No export by that id. A restarted server, and one that has run other exports since, \
                 both forget finished ones.",
            )
        })?;
        let open = self.open_to(caller, export.level);
        let about = export.about.iter();
        let is_open = |kind: &&&str| open.iter().any(|served| served.kind == **kind);
        let closed: Vec<_> = about.filter(|kind| !is_open(kind)).collect();
        if closed.is_empty() {
            return Ok(export);
        }
        let why = json!({ "reason": "bulk export with a type without a grant", "types": closed });
        let detail = format!(
            "This export contains {}, which this token may not read. An export is retrievable only by an \
             authorisation that could have created it.",
            list(closed)
        );
        Err(caller.turn_away(why, &detail))
    }
}

/// Refuses whoever has a token for less than all patients. That they may see all sites has been looked at
/// before.
fn check(caller: &mut Caller) -> Result<(), Problem> {
    permits(caller, "Patient", Interaction::Read, "read")?;
    if caller.principal().own_chart.is_none() {
        return Ok(());
    }
    let why = json!({ "reason": "bulk export from a patient-scoped token" });
    let detail = "A patient-scoped token cannot run a bulk export. Read the chart through the Patient \
                  endpoints instead.";
    Err(caller.turn_away(why, detail))
}

/// What happened to an export, for the audit trail.
fn event(action: &'static str, export: Uuid, metadata: Value) -> Event {
    Event {
        action,
        target: "Export",
        id: export.to_string(),
        chart: None,
        facility: None,
        metadata,
    }
}

/// An address on this server, for somebody who is elsewhere.
fn from_elsewhere(here: &Here, address: &str) -> String {
    let server = here.base.strip_suffix(path::BASE).unwrap_or_default();
    format!("{server}{address}")
}

async fn everything(
    caller: &mut Caller,
    asked: Asked,
    Shared(exports): Shared<Exports>,
) -> Result<Response, Problem> {
    export(caller, Level::Practice, &asked, &exports).await
}

async fn patients(
    caller: &mut Caller,
    asked: Asked,
    Shared(exports): Shared<Exports>,
) -> Result<Response, Problem> {
    export(caller, Level::Patients, &asked, &exports).await
}

async fn export(
    caller: &mut Caller,
    level: Level,
    asked: &Asked,
    exports: &Exports,
) -> Result<Response, Problem> {
    check(caller)?;
    if !asked.comes_back {
        let refused =
            Problem::malformed("Bulk export requires the header `Prefer: respond-async`.");
        return Err(refused
            .at("Prefer", "expected respond-async")
            .coded("required"));
    }
    let wanted = Wanted::read(&asked.query)?;
    let kinds = exports.wanted(caller, level, &wanted.kinds)?;
    // Nothing has been asked of the database yet, so whoever has to wait here keeps no connection from others.
    caller.take_turn(exports.turn).await?;
    // Somebody who is changing something as this begins has not finished, and what they change is not in here.
    // It says all the same that it is older than this. So the next export has to ask from a little earlier,
    // and what changed in between comes twice.
    let transaction_time = caller.now().checked_sub(UNDER_WAY);
    let transaction_time = transaction_time.map_or(caller.now(), Instant::from);

    let (mut found, mut made) = (Vec::new(), 0);
    let mut records = Records::new(caller, Some(Purpose::Export), &asked.here.installation);
    for served in kinds {
        let collected = exports.collect(served, wanted.since, made, &mut records);
        let collected = collected.await?;
        made += collected.lines.text.len();
        found.push(collected);
    }

    let has_some = |one: &&Collected| one.lines.count > 0;
    let counts = found.iter().filter(has_some);
    let counts: Map<_, _> = counts
        .map(|one| (one.kind.to_owned(), one.lines.count.into()))
        .collect();
    let entry = level.address().strip_prefix(path::BASE);
    let mut metadata = Map::from_iter([
        ("entry".to_owned(), entry.into()),
        ("transactionTime".to_owned(), json!(transaction_time)),
        ("exported".to_owned(), counts.into()),
    ]);
    let mut outcomes = Lines::default();
    // Whoever names the kinds has been refused already when one of them is not open.
    if wanted.kinds.is_empty() {
        for served in exports.left_out(caller, level) {
            outcomes.add(&not_without_its_condition(served.kind))?;
        }
    }
    let short: Vec<_> = found.iter().filter(|one| one.is_short()).collect();
    for one in &short {
        outcomes.add(&one.outcome(exports))?;
    }
    if !short.is_empty() {
        let short = short.into_iter().map(Collected::shortfall);
        metadata.insert("truncated".to_owned(), short.collect());
    }
    let about = found.iter().filter(|one| has_some(one) || one.is_short());
    let about = about.map(|one| one.kind).collect();
    let files = found.into_iter().map(|one| (one.kind, one.lines));
    let files = files.chain([(OUTCOME, outcomes)]);
    let files = files.filter(|(_, lines)| lines.count > 0);
    let files = files.map(|(kind, lines)| Written {
        kind,
        text: lines.text.into(),
        count: lines.count,
    });

    let id = Uuid::now_v7();
    caller.note(event("export.created", id, metadata.into()));
    let who = caller.principal();
    exports.keep(Export {
        id,
        practice: who.practice,
        subject: who.subject.clone(),
        level,
        about,
        transaction_time,
        request: from_elsewhere(&asked.here, &asked.address),
        files: files.collect(),
    });
    let status = from_elsewhere(&asked.here, &path::export_status(id));
    Ok((StatusCode::ACCEPTED, [(CONTENT_LOCATION, status)]).into_response())
}

async fn look_at(
    caller: &mut Caller,
    Path(id): Path<String>,
    here: Here,
    Shared(exports): Shared<Exports>,
) -> Result<Response, Problem> {
    let export = exports.find(caller, &id)?;
    let files = export.files.iter().map(|file| File {
        kind: file.kind.to_owned(),
        url: from_elsewhere(&here, &path::export_file(export.id, file.kind)),
        count: file.count,
    });
    let (error, output) = files.partition(|file| file.kind == OUTCOME);
    let manifest = Manifest {
        transaction_time: export.transaction_time,
        request: export.request.clone(),
        requires_access_token: true,
        output,
        error,
    };
    Ok(content("application/json", json::write(&manifest)?))
}

async fn fetch(
    caller: &mut Caller,
    Path((id, kind)): Path<(String, String)>,
    Shared(exports): Shared<Exports>,
) -> Result<Response, Problem> {
    let export = exports.find(caller, &id)?;
    let file = export.files.iter().find(|file| file.kind == kind);
    let file = file.ok_or_else(|| Problem::not_found("No such export file."))?;
    // Making an export moves nothing out of this server. This does.
    let metadata = json!({ "type": file.kind, "count": file.count });
    caller.note(event("export.downloaded", export.id, metadata));
    Ok(content("application/fhir+ndjson", file.text.clone()))
}

async fn give_up(
    caller: &mut Caller,
    Path(id): Path<String>,
    Shared(exports): Shared<Exports>,
) -> Result<Response, Problem> {
    let export = exports.find(caller, &id)?;
    exports.kept().retain(|kept| kept.id != export.id);
    Ok(StatusCode::ACCEPTED.into_response())
}
