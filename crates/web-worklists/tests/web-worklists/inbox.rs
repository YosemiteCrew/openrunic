//! The inbox: what waits, in which order, and what is said of what is not in the list.

use openrunic_api_inbox::path::TASKS;
use openrunic_api_patients::path::PATIENTS;
use openrunic_api_platform::path::ME;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::inbox::Task;
use serde_json::{Value, json};

use crate::support::{MYSELF, clinic, id, item, lists, page, queries, rows, stand_in, with};

const ITEMS: &str = "Inbox items";

/// The buttons above the list, with the number on each.
fn streams(visitor: &Visitor) -> Vec<String> {
    let group = visitor.find(Role::Group.named("Filter by stream"));
    let buttons = group.all(Role::Button);
    buttons.iter().map(|button| button.name()).collect()
}

/// The one of these buttons that is pressed in.
fn picked(visitor: &Visitor) -> Vec<String> {
    let group = visitor.find(Role::Group.named("Filter by stream"));
    let mut buttons = group.all(Role::Button);
    buttons.retain(|button| button.attribute("aria-pressed") == Some("true"));
    buttons.iter().map(|button| button.name()).collect()
}

#[tokio::test]
async fn what_waits_is_in_the_order_in_which_it_was_promised() {
    let clinic = clinic().await;
    let visitor = clinic.doctor("/inbox").await;

    let expected = [
        "Everything 15",
        "Results 7",
        "Messages 2",
        "Refills 2",
        "Cosign 2",
        "Tasks 2",
    ];
    assert_eq!(streams(&visitor), expected);
    assert_eq!(picked(&visitor), ["Everything 15"]);
    let rows = rows(&visitor, ITEMS);
    assert_eq!(rows.len(), 15);
    let expected = [
        "Refills Sandboxer, Prototypo OR-100913 Levothyroxine 75 mcg, portal request \
         TSH from 8 Aug 2026 is above range, so the dose may need review first. Received 10 Aug, 20:14 \
         Overdue by 17 h 20 min Mine Approve refill",
        "Cosign Nullsson, Placeholder OR-100641 Acute visit note, 9 Aug, awaiting cosign \
         Three days in the queue. The visit is otherwise closed. Received 9 Aug, 17:30 \
         Overdue by 17 h 20 min Mine Cosign note",
        "Results Testperson, Exampla OR-100517 Critical potassium on a metabolic panel \
         Potassium 6.2 mmol/L, above range. Reported 09:40 today by Cedar Reference Lab. Received 12 Aug, 09:41 \
         Due in 40 min Mine Review result",
        "Tasks Stubbins, Dummonde OR-100866 Chase Birchwood Imaging for the ankle X-ray \
         Transmitted 10 Aug at 11:06 and still unacknowledged. Received 12 Aug, 08:00 \
         Due in 1 h 40 min Team pool Mark done Assign to me",
        "Messages Fakeley, Syntheta OR-100702 Asks whether to finish the antibiotic course \
         Portal message, sent 08:40 today. Two days of the course remain. Received 12 Aug, 08:40 \
         Due 12 Aug, 17:00 Mine Reply",
    ];
    assert_eq!(rows[..5], expected);
    let practice = "Tasks Practice-wide Physiotherapy prior authorisation expires on 20 Aug \
                    Practice-wide task. Renew before the first appointment of next week. Received 12 Aug, 07:30 \
                    Due 14 Aug, 17:00 Team pool Mark done Assign to me";
    assert!(rows.iter().any(|row| row == practice), "{rows:#?}");
    visitor.sees("15 open items");
    visitor.sees("2 past their due time. The oldest is overdue by 17 h 20 min.");
    visitor.does_not_see("not listed");
    visitor.does_not_see("The rest are on pages");
}

#[tokio::test]
async fn one_stream_can_be_seen_alone() {
    let clinic = clinic().await;
    let mut visitor = clinic.doctor("/inbox").await;
    let all = rows(&visitor, ITEMS);
    for (button, address, label) in [
        ("Results 7", "results", "Results"),
        ("Messages 2", "messages", "Messages"),
        ("Refills 2", "refills", "Refills"),
        ("Cosign 2", "cosign", "Cosign"),
        ("Tasks 2", "tasks", "Tasks"),
    ] {
        visitor.press(button).await;
        assert_eq!(visitor.address(), format!("/inbox?stream={address}"));
        assert_eq!(picked(&visitor), [button]);
        let expected: Vec<_> = all
            .iter()
            .filter(|row| row.starts_with(label))
            .cloned()
            .collect();
        assert_eq!(rows(&visitor, ITEMS), expected);
        visitor.find(Role::Heading.named(&format!("{label} stream")));
        // The numbers stay those of the whole inbox, and so does what stands beside it.
        assert_eq!(streams(&visitor)[0], "Everything 15");
        visitor.sees("15 open items");
    }
    visitor.press("Everything 15").await;
    assert_eq!(rows(&visitor, ITEMS), all);
}

