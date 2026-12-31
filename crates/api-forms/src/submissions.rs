//! What was filled in: beginning a form, saying that it is finished, signing it, and correcting it
//! afterwards.

use openrunic_api_core::{
    About, Actor, Body, Caller, Change, Created, Direction, Id, Json, Kind, Method, Page, Paging,
    Permission, Problem, Query, Resource, Route, inbox, needs, transition,
};
use openrunic_database::{
    Filter,
    tables::forms::{
        FormBinding, FormCompletedByType, FormDefinition, FormStatus, FormSubmission,
        FormSubmissionStatus,
    },
};
use openrunic_schema::{Broken, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{definitions::object, path};

/// Which of the forms that were filled in to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmissionQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// About this patient.
    pub patient_id: Option<Uuid>,
    /// In this visit.
    pub encounter_id: Option<Uuid>,
    /// On this version of a form.
    pub form_definition_id: Option<Uuid>,
    /// In this state.
    pub status: Option<FormSubmissionStatus>,
    /// True of the patient at this moment or later.
    pub from: Option<Instant>,
    /// True of the patient before this moment.
    pub to: Option<Instant>,
    /// What to sort by.
    #[serde(default)]
    pub sort: SubmissionSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of filled in forms can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SubmissionSort {
    /// By the moment the answers are about.
    #[default]
    EffectiveAt,
    /// By when they were recorded.
    CreatedAt,
}

/// A form that somebody begins to fill in, or has filled in elsewhere.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewSubmission {
    /// Which version of which form. It has to be published.
    pub form_definition_id: Uuid,
    /// Who it is about.
    pub patient_id: Uuid,
    /// The visit it belongs to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter_id: Option<Uuid>,
    /// What state it is in. It is in progress unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<FormSubmissionStatus>,
    /// The answers, each under the key of its field.
    pub values: Map<String, Value>,
    /// Who filled it in: the staff, unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_by_type: Option<FormCompletedByType>,
    /// Which member of staff that was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_by_user_id: Option<Uuid>,
    /// When it was finished.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<Instant>,
    /// The moment the answers are about, if that is not now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective_at: Option<Instant>,
}

impl Rules for NewSubmission {
    fn check(&self, broken: &mut Broken<'_>) {
        names_the_staff(self.completed_by_type, self.completed_by_user_id, broken);
        broken.unless(
            self.status != Some(FormSubmissionStatus::Completed) || self.completed_at.is_some(),
            "completedAt",
            "a completed submission must record when it was completed",
        );
    }
}

/// "Somebody of the staff filled this in" is no answer that anybody can follow up.
fn names_the_staff(by: Option<FormCompletedByType>, whom: Option<Uuid>, broken: &mut Broken<'_>) {
    broken.unless(
        by != Some(FormCompletedByType::User) || whom.is_some(),
        "completedByUserId",
        "a staff-completed submission must name the user",
    );
}

/// What to change about a form that was filled in. What is not mentioned stays as it is.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmissionChange {
    /// That it should not be there. Every other step has an address of its own, where the moment of it is
    /// written together with the state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Withdrawn>,
    /// The answers. This replaces all of them, and only while the form is being filled in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<Map<String, Value>>,
    /// The visit it belongs to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter_id: Option<Uuid>,
    /// Who filled it in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_by_type: Option<FormCompletedByType>,
    /// Which member of staff that was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_by_user_id: Option<Uuid>,
    /// The moment the answers are about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective_at: Option<Instant>,
}

impl Rules for SubmissionChange {
    fn check(&self, broken: &mut Broken<'_>) {
        names_the_staff(self.completed_by_type, self.completed_by_user_id, broken);
    }
}

/// The one state that a change can give to a form.
///
/// Nothing in a chart is deleted. What was filled in by mistake is part of what happened, and a chart that
/// forgot it would no longer agree with the audit trail.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Withdrawn {
    /// It was entered in error.
    EnteredInError,
}

/// What there is to say when a form is finished.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Completion {
    /// When that was, if not just now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<Instant>,
    /// Who filled it in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_by_type: Option<FormCompletedByType>,
    /// Which member of staff that was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_by_user_id: Option<Uuid>,
}

impl Rules for Completion {
    fn check(&self, broken: &mut Broken<'_>) {
        names_the_staff(self.completed_by_type, self.completed_by_user_id, broken);
    }
}

