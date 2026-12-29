//! What somebody has to do: who is given it, where they find it, and how it ends.

use openrunic_api_core::Kind;
use openrunic_api_inbox::{path, tasks::TaskAnswer};
use openrunic_database::tables::inbox::Task;
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    colleague, filled, finds, for_a_person, for_a_team, her_visit, just, listed, new_task, noted,
    practice, program, refused, row, rows, sorts, task, testina, text, told, with, wrong,
};

#[tokio::test]
async fn a_list_finds_what_was_asked_for_and_sorts_it() {
    let demo = practice().await;
    let (clinician, colleague) = (demo.signed_in_as("clinician"), colleague(&demo).await);
    let (testina, report) = (testina(&demo).await, Uuid::now_v7());
    let for_a_colleague = for_a_person(colleague.user);
    for except in [
        json!({ "type": "FAX", "status": "IN_PROGRESS", "assigneeTeamKey": "nursing" }),
        json!({ "priority": "LOW", "status": "DONE", "patientId": testina }),
        json!({ "priority": "URGENT", "slaState": "BREACH", "dueAt": "2026-08-15T09:19:59.999Z" }),
        json!({ "subjectType": "DiagnosticReport", "subjectId": report, "status": "ON_HOLD" }),
        with(json!({ "status": "CANCELLED" }), for_a_colleague.clone()),
        with(json!({ "status": "EXPIRED" }), for_a_colleague),
    ] {
        task(&demo, except).await;
    }
    let rows = rows::<Task>(&demo).await;
    let list = path::TASKS;
    for (parameter, value) in [
        ("type", "FAX".to_owned()),
        ("status", "OPEN".to_owned()),
        ("priority", "HIGH".to_owned()),
        ("patientId", testina.to_string()),
        ("assigneeUserId", colleague.user.to_string()),
        ("assigneeTeamKey", "nursing".to_owned()),
        ("assigneeType", "TEAM".to_owned()),
        ("slaState", "BREACH".to_owned()),
        ("subjectType", "DiagnosticReport".to_owned()),
        ("subjectId", report.to_string()),
    ] {
        let question = format!("{list}?{parameter}={value}");
        finds(&clinician, &question, &rows, |row| row[parameter] == *value).await;
    }
    // Two of the demo practice are due at these moments. The first is in the window, the last is not.
    let (from, to) = ("2026-08-15T09:20:00.000Z", "2026-08-18T05:20:00.000Z");
    let in_between = |row: &Value| {
        row["dueAt"]
            .as_str()
            .is_some_and(|due| (from..to).contains(&due))
    };
    finds(
        &clinician,
        &format!("{list}?from={from}&to={to}"),
        &rows,
        in_between,
    )
    .await;

    // There is still something to do in three of the states, and nothing in the others.
    let open =
        |row: &Value| ["OPEN", "IN_PROGRESS", "ON_HOLD"].contains(&row["status"].as_str().unwrap());
    finds(&clinician, &format!("{list}?open=true"), &rows, open).await;
    finds(&clinician, &format!("{list}?open=false"), &rows, |row| {
        !open(row)
    })
    .await;
    // With a state as well both have to hold, and that can be impossible.
    let on_hold = format!("{list}?open=true&status=ON_HOLD");
    finds(&clinician, &on_hold, &rows, |row| {
        row["status"] == "ON_HOLD"
    })
    .await;
    let impossible = clinician
        .get(&format!("{list}?open=true&status=DONE"))
        .await;
    assert!(listed(&impossible).is_empty());

    sorts(&clinician, list, "dueAt", &rows, text("dueAt")).await;
    sorts(&clinician, list, "createdAt", &rows, text("createdAt")).await;
    let priorities = |row: &Value| {
        let order = ["LOW", "NORMAL", "HIGH", "URGENT"];
        order
            .iter()
            .position(|priority| row["priority"] == *priority)
    };
    sorts(&clinician, list, "priority", &rows, priorities).await;
    // Unless somebody asks for something else, what is due first is at the top.
    let usual = listed(&clinician.get(list).await);
    let due_first = listed(&clinician.get(&format!("{list}?sort=dueAt&order=asc")).await);
    assert_eq!(usual, due_first);
}

