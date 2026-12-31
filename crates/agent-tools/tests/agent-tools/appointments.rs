//! `appointments.findSlots` and `appointments.propose`.

use openrunic_agent_tools::{
    Error, Principal, Tool,
    testing::{self, PATIENT, RecordedApi},
    tools::{self, AppointmentRules},
};
use serde_json::{Value, json};

use super::support::{
    OTHER_PATIENT, OTHER_RECORD, RECORD, api, asked, clinician, now, page, run, with, words,
};

const SCHEDULE: &str = "/bff/v0/appointments";

fn appointment(status: &str, start: &str, end: &str) -> Value {
    json!({ "id": OTHER_RECORD, "status": status, "start": start, "end": end })
}

const COLLEAGUES: &str = "/bff/v0/users";

fn colleague(id: &str, given: &str, status: &str) -> Value {
    json!({ "id": id, "givenName": given, "familyName": "Testberg", "status": status })
}

/// The one who has the name in [`window`].
fn boris() -> Value {
    page([colleague(RECORD, "Boris", "ACTIVE")])
}

fn window(from: &str, to: &str, minutes: u16) -> Value {
    json!({ "provider": "Testberg", "from": from, "to": to, "durationMinutes": minutes })
}

const NINE: &str = "2026-09-01T09:00:00.000Z";
const HALF_PAST_TEN: &str = "2026-09-01T10:30:00.000Z";

/// The times of day that are offered between nine and half past ten, when somebody has these appointments.
async fn free(appointments: impl IntoIterator<Item = Value>) -> (Value, Vec<String>) {
    let appointments: Vec<_> = appointments.into_iter().collect();
    // It finds them as the real one does.
    let api = RecordedApi::new(move |request| {
        if request.path == COLLEAGUES {
            return Ok(boris());
        }
        let term = |name| {
            let mut terms = request.query.iter();
            terms.find(|(known, _)| *known == name).unwrap().1.as_str()
        };
        let is_asked_for = |row: &&Value| {
            let (start, end) = (row["start"].as_str(), row["end"].as_str());
            start.unwrap() < term("to") && end.unwrap() > term("endsAfter")
        };
        Ok(page(appointments.iter().filter(is_asked_for).cloned()))
    });
    let sent = window(NINE, HALF_PAST_TEN, 30);
    let found = run(
        &tools::appointments_find_slots(),
        testing::principal(),
        &api,
        sent,
    )
    .await;
    let found = found.unwrap();
    let time = |slot: &Value| slot["start"].as_str().unwrap()[11..16].to_owned();
    let times = found["slots"].as_array().unwrap().iter().map(time);
    (found["consideredCount"].clone(), times.collect())
}

#[tokio::test]
async fn free_times_follow_from_what_is_booked() {
    let booked = appointment(
        "BOOKED",
        "2026-09-01T09:15:00.000Z",
        "2026-09-01T09:45:00.000Z",
    );
    let api = api([(COLLEAGUES, boris()), (SCHEDULE, page([booked]))]);
    let sent = window(NINE, HALF_PAST_TEN, 30);
    let found = run(
        &tools::appointments_find_slots(),
        testing::principal(),
        &api,
        sent,
    )
    .await;
    assert_eq!(
        asked(&api),
        [
            format!("GET {COLLEAGUES} isProvider=true pageSize=100 q=Testberg"),
            format!(
                "GET {SCHEDULE} pageSize=100 page=1 providerId={RECORD} \
                 endsAfter={NINE} to={HALF_PAST_TEN}"
            )
        ]
    );
    assert_eq!(
        found.unwrap(),
        json!({
            "queryRan": format!("provider=Testberg from={NINE} to={HALF_PAST_TEN} minutes=30"),
            // An answer is shown with the records it was drawn from, and this is what was looked at.
            "providers": [{
                "type": "User",
                "id": RECORD,
                "label": "Boris Testberg",
                "fields": [],
                "source": { "resourceType": "User", "resourceId": RECORD, "field": "familyName" }
            }],
            "consideredCount": 1,
            "slots": [
                { "start": "2026-09-01T09:45:00.000Z", "end": "2026-09-01T10:15:00.000Z" },
                { "start": "2026-09-01T10:00:00.000Z", "end": "2026-09-01T10:30:00.000Z" }
            ]
        })
    );
}