/// What there is to say when a form is signed. Who signs it is whoever is signed in, and nobody can say
/// otherwise.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Signature {
    /// When that was, if not just now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signed_at: Option<Instant>,
}

impl Rules for Signature {}

/// The answers that take the place of signed ones.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Amendment {
    /// The answers, all of them.
    pub values: Map<String, Value>,
    /// The moment they are about, if that is another one now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective_at: Option<Instant>,
}

impl Rules for Amendment {}

/// A form that was filled in.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmissionAnswer {
    /// Which one.
    pub id: Uuid,
    /// Which version of which form it is.
    pub form_definition_id: Uuid,
    /// Who it is about.
    pub patient_id: Uuid,
    /// The visit it belongs to.
    pub encounter_id: Option<Uuid>,
    /// What state it is in.
    pub status: FormSubmissionStatus,
    /// The answers, each under the key of its field.
    pub values: Map<String, Value>,
    /// Who filled it in.
    pub completed_by_type: FormCompletedByType,
    /// Which member of staff that was.
    pub completed_by_user_id: Option<Uuid>,
    /// When it was finished.
    pub completed_at: Option<Instant>,
    /// When it was signed.
    pub signed_at: Option<Instant>,
    /// Who signed it.
    pub signed_by_id: Option<Uuid>,
    /// The moment the answers are about, which may be earlier than when they were typed in.
    pub effective_at: Instant,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<FormSubmission> for SubmissionAnswer {
    fn from(row: FormSubmission) -> Self {
        Self {
            id: row.id,
            form_definition_id: row.form_definition_id,
            patient_id: row.patient_id,
            encounter_id: row.encounter_id,
            status: row.status,
            values: object(row.values).unwrap_or_default(),
            completed_by_type: row.completed_by_type,
            completed_by_user_id: row.completed_by_user_id,
            completed_at: row.completed_at,
            signed_at: row.signed_at,
            signed_by_id: row.signed_by_id,
            effective_at: row.effective_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const SUBMISSIONS: Resource = Resource {
    path: path::SUBMISSIONS,
    one: "form submission",
    many: "form submissions",
    operation: "FormSubmission",
    tag: "forms",
    read: Permission::FormRead,
    write: Permission::FormWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    let (tag, id) = (SUBMISSIONS.tag, "form submission id (UUIDv7).");
    let no_place = "The definition is not PUBLISHED, or the submission is past editing.";
    let closed = "The record is not in a state that allows this.";
    let as_it_is = &[(200, "The form submission.")];
    vec![
        SUBMISSIONS.list(list).describe(
            "`from` is inclusive and `to` exclusive on `effectiveAt`, which is the clinically \
             effective instant rather than when the form was keyed in.",
        ),
        SUBMISSIONS
            .create(begin)
            .describe(
                "A patient fills in the forms that are bound to the portal, or a relative does. Which visit \
                 it belongs to, and that it was finished elsewhere, is for the staff to say.",
            )
            .says(404, "No such patient.")
            .says(409, no_place),
        SUBMISSIONS.read(read),
        SUBMISSIONS
            .update(edit)
            .describe(
                "A patient changes the answers, and when they are true, of a form that is bound to the \
                 portal. Everything else is for the staff.",
            )
            .says(409, no_place),
        Route::new(
            Method::POST,
            path::complete_submission("{id}"),
            needs(Permission::FormWrite, complete),
            About {
                operation: "completeFormSubmission",
                tag,
                summary: "Complete a form submission.",
                description: "IN_PROGRESS becomes COMPLETED, stamping when it was completed, which \
                              a completed submission must record. When a patient does it, they have \
                              filled it in, and it was now, and the form waits in the inbox of the \
                              practice until somebody has read it.",
                answers: as_it_is,
            },
        )
        .id_is(id)
        .says(409, closed),
        Route::new(
            Method::POST,
            path::sign_submission("{id}"),
            needs(Permission::FormWrite, sign),
            About {
                operation: "signFormSubmission",
                tag,
                summary: "Sign a form submission.",
                description: "COMPLETED becomes SIGNED, stamping who signed it and when. A patient \
                              signs what they have filled in themselves, and does so now.",
                answers: as_it_is,
            },
        )
        .id_is(id)
        .says(409, closed),
        Route::new(
            Method::POST,
            path::amend_submission("{id}"),
            needs(Permission::FormWrite, amend),
            About {
                operation: "amendFormSubmission",
                tag,
                summary: "Amend a signed form submission.",
                description: "SIGNED becomes AMENDED and takes the replacement answer set. A signed \
                              submission is never edited in place. This is for the staff.",
                answers: as_it_is,
            },
        )
        .id_is(id)
        .says(409, closed),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<SubmissionQuery>,
) -> Result<Json<Page<SubmissionAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("encounterId", query.encounter_id)
        .maybe_is("formDefinitionId", query.form_definition_id)
        .maybe_is("status", query.status)
        .within("effectiveAt", query.from, query.to);
    let order = match query.sort {
        SubmissionSort::EffectiveAt => query.order.of("effectiveAt"),
        SubmissionSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<FormSubmission>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(SubmissionAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<SubmissionAnswer>, Problem> {
    Ok(Json(caller.read::<FormSubmission>(id).await?.into()))
}

/// The form when it is a patient who is asking, and then only as long as they keep to what is theirs: the answers to a
/// form of the portal. `more` is whether they have said anything else about it. For the staff it is nothing.
///
/// Patients and staff have the same permission, because both write answers with it. Without this a patient could write
/// into what a clinician has taken down, or say that a clinician did.
async fn of_a_patient(
    caller: &mut Caller,
    form: Uuid,
    more: bool,
) -> Result<Option<FormDefinition>, Problem> {
    if !caller.principal().is_patient() {
        return Ok(None);
    }
    let form = caller.find::<FormDefinition>(form).await?;
    match form.filter(|form| form.bind_to == FormBinding::Portal && !more) {
        Some(form) => Ok(Some(form)),
        None => Err(for_the_staff(caller)),
    }
}

fn for_the_staff(caller: &mut Caller) -> Problem {
    let why = json!({ "reason": "staff-only" });
    let detail =
        "Patients answer the forms of the portal. Everything else about a form is for the staff.";
    caller.turn_away(why, detail)
}

/// Whether a patient has filled it in, or somebody close to them.
const fn is_theirs(by: FormCompletedByType) -> bool {
    use FormCompletedByType::{Patient, RelatedPerson};
    matches!(by, Patient | RelatedPerson)
}

/// Whether this says that it was somebody else.
fn is_by_others(by: Option<FormCompletedByType>, whom: Option<Uuid>) -> bool {
    whom.is_some() || !by.is_none_or(is_theirs)
}

/// Answers belong to a version of a form that will not change any more. A draft is still being drawn up,
/// and later nobody could tell which questions these were the answers to.
async fn begin(
    caller: &mut Caller,
    Body(mut new): Body<NewSubmission>,
) -> Result<Created<SubmissionAnswer>, Problem> {
    let form = caller
        .find::<FormDefinition>(new.form_definition_id)
        .await?;
    let form = form.ok_or_else(|| {
        let why = "no such form definition in this organisation";
        Problem::invalid("formDefinitionId", why)
    })?;
    let begun = Some(FormSubmissionStatus::InProgress);
    let more = new.encounter_id.is_some()
        || new.completed_at.is_some()
        || new.status.or(begun) != begun
        || is_by_others(new.completed_by_type, new.completed_by_user_id);
    if of_a_patient(caller, form.id, more).await?.is_some() {
        // It would say that the staff has filled it in otherwise.
        new.completed_by_type
            .get_or_insert(FormCompletedByType::Patient);
    }
    if form.status != FormStatus::Published {
        return Err(Problem::conflict(format!(
            "Version {} of the form {} is {}. A submission may only be recorded against a PUBLISHED \
             definition.",
            form.version,
            form.key,
            json!(form.status).as_str().unwrap_or_default(),
        )));
    }
    // The database would fill in a moment too, but by its own clock, and every other moment here is by this one.
    new.effective_at.get_or_insert(caller.now());
    let submission: FormSubmission = caller.insert(&new).await?;
    let address = path::submission(submission.id);
    Ok(Created::at(address, submission.into()))
}

/// What becomes of a form that was begun. From every state it can turn out to be a mistake, and one that
/// was corrected can be corrected again.
const fn next(status: FormSubmissionStatus) -> &'static [FormSubmissionStatus] {
    use FormSubmissionStatus::{Amended, Completed, EnteredInError, InProgress, Signed};
    match status {
        InProgress => &[Completed, EnteredInError],
        Completed => &[Signed, EnteredInError],
        Signed | Amended => &[Amended, EnteredInError],
        EnteredInError => &[],
    }
}

/// While a form is filled in its answers come and go. When it is finished they are what somebody stands
/// by, and an amendment changes them, which says that they were changed.
async fn edit(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<SubmissionChange>,
) -> Result<Json<SubmissionAnswer>, Problem> {
    let submission = caller.hold::<FormSubmission>(id).await?;
    let more = change.status.is_some()
        || change.encounter_id.is_some()
        || is_by_others(change.completed_by_type, change.completed_by_user_id);
    of_a_patient(caller, submission.form_definition_id, more).await?;
    if let Some(Withdrawn::EnteredInError) = change.status {
        step(&submission, FormSubmissionStatus::EnteredInError)?;
    }
    if change.values.is_some() && submission.status != FormSubmissionStatus::InProgress {
        let why = format!(
            "A {} form submission is not edited in place. Amend it instead.",
            json!(submission.status).as_str().unwrap_or_default(),
        );
        let problem = Problem::new(Kind::InvalidTransition, why);
        return Err(problem.at("values", "only an IN_PROGRESS submission may be edited"));
    }
    Ok(Json(caller.update(submission, &change).await?.into()))
}

fn step(submission: &FormSubmission, to: FormSubmissionStatus) -> Result<(), Problem> {
    let from = submission.status;
    transition("form submission", from, to, next(from))
}

async fn complete(
    caller: &mut Caller,
    Id(id): Id,
    Body(completion): Body<Completion>,
) -> Result<Json<SubmissionAnswer>, Problem> {
    let submission = caller.hold::<FormSubmission>(id).await?;
    let mut by = completion.completed_by_type;
    let more =
        completion.completed_at.is_some() || is_by_others(by, completion.completed_by_user_id);
    let form = of_a_patient(caller, submission.form_definition_id, more).await?;
    if form.is_some() {
        by.get_or_insert(FormCompletedByType::Patient);
    }
    let completed = FormSubmissionStatus::Completed;
    step(&submission, completed)?;
    let change = json!({
        "status": completed,
        "completedAt": completion.completed_at.unwrap_or(caller.now()),
        "completedByType": by,
        "completedByUserId": completion.completed_by_user_id,
    });
    let sent = caller.update(submission, &change).await?;
    if let Some(form) = form {
        inbox::patient_sent_in(caller, &sent, &form.title).await?;
    }
    Ok(Json(sent.into()))
}

/// A signature has a name, and it is that of whoever is asking, as in the audit trail. Patients sign in the
/// portal what they filled in there, so theirs may be the one. It is not taken from the chart: somebody who
/// signs for a child has the child's chart open.
async fn sign(
    caller: &mut Caller,
    Id(id): Id,
    Body(signature): Body<Signature>,
) -> Result<Json<SubmissionAnswer>, Problem> {
    let submission = caller.hold::<FormSubmission>(id).await?;
    let is_theirs = is_theirs(submission.completed_by_type) && signature.signed_at.is_none();
    if caller.principal().is_patient() && !is_theirs {
        return Err(for_the_staff(caller));
    }
    let signed = FormSubmissionStatus::Signed;
    step(&submission, signed)?;
    let who = caller.principal();
    let patient = Uuid::try_parse(&who.subject).ok();
    let signer = match patient.filter(|_| who.actor == Actor::Patient) {
        Some(patient) => patient,
        None => caller.user().await?,
    };
    let change = json!({
        "status": signed,
        "signedAt": signature.signed_at.unwrap_or(caller.now()),
        "signedById": signer,
    });
    Ok(Json(caller.update(submission, &change).await?.into()))
}

async fn amend(
    caller: &mut Caller,
    Id(id): Id,
    Body(amendment): Body<Amendment>,
) -> Result<Json<SubmissionAnswer>, Problem> {
    let submission = caller.hold::<FormSubmission>(id).await?;
    if caller.principal().is_patient() {
        return Err(for_the_staff(caller));
    }
    let amended = FormSubmissionStatus::Amended;
    step(&submission, amended)?;
    let change = json!({
        "status": amended,
        "values": amendment.values,
        "effectiveAt": amendment.effective_at,
    });
    Ok(Json(caller.update(submission, &change).await?.into()))
}
