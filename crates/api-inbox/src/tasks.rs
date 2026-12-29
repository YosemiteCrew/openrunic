//! Tasks: what somebody has to do, whoever or whatever asked for it.
//!
//! There is one kind of list for all of it. Results to look at, refills, faxes and claims that came
//! back are tasks of different types, and an inbox is that list with a filter.

use openrunic_api_core::{
    About, Body, Caller, Change, Created, Direction, Flag, Id, Json, MaybeBody, Method, Nothing,
    Page, Paging, Permission, Problem, Query, Resource, Route, inbox::OPEN, needs, transition,
};
use openrunic_database::{
    Filter,
    tables::{
        Table,
        inbox::{
            MessageThread, Task, TaskAssigneeType, TaskPriority, TaskSlaState, TaskStatus, TaskType,
        },
    },
};
use openrunic_schema::{Broken, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::path;

/// Which tasks to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Due at this moment or later.
    pub from: Option<Instant>,
    /// Due before this moment.
    pub to: Option<Instant>,
    /// Of this type.
    #[serde(rename = "type")]
    pub kind: Option<TaskType>,
    /// In this state.
    pub status: Option<TaskStatus>,
    /// Of this priority.
    pub priority: Option<TaskPriority>,
    /// About this patient.
    pub patient_id: Option<Uuid>,
    /// Given to this person.
    pub assignee_user_id: Option<Uuid>,
    /// Given to this team.
    #[schemars(length(min = 1, max = 64))]
    pub assignee_team_key: Option<String>,
    /// Given to a person, or to a team, whichever it is.
    pub assignee_type: Option<TaskAssigneeType>,
    /// Everything this person could do next: what was given to them, and what was given to a team and
    /// nobody has taken yet.
    ///
    /// It is one question and not two lists, because a task that somebody takes between the two would
    /// be in both of them or in neither.
    pub inbox_for: Option<Uuid>,
    /// Whether there is still something to do: open, begun or put aside for now.
    pub open: Option<Flag>,
    /// How it stands against the time it may take.
    pub sla_state: Option<TaskSlaState>,
    /// About this kind of thing, such as `DiagnosticReport`.
    pub subject_type: Option<String>,
    /// About this very thing.
    pub subject_id: Option<Uuid>,
    /// What to sort by.
    #[serde(default)]
    pub sort: TaskSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of tasks can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskSort {
    /// By when they are due. One without a date is not the most urgent, so going up it comes last.
    #[default]
    DueAt,
    /// By priority.
    Priority,
    /// By when they were recorded.
    CreatedAt,
}

/// Who has to do a task, and until when.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskDetails {
    /// The person.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assignee_user_id: Option<Uuid>,
    /// The team.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub assignee_team_key: Option<String>,
    /// When it is due.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due_at: Option<Instant>,
    /// How it stands against the time it may take.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sla_state: Option<TaskSlaState>,
    /// Until when it matters. That is for what somebody only has to know. It stays open after that until
    /// somebody ends it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<Instant>,
}

/// Something to do.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewTask {
    /// What type of work it is.
    #[serde(rename = "type")]
    pub kind: TaskType,
    /// What state it is in. It is open unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<TaskStatus>,
    /// How it compares with other tasks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<TaskPriority>,
    /// Which patient it is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patient_id: Option<Uuid>,
    /// Which visit it is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter_id: Option<Uuid>,
    /// What kind of thing it is about, such as `DiagnosticReport`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub subject_type: Option<String>,
    /// Which one of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_id: Option<Uuid>,
    /// What there is to do, in one line.
    #[schemars(length(min = 1, max = 256))]
    pub title: String,
    /// What else there is to know.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 20_000))]
    pub description: Option<String>,
    /// Whether a person or a team has to do it.
    pub assignee_type: TaskAssigneeType,
    /// Whatever else there is to say about it.
    #[serde(flatten)]
    pub details: TaskDetails,
    /// The event that it comes from. An event that arrives twice makes one task and not two.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 128))]
    pub source_event_id: Option<String>,
}