/// Nobody types only the name that stands in the record, and the list finds more than that name.
#[tokio::test]
async fn a_colleague_is_found_by_the_name_that_people_say() {
    let called = |id: &str, given: &str, family: &str| {
        json!({
            "id": id, "givenName": given, "familyName": family, "credential": "MD",
            "status": "ACTIVE",
        })
    };
    let boris = || vec![called(RECORD, "Boris", "Testberg")];
    let several = || {
        vec![
            called(OTHER_RECORD, "Exampla", "Nguyen"),
            called(RECORD, "Testo", "Ng"),
            called(OTHER_RECORD, "Angela", "Young"),
        ]
    };
    let one_has_left = || {
        let left = json!({ "status": "DEACTIVATED" });
        let mut colleagues = several();
        colleagues[1] = with(colleagues[1].clone(), left);
        colleagues
    };
    for (said, asks, colleagues, found) in [
        ("Dr. Testberg", "Testberg", boris(), &["Boris Testberg"][..]),
        ("dra Testberg", "Testberg", boris(), &["Boris Testberg"]),
        (
            "Prof.Dr. Testberg",
            "Testberg",
            boris(),
            &["Boris Testberg"],
        ),
        (
            "Testberg, Boris",
            "Testberg Boris",
            boris(),
            &["Boris Testberg"],
        ),
        (
            "B. testberg MD",
            "B testberg MD",
            boris(),
            &["Boris Testberg"],
        ),
        (
            "Dr. Testberg-Quill",
            "Testberg Quill",
            vec![called(RECORD, "Boris", "Testberg-Quill")],
            &["Boris Testberg-Quill"],
        ),
        ("Dr. Ng", "Ng", several(), &["Testo Ng"]),
        // The time of somebody else is no answer to that either.
        ("Dr. Ng", "Ng", one_has_left(), &[]),
        ("Nguy", "Nguy", several(), &["Exampla Nguyen"]),
        // The words are in "Exampla" and "Testo", and nobody is called that.
        ("pla", "pla", several(), &[]),
        ("esto", "esto", several(), &[]),
        // A title alone is all that was said.
        ("Doctor", "Doctor", several(), &[]),
    ] {
        let api = api([(COLLEAGUES, page(colleagues)), (SCHEDULE, page([]))]);
        let sent = with(window(NINE, HALF_PAST_TEN, 30), json!({ "provider": said }));
        let tool = tools::appointments_find_slots();
        let answer = run(&tool, testing::principal(), &api, sent).await;
        let theirs = format!("GET {COLLEAGUES} isProvider=true pageSize=100 q={asks}");
        assert_eq!(asked(&api)[0], theirs, "{said}");
        let names = answer.map_or_else(
            |_| Vec::new(),
            |answer| {
                let people = answer["providers"].as_array().unwrap().iter();
                let name = |one: &Value| one["label"].as_str().unwrap().to_owned();
                people.map(name).collect()
            },
        );
        assert_eq!(names, found, "{said}");
    }
}

/// In the schedule of somebody who does not exist every time is free, and in that of somebody who has left as well.
#[tokio::test]
async fn times_are_only_those_of_the_one_who_is_meant() {
    let both = [
        colleague(RECORD, "Boris", "ACTIVE"),
        colleague(OTHER_RECORD, "Exampla", "INVITED"),
    ];
    let find = async |colleagues: Vec<Value>| {
        let api = api([(COLLEAGUES, page(colleagues)), (SCHEDULE, page([]))]);
        let sent = window(NINE, HALF_PAST_TEN, 30);
        let tool = tools::appointments_find_slots();
        let found = run(&tool, testing::principal(), &api, sent).await;
        (found, asked(&api).len())
    };
    let (found, asked) = find(both.to_vec()).await;
    let found = found.unwrap();
    assert_eq!(asked, 1, "the schedule of neither was read");
    assert_eq!(found["slots"], json!([]));
    let names = [
        &found["providers"][0]["label"],
        &found["providers"][1]["label"],
    ];
    assert_eq!(names, ["Boris Testberg", "Exampla Testberg"]);
    let reason = found["reason"].as_str().unwrap();
    assert!(reason.contains("no times were looked for"), "{reason}");

    let gone = |status| colleague(OTHER_RECORD, "Exampla", status);
    for nobody in [vec![], vec![gone("SUSPENDED")], vec![gone("DEACTIVATED")]] {
        let (found, asked) = find(nobody).await;
        let error = found.unwrap_err();
        assert!(error.to_string().starts_with("Nobody"), "{error}");
        assert_eq!((error.code(), asked), ("AGENT_TOOL_FAILED", 1));
    }
    let [boris, exampla] = both;
    let (found, asked) = find(vec![boris, gone("DEACTIVATED")]).await;
    assert_eq!(asked, 2);
    assert_eq!(found.unwrap()["slots"].as_array().unwrap().len(), 5);
    // Somebody who was invited can be booked before they sign in for the first time.
    assert_eq!(find(vec![exampla]).await.1, 2);
}

