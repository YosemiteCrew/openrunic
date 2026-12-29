//! The worklist of the practice: what is on it, in which order, and what it says about the rest.

use std::collections::BTreeSet;

use futures_util::future::try_join_all;
use openrunic_api_core::testing::Person;
use openrunic_api_inbox::{
    path,
    worklist::{Owner, Source, WorkStatus, Worklist, WorklistEntry},
};
use openrunic_database::{
    Filter,
    tables::{
        inbox::{Task, TaskStatus},
        orders::{Referral, ReferralStatus},
        registration::Patient,
    },
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    colleague, entries, for_a_person, has_to_do_with, new_referral, new_task, newcomer, noted,
    practice, referral, refused, task, testina, told, with,
};

/// The worklist as this person sees it, or the part of it that this question is about.
async fn worklist(person: &Person<'_>, question: &str) -> Worklist {
    told(
        &person.get(&format!("{}{question}", path::WORKLIST)).await,
        200,
    )
}

fn ids(list: &Worklist) -> Vec<Uuid> {
    list.entries.iter().map(|entry| entry.id).collect()
}

#[tokio::test]
async fn everything_that_waits_for_somebody_is_in_one_list() {
    let demo = practice().await;
    let (clinician, testina) = (demo.signed_in_as("clinician"), testina(&demo).await);
    // The three that the demo practice has are all late by now.
    let late = worklist(&clinician, "").await;
    assert_eq!(late.entries.len(), 3);
    assert!(late.entries.iter().all(|entry| entry.overdue));

    let one_day = json!({ "patientId": testina, "dueAt": "2999-08-17T09:00:00.000Z" });
    let one_day = task(&demo, with(one_day, json!({ "status": "ON_HOLD" }))).await;
    let sent = referral(&demo, testina, json!({})).await;
    let list = worklist(&clinician, "").await;
    let expected = [
        WorklistEntry {
            source: Source::Task,
            id: one_day.id,
            patient_id: Some(testina),
            title: "Call back".to_owned(),
            status: WorkStatus::Task(TaskStatus::OnHold),
            owner: Owner {
                user_id: None,
                team_key: Some("front-desk".to_owned()),
            },
            due_at: one_day.due_at,
            overdue: false,
            blocked_by: None,
            href: path::task(one_day.id),
        },
        WorklistEntry {
            source: Source::Referral,
            id: sent.id,
            patient_id: Some(testina),
            title: "Cardiology".to_owned(),
            status: WorkStatus::Referral(ReferralStatus::Sent),
            owner: Owner {
                user_id: Some(clinician.user),
                team_key: None,
            },
            due_at: None,
            overdue: false,
            blocked_by: Some("an appointment".to_owned()),
            href: format!("/bff/v0/referrals/{}", sent.id),
        },
    ];
    assert_eq!(list.entries.data[..3], late.entries.data[..]);
    assert_eq!(list.entries.data[3..], expected);
    assert!(list.withheld.sources.is_empty());
    assert!(list.truncated.sources.is_empty());
}

#[tokio::test]
async fn what_is_over_is_not_on_it() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let mut made = BTreeSet::new();
    for status in [
        "OPEN",
        "IN_PROGRESS",
        "ON_HOLD",
        "DONE",
        "CANCELLED",
        "EXPIRED",
    ] {
        made.insert(task(&demo, json!({ "status": status })).await.id);
    }
    for status in [
        "DRAFT",
        "SENT",
        "ACCEPTED",
        "SCHEDULED",
        "SEEN",
        "COMPLETED",
        "DECLINED",
        "CANCELLED",
        "ENTERED_IN_ERROR",
    ] {
        made.insert(
            referral(&demo, testina, json!({ "status": status }))
                .await
                .id,
        );
    }
    let list = worklist(&demo.signed_in_as("clinician"), "").await;
    let found = list.entries.iter().filter(|entry| made.contains(&entry.id));
    let found: Vec<Value> = found.map(|entry| json!(entry.status)).collect();
    // None of them has a date. The referrals are somebody's, and the tasks are for whoever comes first.
    let expected = [
        "SENT",
        "ACCEPTED",
        "SCHEDULED",
        "SEEN",
        "OPEN",
        "IN_PROGRESS",
        "ON_HOLD",
    ];
    assert_eq!(found, expected);
}