#[tokio::test]
async fn an_inbox_has_what_somebody_was_given_and_what_a_team_was() {
    let demo = practice().await;
    let (clinician, colleague) = (demo.signed_in_as("clinician"), colleague(&demo).await);
    task(&demo, for_a_person(colleague.user)).await;
    task(&demo, for_a_person(clinician.user)).await;
    task(&demo, for_a_team()).await;
    let rows = rows::<Task>(&demo).await;
    let theirs = |row: &Value| row["assigneeUserId"] == json!(colleague.user);
    let of_a_team = |row: &Value| row["assigneeType"] == "TEAM";
    let inbox = format!("{}?inboxFor={}", path::TASKS, colleague.user);
    finds(&clinician, &inbox, &rows, |row| {
        theirs(row) || of_a_team(row)
    })
    .await;
    // Whoever asks for one half as well gets that half.
    finds(
        &clinician,
        &format!("{inbox}&assigneeType=USER"),
        &rows,
        theirs,
    )
    .await;
    finds(
        &clinician,
        &format!("{inbox}&assigneeType=TEAM"),
        &rows,
        of_a_team,
    )
    .await;
}

#[tokio::test]
async fn a_new_task_is_open_unless_something_else_is_said() {
    let demo = practice().await;
    let (clinician, colleague) = (demo.signed_in_as("clinician"), colleague(&demo).await);
    let new = with(new_task(), for_a_person(colleague.user));
    let answer = clinician.post(path::TASKS, &new).await;
    let made: TaskAnswer = told(&answer, 201);
    assert_eq!(answer.header("location"), path::task(made.id));
    let usual = json!({
        "id": made.id,
        "status": "OPEN",
        "priority": "NORMAL",
        "slaState": "OK",
        "createdAt": made.created_at,
        "updatedAt": made.updated_at,
    });
    assert_eq!(filled(&made), with(new, usual));

    let everything = json!({
        "type": "PRIOR_AUTH",
        "status": "ON_HOLD",
        "priority": "URGENT",
        "patientId": testina(&demo).await,
        "encounterId": her_visit(&demo).await,
        "subjectType": "DiagnosticReport",
        "subjectId": Uuid::now_v7(),
        "description": "Before noon.",
        "dueAt": "2026-08-18T12:00:00.000Z",
        "slaState": "AGING",
        "expiresAt": "2026-08-19T12:00:00.000Z",
        "sourceEventId": "event-1",
    });
    let everything = with(with(new_task(), for_a_team()), everything);
    let made = clinician.post(path::TASKS, &everything).await;
    let made: TaskAnswer = told(&made, 201);
    let marks = json!({
        "id": made.id,
        "createdAt": made.created_at,
        "updatedAt": made.updated_at,
    });
    assert_eq!(filled(&made), with(everything.clone(), marks));
    let read = clinician.get(&path::task(made.id)).await;
    assert_eq!(told::<TaskAnswer>(&read, 200), made);

    let mut entry = noted(&demo, "task.created").await;
    let fields = entry["noted"]
        .as_object_mut()
        .unwrap()
        .remove("fields")
        .unwrap();
    // Who gave it is among them, and the answer does not say who that was.
    assert!(fields.as_array().unwrap().contains(&json!("assignedById")));
    let expected = json!({
        "table": "Task",
        "id": made.id,
        "chart": everything["patientId"],
        "visit": everything["encounterId"],
        "by": clinician.user,
        "noted": { "type": "PRIOR_AUTH", "status": "ON_HOLD" },
    });
    assert_eq!(entry, expected);
}

