//! Clinical notes: writing one, signing and cosigning it, and adding to it when it cannot be changed any
//! more.

use openrunic_api_core::{
    About, Body, Caller, Change, Created, Direction, Event, Id, Json, Method, Page, Paging,
    Permission, Problem, Query, Resource, Route, needs, transition,
};
use openrunic_database::{
    Filter,
    tables::{
        Table,
        clinical::{ClinicalNote, NoteAddendum, NoteState},
    },
};
use openrunic_schema::{Broken, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::path;

/// One block of a note: a heading, a paragraph, a list. What is in it is a matter of the editor.
pub type Block = Map<String, Value>;

/// Which notes to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// About this patient.
    pub patient_id: Option<Uuid>,
    /// About this visit.
    pub encounter_id: Option<Uuid>,
    /// By this author.
    pub author_id: Option<Uuid>,
    /// In this state.
    pub state: Option<NoteState>,
    /// What to sort by.
    #[serde(default)]
    pub sort: NoteSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of notes can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NoteSort {
    /// By when they were begun.
    #[default]
    CreatedAt,
    /// By when they were signed. What is not signed comes last going up and first going down.
    SignedAt,
}

/// A note to begin.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewNote {
    /// Who it is about.
    pub patient_id: Uuid,
    /// Which visit it is about.
    pub encounter_id: Uuid,
    /// Who writes it.
    pub author_id: Uuid,
    /// What it is called.
    #[schemars(length(min = 1, max = 256))]
    pub title: String,
    /// What it says.
    #[schemars(length(max = 500))]
    pub blocks: Vec<Block>,
    /// What state it is in. It is a draft unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<NoteState>,
    /// Who has to sign it as well.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cosigner_id: Option<Uuid>,
}

impl Rules for NewNote {
    fn check(&self, broken: &mut Broken<'_>) {
        let unsigned = !self.state.is_some_and(is_signed);
        broken.unless(unsigned, "state", "a new note must not be signed already");
    }
}

/// What to change about a note. What is not mentioned stays as it is.
///
/// Signing is not a change: it has an address of its own, where the signature and the lock are written
/// together.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteChange {
    /// What it is called.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub title: Option<String>,
    /// What it says. This replaces all of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 500))]
    pub blocks: Option<Vec<Block>>,
    /// What state it is in now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<NoteState>,
    /// Who has to sign it as well.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cosigner_id: Option<Uuid>,
}

impl Rules for NoteChange {}

/// Which version of a note somebody has read before they change or sign it.
///
/// Two people can have the same note open, and one person can have it open in two windows. Without this the
/// second of them would write over what the first has saved, or put their name to a text that they have never
/// seen.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    /// The `updatedAt` of the note as it was read. When somebody has changed it since then, nothing is done.
    /// Without it nothing is compared.
    pub unchanged_since: Option<Instant>,
}

impl Seen {
    fn is_current(self, note: &ClinicalNote) -> Result<(), Problem> {
        match self.unchanged_since {
            Some(at) if at != note.updated_at => {
                let why = "Somebody has changed this note since it was read. Read it again first.";
                Err(Problem::conflict(why))
            }
            _ => Ok(()),
        }
    }
}