#[tokio::test]
async fn what_is_due_first_is_at_the_top_and_the_order_never_changes() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let mut people = [clinician.user, colleague(&demo).await.user];
    people.sort();
    let [one, other] = people.map(for_a_person);
    let team = |key: &str| json!({ "assigneeType": "TEAM", "assigneeTeamKey": key });
    let undated = json!({});
    let first = json!({ "dueAt": "2026-08-13T09:00:00.000Z" });
    let second = json!({ "dueAt": "2026-08-14T09:00:00.000Z" });
    let mut expected = Vec::new();
    // They are made from the last to the first, so nothing is in its place because of when it was made.
    // The one that is made first is nobody's. A capital letter comes before the small ones, in every
    // language that somebody has set.
    for (due, whose) in [
        (&undated, json!({ "assigneeType": "TEAM" })),
        (&undated, team("front-desk")),
        (&undated, team("Nursing")),
        (&undated, other.clone()),
        (&second, team("front-desk")),
        (&second, team("Nursing")),
        (&second, other),
        (&second, one.clone()),
        (&first, team("front-desk")),
    ] {
        expected.insert(0, task(&demo, with(due.clone(), whose)).await.id);
    }
    // Nothing but its identifier tells this one from the one before it.
    expected.insert(2, task(&demo, with(second, one)).await.id);
    let mut found = ids(&worklist(&clinician, "").await);
    found.retain(|id| expected.contains(id));
    assert_eq!(found, expected);

    // It is the same between a referral and a task: what somebody had first is first.
    let sent = referral(&demo, testina(&demo).await, json!({})).await.id;
    let given = task(&demo, for_a_person(clinician.user)).await.id;
    let mut found = ids(&worklist(&clinician, "").await);
    found.retain(|id| [sent, given].contains(id));
    assert_eq!(found, [sent, given]);
}

#[tokio::test]
async fn the_list_is_turned_page_by_page() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    for _ in 0..2 {
        referral(&demo, testina(&demo).await, json!({})).await;
    }
    let whole = ids(&worklist(&clinician, "").await);
    assert_eq!(whole.len(), 5);
    for (page, on_it) in [
        (1, &whole[..2]),
        (2, &whole[2..4]),
        (3, &whole[4..]),
        (4, &[]),
    ] {
        let list = worklist(&clinician, &format!("?page={page}&pageSize=2")).await;
        assert_eq!(ids(&list), on_it, "page {page}");
        let pages = list.entries.page;
        let numbers = (pages.page, pages.page_size, pages.total, pages.total_pages);
        assert_eq!(numbers, (page, 2, 5, 3));
        // To put one page together all of it was read, and that is what is written down.
        let read = &noted(&demo, "phi.read").await["noted"];
        assert_eq!(read["targetCount"], 5, "{read}");
    }
    // A page that is full to the last line is the only one.
    let list = worklist(&clinician, "?pageSize=5").await;
    assert_eq!(list.entries.page.total_pages, 1);
}

#[tokio::test]
async fn a_window_is_about_tasks_because_a_referral_has_no_date() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let sent = referral(&demo, testina(&demo).await, json!({})).await.id;
    task(&demo, json!({})).await;
    task(&demo, json!({ "dueAt": "2026-08-15T09:19:59.999Z" })).await;
    // Two of the demo practice are due at these moments. The first is in the window, the last is not.
    let window = "?from=2026-08-15T09:20:00.000Z&to=2026-08-18T05:20:00.000Z";
    let list = worklist(&clinician, window).await;
    let [first, second, referral] = &list.entries[..] else {
        panic!("{list:?}");
    };
    assert_eq!(
        first.title,
        "Review abnormal CBC panel - blood by automated count"
    );
    assert_eq!(second.title, "Reply: question about inhaler technique");
    assert_eq!(referral.id, sent);
}

#[tokio::test]
async fn whoever_may_not_see_referrals_is_told_that_there_could_be_some() {
    let demo = practice().await;
    // This one is in a chart that nobody has anything to do with. It is not even looked at.
    referral(&demo, newcomer(&demo).await, json!({})).await;
    for role in ["front-desk", "biller"] {
        let person = demo.signed_in_as(role);
        for number in ["OR-100482", "OR-100500"] {
            let patient = demo.id_of::<Patient>("mrn", number).await.unwrap();
            has_to_do_with(&demo, &person, patient).await;
        }
        let list = worklist(&person, "").await;
        assert_eq!(list.withheld.sources, [Source::Referral], "{role}");
        assert_eq!(list.entries.page.total, 3, "{role}");
        assert!(
            list.entries
                .iter()
                .all(|entry| entry.source == Source::Task),
            "{role}"
        );
        // Where there is nothing to see, that is what it says all the same, on a page that is empty.
        let list = worklist(&person, "?to=2000-01-01T00:00:00.000Z").await;
        assert_eq!(list.withheld.sources, [Source::Referral], "{role}");
        let pages = list.entries.page;
        assert_eq!((pages.total, pages.total_pages), (0, 1), "{role}");
    }
}