#[tokio::test]
async fn a_task_that_cannot_be_right_is_refused_with_a_reason() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let person = for_a_person(clinician.user);
    let (team, both) = (for_a_team(), with(for_a_team(), person.clone()));
    let one = ": assigneeType must match exactly one of assigneeUserId or assigneeTeamKey";
    for (except, expected) in [
        // It would be in no inbox at all.
        (json!({ "assigneeType": "USER" }), one),
        (json!({ "assigneeType": "TEAM" }), one),
        // It would be in the wrong one, or in two.
        (with(person.clone(), json!({ "assigneeType": "TEAM" })), one),
        (with(team.clone(), json!({ "assigneeType": "USER" })), one),
        (both.clone(), one),
        (with(both, json!({ "assigneeType": "TEAM" })), one),
        (
            with(team.clone(), json!({ "title": "t".repeat(257) })),
            "title: Too big: expected string to have <=256 characters",
        ),
        (
            with(team.clone(), json!({ "description": "d".repeat(20_001) })),
            "description: Too big: expected string to have <=20000 characters",
        ),
        (
            with(team.clone(), json!({ "assigneeTeamKey": "k".repeat(65) })),
            "assigneeTeamKey: Too big: expected string to have <=64 characters",
        ),
        (
            with(team.clone(), json!({ "subjectType": "s".repeat(65) })),
            "subjectType: Too big: expected string to have <=64 characters",
        ),
        (
            with(team, json!({ "sourceEventId": "e".repeat(129) })),
            "sourceEventId: Too big: expected string to have <=128 characters",
        ),
        // Nobody can be given something to do who does not work here.
        (
            for_a_person(Uuid::now_v7()),
            "assigneeUserId: there is no such record",
        ),
    ] {
        let answer = clinician.post(path::TASKS, &with(new_task(), except)).await;
        assert_eq!(wrong(&answer), [expected]);
    }
}

#[tokio::test]
async fn an_event_that_arrives_twice_makes_one_task() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let new = |kind: &str, event: Option<&str>| {
        let mut new = with(with(new_task(), for_a_team()), json!({ "type": kind }));
        if let Some(event) = event {
            new = with(new, json!({ "sourceEventId": event }));
        }
        new
    };
    let first = clinician
        .post(path::TASKS, &new("FAX", Some("event-1")))
        .await;
    assert_eq!(first.status, 201, "{first}");
    let second = clinician
        .post(path::TASKS, &new("FAX", Some("event-1")))
        .await;
    let expected = "A FAX task already exists for source event event-1.";
    assert_eq!(refused(&second, 409), expected);
    // Something else that has to be done because of it is a task as well, and so is another event.
    for new in [new("GENERAL", Some("event-1")), new("FAX", Some("event-2"))] {
        assert_eq!(clinician.post(path::TASKS, &new).await.status, 201);
    }
    // Two that come from no event have nothing in common.
    for _ in 0..2 {
        assert_eq!(
            clinician.post(path::TASKS, &new("FAX", None)).await.status,
            201
        );
    }
    // Another practice has events of its own.
    let elsewhere = practice().await;
    let theirs = elsewhere.signed_in_as("clinician");
    assert_eq!(
        theirs
            .post(path::TASKS, &new("FAX", Some("event-1")))
            .await
            .status,
        201
    );
}

#[tokio::test]
async fn a_task_is_changed_without_touching_the_rest() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let given = task(&demo, json!({ "patientId": testina(&demo).await })).await;
    let address = path::task(given.id);
    let change = json!({
        "priority": "URGENT",
        "title": "Call back today",
        "description": "Before noon.",
        "dueAt": "2026-08-18T12:00:00.000Z",
        "slaState": "BREACH",
        "expiresAt": "2026-08-19T12:00:00.000Z",
    });
    let changed: TaskAnswer = told(&clinician.patch(&address, &change).await, 200);
    let marks = json!({ "updatedAt": changed.updated_at });
    let expected = with(
        with(filled(&TaskAnswer::from(given.clone())), change),
        marks,
    );
    assert_eq!(filled(&changed), expected);
    let entry = json!({
        "table": "Task",
        "id": given.id,
        "chart": given.patient_id,
        "visit": null,
        "by": clinician.user,
        "noted": {
            "type": "GENERAL",
            "fields": ["priority", "title", "description", "dueAt", "slaState", "expiresAt"],
        },
    });
    assert_eq!(noted(&demo, "task.updated").await, entry);

    // How it ends is a step of its own, and who gave it is not for the body to say.
    let to_whom = ": reassigning must name the assignee the new type uses";
    for (change, expected) in [
        (json!({}), ": the patch must change at least one field"),
        (
            json!({ "title": "Mine", "status": "DONE" }),
            ": Unrecognized key: \"status\"",
        ),
        (
            json!({ "title": "Mine", "assignedById": clinician.user }),
            ": Unrecognized key: \"assignedById\"",
        ),
        (json!({ "assigneeType": "TEAM" }), to_whom),
        (json!({ "assigneeType": "USER" }), to_whom),
        (
            json!({ "assigneeType": "TEAM", "assigneeUserId": clinician.user }),
            to_whom,
        ),
    ] {
        assert_eq!(wrong(&clinician.patch(&address, &change).await), [expected]);
    }
    assert_eq!(
        TaskAnswer::from(row::<Task>(&demo, given.id).await),
        changed
    );
}