#[tokio::test]
async fn whose_items_are_shown_can_be_picked() {
    let clinic = clinic().await;
    let mut visitor = clinic.doctor("/inbox?stream=refills").await;
    assert_eq!(visitor.find("Assignment").chosen(), "Everything");

    visitor.choose("Assignment", "Mine");
    visitor.press("Show").await;
    // The stream that was picked before stays picked.
    assert_eq!(visitor.address(), "/inbox?stream=refills&assignment=mine");
    assert_eq!(rows(&visitor, ITEMS).len(), 1);
    assert_eq!(streams(&visitor)[0], "Everything 9");

    visitor.choose("Assignment", "Team pool");
    visitor.press("Show").await;
    assert_eq!(streams(&visitor)[0], "Everything 6");
    // And whose they are stays picked when somebody picks another stream.
    visitor.press("Tasks 2").await;
    assert_eq!(visitor.find("Assignment").chosen(), "Team pool");
    assert_eq!(rows(&visitor, ITEMS).len(), 2);
    assert!(
        rows(&visitor, ITEMS)
            .iter()
            .all(|row| row.contains("Team pool"))
    );
}

#[tokio::test]
async fn everything_that_can_be_picked_is_a_command_as_well() {
    let clinic = clinic().await;
    let mut visitor = clinic.doctor("/inbox").await;
    let list = visitor.find(Role::Listbox.named("Commands"));
    let commands: Vec<_> = list
        .all(Role::Option)
        .iter()
        .map(|command| command.name())
        .collect();
    let expected = [
        "Show results in the inbox",
        "Show messages in the inbox",
        "Show refills in the inbox",
        "Show cosign in the inbox",
        "Show tasks in the inbox",
        "Show every inbox stream",
        "Show only my inbox items",
        "Show the team pool",
    ];
    assert_eq!(commands, expected);
    for (command, pressed) in [
        ("Show results in the inbox", "Results 7"),
        ("Show messages in the inbox", "Messages 2"),
        ("Show refills in the inbox", "Refills 2"),
        ("Show cosign in the inbox", "Cosign 2"),
        ("Show tasks in the inbox", "Tasks 2"),
        ("Show every inbox stream", "Everything 15"),
    ] {
        visitor.press(Role::Option.named(command)).await;
        assert_eq!(picked(&visitor), [pressed]);
    }
    visitor
        .press(Role::Option.named("Show only my inbox items"))
        .await;
    assert_eq!(visitor.find("Assignment").chosen(), "Mine");
    visitor
        .press(Role::Option.named("Show the team pool"))
        .await;
    assert_eq!(visitor.find("Assignment").chosen(), "Team pool");
}

#[tokio::test]
async fn the_api_is_asked_for_everything_that_waits_for_somebody() {
    let (api, mut visitor) = stand_in().await;
    lists(&api, TASKS, &[item(20, "GENERAL", json!({}))]);
    for (address, expected) in [
        ("/inbox", None),
        ("/inbox?assignment=mine", Some("assigneeType=USER")),
        ("/inbox?assignment=team", Some("assigneeType=TEAM")),
        // One stream is a part of what came, so that the numbers of the others are still there.
        ("/inbox?stream=refills", None),
    ] {
        visitor.open(address).await;
        let asked = queries(&api, TASKS);
        let asked = asked.last().unwrap();
        let has = |part: &str| asked.split('&').any(|it| it == part);
        assert!(
            has("open=true") && has(&format!("inboxFor={MYSELF}")),
            "{asked}"
        );
        assert!(has("leaveOutClosed=true"), "{asked}");
        assert!(!asked.contains("type="), "{asked}");
        match expected {
            Some(part) => assert!(has(part), "{asked}"),
            None => assert!(!asked.contains("assigneeType"), "{asked}"),
        }
    }
}

