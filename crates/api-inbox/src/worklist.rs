//! The worklist of the practice: every open task and every referral that is not finished, in one list.

use openrunic_api_core::{
    About, Caller, Json, Method, Page, Pages, Paging, Permission, Problem, Query, Route, inbox,
    needs, referral,
};
use openrunic_database::{
    Filter, Order,
    tables::{
        inbox::{Task, TaskStatus},
        orders::{Referral, ReferralStatus},
    },
};
use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::path;

/// Which part of the worklist.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorklistQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Only tasks due at this moment or later. A referral has no such date and is there in any case.
    pub from: Option<Instant>,
    /// Only tasks due before this moment.
    pub to: Option<Instant>,
}

/// One page of the worklist, and what is not in it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Worklist {
    /// The page.
    #[serde(flatten)]
    pub entries: Page<WorklistEntry>,
    /// What whoever asks may not see. An empty list would have told them that there is nothing to do.
    pub withheld: Sources,
    /// What there is more of than was looked at. The total counts what was looked at.
    pub truncated: Sources,
}

/// Some of the sources, without a word about how much there is in them.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Sources {
    /// Which ones.
    pub sources: Vec<Source>,
}

/// Where an entry comes from.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// It is a task.
    Task,
    /// It is a referral.
    Referral,
}

/// Something that waits for somebody.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorklistEntry {
    /// Whether it is a task or a referral.
    pub source: Source,
    /// Which one.
    pub id: Uuid,
    /// Which patient it is about.
    pub patient_id: Option<Uuid>,
    /// What there is to do, in one line: the title of the task, or the specialty of the referral.
    pub title: String,
    /// What state it is in.
    #[schemars(with = "String")]
    pub status: WorkStatus,
    /// Whose it is.
    pub owner: Owner,
    /// When it is due. A referral has no such date.
    pub due_at: Option<Instant>,
    /// Whether that was before now. It is worked out for every answer, so it is never out of date.
    pub overdue: bool,
    /// What has to happen before the owner can go on. A task waits for nothing: that would be another
    /// task.
    pub blocked_by: Option<String>,
    /// Where it is, because this list is not where the work is done.
    pub href: String,
}

/// The state of a task or of a referral, in its own words.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum WorkStatus {
    /// Of a task.
    Task(TaskStatus),
    /// Of a referral.
    Referral(ReferralStatus),
}

/// Whose work it is. With neither it is nobody's yet.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Owner {
    /// The person.
    pub user_id: Option<Uuid>,
    /// The team.
    pub team_key: Option<String>,
}

impl WorklistEntry {
    fn of_a_task(task: Task, now: Instant) -> Self {
        Self {
            source: Source::Task,
            id: task.id,
            patient_id: task.patient_id,
            title: task.title,
            status: WorkStatus::Task(task.status),
            owner: Owner {
                user_id: task.assignee_user_id,
                team_key: task.assignee_team_key,
            },
            due_at: task.due_at,
            overdue: task.due_at.is_some_and(|due| due < now),
            blocked_by: None,
            href: path::task(task.id),
        }
    }

    fn of_a_referral(referral: Referral) -> Self {
        Self {
            source: Source::Referral,
            id: referral.id,
            patient_id: Some(referral.patient_id),
            blocked_by: referral::awaiting(&referral).map(str::to_owned),
            title: referral.specialty_display,
            status: WorkStatus::Referral(referral.status),
            owner: Owner {
                user_id: Some(referral.referred_by_id),
                team_key: None,
            },
            due_at: None,
            overdue: false,
            href: format!("{}/{}", referral::PATH, referral.id),
        }
    }
}

pub(crate) fn route() -> Route {
    Route::new(
        Method::GET,
        path::WORKLIST,
        needs(Permission::TaskRead, worklist),
        About {
            operation: "getAdminWorklist",
            tag: "admin",
            summary: "The administrative worklist.",
            description: "Open tasks and outstanding referrals across the practice, one entry per \
                source, ordered by due date and owner. The window narrows tasks by due date; the \
                referral half is the whole open tray. Callers holding `task.read` but not \
                `order.read` receive the task half with the referral source withheld explicitly \
                rather than shown empty. A source with more outstanding work than one assembly reads \
                is named in `truncated`, so `total` is never read as the whole tray.",
            answers: &[(
                200,
                "One page of the worklist, plus which sources were withheld and which were truncated.",
            )],
        },
    )
}

/// How much of each source is looked at.
///
/// The two are sorted together, so neither of them can be read page by page, and something has to end
/// it. What there is more of is named in the answer.
const MOST: u32 = 5000;

async fn worklist(
    caller: &mut Caller,
    Query(query): Query<WorklistQuery>,
) -> Result<Json<Worklist>, Problem> {
    let now = caller.now();
    let (mut withheld, mut truncated) = (Sources::default(), Sources::default());

    // All open states are one question. A task that goes from one to the other between two of them
    // would be in both answers, or in neither.
    let open = Filter::default()
        .is_one_of("status", inbox::OPEN)
        .within("dueAt", query.from, query.to);
    let most = Paging {
        page: 1,
        page_size: MOST,
        ..query.paging
    };
    let tasks = caller
        .list::<Task>(&open, &[Order::Rising("dueAt")], most)
        .await?;
    let mut left_out = tasks.left_out;
    if tasks.page.total_pages > 1 {
        truncated.sources.push(Source::Task);
    }
    let tasks = tasks.data.into_iter();
    let mut entries: Vec<_> = tasks
        .map(|task| WorklistEntry::of_a_task(task, now))
        .collect();

    if caller.may(Permission::OrderRead) {
        let open = Filter::default().is_one_of("status", referral::OPEN);
        let oldest = [Order::Rising("createdAt")];
        let referrals = caller.list::<Referral>(&open, &oldest, most).await?;
        left_out = left_out
            .zip(referrals.left_out)
            .map(|(one, other)| one + other);
        if referrals.page.total_pages > 1 {
            truncated.sources.push(Source::Referral);
        }
        entries.extend(referrals.data.into_iter().map(WorklistEntry::of_a_referral));
    } else {
        withheld.sources.push(Source::Referral);
    }

    sort(&mut entries);
    Ok(Json(Worklist {
        entries: Page {
            left_out,
            ..part(entries, query.paging)
        },
        withheld,
        truncated,
    }))
}

/// What has been due for the longest comes first, and what has no date last. The rest only keeps the
/// order the same from one page to the next.
fn sort(entries: &mut [WorklistEntry]) {
    entries.sort_by_cached_key(|entry| {
        let Owner { user_id, team_key } = entry.owner.clone();
        (
            (entry.due_at.is_none(), entry.due_at),
            (user_id.is_none(), user_id),
            (team_key.is_none(), team_key),
            entry.id,
        )
    });
}

/// One page of a list that is put together here and not in the database.
fn part(entries: Vec<WorklistEntry>, paging: Paging) -> Page<WorklistEntry> {
    let Paging {
        page, page_size, ..
    } = paging;
    let total = entries.len() as u64;
    let before = page.saturating_sub(1).saturating_mul(page_size.into());
    let before = usize::try_from(before).unwrap_or(usize::MAX);
    Page {
        data: entries
            .into_iter()
            .skip(before)
            .take(page_size as usize)
            .collect(),
        page: Pages {
            page,
            page_size,
            total,
            total_pages: total.div_ceil(page_size.max(1).into()).max(1),
        },
        left_out: None,
    }
}