#[tokio::test]
async fn a_task_leaves_the_inbox_it_was_in_when_somebody_else_is_given_it() {
    let demo = practice().await;
    let (clinician, colleague) = (demo.signed_in_as("clinician"), colleague(&demo).await);
    let given = json!({ "assignedById": colleague.user });
    let given = task(&demo, with(given, for_a_person(clinician.user))).await;
    let address = path::task(given.id);
    // To whom it is given, whose it is then, who answers for that, and what is written about it.
    let steps = [
        (
            for_a_team(),
            (None, Some("front-desk")),
            Some(colleague.user),
            vec!["assigneeType", "assigneeTeamKey", "assigneeUserId"],
        ),
        (
            for_a_person(colleague.user),
            (Some(colleague.user), None),
            Some(clinician.user),
            vec![
                "assigneeType",
                "assigneeUserId",
                "assignedById",
                "assigneeTeamKey",
            ],
        ),
        // Whoever says less changes less.
        (
            json!({ "assigneeUserId": clinician.user }),
            (Some(clinician.user), None),
            Some(clinician.user),
            vec!["assigneeUserId", "assignedById"],
        ),
    ];
    for (change, (person, team), giver, fields) in steps {
        let changed: TaskAnswer = told(&clinician.patch(&address, &change).await, 200);
        let now = (
            changed.assignee_user_id,
            changed.assignee_team_key.as_deref(),
        );
        assert_eq!(now, (person, team), "{change}");
        assert_eq!(
            row::<Task>(&demo, given.id).await.assigned_by_id,
            giver,
            "{change}"
        );
        assert_eq!(
            noted(&demo, "task.updated").await["noted"]["fields"],
            json!(fields)
        );
    }
    // Nobody answers for what a program does, and least of all whoever gave it the last time.
    let answer = program(&demo)
        .patch(&address, &for_a_person(colleague.user))
        .await;
    assert_eq!(answer.status, 200, "{answer}");
    let by_a_program = row::<Task>(&demo, given.id).await;
    assert_eq!(by_a_program.assignee_user_id, Some(colleague.user));
    assert_eq!(by_a_program.assigned_by_id, None);

    let nobody = clinician
        .patch(&address, &for_a_person(Uuid::now_v7()))
        .await;
    assert_eq!(wrong(&nobody), ["assigneeUserId: there is no such record"]);
}

/// Two colleagues take the same task from their team. The second must not take it from the first without a word.
#[tokio::test]
async fn a_change_can_ask_that_the_task_is_still_the_one_that_was_seen() {
    let demo = practice().await;
    let (clinician, colleague) = (demo.signed_in_as("clinician"), colleague(&demo).await);
    let read = task(&demo, for_a_team()).await;
    let seen = |task: &Task| format!("{}?unchangedSince={}", path::task(task.id), task.updated_at);
    let mine = for_a_person(clinician.user);
    let taken = clinician.patch(&seen(&read), &mine).await;
    assert_eq!(taken.status, 200, "{taken}");
    let taken = row::<Task>(&demo, read.id).await;

    let theirs = for_a_person(colleague.user);
    let sentence = "Somebody has changed this task since it was read. Read it again first.";
    let answer = colleague.patch(&seen(&read), &theirs).await;
    assert_eq!(refused(&answer, 409), sentence);
    for step in [path::complete_task(read.id), path::cancel_task(read.id)] {
        let step = format!("{step}?unchangedSince={}", read.updated_at);
        assert_eq!(refused(&just(&colleague, &step).await, 409), sentence);
    }
    assert_eq!(row::<Task>(&demo, read.id).await, taken);

    // Whoever has seen that it is taken can still give it to somebody else.
    let given = colleague.patch(&seen(&taken), &theirs).await;
    assert_eq!(given.status, 200, "{given}");
    let given = row::<Task>(&demo, read.id).await;
    assert_eq!(given.assignee_user_id, Some(colleague.user));
}