#[tokio::test]
async fn an_empty_inbox_says_so_and_leads_to_the_day() {
    let (api, mut visitor) = stand_in().await;
    lists(&api, TASKS, &[]);
    visitor.open("/inbox").await;
    visitor.sees("Inbox zero, for now");
    visitor.sees("What patients write to you and the forms they send in land here as they arrive");
    visitor.sees("New results are in the results queue.");
    visitor.sees("Nothing is overdue.");
    let schedule = visitor.find(Role::Link.named("Go to the schedule"));
    assert_eq!(schedule.attribute("href"), Some("/schedule"));

    // One stream with nothing in it is not an empty inbox.
    lists(&api, TASKS, &[item(20, "GENERAL", json!({}))]);
    visitor.open("/inbox?stream=refills").await;
    // Nobody has promised when it will be done, so nobody says that there is still time.
    visitor.sees("Nothing is overdue. An item without a due time says when it was received.");
    visitor.sees("No refills waiting");
    visitor.does_not_see("Inbox zero");
    visitor.press("Everything 1").await;
    assert_eq!(rows(&visitor, ITEMS).len(), 1);
}

/// What a patient sends in is for whoever is there, and nobody looks after every patient.
#[tokio::test]
async fn one_closed_chart_does_not_hide_the_rest_of_the_inbox() {
    let clinic = clinic().await;
    let mut visitor = clinic.doctor("/inbox").await;
    let open = rows(&visitor, ITEMS);
    visitor.does_not_see("closed to you");
    let gone = clinic.long_gone().await;
    let sent_in = json!({
        "type": "GENERAL", "title": "Sleep diary", "patientId": gone,
        "assigneeType": "TEAM", "assigneeTeamKey": "nursing",
    });
    let _: Task = clinic.demo.insert(&sent_in).await.unwrap();
    visitor.open("/inbox").await;
    assert_eq!(rows(&visitor, ITEMS), open);
    visitor.sees(
        "1 item is in a chart that is closed to you, so it is not shown here. \
         Whoever has seen the patient or is in their care team can open such a chart",
    );
    visitor.does_not_see("Sleep diary");
}

#[tokio::test]
async fn an_inbox_is_not_called_empty_while_something_is_left_out_of_it() {
    let (api, mut visitor) = stand_in().await;
    let nothing = with(page(&[], 0), json!({ "leftOut": 2 }));
    api.answers("GET", TASKS, &nothing);
    for (address, empty) in [
        ("/inbox", "Inbox zero"),
        ("/inbox?stream=refills", "No refills waiting"),
    ] {
        visitor.open(address).await;
        visitor.sees("2 items are in charts that are closed to you, so they are not shown here.");
        visitor.does_not_see(empty);
    }
    // Who can help is said in the language of the rest of the page.
    visitor.reads("es");
    visitor.open("/inbox").await;
    visitor.sees(
        "2 elementos están en historias clínicas cerradas para usted, así que no se muestran aquí. \
         Quien haya atendido al paciente o forme parte de su equipo asistencial puede abrir una historia clínica así",
    );
}

#[tokio::test]
async fn an_inbox_that_does_not_come_says_so_and_can_be_asked_for_again() {
    let (api, mut visitor) = stand_in().await;
    api.is_silent("GET", TASKS);
    visitor.open("/inbox").await;
    visitor.sees("No connection to the server");
    visitor.does_not_see("Inbox zero");
    visitor.does_not_see("open items");

    lists(&api, TASKS, &[item(20, "GENERAL", json!({}))]);
    visitor.press("Try again").await;
    assert_eq!(rows(&visitor, ITEMS).len(), 1);
}

#[tokio::test]
async fn whoever_does_not_work_here_has_an_empty_inbox_and_not_everybodys() {
    let (api, mut visitor) = stand_in().await;
    let nobody = json!({ "roles": ["clinician"], "permissions": [], "userId": null });
    api.answers("GET", ME, &nobody);
    visitor.open("/inbox").await;
    visitor.sees("Inbox zero, for now");
    assert!(queries(&api, TASKS).is_empty());

    api.is_silent("GET", ME);
    visitor.open("/inbox").await;
    visitor.sees("No connection to the server");
    assert!(queries(&api, TASKS).is_empty());
}