/// A clinical note.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteAnswer {
    /// Which one.
    pub id: Uuid,
    /// Who it is about.
    pub patient_id: Uuid,
    /// Which visit it is about.
    pub encounter_id: Uuid,
    /// Who wrote it.
    pub author_id: Uuid,
    /// What it is called.
    pub title: String,
    /// What it says.
    pub blocks: Vec<Block>,
    /// What state it is in.
    pub state: NoteState,
    /// Who has to sign it as well.
    pub cosigner_id: Option<Uuid>,
    /// When they did.
    pub cosigned_at: Option<Instant>,
    /// When it was signed.
    pub signed_at: Option<Instant>,
    /// Who signed it.
    pub signed_by_id: Option<Uuid>,
    /// Since when nothing in it can be changed.
    pub locked_at: Option<Instant>,
    /// When it was begun.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<ClinicalNote> for NoteAnswer {
    fn from(row: ClinicalNote) -> Self {
        Self {
            id: row.id,
            patient_id: row.patient_id,
            encounter_id: row.encounter_id,
            author_id: row.author_id,
            title: row.title,
            blocks: blocks(row.blocks),
            state: row.state,
            cosigner_id: row.cosigner_id,
            cosigned_at: row.cosigned_at,
            signed_at: row.signed_at,
            signed_by_id: row.signed_by_id,
            locked_at: row.locked_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// The blocks that are in a column. The database only says that it holds JSON. A chart has to open
/// whatever was written there, so what is no block is left out.
fn blocks(column: Value) -> Vec<Block> {
    let Value::Array(entries) = column else {
        return Vec::new();
    };
    let block = |entry| match entry {
        Value::Object(block) => Some(block),
        _ => None,
    };
    entries.into_iter().filter_map(block).collect()
}

/// Which addenda of a note to list. The note is in the address.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddendumQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// What to sort by.
    #[serde(default)]
    pub sort: AddendumSort,
    /// Which way. They have to be read from the oldest to the newest.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of addenda can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AddendumSort {
    /// By when they were written.
    #[default]
    CreatedAt,
}

/// Something to add to a signed note. Who adds it is whoever is signed in, and nobody can say otherwise.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewAddendum {
    /// What it says.
    #[schemars(length(max = 500))]
    pub blocks: Vec<Block>,
    /// Why it had to be added.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub reason: Option<String>,
}

impl Rules for NewAddendum {}