impl Rules for NewTask {
    /// A task for both, or for neither, would be in no inbox at all, and nobody would miss it.
    fn check(&self, broken: &mut Broken<'_>) {
        let given_to = (
            self.details.assignee_user_id.is_some(),
            self.details.assignee_team_key.is_some(),
        );
        let expected = match self.assignee_type {
            TaskAssigneeType::User => (true, false),
            TaskAssigneeType::Team => (false, true),
        };
        broken.unless(
            given_to == expected,
            "",
            "assigneeType must match exactly one of assigneeUserId or assigneeTeamKey",
        );
    }
}

/// What to change about a task. What is not mentioned stays as it is.
///
/// Its state is not here. A task is done or called off, and both say who did it and when.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskChange {
    /// How it compares with other tasks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<TaskPriority>,
    /// What there is to do, in one line.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub title: Option<String>,
    /// What else there is to know.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 20_000))]
    pub description: Option<String>,
    /// Whether a person or a team has to do it from now on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assignee_type: Option<TaskAssigneeType>,
    /// Whatever else there is to say about it.
    #[serde(flatten)]
    pub details: TaskDetails,
}

impl Rules for TaskChange {
    fn check(&self, broken: &mut Broken<'_>) {
        let named = match self.assignee_type {
            None => true,
            Some(TaskAssigneeType::User) => self.details.assignee_user_id.is_some(),
            Some(TaskAssigneeType::Team) => self.details.assignee_team_key.is_some(),
        };
        let message = "reassigning must name the assignee the new type uses";
        broken.unless(named, "", message);
    }
}

/// Which version of a task somebody has seen before they change it.
///
/// Two colleagues can take the same task from their team at the same moment. Without this the second of them would take
/// it from the first, and nobody would tell either. A patient can write while somebody closes the task that asks for an
/// answer. Every message changes that task, so whoever has not read the last one does not close it.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    /// The `updatedAt` of the task as it was read. When it was changed since then, nothing is done.
    /// Without it nothing is compared.
    pub unchanged_since: Option<Instant>,
}

impl Seen {
    fn is_current(self, task: &Task) -> Result<(), Problem> {
        match self.unchanged_since {
            Some(at) if at != task.updated_at => {
                let why = "Somebody has changed this task since it was read. Read it again first.";
                Err(Problem::conflict(why))
            }
            _ => Ok(()),
        }
    }
}

/// What came of a task that is done.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Completion {
    /// In one line, for whoever reads it next.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub outcome: Option<String>,
}

impl Rules for Completion {}