#[tokio::test]
async fn an_appointment_only_takes_the_time_it_lasts() {
    let all = ["09:00", "09:15", "09:30", "09:45", "10:00"].as_slice();
    for (start, end, considered, times) in [
        // Over as the window opens, and begun as it closes.
        ("09-01T08:30", "09-01T09:00", 0, all),
        ("09-01T10:30", "09-01T11:00", 0, all),
        // Begun before the window opens, on the day before, and before that.
        ("09-01T08:45", "09-01T09:15", 1, &all[1..]),
        ("08-31T10:00", "09-01T10:00", 1, &all[4..]),
        ("08-28T10:00", "09-01T09:45", 1, &all[3..]),
        // Still going on as it closes.
        ("09-01T10:15", "09-01T11:15", 1, &all[..4]),
        (
            "09-01T09:30",
            "09-01T09:45",
            1,
            &["09:00", "09:45", "10:00"],
        ),
    ] {
        let at = |time| format!("2026-{time}:00.000Z");
        let (count, free) = free([appointment("BOOKED", &at(start), &at(end))]).await;
        assert_eq!(count, considered, "{start}");
        assert_eq!(free, times, "{start}");
    }
    assert_eq!(free([]).await, (json!(0), words(all)));
}

#[tokio::test]
async fn an_appointment_nobody_comes_to_takes_no_time() {
    for (status, takes_time) in [
        ("cancelled", false),
        ("CANCELLED", false),
        ("noshow", false),
        ("NOSHOW", false),
        ("PROPOSED", true),
        ("BOOKED", true),
        ("CHECKED_IN", true),
        ("a status nobody knows", true),
    ] {
        let (count, free) = free([appointment(status, NINE, HALF_PAST_TEN)]).await;
        // It was looked at either way.
        assert_eq!(count, 1);
        assert_eq!(free.is_empty(), takes_time, "{status}");
    }
}

#[tokio::test]
async fn a_dozen_times_are_enough() {
    let sent = window(NINE, "2026-09-15T09:00:00.000Z", 15);
    let api = api([(COLLEAGUES, boris()), (SCHEDULE, page([]))]);
    let found = run(
        &tools::appointments_find_slots(),
        testing::principal(),
        &api,
        sent,
    )
    .await;
    let slots = &found.unwrap()["slots"];
    assert_eq!(slots.as_array().unwrap().len(), 12);
    assert_eq!(slots[11]["start"], "2026-09-01T11:45:00.000Z");
}

#[tokio::test]
async fn a_schedule_is_read_to_its_end() {
    // A busy day has more appointments than the API gives at a time.
    let answers = |last: Vec<Value>| {
        RecordedApi::new(move |request| {
            if request.path == COLLEAGUES {
                return Ok(boris());
            }
            let (_, number) = &request.query[1];
            let short = appointment("BOOKED", "2026-09-01T08:58:00.000Z", NINE);
            let rows = match number.as_str() {
                "1" => vec![short; 100],
                "2" => last.clone(),
                _ => Vec::new(),
            };
            Ok(json!({ "data": rows, "page": { "total": 101 } }))
        })
    };
    let sent = window(NINE, HALF_PAST_TEN, 90);
    let tool = tools::appointments_find_slots();

    let api = answers(vec![appointment("BOOKED", NINE, HALF_PAST_TEN)]);
    let found = run(&tool, testing::principal(), &api, sent.clone()).await;
    assert_eq!(found.unwrap()["slots"], json!([]));
    assert_eq!(api.calls().len(), 3);

    // One that was taken off the list in between is not waited for.
    let api = answers(Vec::new());
    let found = run(&tool, testing::principal(), &api, sent).await;
    assert_eq!(found.unwrap()["slots"].as_array().unwrap().len(), 1);
    assert_eq!(api.calls().len(), 3);
}