/// What was added to a note after it was signed.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddendumAnswer {
    /// Which one.
    pub id: Uuid,
    /// The note it was added to.
    pub note_id: Uuid,
    /// Who added it.
    pub author_id: Uuid,
    /// What it says.
    pub blocks: Vec<Block>,
    /// Why it had to be added.
    pub reason: Option<String>,
    /// When it was signed, which is when it was added.
    pub signed_at: Option<Instant>,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<NoteAddendum> for AddendumAnswer {
    fn from(row: NoteAddendum) -> Self {
        Self {
            id: row.id,
            note_id: row.note_id,
            author_id: row.author_id,
            blocks: blocks(row.blocks),
            reason: row.reason,
            signed_at: row.signed_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const NOTES: Resource = Resource {
    path: path::NOTES,
    one: "clinical note",
    many: "clinical notes",
    operation: "Note",
    tag: "notes",
    read: Permission::EncounterRead,
    write: Permission::EncounterWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    let (tag, id) = (NOTES.tag, "Note id (UUIDv7).");
    let as_it_is = &[(200, "The note, as it now stands.")];
    vec![
        NOTES.list(list).describe(
            "The signing debt board is `authorId` plus `state`; a chart timeline is `patientId`. \
             Sorting by `signedAt` puts unsigned notes last.",
        ),
        NOTES.create(begin),
        NOTES.read(read),
        NOTES.update(edit).says(
            409,
            "The note is signed, cannot move to that state from this one, or was changed after \
             `unchangedSince`.",
        ),
        Route::new(
            Method::POST,
            path::sign_note("{id}"),
            needs(Permission::EncounterWrite, sign),
            About {
                operation: "signNote",
                tag,
                summary: "Sign a clinical note.",
                description: "Moves a `DRAFT`, `AI_DRAFT_REVIEW` or `UNSIGNED` note to `SIGNED`, \
                              stamping the signature and the lock together. A signed note is no \
                              longer editable; corrections are addenda.",
                answers: as_it_is,
            },
        )
        .id_is(id)
        .says(
            409,
            "The note is not in a state that can be signed, or was changed after `unchangedSince`.",
        ),
        Route::new(
            Method::POST,
            path::cosign_note("{id}"),
            needs(Permission::EncounterWrite, cosign),
            About {
                operation: "cosignNote",
                tag,
                summary: "Cosign a clinical note.",
                description: "Records the assigned cosigner's attestation on an already signed \
                              note. A retry by that same cosigner returns the existing attestation \
                              so its inbox task can still be completed.",
                answers: as_it_is,
            },
        )
        .id_is(id)
        .says(
            403,
            "The role lacks the permission, or the note names another cosigner.",
        )
        .says(409, "The note is unsigned, or needs no cosignature."),
        Route::new(
            Method::GET,
            path::addenda("{id}"),
            needs(Permission::EncounterRead, addenda),
            About {
                operation: "listNoteAddenda",
                tag,
                summary: "List a note's addenda.",
                description: "Oldest first, which is the order they have to be read in.",
                answers: &[(200, "One page of addenda.")],
            },
        )
        .id_is(id),
        Route::new(
            Method::POST,
            path::addenda("{id}"),
            needs(Permission::EncounterWrite, amend),
            About {
                operation: "createNoteAddendum",
                tag,
                summary: "Add an addendum to a signed note.",
                description: "The way a signed note is corrected. Allowed only on a `SIGNED` or \
                              `AMENDED` note, because an addendum to a draft is just an edit, and \
                              the note moves to `AMENDED` with the addendum.",
                answers: &[(201, "The recorded addendum.")],
            },
        )
        .id_is(id)
        .says(409, "The record is not in a state that allows this."),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<NoteQuery>,
) -> Result<Json<Page<NoteAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("encounterId", query.encounter_id)
        .maybe_is("authorId", query.author_id)
        .maybe_is("state", query.state);
    let order = match query.sort {
        NoteSort::CreatedAt => query.order.of("createdAt"),
        NoteSort::SignedAt => query.order.of("signedAt"),
    };
    let page = caller
        .list::<ClinicalNote>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(NoteAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<NoteAnswer>, Problem> {
    Ok(Json(caller.read::<ClinicalNote>(id).await?.into()))
}

async fn begin(
    caller: &mut Caller,
    Body(new): Body<NewNote>,
) -> Result<Created<NoteAnswer>, Problem> {
    let note: ClinicalNote = caller.insert(&new).await?;
    Ok(Created::at(path::note(note.id), note.into()))
}

/// Whether this is the state of a note that somebody has signed. What was added to it since then has not
/// undone that.
const fn is_signed(state: NoteState) -> bool {
    matches!(state, NoteState::Signed | NoteState::Amended)
}

/// What a change can make of a note.
///
/// Signed and amended are not among it. A signature is a name, a moment and a lock, and an amendment is
/// what was added. All of that would be missing if only the state were written, so each of the two has
/// an address of its own.
const fn next(state: NoteState) -> &'static [NoteState] {
    use NoteState::{AiDraftReview, Amended, Draft, EnteredInError, Signed, Unsigned};
    match state {
        Draft => &[AiDraftReview, Unsigned, EnteredInError],
        AiDraftReview => &[Draft, Unsigned, EnteredInError],
        Unsigned => &[Draft, AiDraftReview, EnteredInError],
        Signed | Amended => &[EnteredInError],
        EnteredInError => &[],
    }
}

/// A signed note is what somebody has put their name to, so from then on nobody changes what it says.
/// Decisions were taken from it, and whoever asks about them later has to find what was there to read.
/// A correction is an addendum, which leaves both to be read.
async fn edit(
    caller: &mut Caller,
    Id(id): Id,
    Query(seen): Query<Seen>,
    Change(change): Change<NoteChange>,
) -> Result<Json<NoteAnswer>, Problem> {
    let note = caller.hold::<ClinicalNote>(id).await?;
    if change.title.is_some() || change.blocks.is_some() {
        if is_signed(note.state) {
            let instead = "A signed note cannot be edited. Record an addendum against it instead.";
            return Err(Problem::conflict(instead));
        }
        // It can only have been entered in error since then, and that is no way to a signature under
        // something else.
        if note.signed_at.is_some() {
            let why = "This note was signed before it was entered in error, and cannot be edited.";
            return Err(Problem::conflict(why));
        }
    }
    seen.is_current(&note)?;
    // Another name would be that of somebody who never signed it.
    if note.cosigned_at.is_some()
        && change
            .cosigner_id
            .is_some_and(|id| note.cosigner_id != Some(id))
    {
        let why = "A cosigned note cannot be assigned to a different cosigner.";
        return Err(Problem::conflict(why));
    }
    // Naming the state it is in already moves nothing.
    if let Some(state) = change.state.filter(|state| *state != note.state) {
        transition("clinical note", note.state, state, next(note.state))?;
    }
    Ok(Json(caller.update(note, &change).await?.into()))
}

async fn sign(
    caller: &mut Caller,
    Id(id): Id,
    Query(seen): Query<Seen>,
) -> Result<Json<NoteAnswer>, Problem> {
    let note = caller.hold::<ClinicalNote>(id).await?;
    let signed = NoteState::Signed;
    let signable: &[_] = match note.state {
        NoteState::Draft | NoteState::AiDraftReview | NoteState::Unsigned => &[signed],
        _ => &[],
    };
    transition("clinical note", note.state, signed, signable)?;
    seen.is_current(&note)?;
    let signature = json!({
        "state": signed,
        "signedAt": caller.now(),
        "signedById": caller.user().await?,
        "lockedAt": caller.now(),
    });
    Ok(Json(caller.update(note, &signature).await?.into()))
}

async fn cosign(caller: &mut Caller, Id(id): Id) -> Result<Json<NoteAnswer>, Problem> {
    let note = caller.hold::<ClinicalNote>(id).await?;
    if !is_signed(note.state) || note.signed_at.is_none() {
        let first = "A clinical note must be signed before it can be cosigned.";
        return Err(Problem::conflict(first));
    }
    let Some(cosigner) = note.cosigner_id else {
        let why = "This clinical note does not require a cosignature.";
        return Err(Problem::conflict(why));
    };
    if caller.staff().await? != Some(cosigner) {
        let refused = Event {
            action: "authorisation.denied",
            target: ClinicalNote::NAME,
            id: id.to_string(),
            chart: Some(note.patient_id),
            facility: None,
            metadata: json!({ "reason": "cosigner" }),
        };
        let why = "Only the assigned cosigner may cosign this clinical note.";
        let problem = Problem::forbidden(why).for_reason("cosigner");
        return Err(caller.refuse(refused, problem));
    }
    if note.cosigned_at.is_some() {
        // The same person again: they did not see the answer to the first time, or could not tick off the
        // task after it. The cosignature stays the first one, and the task can be finished now.
        return Ok(Json(ClinicalNote::clone(&note).into()));
    }
    let cosignature = json!({ "cosignedAt": caller.now() });
    Ok(Json(caller.update(note, &cosignature).await?.into()))
}

/// The note is read first. For a note that is out of reach an empty list would say that nothing was added
/// to it, which nobody can tell.
async fn addenda(
    caller: &mut Caller,
    Id(id): Id,
    Query(query): Query<AddendumQuery>,
) -> Result<Json<Page<AddendumAnswer>>, Problem> {
    let note: ClinicalNote = caller.read(id).await?;
    let order = match query.sort {
        AddendumSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .page_of_parts::<_, NoteAddendum>(&note, &[order], query.paging)
        .await?;
    Ok(Json(page.map(AddendumAnswer::from)))
}

/// An addendum as it is written down, with who adds it and when.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Added {
    #[serde(flatten)]
    new: NewAddendum,
    author_id: Uuid,
    signed_at: Instant,
}

/// The note becomes an amended one with the first addendum, so that whoever reads it knows to look for
/// more. A correction of a correction is another addendum.
async fn amend(
    caller: &mut Caller,
    Id(id): Id,
    Body(new): Body<NewAddendum>,
) -> Result<Created<AddendumAnswer>, Problem> {
    let note = caller.hold::<ClinicalNote>(id).await?;
    let amended = NoteState::Amended;
    let amendable: &[_] = if is_signed(note.state) {
        &[amended]
    } else {
        &[]
    };
    transition("clinical note", note.state, amended, amendable)?;
    let addendum = Added {
        new,
        author_id: caller.user().await?,
        signed_at: caller.now(),
    };
    let note = caller.update(note, &json!({ "state": amended })).await?;
    let added = caller
        .insert_parts::<_, NoteAddendum>(&note, [addendum])
        .await?
        .pop();
    let added = added.ok_or_else(|| Problem::internal("an addendum was not added"))?;
    // Nobody reads an addendum without its note, so there is no address of just one.
    Ok(Created::at(path::addenda(id), added.into()))
}