/// A task.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskAnswer {
    /// Which one.
    pub id: Uuid,
    /// What type of work it is.
    #[serde(rename = "type")]
    pub kind: TaskType,
    /// What state it is in.
    pub status: TaskStatus,
    /// How it compares with other tasks.
    pub priority: TaskPriority,
    /// Which patient it is about.
    pub patient_id: Option<Uuid>,
    /// Which visit it is about.
    pub encounter_id: Option<Uuid>,
    /// What kind of thing it is about, such as `DiagnosticReport`.
    pub subject_type: Option<String>,
    /// Which one of them.
    pub subject_id: Option<Uuid>,
    /// What there is to do, in one line.
    pub title: String,
    /// What else there is to know.
    pub description: Option<String>,
    /// Whether a person or a team has to do it.
    pub assignee_type: TaskAssigneeType,
    /// The person.
    pub assignee_user_id: Option<Uuid>,
    /// The team.
    pub assignee_team_key: Option<String>,
    /// When it is due.
    pub due_at: Option<Instant>,
    /// How it stands against the time it may take.
    pub sla_state: TaskSlaState,
    /// Until when it matters. It stays open after that until somebody ends it.
    pub expires_at: Option<Instant>,
    /// The event that it comes from.
    pub source_event_id: Option<String>,
    /// When it was done or called off.
    pub completed_at: Option<Instant>,
    /// Who did that.
    pub completed_by_id: Option<Uuid>,
    /// What came of it.
    pub outcome: Option<String>,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<Task> for TaskAnswer {
    fn from(row: Task) -> Self {
        Self {
            id: row.id,
            kind: row.r#type,
            status: row.status,
            priority: row.priority,
            patient_id: row.patient_id,
            encounter_id: row.encounter_id,
            subject_type: row.subject_type,
            subject_id: row.subject_id,
            title: row.title,
            description: row.description,
            assignee_type: row.assignee_type,
            assignee_user_id: row.assignee_user_id,
            assignee_team_key: row.assignee_team_key,
            due_at: row.due_at,
            sla_state: row.sla_state,
            expires_at: row.expires_at,
            source_event_id: row.source_event_id,
            completed_at: row.completed_at,
            completed_by_id: row.completed_by_id,
            outcome: row.outcome,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const TASKS: Resource = Resource {
    path: path::TASKS,
    one: "task",
    many: "tasks",
    operation: "Task",
    tag: "tasks",
    read: Permission::TaskRead,
    write: Permission::TaskWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    let there_already = "A task of that type already exists for that source event.";
    let mut routes = vec![
        TASKS.list(list).describe(
            "One work engine; the streams are `type` filters rather than separate systems. A personal \
             inbox is `assigneeUserId` plus `status=OPEN`, sorted by `dueAt` ascending, so a task with \
             no due date sorts last rather than first.",
        ),
        TASKS.create(give).says(409, there_already),
        TASKS.read(read),
        TASKS.update(change).says(
            409,
            "A task of that type already exists for that source event, or this one was changed after \
             `unchangedSince`.",
        ),
    ];
    let moved = &[(200, "The task after the move.")];
    let steps = [
        Route::new(
            Method::POST,
            path::complete_task("{id}"),
            needs(TASKS.write, complete),
            About {
                operation: "completeTask",
                tag: TASKS.tag,
                summary: "Complete a task.",
                description: "An open, in-progress or on-hold task becomes done, stamping \
                    `completedAt`, `completedById` and the `outcome` from the body.",
                answers: moved,
            },
        ),
        Route::new(
            Method::POST,
            path::cancel_task("{id}"),
            needs(TASKS.write, cancel),
            About {
                operation: "cancelTask",
                tag: TASKS.tag,
                summary: "Cancel a task.",
                description: "The same three states become cancelled. Done, cancelled and expired are \
                    terminal.",
                answers: moved,
            },
        ),
    ];
    let id = "The task's id (UUIDv7).";
    let too_late =
        "The task is not in a state that allows this, or was changed after `unchangedSince`.";
    routes.extend(steps.map(|step| step.id_is(id).says(409, too_late)));
    routes
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<TaskQuery>,
) -> Result<Json<Page<TaskAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("type", query.kind)
        .maybe_is("status", query.status)
        .maybe_is("priority", query.priority)
        .maybe_is("patientId", query.patient_id)
        .maybe_is("assigneeUserId", query.assignee_user_id)
        .maybe_is("assigneeTeamKey", query.assignee_team_key)
        .maybe_is("assigneeType", query.assignee_type)
        .maybe_is("slaState", query.sla_state)
        .maybe_is("subjectType", query.subject_type)
        .maybe_is("subjectId", query.subject_id)
        .given(query.inbox_for, |filter, person| {
            let theirs = Filter::default().is("assigneeUserId", person);
            let of_a_team = Filter::default().is("assigneeType", TaskAssigneeType::Team);
            filter.either([theirs, of_a_team])
        })
        .given(query.open, |filter, open| match open {
            Flag::True => filter.is_one_of("status", OPEN),
            Flag::False => filter.is_none_of("status", OPEN),
        })
        .within("dueAt", query.from, query.to);
    let order = match query.sort {
        TaskSort::DueAt => query.order.of("dueAt"),
        TaskSort::Priority => query.order.of("priority"),
        TaskSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller.list::<Task>(&filter, &[order], query.paging).await?;
    Ok(Json(page.map(TaskAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<TaskAnswer>, Problem> {
    Ok(Json(caller.read::<Task>(id).await?.into()))
}

/// What is written about a task that somebody is given: what was said about it, and who gave it to them.
///
/// Whoever is given a task about a patient by somebody else may open that patient's chart. So who gave
/// it is never something to say in the body.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Given<T> {
    #[serde(flatten)]
    said: T,
    assigned_by_id: Option<Uuid>,
}

async fn give(
    caller: &mut Caller,
    Body(new): Body<NewTask>,
) -> Result<Created<TaskAnswer>, Problem> {
    let given = Given {
        said: new,
        assigned_by_id: caller.staff().await?,
    };
    let task: Task = caller.insert(&given).await?;
    Ok(Created::at(path::task(task.id), task.into()))
}

async fn change(
    caller: &mut Caller,
    Id(id): Id,
    Query(seen): Query<Seen>,
    Change(change): Change<TaskChange>,
) -> Result<Json<TaskAnswer>, Problem> {
    let mut task = caller.hold::<Task>(id).await?;
    seen.is_current(&task)?;
    // It is for one or the other. Whoever had it before would otherwise still have it in their inbox.
    let beside = match task.assignee_type {
        TaskAssigneeType::User => change.details.assignee_team_key.is_some(),
        TaskAssigneeType::Team => change.details.assignee_user_id.is_some(),
    };
    match change.assignee_type {
        Some(TaskAssigneeType::User) => task = task.emptying("assigneeTeamKey"),
        Some(TaskAssigneeType::Team) => task = task.emptying("assigneeUserId"),
        None if beside => {
            let problem = "A task is for a person or for a team, and not for both.";
            return Err(Problem::validation(problem, Vec::new()).at(
                "assigneeType",
                "has to say so when it was for a person and is for a team now, or the other way round",
            ));
        }
        None => {}
    }
    // Whoever gives it to somebody else answers for that, and not whoever gave it the last time.
    let by = change.details.assignee_user_id.and(caller.staff().await?);
    if change.details.assignee_user_id.is_some() && by.is_none() {
        task = task.emptying("assignedById");
    }
    let given = Given {
        said: change,
        assigned_by_id: by,
    };
    Ok(Json(caller.update(task, &given).await?.into()))
}

/// What can become of a task. One that is over stays over: nobody would trust an empty inbox if what had
/// left it could come back.
const fn next(status: TaskStatus) -> &'static [TaskStatus] {
    use TaskStatus::{Cancelled, Done, Expired, InProgress, OnHold, Open};
    match status {
        Open => &[InProgress, OnHold, Done, Cancelled, Expired],
        InProgress => &[OnHold, Done, Cancelled, Expired],
        OnHold => &[InProgress, Done, Cancelled, Expired],
        Done | Cancelled | Expired => &[],
    }
}

async fn complete(
    caller: &mut Caller,
    Id(id): Id,
    Query(seen): Query<Seen>,
    MaybeBody(completion): MaybeBody<Completion>,
) -> Result<Json<TaskAnswer>, Problem> {
    end(caller, id, seen, TaskStatus::Done, completion).await
}

async fn cancel(
    caller: &mut Caller,
    Id(id): Id,
    Query(seen): Query<Seen>,
    MaybeBody(Nothing {}): MaybeBody<Nothing>,
) -> Result<Json<TaskAnswer>, Problem> {
    let nothing = Completion::default();
    end(caller, id, seen, TaskStatus::Cancelled, nothing).await
}

/// Ends the task that a message in this thread answers, in the transaction of the message. One that stayed open after its
/// answer was sent would be answered once more.
pub(crate) async fn answered(caller: &mut Caller, id: Uuid, thread: Uuid) -> Result<(), Problem> {
    caller.needs(Permission::TaskWrite)?;
    let task = caller.hold::<Task>(id).await?;
    let is_about_a_thread = task.subject_type.as_deref() == Some(MessageThread::NAME);
    if !is_about_a_thread || task.subject_id != Some(thread) {
        let problem = "A message can only end a task about its own thread.";
        return Err(Problem::validation(problem, Vec::new())
            .at("taskId", "this task is not about this thread"));
    }
    let nothing = Completion::default();
    end(caller, id, Seen::default(), TaskStatus::Done, nothing).await?;
    Ok(())
}

/// Ends a task, and says who did and when. That holds for one that is called off as well: it has left
/// somebody's inbox, and when it left is what whoever counts them wants to know.
///
/// A program cannot do it. If it could clear the list of results to look at, nobody would have looked.
async fn end(
    caller: &mut Caller,
    id: Uuid,
    seen: Seen,
    to: TaskStatus,
    completion: Completion,
) -> Result<Json<TaskAnswer>, Problem> {
    let by = caller.user().await?;
    let task = caller.hold::<Task>(id).await?;
    seen.is_current(&task)?;
    transition("task", task.status, to, next(task.status))?;
    let ended = json!({
        "status": to,
        "completedAt": caller.now(),
        "completedById": by,
        "outcome": completion.outcome,
    });
    Ok(Json(caller.update(task, &ended).await?.into()))
}