#[tokio::test]
async fn a_window_that_cannot_be_searched_is_refused() {
    let tool = tools::appointments_find_slots();
    let two_weeks = "2026-09-15T09:00:00.000Z";
    for (to, is_fine) in [
        ("2026-08-31T09:00:00.000Z", false),
        (NINE, false),
        ("2026-09-01T09:00:00.001Z", true),
        (two_weeks, true),
        ("2026-09-15T09:00:00.001Z", false),
    ] {
        let api = api([(COLLEAGUES, boris()), (SCHEDULE, page([]))]);
        let found = run(&tool, testing::principal(), &api, window(NINE, to, 30)).await;
        assert_eq!(found.is_ok(), is_fine, "{to}");
        assert_eq!(api.calls().len(), if is_fine { 2 } else { 0 });
        if let Err(error) = found {
            assert!(matches!(error, Error::Arguments("appointments.findSlots")));
        }
    }
}

#[tokio::test]
async fn no_time_is_offered_from_a_schedule_that_cannot_be_read() {
    let unreadable = page([appointment("BOOKED", "tomorrow morning", HALF_PAST_TEN)]);
    for answer in [json!({ "appointments": [] }), unreadable] {
        let api = api([(COLLEAGUES, boris()), (SCHEDULE, answer)]);
        let sent = window(NINE, HALF_PAST_TEN, 30);
        let found = run(
            &tools::appointments_find_slots(),
            testing::principal(),
            &api,
            sent,
        )
        .await;
        let error = found.unwrap_err();
        assert_eq!(error.code(), "AGENT_TOOL_OUTPUT_INVALID");
        assert_eq!(
            error.to_string(),
            "appointments.findSlots read a schedule the API described differently than expected."
        );
    }
}

fn booking() -> Value {
    json!({
        "mode": "book",
        "facilityId": RECORD,
        "providerId": OTHER_RECORD,
        "typeCode": "FOLLOWUP",
        "typeDisplay": "Follow up",
        "start": "2026-03-03T09:00:00Z",
        "durationMinutes": 20
    })
}

fn new_time() -> Value {
    json!({
        "mode": "reschedule",
        "appointmentId": RECORD,
        "start": "2026-03-03T09:00:00Z",
        "durationMinutes": 45
    })
}

/// The one that is to be moved.
fn booked() -> Value {
    json!({
        "id": RECORD,
        "patientId": PATIENT,
        "type": { "code": "FOLLOWUP", "display": "Follow up" },
        "status": "BOOKED",
        "start": "2026-03-02T15:00:00.000Z",
    })
}

/// What comes of it when the appointment that is to be moved is this one.
async fn moves(tool: &Tool, booked: Value, sent: Value) -> Result<Value, Error> {
    let api = RecordedApi::new(move |_| Ok(booked.clone()));
    let draft = run(tool, clinician(), &api, sent).await;
    // It looks at the one appointment, if at anything, and changes nothing.
    let looked = asked(&api);
    assert!(
        looked.is_empty() || looked == [format!("GET {SCHEDULE}/{RECORD}")],
        "{looked:?}"
    );
    draft
}

async fn propose(tool: &Tool, who: Principal, sent: Value) -> Result<Value, Error> {
    let api = RecordedApi::empty();
    let draft = run(tool, who, &api, sent).await;
    // It books nothing and looks nothing up.
    assert_eq!(asked(&api), [""; 0]);
    draft
}

/// The tool as every practice has it, on a Monday at nine.
fn tool() -> Tool {
    tools::appointments_propose(AppointmentRules::default(), now)
}