#[tokio::test]
async fn one_chart_that_is_not_open_keeps_the_whole_list_back() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let newcomer = newcomer(&demo).await;
    let theirs = json!({ "patientId": newcomer, "dueAt": "2999-08-17T09:00:00.000Z" });
    let theirs = task(&demo, theirs).await.id;
    let refusal = async |question: &str| {
        let answer = clinician
            .get(&format!("{}{question}", path::WORKLIST))
            .await;
        assert_eq!(refused(&answer, 404), "No such patient.", "{question}");
        let refusal = entries(&demo, "chart.access.denied").await.pop().unwrap();
        assert_eq!(refusal.patient_id, Some(newcomer));
        assert!(entries(&demo, "phi.read").await.is_empty());
    };
    refusal("").await;
    // It is at the very end, and still the first page counts it.
    refusal("?pageSize=1").await;

    // Whoever asks for what is open to them gets that on every page, and hears how much there is besides.
    let open = async |question: &str| {
        let list = worklist(&clinician, &format!("?leaveOutClosed=true{question}")).await;
        (
            list.entries.len(),
            list.entries.page.total,
            list.entries.left_out,
        )
    };
    assert_eq!(open("").await, (3, 3, Some(1)));
    assert_eq!(open("&pageSize=1").await, (1, 3, Some(1)));
    assert_eq!(entries(&demo, "chart.access.denied").await.len(), 2);

    // As soon as it is done nobody has to know whose it was. A referral counts just as much.
    let rows = demo.open().await.unwrap();
    let (theirs, done) = (
        Filter::default().is("id", theirs),
        json!({ "status": "DONE" }),
    );
    rows.update::<Task>(&theirs, &done).await.unwrap();
    rows.commit().await.unwrap();
    assert_eq!(worklist(&clinician, "").await.entries.len(), 3);
    referral(&demo, newcomer, json!({})).await;
    assert_eq!(open("").await, (3, 3, Some(1)));
    let before = entries(&demo, "phi.read").await.len();
    let answer = clinician.get(path::WORKLIST).await;
    assert_eq!(refused(&answer, 404), "No such patient.");
    // The tasks had been read by then, and that is written down. The referral had not.
    assert_eq!(entries(&demo, "phi.read").await.len(), before + 1);
    let read = noted(&demo, "phi.read").await;
    assert_eq!(read["noted"]["targetCount"], 3, "{read}");
}

#[tokio::test]
async fn more_than_can_be_looked_at_is_said_and_never_hidden() {
    let demo = practice().await;
    let (clinician, testina) = (demo.signed_in_as("clinician"), testina(&demo).await);
    let new_task = with(new_task(), for_a_person(clinician.user));
    let new_referral = new_referral(&demo, testina);
    // Up to 5000 of each are looked at, and the demo practice has three tasks already.
    let rows = demo.open().await.unwrap();
    // One after the other they would take minutes where the database is not close by.
    let tasks = (3..5000).map(|_| rows.insert::<Task>(&new_task));
    try_join_all(tasks).await.unwrap();
    let referrals = (0..5000).map(|_| rows.insert::<Referral>(&new_referral));
    try_join_all(referrals).await.unwrap();
    rows.commit().await.unwrap();
    let list = worklist(&clinician, "").await;
    assert!(list.truncated.sources.is_empty());
    assert_eq!(list.entries.page.total, 10_000);

    // Whichever tasks are left out, the one that has been due for the longest is not among them.
    let urgent = json!({ "dueAt": "2020-01-01T00:00:00.000Z" });
    let urgent = task(&demo, urgent).await.id;
    let list = worklist(&clinician, "").await;
    assert_eq!(list.truncated.sources, [Source::Task]);
    assert_eq!(list.entries.page.total, 10_000);
    assert_eq!(ids(&list)[0], urgent);

    // Of the referrals it is the newest one, which would be on the last page.
    let newest = referral(&demo, testina, json!({})).await.id;
    let list = worklist(&clinician, "?pageSize=100&page=100").await;
    assert_eq!(list.truncated.sources, [Source::Task, Source::Referral]);
    assert_eq!(list.entries.page.total, 10_000);
    assert!(!ids(&list).contains(&newest));
}
