//! Documents that came in: whose chart each belongs in, what replaced it, and what never belonged in
//! the record.

use openrunic_api_core::{
    About, Body, Caller, Change, Created, Direction, Held, Id, Json, Kind, MaybeBody, Method, Page,
    Paging, Permission, Problem, Query, Resource, Route, needs, transition,
};
use openrunic_database::{
    Filter, Order,
    tables::registration::{Document, DocumentSource, DocumentStatus, SensitivityClass},
};
use openrunic_schema::{Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{WRONG_STATE, path};

/// What a SHA-256 looks like when it is written down, which is in one way only. Otherwise the same
/// bytes could arrive twice without anybody noticing.
const SHA256: &str = "^[0-9a-f]{64}$";

/// Which documents to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Received at this moment or later.
    pub from: Option<Instant>,
    /// Received before this moment.
    pub to: Option<Instant>,
    /// In the chart of this patient.
    pub patient_id: Option<Uuid>,
    /// From this visit.
    pub encounter_id: Option<Uuid>,
    /// In this state. Those that nobody has put into a chart yet are in the inbox.
    pub status: Option<DocumentStatus>,
    /// Of this category.
    #[schemars(length(min = 1, max = 64))]
    pub category: Option<String>,
    /// That came in this way, such as by fax.
    pub source: Option<DocumentSource>,
    /// With exactly these bytes. That is how to find out whether something has arrived before.
    #[schemars(regex(pattern = SHA256))]
    pub sha256: Option<String>,
    /// What to sort by.
    #[serde(default)]
    pub sort: DocumentSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of documents can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DocumentSort {
    /// By when they were received.
    #[default]
    ReceivedAt,
    /// By title.
    Title,
    /// By when they were recorded here.
    CreatedAt,
}

/// A document to record. Its bytes are in the object storage already and never pass through here.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewDocument {
    /// Whose chart it belongs in, when that is known already.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patient_id: Option<Uuid>,
    /// From which visit it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter_id: Option<Uuid>,
    /// What kind of document it is, as a code.
    #[schemars(length(min = 1, max = 64))]
    pub category: String,
    /// What it is called.
    #[schemars(length(min = 1, max = 256))]
    pub title: String,
    /// Where its bytes are in the object storage.
    #[schemars(length(min = 1, max = 1024))]
    pub storage_key: String,
    /// What the bytes are, such as `application/pdf`.
    #[schemars(length(min = 1, max = 128))]
    pub content_type: String,
    /// The SHA-256 of the bytes, in lower case. It tells whether they came back whole from a backup.
    #[schemars(regex(pattern = SHA256))]
    pub sha256: String,
    /// How many bytes there are.
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub byte_size: i32,
    /// How it came in. It was uploaded unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<DocumentSource>,
    /// What state it is in. It is in the inbox unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<DocumentStatus>,
    /// How closely it is guarded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sensitivity_class: Option<SensitivityClass>,
    /// When it was received. That is now unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub received_at: Option<Instant>,
    /// Until when it is of use.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<Instant>,
}

impl Rules for NewDocument {}

/// What can be corrected about a document whose bytes stay as they are.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentDetails {
    /// What kind of document it is, as a code.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub category: Option<String>,
    /// What it is called.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub title: Option<String>,
    /// How closely it is guarded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sensitivity_class: Option<SensitivityClass>,
}

/// What to correct about a document. What is not mentioned stays as it is.
///
/// Its bytes are not something to correct. The key, the digest and the size describe what is stored,
/// and a digest that can be changed proves nothing.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentChange {
    /// Whose chart it belongs in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patient_id: Option<Uuid>,
    /// From which visit it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter_id: Option<Uuid>,
    /// Whatever else there is to say about it.
    #[serde(flatten)]
    pub details: DocumentDetails,
    /// Until when it is of use.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<Instant>,
}

impl Rules for DocumentChange {}

/// Into which chart a document goes.
///
/// What is wrong with it can be corrected in the same step, because that is when somebody sees it. A
/// fax has the title that the machine gave it which sent it, and whoever had to correct first and file
/// afterwards would file it with that one.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Filing {
    /// Whose chart. It can be left out when the document names a patient already: whoever has to say it
    /// again can get it wrong.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patient_id: Option<Uuid>,
    /// From which visit it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter_id: Option<Uuid>,
    /// Whatever else there is to say about it.
    #[serde(flatten)]
    pub details: DocumentDetails,
}