#[tokio::test]
async fn nothing_breaks_where_the_calendar_ends() {
    // The last moment there is comes at ten in the evening on this day.
    let booked = appointment(
        "BOOKED",
        "9999-12-30T21:45:00.000Z",
        "9999-12-30T21:59:59.999Z",
    );
    let api = api([(COLLEAGUES, boris()), (SCHEDULE, page([booked]))]);
    let sent = window("9999-12-30T21:00:00.000Z", "9999-12-30T22:00:00.000Z", 30);
    let find = tools::appointments_find_slots();
    let found = run(&find, testing::principal(), &api, sent).await;
    assert_eq!(
        found.unwrap()["slots"],
        json!([
            { "start": "9999-12-30T21:00:00.000Z", "end": "9999-12-30T21:30:00.000Z" },
            { "start": "9999-12-30T21:15:00.000Z", "end": "9999-12-30T21:45:00.000Z" },
        ])
    );
    for sent in [booking(), new_time()] {
        let sent = with(sent, json!({ "start": "9999-12-30T21:50:00.000Z" }));
        let refused = propose(&tool(), clinician(), sent).await;
        assert!(matches!(
            refused,
            Err(Error::Arguments("appointments.propose"))
        ));
    }
}

#[tokio::test]
async fn a_booking_is_for_the_patient_whose_chart_is_open() {
    assert_eq!(
        propose(&tool(), clinician(), booking()).await.unwrap(),
        json!({
            "status": "pending",
            "proposal": {
                "kind": "appointment.book",
                "effect": [
                    { "label": "Type", "value": "FOLLOWUP" },
                    { "label": "Starts", "value": "2026-03-03T09:00:00Z" },
                    { "label": "Minutes", "value": "20" }
                ],
                "affects": [{ "type": "Patient", "id": PATIENT }],
                "commit": {
                    "method": "POST",
                    "path": "/bff/v0/appointments",
                    "body": {
                        "facilityId": RECORD,
                        "providerId": OTHER_RECORD,
                        "patientId": PATIENT,
                        "typeCode": "FOLLOWUP",
                        "typeDisplay": "Follow up",
                        "start": "2026-03-03T09:00:00Z",
                        "end": "2026-03-03T09:20:00.000Z",
                        "durationMinutes": 20,
                        "createdVia": "STAFF"
                    }
                },
                "derivedFromUntrusted": false
            }
        })
    );
    // There is nowhere to name another.
    let for_somebody_else = with(booking(), json!({ "patientId": OTHER_RECORD }));
    let refused = propose(&tool(), clinician(), for_somebody_else).await;
    assert!(matches!(
        refused,
        Err(Error::Arguments("appointments.propose"))
    ));
}

#[tokio::test]
async fn nothing_is_booked_while_no_chart_is_open() {
    let error = propose(&tool(), testing::principal(), booking()).await;
    let error = error.unwrap_err();
    assert_eq!(error.code(), "AGENT_SCOPE_DENIED");
    assert!(!error.ends_turn());
    assert_eq!(
        error.to_string(),
        "appointments.propose needs an open chart. Open the patient first."
    );
}

#[tokio::test]
async fn a_new_time_changes_the_appointment_there_is() {
    assert_eq!(
        moves(&tool(), booked(), new_time()).await.unwrap(),
        json!({
            "status": "pending",
            "proposal": {
                "kind": "appointment.reschedule",
                "effect": [
                    { "label": "Type", "value": "Follow up" },
                    { "label": "Starts now", "value": "2026-03-02T15:00:00.000Z" },
                    { "label": "New start", "value": "2026-03-03T09:00:00Z" },
                    { "label": "Minutes", "value": "45" }
                ],
                "affects": [
                    { "type": "Patient", "id": PATIENT },
                    { "type": "Appointment", "id": RECORD }
                ],
                "commit": {
                    "method": "PATCH",
                    "path": format!("/bff/v0/appointments/{RECORD}"),
                    "body": {
                        "start": "2026-03-03T09:00:00Z",
                        "end": "2026-03-03T09:45:00.000Z",
                        "durationMinutes": 45
                    }
                },
                "derivedFromUntrusted": false
            }
        })
    );
}

/// Whoever confirms it sees one chart and has to be able to rely on that.
#[tokio::test]
async fn only_an_appointment_of_the_open_chart_is_moved() {
    for whose in [json!(OTHER_PATIENT), Value::Null] {
        let theirs = with(booked(), json!({ "patientId": whose }));
        let error = moves(&tool(), theirs, new_time()).await.unwrap_err();
        assert!(matches!(error, Error::OtherChart("appointments.propose")));
        assert!(error.ends_turn());
    }
    // One that is not there is moved nowhere.
    let api = api([]);
    let error = run(&tool(), clinician(), &api, new_time())
        .await
        .unwrap_err();
    assert_eq!(error.code(), "AGENT_TOOL_FAILED");
}