#[tokio::test]
async fn nobody_is_given_a_task_beside_whoever_has_it() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let to_a_person = json!({ "assigneeUserId": clinician.user });
    let to_a_team = json!({ "assigneeTeamKey": "nursing" });
    for (now, change) in [
        (for_a_team(), to_a_person),
        (for_a_person(clinician.user), to_a_team),
    ] {
        let given = task(&demo, now).await;
        let answer = clinician.patch(&path::task(given.id), &change).await;
        let expected = "assigneeType: has to say so when it was for a person and is for a team now, \
                        or the other way round";
        assert_eq!(wrong(&answer), [expected]);
        let sentence = "A task is for a person or for a team, and not for both.";
        assert_eq!(refused(&answer, 422), sentence);
        let after = row::<Task>(&demo, given.id).await;
        assert_eq!(TaskAnswer::from(after), TaskAnswer::from(given));
    }
}

#[tokio::test]
async fn a_task_ends_once_and_it_says_who_ended_it() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    for (address, end) in [
        (path::complete_task as fn(Uuid) -> String, "DONE"),
        (path::cancel_task, "CANCELLED"),
    ] {
        for from in ["OPEN", "IN_PROGRESS", "ON_HOLD"] {
            let open = task(&demo, json!({ "status": from })).await;
            let before = Instant::now();
            let ended: TaskAnswer = told(&just(&clinician, &address(open.id)).await, 200);
            let at = ended.completed_at.unwrap();
            assert!((before..=Instant::now()).contains(&at));
            let done = json!({
                "status": end,
                "completedAt": at,
                "completedById": clinician.user,
                "updatedAt": ended.updated_at,
            });
            let expected = with(filled(&TaskAnswer::from(open)), done);
            assert_eq!(filled(&ended), expected, "{from} to {end}");
            let expected = json!({
                "type": "GENERAL",
                "fields": ["status", "completedAt", "completedById"],
                "statusFrom": from,
                "statusTo": end,
            });
            assert_eq!(noted(&demo, "task.updated").await["noted"], expected);
        }
        for over in ["DONE", "CANCELLED", "EXPIRED"] {
            let over = task(&demo, json!({ "status": over })).await;
            let answer = just(&clinician, &address(over.id)).await;
            let expected = format!(
                "A task in {} cannot move to {end}. It can move to: nothing.",
                json!(over.status).as_str().unwrap()
            );
            assert_eq!(refused(&answer, 409), expected);
            assert_eq!(answer.problem().unwrap().kind, Kind::InvalidTransition);
            assert_eq!(row::<Task>(&demo, over.id).await, over);
        }
        // A list of what nobody has looked at yet is not for a program to clear.
        let open = task(&demo, json!({})).await;
        let answer = just(&program(&demo), &address(open.id)).await;
        assert_eq!(
            refused(&answer, 403),
            "This has to be done by a member of staff."
        );
        assert_eq!(row::<Task>(&demo, open.id).await, open);
    }
}

#[tokio::test]
async fn what_came_of_a_task_is_kept_with_it() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let open = task(&demo, json!({})).await.id;
    for (outcome, expected) in [
        (
            String::new(),
            "outcome: Too small: expected string to have >=1 characters",
        ),
        (
            "o".repeat(257),
            "outcome: Too big: expected string to have <=256 characters",
        ),
    ] {
        let answer = clinician
            .post(&path::complete_task(open), &json!({ "outcome": outcome }))
            .await;
        assert_eq!(wrong(&answer), [expected]);
    }
    let outcome = json!({ "outcome": "Reached her by phone." });
    // Of one that is called off there is nothing to tell.
    let answer = clinician.post(&path::cancel_task(open), &outcome).await;
    assert_eq!(wrong(&answer), [": Unrecognized key: \"outcome\""]);
    let done: TaskAnswer = told(
        &clinician.post(&path::complete_task(open), &outcome).await,
        200,
    );
    assert_eq!(done.outcome.as_deref(), Some("Reached her by phone."));
    let fields = json!(["status", "completedAt", "completedById", "outcome"]);
    assert_eq!(
        noted(&demo, "task.updated").await["noted"]["fields"],
        fields
    );
}
