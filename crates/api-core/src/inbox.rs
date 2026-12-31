//! What waits in the inbox of the practice because a patient has written something or sent a form in.
//!
//! Patients answer in the portal, a program that they use can write in the same conversation where the staff do, and a
//! form is finished in a third place. No group of routes depends on another, so what all three owe the practice is said
//! here. The inbox is the one list that the staff work through. Nobody goes through every conversation and every form to
//! see whether there is something new in it.

use openrunic_database::{
    Error, Filter, Order, Practice,
    tables::{
        Table,
        forms::FormSubmission,
        inbox::{Message, MessageThread, Task, TaskAssigneeType, TaskStatus, TaskType},
        practice::{RoleAssignment, User, UserFacility, UserStatus},
    },
};
use serde_json::json;
use uuid::Uuid;

use crate::{
    Caller, Problem,
    relationship::{Reader, Reason},
};

/// The states in which there is still something to do.
pub const OPEN: [TaskStatus; 3] = [TaskStatus::Open, TaskStatus::InProgress, TaskStatus::OnHold];

/// The team that gets what is for nobody in particular. A team is a name and no row, and every item of a team is in the
/// inbox of everybody who works here.
const TEAM: &str = "nursing";

/// Where the practice has put somebody down: at the sites of their own, and at those that one of their roles is narrowed to.
/// Nothing stands for every site. That is where somebody works who has a role in the whole practice and no site of their own.
async fn sites_of(practice: &Practice, user: Uuid) -> Result<Option<Vec<Uuid>>, Error> {
    let theirs = Filter::default().is("userId", user);
    let mut sites: Vec<Uuid> = practice
        .values::<UserFacility, _>("facilityId", &theirs)
        .await?;
    let roles: Vec<Option<Uuid>> = practice
        .values::<RoleAssignment, _>("facilityId", &theirs)
        .await?;
    sites.extend(roles.iter().flatten());
    let is_everywhere = sites.is_empty() && roles.contains(&None);
    Ok((!is_everywhere).then_some(sites))
}

/// A patient has written in this conversation, and somebody has to read it.
///
/// It waits for whoever of the staff wrote last, because that is who was answered. It waits for the team when there is
/// nobody, when they do not work here any more, and when they have no lasting reason to open the chart. They would only
/// hear that something waits, and nobody else would hear of it.
///
/// One item is enough for everything that is said in a conversation while it waits with somebody who can read it. Each
/// message changes it, so whoever closes it can say how far they have read with its `updatedAt`.
///
/// The item has the subject of the conversation and not the words: whoever may see tasks is not always somebody who may
/// read messages. It says neither who gave it to anybody, because nobody did, nor by when it is due, because nobody has
/// promised anything.
///
/// # Errors
///
/// When the database cannot be reached.
pub async fn patient_wrote(caller: &mut Caller, thread: &MessageThread) -> Result<(), Problem> {
    let works_here = Filter::default().is("status", UserStatus::Active);
    let by_the_staff = Filter::default()
        .is("threadId", thread.id)
        .whose::<User>("senderUserId", works_here.clone());
    let about_it = Filter::default()
        .is("type", TaskType::Message)
        .is("subjectType", MessageThread::NAME)
        .is("subjectId", thread.id)
        .is("patientId", thread.patient_id)
        .is_one_of("status", OPEN);
    let of_a_team = Filter::default().is("assigneeType", TaskAssigneeType::Team);
    let of_somebody = Filter::default().whose::<User>("assigneeUserId", works_here);

    let now = caller.now();
    let practice = caller.practice().await?;
    let latest_first = [Order::Falling("sentAt")];
    let latest: Vec<Message> = practice.list(&by_the_staff, &latest_first, 0..1).await?;
    let last = latest.first().and_then(|message| message.sender_user_id);
    let theirs = about_it.clone().either([of_somebody.clone()]);
    let have_it: Vec<Uuid> = practice
        .values::<Task, _>("assigneeUserId", &theirs)
        .await?;
    let chart = Vec::from_iter(thread.patient_id);
    let mut shut_out = Vec::new();
    for user in have_it.into_iter().chain(last) {
        let sites = sites_of(practice, user).await?;
        let reader = Reader {
            user: Some(user),
            own_chart: None,
            // Only their own sign-in could say more than what the practice has on record. Where that is nothing, the team
            // gets what they have no other reason to open.
            sites: sites.as_deref(),
            now,
        };
        let reasons = reader.reasons(practice, &chart, false).await?;
        // An emergency opens a chart for some hours, and nobody knows when the item will be looked at.
        if reasons.values().all(|reason| *reason == Reason::BreakGlass) {
            shut_out.push(user);
        }
    }

    let of_somebody = of_somebody.is_none_of("assigneeUserId", &shut_out);
    let waits = about_it.either([of_a_team, of_somebody]);
    // Somebody may be closing the item at this very moment. Then this waits for them, and the message gets one of its own.
    if let Some(item) = practice.hold::<Task>(&waits).await? {
        let item = caller.held(item);
        caller.update(item, &json!({})).await?;
        return Ok(());
    }
    let whom = last.filter(|last| !shut_out.contains(last));
    let item = json!({
        "type": TaskType::Message,
        "patientId": thread.patient_id,
        "subjectType": MessageThread::NAME,
        "subjectId": thread.id,
        "title": thread.subject,
        "assigneeType": whom.map_or(TaskAssigneeType::Team, |_| TaskAssigneeType::User),
        "assigneeUserId": whom,
        "assigneeTeamKey": whom.is_none().then_some(TEAM),
    });
    caller.insert::<Task>(&item).await?;
    Ok(())
}

/// A patient has sent this form in, and somebody has to read it. It waits for the team, and has the title of the form.
///
/// # Errors
///
/// When the database cannot be reached.
pub async fn patient_sent_in(
    caller: &mut Caller,
    sent: &FormSubmission,
    title: &str,
) -> Result<(), Problem> {
    let item = json!({
        "type": TaskType::General,
        "patientId": sent.patient_id,
        "subjectType": FormSubmission::NAME,
        "subjectId": sent.id,
        "title": title,
        "assigneeType": TaskAssigneeType::Team,
        "assigneeTeamKey": TEAM,
    });
    caller.insert::<Task>(&item).await?;
    Ok(())
}