#[tokio::test]
async fn an_appointment_that_has_begun_or_is_over_is_moved_by_a_person() {
    let person =
        |status| format!("An appointment that is {status} is changed by a person, not here.");
    for (status, reason) in [
        ("PROPOSED", None),
        ("PENDING", None),
        ("BOOKED", None),
        ("ARRIVED", Some("arrived")),
        ("CHECKED_IN", Some("checked in")),
        ("IN_PROGRESS", Some("in progress")),
        ("CHECKED_OUT", Some("checked out")),
        ("FULFILLED", Some("fulfilled")),
        ("CANCELLED", Some("cancelled")),
        ("NOSHOW", Some("noshow")),
        ("ENTERED_IN_ERROR", Some("entered in error")),
        ("A_STATUS_NOBODY_KNOWS", Some("a status nobody knows")),
    ] {
        let there = with(booked(), json!({ "status": status }));
        let draft = moves(&tool(), there, new_time()).await.unwrap();
        match reason {
            Some(reason) => {
                assert_eq!(
                    draft,
                    json!({ "status": "deferred", "reason": person(reason) })
                );
            }
            None => assert_eq!(draft["status"], "pending", "{status}"),
        }
    }
}

#[tokio::test]
async fn what_the_assistant_may_not_book_goes_to_the_desk() {
    let soon = "Inside the 60 minute lead time. Book this at the desk.";
    let long = "Longer than the 120 minute maximum. Book this at the desk.";
    let surgery = "SURGERY is not a type the assistant may book. Book this at the desk.";
    for (sent, change, reason) in [
        (booking(), json!({ "start": "2026-03-02T10:00:00Z" }), None),
        (
            booking(),
            json!({ "start": "2026-03-02T09:59:59.999Z" }),
            Some(soon.to_owned()),
        ),
        (
            booking(),
            json!({ "start": "2026-03-01T10:00:00Z" }),
            Some(soon.to_owned()),
        ),
        (
            new_time(),
            json!({ "start": "2026-03-02T09:30:00Z" }),
            Some(soon.to_owned()),
        ),
        (booking(), json!({ "durationMinutes": 120 }), None),
        (
            booking(),
            json!({ "durationMinutes": 121 }),
            Some(long.to_owned()),
        ),
        (
            new_time(),
            json!({ "durationMinutes": 240 }),
            Some(long.to_owned()),
        ),
        (
            booking(),
            json!({ "typeCode": "SURGERY" }),
            Some(surgery.to_owned()),
        ),
        (booking(), json!({ "typeCode": "ROUTINE" }), None),
        (booking(), json!({ "typeCode": "ANNUAL" }), None),
        (booking(), json!({ "typeCode": "TELEHEALTH" }), None),
    ] {
        let draft = propose(&tool(), clinician(), with(sent, change.clone()))
            .await
            .unwrap();
        match reason {
            Some(reason) => {
                assert_eq!(draft, json!({ "status": "deferred", "reason": reason }));
            }
            None => assert_eq!(draft["status"], "pending", "{change}"),
        }
    }
}

#[tokio::test]
async fn a_practice_can_let_the_assistant_book_less() {
    let rules = AppointmentRules {
        types: words(&["ROUTINE"]),
        least_notice: 24 * 60,
        longest: 15,
        movable: words(&["PROPOSED"]),
    };
    let tool = tools::appointments_propose(rules, now);
    let tomorrow = json!({ "typeCode": "ROUTINE", "durationMinutes": 15 });
    for (sent, reason) in [
        (with(booking(), tomorrow.clone()), None),
        (
            with(
                with(booking(), tomorrow),
                json!({ "start": "2026-03-03T08:59:00Z" }),
            ),
            Some("Inside the 1440 minute lead time. Book this at the desk."),
        ),
        (
            booking(),
            Some("Longer than the 15 minute maximum. Book this at the desk."),
        ),
        (
            with(booking(), json!({ "durationMinutes": 15 })),
            Some("FOLLOWUP is not a type the assistant may book. Book this at the desk."),
        ),
        (
            with(new_time(), json!({ "durationMinutes": 15 })),
            Some("An appointment that is booked is changed by a person, not here."),
        ),
    ] {
        let draft = moves(&tool, booked(), sent).await.unwrap();
        assert_eq!(draft["reason"].as_str(), reason);
    }
}