#[tokio::test]
async fn an_item_of_the_practice_is_not_one_whose_patient_has_no_name_here() {
    let (api, mut visitor) = stand_in().await;
    let tasks = [
        item(20, "GENERAL", json!({ "patientId": null })),
        item(21, "GENERAL", json!({ "patientId": id(99) })),
        item(22, "GENERAL", json!({})),
    ];
    lists(&api, TASKS, &tasks);
    visitor.open("/inbox").await;

    let listed = rows(&visitor, ITEMS);
    assert!(
        listed[0].starts_with("Tasks Practice-wide Item 20"),
        "{listed:?}"
    );
    assert!(
        listed[1].starts_with("Tasks Patient record Item 21"),
        "{listed:?}"
    );
    assert!(
        listed[2].starts_with("Tasks Patientsson, Testina OR-100482 Item 22"),
        "{listed:?}"
    );

    // Without any name each of them is still in the list.
    api.is_silent("GET", PATIENTS);
    visitor.reload().await;
    assert_eq!(rows(&visitor, ITEMS).len(), 3);
}

#[tokio::test]
async fn what_an_item_says_about_its_time_is_in_words() {
    let (api, mut visitor) = stand_in().await;
    // It is 10:20.
    let due = |number, at: Value| item(number, "GENERAL", json!({ "dueAt": at }));
    let tasks = [
        due(20, json!(null)),
        due(21, json!("2026-08-12T14:21:00.000Z")),
        due(22, json!("2026-08-12T14:20:30.000Z")),
        due(23, json!("2026-08-12T10:20:00.000Z")),
        due(24, json!("2026-08-12T10:19:00.000Z")),
        due(25, json!("2026-08-10T10:20:00.000Z")),
    ];
    lists(&api, TASKS, &tasks);
    visitor.open("/inbox").await;

    let said: Vec<_> = rows(&visitor, ITEMS)
        .iter()
        .map(|row| row.split("11 Aug, 09:00 ").nth(1).unwrap().to_owned())
        .collect();
    let expected = [
        "Overdue by 2 d Mine Mark done",
        "Overdue by 1 min Mine Mark done",
        "Due in 0 min Mine Mark done",
        "Due in 4 h Mine Mark done",
        "Due 12 Aug, 14:21 Mine Mark done",
        // Nothing was promised about this one, so nothing is said.
        "Mine Mark done",
    ];
    assert_eq!(said, expected);
}

#[tokio::test]
async fn what_belongs_to_the_office_is_counted_and_not_listed() {
    let (api, mut visitor) = stand_in().await;
    let kinds = [
        "DOCUMENT",
        "FAX",
        "PRIOR_AUTH",
        "CLAIM_EXCEPTION",
        "GENERAL",
    ];
    let tasks: Vec<_> = (20..)
        .zip(kinds)
        .map(|(number, kind)| item(number, kind, json!({})))
        .collect();
    lists(&api, TASKS, &tasks);
    visitor.open("/inbox").await;

    assert_eq!(rows(&visitor, ITEMS).len(), 1);
    assert_eq!(streams(&visitor)[0], "Everything 1");
    visitor.sees("1 open item");
    visitor.sees("4 of the items on this page are not listed, because they belong to an administrative worklist");
    visitor.does_not_see("The rest are on pages");
}

#[tokio::test]
async fn a_long_inbox_shows_what_was_promised_first_and_says_how_much_there_is() {
    let (api, mut visitor) = stand_in().await;
    let mut tasks: Vec<_> = (100..220)
        .map(|number| item(number, "GENERAL", json!({})))
        .collect();
    // The last one of all is the only one that was promised to anybody.
    tasks.push(item(
        220,
        "REFILL",
        json!({ "dueAt": "2026-08-12T09:20:00.000Z" }),
    ));
    api.answers("GET", TASKS, &page(&tasks[..100], tasks.len()));
    visitor.open("/inbox").await;
    let first = queries(&api, TASKS);
    let second = first[0].replace("page=1&", "page=2&");
    api.answers(
        "GET",
        &format!("{TASKS}?{second}"),
        &page(&tasks[100..], tasks.len()),
    );
    visitor.open("/inbox").await;

    let listed = rows(&visitor, ITEMS);
    assert_eq!(listed.len(), 100);
    assert!(listed[0].contains("Item 220"), "{}", listed[0]);
    visitor.sees("121 open items");
    visitor.sees("100 of 121 items. The rest are on pages this screen cannot reach.");
    assert_eq!(streams(&visitor)[..2], ["Everything 121", "Results 0"]);

    // The one stream that is short enough says nothing of the kind.
    visitor.press("Refills 1").await;
    visitor.does_not_see("The rest are on pages");
}