impl Rules for Filing {}

/// What replaces a document.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Replacement {
    /// The newer document. It has to be there already.
    pub superseded_by_id: Uuid,
}

impl Rules for Replacement {}

/// Why a document does not belong in the record.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rejection {
    /// What somebody saw. The audit trail has who it was and when, and cannot know this.
    #[schemars(length(min = 1, max = 500))]
    pub reason: String,
}

impl Rules for Rejection {}

/// A document.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentAnswer {
    /// Which one.
    pub id: Uuid,
    /// Whose chart it belongs in, when somebody has said so.
    pub patient_id: Option<Uuid>,
    /// From which visit it is.
    pub encounter_id: Option<Uuid>,
    /// How it came in.
    pub source: DocumentSource,
    /// What state it is in.
    pub status: DocumentStatus,
    /// How closely it is guarded.
    pub sensitivity_class: SensitivityClass,
    /// What kind of document it is, as a code.
    pub category: String,
    /// What it is called.
    pub title: String,
    /// Where its bytes are in the object storage. They never pass through here.
    pub storage_key: String,
    /// What the bytes are.
    pub content_type: String,
    /// The SHA-256 of the bytes.
    pub sha256: String,
    /// How many bytes there are.
    pub byte_size: i32,
    /// When it was received.
    pub received_at: Instant,
    /// When it was put into a chart.
    pub filed_at: Option<Instant>,
    /// Who put it there.
    pub filed_by_id: Option<Uuid>,
    /// The document that replaced it.
    pub superseded_by_id: Option<Uuid>,
    /// Why it does not belong in the record.
    pub error_reason: Option<String>,
    /// Until when it is of use.
    pub expires_at: Option<Instant>,
    /// When it was recorded here.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<Document> for DocumentAnswer {
    fn from(row: Document) -> Self {
        Self {
            id: row.id,
            patient_id: row.patient_id,
            encounter_id: row.encounter_id,
            category: row.category,
            title: row.title,
            storage_key: row.storage_key,
            content_type: row.content_type,
            sha256: row.sha256,
            byte_size: row.byte_size,
            source: row.source,
            status: row.status,
            sensitivity_class: row.sensitivity_class,
            received_at: row.received_at,
            filed_at: row.filed_at,
            filed_by_id: row.filed_by_id,
            superseded_by_id: row.superseded_by_id,
            error_reason: row.error_reason,
            expires_at: row.expires_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const DOCUMENTS: Resource = Resource {
    path: path::DOCUMENTS,
    one: "document",
    many: "documents",
    operation: "Document",
    tag: "documents",
    read: Permission::DocumentRead,
    write: Permission::DocumentWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    let mut routes = vec![
        DOCUMENTS.list(list).describe(
            "The triage inbox is `status=INBOX`, usually narrowed to `source=FAX`. The bytes live in \
             object storage; this aggregate carries the key and the digest.",
        ),
        DOCUMENTS
            .create(record)
            .says(409, "The practice has these bytes already."),
        DOCUMENTS.read(read),
        DOCUMENTS.update(correct).describe(
            "A document that is moved into the chart of another patient keeps no encounter but one \
             that is named here. One that has an encounter and no patient yet can only go to the \
             patient of that encounter, unless another encounter is named.",
        ),
    ];
    let moved = &[(200, "The document after the move.")];
    let steps = [
        Route::new(
            Method::POST,
            path::file_document("{id}"),
            needs(DOCUMENTS.write, file),
            About {
                operation: "fileDocument",
                tag: DOCUMENTS.tag,
                summary: "File an inbox document into a chart.",
                description: "An inbox document becomes filed, stamping `filedAt` and `filedById`. A \
                    chart is required: name a `patientId`, or the document must already carry one, \
                    otherwise the filing is refused. Title, category, encounter and sensitivity may \
                    be corrected in the same request, because triage is where they are usually wrong. \
                    A document that is moved into the chart of another patient keeps no encounter \
                    but one that is named here. One that has an encounter and no patient yet can \
                    only go to the patient of that encounter, unless another encounter is named.",
                answers: moved,
            },
        ),
        Route::new(
            Method::POST,
            path::supersede_document("{id}"),
            needs(DOCUMENTS.write, supersede),
            About {
                operation: "supersedeDocument",
                tag: DOCUMENTS.tag,
                summary: "Record that a newer document replaces this one.",
                description: "The document becomes superseded and points at its replacement, which \
                    must already exist, must not be the document itself, and must not have been \
                    replaced or taken back.",
                answers: moved,
            },
        ),
        Route::new(
            Method::POST,
            path::reject_document("{id}"),
            needs(DOCUMENTS.write, reject),
            About {
                operation: "rejectDocument",
                tag: DOCUMENTS.tag,
                summary: "Mark a document as not belonging in the record.",
                description: "The document becomes entered-in-error with the reason recorded. The \
                    audit trail carries who and when; the reason is what it cannot carry.",
                answers: moved,
            },
        ),
    ];
    let id = "The document's id (UUIDv7).";
    routes.extend(steps.map(|step| step.id_is(id).says(409, WRONG_STATE)));
    routes
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<DocumentQuery>,
) -> Result<Json<Page<DocumentAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("encounterId", query.encounter_id)
        .maybe_is("status", query.status)
        .maybe_is("category", query.category)
        .maybe_is("source", query.source)
        .maybe_is("sha256", query.sha256)
        .within("receivedAt", query.from, query.to);
    let order = match query.sort {
        DocumentSort::ReceivedAt => query.order.of("receivedAt"),
        DocumentSort::Title => query.order.of("title"),
        DocumentSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<Document>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(DocumentAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<DocumentAnswer>, Problem> {
    Ok(Json(caller.read::<Document>(id).await?.into()))
}

async fn record(
    caller: &mut Caller,
    Body(new): Body<NewDocument>,
) -> Result<Created<DocumentAnswer>, Problem> {
    refuse_a_copy(caller, &new.sha256).await?;
    let document: Document = caller.insert(&new).await?;
    Ok(Created::at(path::document(document.id), document.into()))
}

/// Refuses what the practice has already.
///
/// A fax that arrives twice is one document. The second would look like new work, and in a chart it
/// would read as a second result: two abnormal values instead of one that was seen twice. What was
/// replaced or rejected does not count, because sending it again is how a mistake is put right.
async fn refuse_a_copy(caller: &mut Caller, sha256: &str) -> Result<(), Problem> {
    // Two copies can arrive at the same moment. They take turns, or neither would find the other.
    let bytes = sha256.get(32..).and_then(|half| Uuid::try_parse(half).ok());
    caller.take_turn(bytes.unwrap_or_default()).await?;

    let same = Filter::default()
        .is("sha256", sha256)
        .is_one_of("status", [DocumentStatus::Inbox, DocumentStatus::Filed]);
    match caller
        .first::<Document>(&same, &[Order::Falling("receivedAt")])
        .await
    {
        Ok(None) => Ok(()),
        // Whoever is told that there is one wants to go and look at it.
        Ok(Some(document)) => {
            let state = json!(document.status);
            let (id, state) = (document.id, state.as_str().unwrap_or_default());
            let detail = format!("These bytes are already stored as document {id}, in {state}.");
            Err(Problem::conflict(detail))
        }
        // It is in the chart of somebody they have nothing to do with. That it is there is all they need
        // to know, and which one it is would be more than that.
        Err(problem) if problem.kind == Kind::NotFound => Err(Problem::conflict(
            "These bytes are already stored, in a chart that is not open to you.",
        )),
        Err(problem) => Err(problem),
    }
}

async fn correct(
    caller: &mut Caller,
    Id(id): Id,
    Change(mut change): Change<DocumentChange>,
) -> Result<Json<DocumentAnswer>, Problem> {
    let document = caller.hold::<Document>(id).await?;
    let document = into_chart(document, change.patient_id, &mut change.encounter_id);
    Ok(Json(caller.update(document, &change).await?.into()))
}

/// Settles which visit a document is from when it goes into the chart of this patient and nobody names one.
///
/// A visit belongs to one patient, so it stays behind when the document leaves a chart. When it was in none, the
/// visit it names has to be one of this patient, as if somebody named it now.
fn into_chart(
    document: Held<Document>,
    patient: Option<Uuid>,
    visit: &mut Option<Uuid>,
) -> Held<Document> {
    let moves = patient.is_some() && patient != document.patient_id;
    if !moves || visit.is_some() || document.encounter_id.is_none() {
        document
    } else if document.patient_id.is_none() {
        *visit = document.encounter_id;
        document
    } else {
        document.emptying("encounterId")
    }
}

/// What can become of a document. One that was filed is never filed again: it can be replaced, or it
/// was a mistake.
const fn next(status: DocumentStatus) -> &'static [DocumentStatus] {
    use DocumentStatus::{EnteredInError, Filed, Inbox, Superseded};
    match status {
        Inbox => &[Filed, Superseded, EnteredInError],
        Filed => &[Superseded, EnteredInError],
        Superseded => &[EnteredInError],
        EnteredInError => &[],
    }
}

/// A document that can go to this state from the one it is in. Nobody else can move it meanwhile.
async fn ready(
    caller: &mut Caller,
    id: Uuid,
    to: DocumentStatus,
) -> Result<Held<Document>, Problem> {
    let document = caller.hold::<Document>(id).await?;
    transition("document", document.status, to, next(document.status))?;
    Ok(document)
}

/// What is written about a document that was filed: what was said about it, and who did it and when.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Filed {
    status: DocumentStatus,
    filed_at: Instant,
    filed_by_id: Uuid,
    #[serde(flatten)]
    filing: Filing,
}

/// Puts a document into a chart.
///
/// Without one it is refused. The document would leave the inbox and arrive nowhere: in no chart, and
/// not on the list of what waits for one any more, and it would look as if all had gone well.
async fn file(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(mut filing): MaybeBody<Filing>,
) -> Result<Json<DocumentAnswer>, Problem> {
    let by = caller.user().await?;
    let to = DocumentStatus::Filed;
    let document = ready(caller, id, to).await?;
    let Some(patient) = filing.patient_id.or(document.patient_id) else {
        return Err(Problem::conflict(
            "Filing needs a chart: name a patient, or the document must already carry one.",
        ));
    };
    let document = into_chart(document, Some(patient), &mut filing.encounter_id);
    let filed = Filed {
        status: to,
        filed_at: caller.now(),
        filed_by_id: by,
        filing: Filing {
            patient_id: Some(patient),
            ..filing
        },
    };
    Ok(Json(caller.update(document.filing(), &filed).await?.into()))
}

/// Notes which document replaced this one. To know that there is a newer one and not which it is would
/// be of less use than not to know.
async fn supersede(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(replacement): MaybeBody<Replacement>,
) -> Result<Json<DocumentAnswer>, Problem> {
    let (to, newer) = (DocumentStatus::Superseded, replacement.superseded_by_id);
    // To point at the newer one the database holds it as well. Two people who each say that the document
    // of the other is the newer one would wait for each other, so they take turns.
    caller.take_turn(id.min(newer)).await?;
    let document = ready(caller, id, to).await?;
    if newer == id {
        let problem = Problem::validation("A document cannot supersede itself.", Vec::new());
        return Err(problem.at("supersededById", "must name a different document"));
    }
    // The newer one can be in another chart, and to point at it is to reach into that one too.
    let newer: Document = caller.read(newer).await?;
    // Two that each point at the other would both be out of date, and nobody would know which one counts.
    if let DocumentStatus::Superseded | DocumentStatus::EnteredInError = newer.status {
        return Err(Problem::conflict(
            "The replacement does not count any more itself: it was replaced or taken back.",
        ));
    }
    let superseded = json!({ "status": to, "supersededById": newer.id });
    Ok(Json(caller.update(document, &superseded).await?.into()))
}

async fn reject(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(rejection): MaybeBody<Rejection>,
) -> Result<Json<DocumentAnswer>, Problem> {
    let to = DocumentStatus::EnteredInError;
    let document = ready(caller, id, to).await?;
    let rejected = json!({ "status": to, "errorReason": rejection.reason });
    Ok(Json(caller.update(document, &rejected).await?.into()))
}