#[tokio::test]
async fn a_long_stream_is_named_where_only_its_items_are_counted() {
    let (api, mut visitor) = stand_in().await;
    let mut tasks: Vec<_> = (100..220)
        .map(|number| item(number, "MESSAGE", json!({})))
        .collect();
    tasks.extend((220..329).map(|number| item(number, "GENERAL", json!({}))));
    let late = json!({ "dueAt": "2026-08-12T09:20:00.000Z" });
    tasks.push(item(329, "REFILL", late));
    let messages = "/inbox?stream=messages";
    api.answers("GET", TASKS, &page(&tasks[..100], tasks.len()));
    visitor.open(messages).await;
    let first = queries(&api, TASKS).remove(0);
    for (number, rows) in (1..).zip(tasks.chunks(100)) {
        let query = first.replace("page=1&", &format!("page={number}&"));
        let rows = page(rows, tasks.len());
        api.answers("GET", &format!("{TASKS}?{query}"), &rows);
    }
    visitor.open(messages).await;
    assert_eq!(rows(&visitor, ITEMS).len(), 100);
    // The refill is late, whatever stream somebody looks at.
    visitor.sees("230 open items");
    visitor.sees("1 past its due time. The oldest is overdue by 1 h.");
    visitor.sees(
        "100 of 120 items in the messages stream. The rest are on pages this screen cannot reach.",
    );

    visitor.press("Everything 230").await;
    visitor.sees("100 of 230 items. The rest are on pages this screen cannot reach.");
    visitor.reads("es");
    visitor.open(messages).await;
    visitor.sees("230 elementos abiertos");
    visitor.sees("100 de 120 elementos del flujo de mensajes.");
}

#[tokio::test]
async fn an_item_offers_only_what_can_be_done_with_it() {
    let (api, mut visitor) = stand_in().await;
    let about = |kind: &str| json!({ "subjectType": kind, "subjectId": id(50) });
    let elsewhere = |kind: &str| json!({ "subjectType": kind, "subjectId": null });
    let tasks = [
        item(20, "RESULT", about("DiagnosticReport")),
        item(21, "RESULT", about("ServiceRequest")),
        item(22, "MESSAGE", about("MessageThread")),
        item(23, "MESSAGE", elsewhere("MessageThread")),
        item(24, "COSIGN", about("ClinicalNote")),
        item(25, "COSIGN", json!({})),
        item(26, "REFILL", json!({})),
        item(27, "GENERAL", json!({})),
        item(28, "GENERAL", about("FormSubmission")),
    ];
    lists(&api, TASKS, &tasks);
    visitor.open("/inbox").await;

    let list = visitor.find(Role::List.named(ITEMS));
    let offered: Vec<Vec<String>> = list
        .all(Role::ListItem)
        .iter()
        .map(|row| {
            let mut names: Vec<_> = row.all(Role::Link).iter().map(|link| link.name()).collect();
            names.extend(row.all(Role::Button).iter().map(|button| button.name()));
            names
        })
        .collect();
    let expected: [&[&str]; 9] = [
        &["Review result"],
        &[],
        &["Reply"],
        &[],
        &["Cosign note"],
        &[],
        &["Approve refill"],
        &["Mark done"],
        // Nobody closes what somebody has filled in without the answers in front of them.
        &["Read answers"],
    ];
    assert_eq!(offered, expected);
}

#[tokio::test]
async fn a_button_that_is_in_every_row_says_which_item_it_is_about() {
    let (api, mut visitor) = stand_in().await;
    let teams = json!({ "assigneeType": "TEAM", "assigneeUserId": null });
    let thread = json!({ "subjectType": "MessageThread", "subjectId": id(50) });
    let tasks = [
        item(20, "REFILL", teams),
        item(21, "GENERAL", json!({ "patientId": null })),
        item(22, "MESSAGE", thread),
    ];
    lists(&api, TASKS, &tasks);
    visitor.open("/inbox").await;

    let list = visitor.find(Role::List.named(ITEMS));
    let mut controls = list.all(Role::Button);
    controls.extend(list.all(Role::Link));
    let read_out: Vec<String> = controls
        .iter()
        .map(|control| format!("{}: {}", control.name(), control.description()))
        .collect();
    let expected = [
        "Approve refill: Patientsson, Testina OR-100482 Item 20",
        "Assign to me: Patientsson, Testina OR-100482 Item 20",
        "Mark done: Practice-wide Item 21",
        "Reply: Patientsson, Testina OR-100482 Item 22",
    ];
    assert_eq!(read_out, expected);
}
