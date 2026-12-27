//! Whose chart somebody may open, and what is written down about it.

use std::{sync::Arc, time::Duration};

use jiff::SignedDuration;
use openrunic_api_core::limits::Kept;
use openrunic_api_core::{
    Actor, Caller, Id, Json, Method, Principal, Problem, Route, Shared, signed_in,
    testing::{Answered, Demo},
};
use openrunic_database::{
    Filter, Practice,
    tables::{
        care::{CareTeam, CareTeamParticipant},
        clinical::Encounter,
        financial::{ChargeItem, Claim, Payment, PaymentAllocation, Statement},
        inbox::Task,
        records::{AuditEvent, BreakGlassGrant},
        registration::{Coverage, Document, Patient, Payer},
        scheduling::Appointment,
    },
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use tokio::sync::{Mutex, mpsc};
use uuid::Uuid;

use crate::tables::{
    Somewhere, actions, all, moment, newcomer, noted, one, over, rows, told, trail_since, with,
};

/// Something in the records that connects somebody with a patient, or looks as if it did. It says how
/// it differs from the usual one, which does connect them.
enum Tie {
    /// A visit, which was here and with a colleague unless something else is said.
    Visit(Value),
    /// A booking, the same.
    Booking(Value),
    /// A care team, and the place in it of whoever is asking.
    Team(Value, Value),
    /// A task from a colleague.
    Task(Value),
    /// An emergency they declared.
    Emergency(Value),
}

use Tie::{Booking, Emergency, Task as Given, Team, Visit};

impl Tie {
    async fn add(self, practice: &Practice, there: &Somewhere, patient: Uuid) {
        match self {
            Visit(differs) => {
                let row = with(there.visit(patient), differs);
                practice.insert::<Encounter>(&row).await.unwrap();
            }
            Booking(differs) => {
                let row = with(there.booking(Some(patient)), differs);
                practice.insert::<Appointment>(&row).await.unwrap();
            }
            Team(team, member) => {
                let row = with(json!({ "patientId": patient, "status": "ACTIVE" }), team);
                let team: CareTeam = practice.insert(&row).await.unwrap();
                let usual = json!({
                    "careTeamId": team.id,
                    "patientId": patient,
                    "memberType": "USER",
                    "memberUserId": there.me,
                    "roleCode": "nurse",
                    "roleSystem": "https://example.org/roles",
                });
                practice
                    .insert::<CareTeamParticipant>(&with(usual, member))
                    .await
                    .unwrap();
            }
            Given(differs) => {
                let usual = json!({
                    "patientId": patient,
                    "title": "Sign the result",
                    "assigneeType": "USER",
                    "assigneeUserId": there.me,
                    "assignedById": there.colleague,
                });
                practice
                    .insert::<Task>(&with(usual, differs))
                    .await
                    .unwrap();
            }
            Emergency(differs) => {
                let usual = json!({
                    "patientId": patient,
                    "userId": there.me,
                    "reason": "Collapsed in the waiting room",
                    "grantedAt": moment(-SignedDuration::from_mins(10)),
                    "expiresAt": moment(SignedDuration::from_hours(1)),
                });
                practice
                    .insert::<BreakGlassGrant>(&with(usual, differs))
                    .await
                    .unwrap();
            }
        }
    }
}

/// Everything there can be at once, the strongest first.
fn every_reason(me: Uuid) -> [(&'static str, Tie); 6] {
    let mine = || json!({ "providerId": me });
    [
        ("break-glass", Emergency(json!({}))),
        ("care-team", Team(json!({}), json!({}))),
        ("encounter", Visit(mine())),
        ("appointment", Booking(mine())),
        ("assigned-task", Given(json!({}))),
        ("facility-activity", Visit(json!({}))),
    ]
}

/// What was written down about one patient.
fn about(entries: &[AuditEvent], patient: Uuid) -> Vec<&AuditEvent> {
    entries
        .iter()
        .filter(|entry| entry.patient_id == Some(patient))
        .collect()
}

/// Asks for each of these charts both ways, and checks what is answered and written down.
///
/// `expected` is the reason that has to be found, or none when there is none.
async fn opens(demo: &Demo, who: Principal, charts: &[(String, Option<&'static str>, Uuid)]) {
    let reader = demo.signed_in(who);
    let before = demo.trail().await.unwrap().len();
    for (why, expected, patient) in charts {
        let status = if expected.is_some() { 200 } else { 404 };
        let path = one::<Patient>(patient);
        for path in [format!("/fhir{path}"), path] {
            let answer = reader.get(&path).await;
            assert_eq!(answer.status, status, "{why}, {path}: {answer}");
        }
    }
    let entries = trail_since(demo, before).await;
    for (why, expected, patient) in charts {
        let theirs = about(&entries, *patient);
        let actions: Vec<_> = theirs.iter().map(|entry| entry.action.as_str()).collect();
        let Some(reason) = expected else {
            assert_eq!(actions, ["chart.access.denied"; 2], "{why}");
            assert!(
                theirs.iter().all(|entry| entry.outcome == "failure"),
                "{why}"
            );
            continue;
        };
        let emergency = *reason == "break-glass";
        let opened = if emergency {
            "chart.access.breakGlass"
        } else {
            "chart.access"
        };
        assert_eq!(actions, [opened, "phi.read", opened, "phi.read"], "{why}");
        assert_eq!(noted(theirs[0], "relationship"), reason, "{why}");
        assert_eq!(theirs[0].breakglass, emergency, "{why}");
        assert_eq!(theirs[0].target_type, "Patient", "{why}");
        assert_eq!(theirs[0].target_id, Some(patient.to_string()), "{why}");
        assert_eq!(theirs[0].outcome, "success", "{why}");
    }
}

#[tokio::test]
async fn there_is_a_reason_to_open_a_chart_or_there_is_none() {
    let demo = Demo::new(over::<Patient>()).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let (me, colleague) = (json!(there.me), json!(there.colleague));
    let elsewhere = json!(there.elsewhere);
    let day = |days: i64| json!(moment(SignedDuration::from_hours(24 * days)));
    let within_a_year = json!(moment(
        SignedDuration::from_hours(1) - SignedDuration::from_hours(24 * 365)
    ));
    let over_a_year_ago = json!(moment(
        -SignedDuration::from_hours(1) - SignedDuration::from_hours(24 * 365)
    ));
    let booked = |start: &Value| json!({ "start": start, "end": day(400) });
    let task = |assignee: &Value, assigner: &Value| json!({ "assigneeUserId": assignee, "assignedById": assigner });

    let mut cases: Vec<(String, Option<&str>, Vec<Tie>)> = Vec::new();
    for strongest in 0..6 {
        let ties = Vec::from(every_reason(there.me)).split_off(strongest);
        let reason = ties[0].0;
        let why = format!("{reason} and everything after it");
        cases.push((
            why,
            Some(reason),
            ties.into_iter().map(|(_, tie)| tie).collect(),
        ));
    }
    let mut case = |why: &str, expected, ties: Vec<Tie>| cases.push((why.into(), expected, ties));

    case("nothing connects them", None, vec![]);

    let old = json!({ "providerId": me, "startedAt": day(-4000) });
    case(
        "they saw the patient many years ago",
        Some("encounter"),
        vec![Visit(old)],
    );
    let old = json!({ "providerId": me, "start": day(-4000), "end": day(-3999) });
    case(
        "they were booked many years ago",
        Some("appointment"),
        vec![Booking(old)],
    );

    let begun = json!({ "periodStart": day(-1), "periodEnd": day(1) });
    let in_force = vec![Team(begun.clone(), begun)];
    case(
        "they are in the team for a while",
        Some("care-team"),
        in_force,
    );
    let two = vec![
        Team(json!({ "status": "INACTIVE" }), json!({})),
        Team(json!({}), json!({})),
    ];
    case("one of their two teams is active", Some("care-team"), two);
    let ended = json!({ "periodEnd": day(-1) });
    let not_begun = json!({ "periodStart": day(1) });
    for (why, team, member) in [
        ("their place in the team is over", json!({}), ended.clone()),
        (
            "their place in the team has not begun",
            json!({}),
            not_begun.clone(),
        ),
        ("the team is over", ended, json!({})),
        ("the team has not begun", not_begun, json!({})),
        (
            "the team is not active",
            json!({ "status": "INACTIVE" }),
            json!({}),
        ),
        (
            "the team is only proposed",
            json!({ "status": "PROPOSED" }),
            json!({}),
        ),
        (
            "the team was a mistake",
            json!({ "status": "ENTERED_IN_ERROR" }),
            json!({}),
        ),
        (
            "a colleague is in the team",
            json!({}),
            json!({ "memberUserId": colleague }),
        ),
    ] {
        case(why, None, vec![Team(team, member)]);
    }

    case(
        "the task is a colleague's",
        None,
        vec![Given(task(&colleague, &me))],
    );
    case(
        "nobody knows who gave the task",
        None,
        vec![Given(task(&me, &Value::Null))],
    );
    case(
        "they gave the task to themselves",
        None,
        vec![Given(task(&me, &me))],
    );

    let over = json!({ "expiresAt": moment(-SignedDuration::from_mins(5)) });
    case("the emergency is over", None, vec![Emergency(over)]);
    let theirs = json!({ "userId": colleague });
    case(
        "a colleague declared the emergency",
        None,
        vec![Emergency(theirs)],
    );

    let recently = Some("facility-activity");
    let start = json!({ "startedAt": within_a_year });
    case(
        "a colleague's visit within a year",
        recently,
        vec![Visit(start)],
    );
    case(
        "a colleague's booking within a year",
        recently,
        vec![Booking(booked(&within_a_year))],
    );
    case(
        "a colleague's booking to come",
        recently,
        vec![Booking(json!({}))],
    );
    let start = json!({ "startedAt": over_a_year_ago });
    case("a colleague's visit before that", None, vec![Visit(start)]);
    case(
        "a colleague's booking before that",
        None,
        vec![Booking(booked(&over_a_year_ago))],
    );

    for provider in [&me, &colleague] {
        let gone = |status: &str| json!({ "providerId": provider, "status": status });
        case(
            "the visit was a mistake",
            None,
            vec![Visit(gone("ENTERED_IN_ERROR"))],
        );
        case(
            "the booking was a mistake",
            None,
            vec![Booking(gone("ENTERED_IN_ERROR"))],
        );
        case(
            "the booking was called off",
            None,
            vec![Booking(gone("CANCELLED"))],
        );
        let away = json!({ "providerId": provider, "facilityId": elsewhere });
        case(
            "all was at a site without a grant",
            None,
            vec![Visit(away.clone()), Booking(away)],
        );
    }

    let practice = demo.open().await.unwrap();
    let mut charts = Vec::new();
    for (why, expected, ties) in cases {
        let patient = newcomer(&practice).await;
        for tie in ties {
            tie.add(&practice, &there, patient).await;
        }
        charts.push((why, expected, patient));
    }
    practice.commit().await.unwrap();

    let clinician = Principal {
        facilities: vec![there.here],
        ..demo.principal("clinician")
    };
    assert_eq!(clinician.subject, there.me.to_string());
    opens(&demo, clinician, &charts).await;
}

#[tokio::test]
async fn a_reason_is_one_for_the_patient_it_is_about_and_for_no_other() {
    let demo = Demo::new(over::<Patient>()).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let practice = demo.open().await.unwrap();
    let mut charts = Vec::new();
    for (reason, tie) in every_reason(there.me) {
        let patient = newcomer(&practice).await;
        tie.add(&practice, &there, patient).await;
        // Each of them has a different one, and the last to come does not take the place of the first.
        charts.push((format!("only {reason}"), Some(reason), patient));
        charts.push((format!("next to {reason}"), None, newcomer(&practice).await));
    }
    practice.commit().await.unwrap();
    opens(&demo, demo.principal("clinician"), &charts).await;
}

#[tokio::test]
async fn whoever_sees_every_site_still_needs_a_reason() {
    let demo = Demo::new(over::<Patient>()).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let practice = demo.open().await.unwrap();
    let (nobodys, away) = (newcomer(&practice).await, newcomer(&practice).await);
    let visit = Visit(json!({ "facilityId": there.elsewhere }));
    visit.add(&practice, &there, away).await;
    practice.commit().await.unwrap();

    let nowhere = |role| Principal {
        facilities: Vec::new(),
        ..demo.principal(role)
    };
    let everywhere = [
        ("nothing connects them".to_owned(), None, nobodys),
        (
            "a visit at any site".to_owned(),
            Some("facility-activity"),
            away,
        ),
    ];
    opens(&demo, nowhere("admin"), &everywhere).await;
    // Without that permission and without a site nothing that happened anywhere is a reason.
    let none = [("no site at all".to_owned(), None, away)];
    opens(&demo, nowhere("clinician"), &none).await;
}

#[tokio::test]
async fn a_program_has_only_the_reasons_of_its_sites() {
    let demo = Demo::new(over::<Patient>()).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let practice = demo.open().await.unwrap();
    let mut charts = Vec::new();
    for (reason, tie) in every_reason(there.me) {
        let patient = newcomer(&practice).await;
        tie.add(&practice, &there, patient).await;
        let expected = ["encounter", "appointment", "facility-activity"].contains(&reason);
        let expected = expected.then_some("facility-activity");
        charts.push((format!("a person has {reason}"), expected, patient));
    }
    practice.commit().await.unwrap();
    let program = Principal {
        subject: "nightly-report".to_owned(),
        actor: Actor::Service,
        ..demo.principal("clinician")
    };
    opens(&demo, program, &charts).await;
    let last = demo.trail().await.unwrap().pop().unwrap();
    assert_eq!(
        (last.actor_type.as_str(), last.actor_id.as_str()),
        ("service", "nightly-report")
    );
}

/// Opens the policy of somebody and then their chart, all in one request.
async fn policy_and_chart(caller: &mut Caller, Id(policy): Id) -> Result<Json<[bool; 2]>, Problem> {
    let Some(policy) = caller.find::<Coverage>(policy).await? else {
        return Ok(Json([false; 2]));
    };
    let patient = caller.find::<Patient>(policy.patient_id).await?;
    Ok(Json([true, patient.is_some()]))
}

/// A bill can be paid years after the last visit, and an insurer can ask about it. The chart is closed by then.
#[tokio::test]
async fn a_visit_opens_the_chart_for_a_year_and_the_account_for_good() {
    let both = Route::unlisted(Method::GET, "/both/{id}", signed_in(policy_and_chart));
    let demo = Demo::new(vec![both]).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let payer = demo.id_of::<Payer>("x12PayerId", "PMH01").await.unwrap();
    let years_ago = |hours: i64| json!(moment(SignedDuration::from_hours(hours - 24 * 4000)));
    let visit = json!({ "startedAt": years_ago(0) });
    let booking = json!({ "start": years_ago(0), "end": years_ago(1) });
    let elsewhere = json!({ "facilityId": there.elsewhere });
    let account = Some("account");
    for (why, expected, tie) in [
        ("a visit", account, Visit(visit.clone())),
        ("a booking", account, Booking(booking.clone())),
        (
            "a visit at another site",
            None,
            Visit(with(visit.clone(), elsewhere.clone())),
        ),
        (
            "a booking at another site",
            None,
            Booking(with(booking.clone(), elsewhere)),
        ),
        (
            "a visit that never was",
            None,
            Visit(with(visit, json!({ "status": "ENTERED_IN_ERROR" }))),
        ),
        (
            "a booking that was called off",
            None,
            Booking(with(booking, json!({ "status": "CANCELLED" }))),
        ),
        (
            "a visit of today",
            Some("facility-activity"),
            Visit(json!({})),
        ),
    ] {
        let practice = demo.open().await.unwrap();
        let patient = newcomer(&practice).await;
        tie.add(&practice, &there, patient).await;
        let policy = json!({ "patientId": patient, "payerId": payer, "memberId": "MEM-1" });
        let policy: Coverage = practice.insert(&policy).await.unwrap();
        practice.commit().await.unwrap();

        let before = demo.trail().await.unwrap().len();
        let biller = Principal {
            facilities: vec![there.here],
            ..demo.principal("biller")
        };
        let answer = demo
            .signed_in(biller)
            .get(&format!("/both/{}", policy.id))
            .await;
        let has_chart = expected == Some("facility-activity");
        assert_eq!(
            answer.json::<Value>().unwrap(),
            json!([expected.is_some(), has_chart]),
            "{why}"
        );
        let entries = trail_since(&demo, before).await;
        let opened = entries.iter().find(|entry| entry.action == "chart.access");
        let reason = opened.map_or(&Value::Null, |entry| noted(entry, "relationship"));
        assert_eq!(*reason, json!(expected), "{why}");
        // Asking for the chart behind an account leaves the trace that it always does.
        let denied = entries
            .iter()
            .any(|entry| entry.action == "chart.access.denied");
        assert_eq!(denied, !has_chart, "{why}");
    }

    // This is all that an account is.
    const {
        assert!(Coverage::LIMITS.is_account && ChargeItem::LIMITS.is_account);
        assert!(Claim::LIMITS.is_account && Statement::LIMITS.is_account);
        assert!(Payment::LIMITS.is_account && PaymentAllocation::LIMITS.is_account);
        assert!(!Patient::LIMITS.is_account && !Encounter::LIMITS.is_account);
        assert!(!Document::LIMITS.is_account && !Appointment::LIMITS.is_account);
    }
}

/// Lets a test write down rows that are exact to the moment at which a request arrived.
struct Moment {
    arrived: mpsc::Sender<Instant>,
    sought: Mutex<mpsc::Receiver<Vec<Uuid>>>,
}

/// Says when the request arrived, waits for the patients to look for, and says who was found.
async fn at_that_moment(
    caller: &mut Caller,
    Shared(moment): Shared<Moment>,
) -> Result<Json<Vec<Uuid>>, Problem> {
    moment
        .arrived
        .send(caller.now())
        .await
        .map_err(Problem::internal)?;
    let sought = moment.sought.lock().await.recv().await.unwrap_or_default();
    let mut found = Vec::new();
    for patient in sought {
        found.extend(
            caller
                .find::<Patient>(patient)
                .await?
                .map(|patient| patient.id),
        );
    }
    Ok(Json(found))
}

/// By the time the rows are there the moment has passed, so none of this could come out right if the
/// clock were looked at again.
#[tokio::test]
async fn a_request_is_judged_by_the_moment_at_which_it_arrived() {
    let (arrived, mut arrival) = mpsc::channel(1);
    let (seek, sought) = mpsc::channel(1);
    let route = Route::unlisted(Method::GET, "/moment", signed_in(at_that_moment))
        .with(Arc::new(Moment {
            arrived,
            sought: Mutex::new(sought),
        }))
        .may_take(Duration::from_secs(300));
    let demo = Demo::new(vec![route]).await.unwrap();
    let there = Somewhere::of(&demo).await;

    let prepared = async {
        let now = arrival.recv().await.unwrap();
        let after = |later: SignedDuration| json!(Instant::from(*now + later));
        let (now, next) = (
            after(SignedDuration::ZERO),
            after(SignedDuration::from_millis(1)),
        );
        let year = -SignedDuration::from_hours(24 * 365);
        let (last, before) = (after(year), after(year - SignedDuration::from_millis(1)));
        let end = after(SignedDuration::from_hours(24));
        let (from, until) = (
            |at: &Value| json!({ "periodStart": at }),
            |at: &Value| json!({ "periodEnd": at }),
        );
        let cases = [
            (
                "an emergency that ends just now",
                false,
                Emergency(json!({ "expiresAt": now })),
            ),
            (
                "one that ends next",
                true,
                Emergency(json!({ "expiresAt": next })),
            ),
            (
                "a team that begins just now",
                true,
                Team(from(&now), json!({})),
            ),
            ("one that begins next", false, Team(from(&next), json!({}))),
            (
                "a team that ends just now",
                false,
                Team(until(&now), json!({})),
            ),
            ("one that ends next", true, Team(until(&next), json!({}))),
            (
                "a place in a team from now on",
                true,
                Team(json!({}), from(&now)),
            ),
            ("one that begins next", false, Team(json!({}), from(&next))),
            (
                "a place in a team until now",
                false,
                Team(json!({}), until(&now)),
            ),
            ("one that ends next", true, Team(json!({}), until(&next))),
            (
                "a visit a year ago",
                true,
                Visit(json!({ "startedAt": last })),
            ),
            (
                "one before that",
                false,
                Visit(json!({ "startedAt": before })),
            ),
            (
                "a booking a year ago",
                true,
                Booking(json!({ "start": last, "end": end })),
            ),
            (
                "one before that",
                false,
                Booking(json!({ "start": before, "end": end })),
            ),
        ];
        let practice = demo.open().await.unwrap();
        let mut patients = Vec::new();
        for (why, expected, tie) in cases {
            let patient = newcomer(&practice).await;
            tie.add(&practice, &there, patient).await;
            patients.push((why, expected, patient));
        }
        practice.commit().await.unwrap();
        seek.send(patients.iter().map(|(_, _, patient)| *patient).collect())
            .await
            .unwrap();
        patients
    };
    let reader = demo.signed_in_as("clinician");
    let (answer, patients) = tokio::join!(reader.get("/moment"), prepared);
    let found: Vec<Uuid> = answer.json().unwrap();
    for (why, expected, patient) in patients {
        assert_eq!(found.contains(&patient), expected, "{why}");
    }
}

/// A care team is a row in a chart, and by itself no reason for anybody to open it.
async fn plan(practice: &Practice, patient: Uuid) -> Uuid {
    let row = json!({ "patientId": patient, "name": "Diabetes" });
    practice.insert::<CareTeam>(&row).await.unwrap().id
}

#[tokio::test]
async fn a_page_ends_at_the_first_patient_out_of_reach() {
    let demo = Demo::new(over::<CareTeam>()).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let practice = demo.open().await.unwrap();
    let mut patients = Vec::new();
    for is_known in [true, false, true, false] {
        let patient = newcomer(&practice).await;
        if is_known {
            Visit(json!({})).add(&practice, &there, patient).await;
        }
        plan(&practice, patient).await;
        plan(&practice, patient).await;
        patients.push(patient);
    }
    practice.commit().await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let before = demo.trail().await.unwrap().len();

    let answer = clinician.get(&all::<CareTeam>()).await;
    assert_eq!(answer.status, 404);
    assert_eq!(answer.problem().unwrap().detail, "No such patient.");
    assert!(
        !answer.text().contains(&patients[0].to_string()),
        "{answer}"
    );
    // Whoever comes after the one that ended it was neither looked at nor written down.
    let entries = trail_since(&demo, before).await;
    let about: Vec<_> = entries.iter().map(|entry| entry.patient_id).collect();
    assert_eq!(about, [Some(patients[0]), Some(patients[1])]);
    assert_eq!(actions(&entries), ["chart.access", "chart.access.denied"]);

    // A page on which everybody is within reach is fine, whoever is on the next.
    let page = clinician
        .get(&format!("{}?pageSize=2", all::<CareTeam>()))
        .await;
    let page = rows::<CareTeam>(&page);
    assert_eq!((page.len(), page.page.total), (2, 8));

    let last = demo.trail().await.unwrap().len();
    let theirs = clinician
        .get(&format!("{}?patientId={}", all::<CareTeam>(), patients[2]))
        .await;
    assert_eq!(rows::<CareTeam>(&theirs).len(), 2);
    let entries = trail_since(&demo, last).await;
    // One chart is opened once, however many rows of it there are.
    assert_eq!(actions(&entries), ["chart.access", "phi.read"]);
    let refused = format!("{}?patientId={}", all::<CareTeam>(), patients[3]);
    assert_eq!(clinician.get(&refused).await.status, 404);
}

/// That there is no such row, or how many there are, is something about the patient as well.
#[tokio::test]
async fn whoever_has_no_reason_does_not_learn_that_there_is_nothing_either() {
    let demo = Demo::new(over::<CareTeam>()).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let practice = demo.open().await.unwrap();
    let [planned, empty] = [newcomer(&practice).await, newcomer(&practice).await];
    for _ in 0..2 {
        plan(&practice, planned).await;
    }
    practice.commit().await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let teams = all::<CareTeam>();
    let asks = async |question: String, about: Uuid, reason: Option<&str>| {
        let before = demo.trail().await.unwrap().len();
        let answer = clinician.get(&format!("{teams}?{question}")).await;
        let entries = trail_since(&demo, before).await;
        let expected = reason.map_or("chart.access.denied", |_| "chart.access");
        assert_eq!(actions(&entries), [expected], "{question}");
        assert_eq!(entries[0].patient_id, Some(about), "{question}");
        assert_eq!(
            noted(&entries[0], "relationship").as_str(),
            reason,
            "{question}"
        );
        answer
    };

    let nobody = Uuid::now_v7();
    let mut answers = Vec::new();
    for (question, about) in [
        // There are two, one page of them, and this is the page after it.
        (format!("patientId={planned}&page=2"), planned),
        ("page=2".to_owned(), planned),
        (format!("patientId={empty}"), empty),
        (format!("patientId={nobody}"), nobody),
    ] {
        let answer = asks(question, about, None).await;
        assert_eq!(answer.status, 404, "{answer}");
        answers.push(said(&answer));
    }
    answers.dedup();
    assert_eq!(answers.len(), 1, "{answers:?}");

    // For somebody with a reason both are answers, and it is written down that the chart was opened for them.
    let practice = demo.open().await.unwrap();
    for patient in [planned, empty] {
        Visit(json!({})).add(&practice, &there, patient).await;
    }
    practice.commit().await.unwrap();
    for (question, about, there_are) in [
        (format!("patientId={planned}&page=2"), planned, 2),
        ("page=2".to_owned(), planned, 2),
        (format!("patientId={empty}"), empty, 0),
    ] {
        let page = asks(question, about, Some("facility-activity")).await;
        let page = rows::<CareTeam>(&page);
        assert_eq!((page.len(), page.page.total), (0, there_are));
    }
}

/// What an answer says, without what is different in every answer.
fn said(answer: &Answered) -> Value {
    let mut problem: Value = answer.json().unwrap();
    for own in ["instance", "requestId"] {
        problem.as_object_mut().unwrap().remove(own).unwrap();
    }
    problem
}

#[tokio::test]
async fn nobody_learns_whether_a_patient_is_there_whom_they_have_nothing_to_do_with() {
    let demo = Demo::new(over::<Patient>()).await.unwrap();
    let practice = demo.open().await.unwrap();
    let there_is = newcomer(&practice).await;
    practice.commit().await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let before = demo.trail().await.unwrap().len();

    let mut answers = Vec::new();
    for patient in [there_is, Uuid::now_v7()] {
        let read = clinician.get(&one::<Patient>(patient)).await;
        let change = json!({ "givenName": "Testo" });
        let changed = clinician.patch(&one::<Patient>(patient), &change).await;
        assert_eq!((read.status, changed.status), (404, 404));
        let entries = trail_since(&demo, before).await;
        let entries = about(&entries, patient).into_iter().map(|entry| {
            assert_eq!(entry.target_id, Some(patient.to_string()));
            (
                entry.action.clone(),
                entry.target_type.clone(),
                entry.outcome.clone(),
            )
        });
        answers.push((said(&read), said(&changed), entries.collect::<Vec<_>>()));
    }
    assert_eq!(answers[0], answers[1]);
    let denied = (
        "chart.access.denied".to_owned(),
        "Patient".to_owned(),
        "failure".to_owned(),
    );
    assert_eq!(answers[0].2, [denied.clone(), denied]);
}

/// Only a patient has a chart. Whatever else is not there has none that somebody could have tried to open.
#[tokio::test]
async fn what_is_not_there_is_not_taken_for_a_chart() {
    let demo = Demo::new(over::<CareTeam>()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let before = demo.trail().await.unwrap().len();
    let answer = clinician.get(&one::<CareTeam>(Uuid::now_v7())).await;
    assert_eq!(answer.status, 404);
    assert_eq!(actions(&trail_since(&demo, before).await), [""; 0]);
}

#[tokio::test]
async fn a_row_in_nobodys_chart_asks_for_nobody() {
    let demo = Demo::new(over::<Document>()).await.unwrap();
    let fax = demo.insert::<Document>(&fax()).await.unwrap();
    // Somebody without a single site has no reason to open any chart.
    let nowhere = Principal {
        facilities: Vec::new(),
        ..demo.principal("front-desk")
    };
    let desk = demo.signed_in(nowhere);
    let before = demo.trail().await.unwrap().len();
    assert_eq!(desk.get(&one::<Document>(fax.id)).await.status, 200);
    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["phi.read"]);
    assert_eq!(entries[0].patient_id, None);
}

fn fax() -> Value {
    json!({
        "category": "FAX",
        "title": "A letter that came in",
        "storageKey": "letters/1",
        "contentType": "application/pdf",
        "sha256": "0".repeat(64),
        "byteSize": 1024,
    })
}

async fn file(
    caller: &mut Caller,
    Id(id): Id,
    openrunic_api_core::AnyJson(change): openrunic_api_core::AnyJson,
) -> Result<Json<Value>, Problem> {
    let document = caller.hold::<Document>(id).await?.filing();
    told(caller.update(document, &change).await?)
}

#[tokio::test]
async fn a_change_needs_a_reason_where_the_row_is_and_where_it_goes() {
    let mut routes = over::<CareTeam>();
    routes.extend(over::<Document>());
    let filing = "/Document/{id}/file";
    routes.push(Route::unlisted(Method::POST, filing, signed_in(file)));
    let demo = Demo::new(routes).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let practice = demo.open().await.unwrap();
    let (stranger, known) = (newcomer(&practice).await, newcomer(&practice).await);
    let friend = newcomer(&practice).await;
    for patient in [known, friend] {
        Visit(json!({})).add(&practice, &there, patient).await;
    }
    let (closed, open) = (
        plan(&practice, stranger).await,
        plan(&practice, known).await,
    );
    let fax = practice.insert::<Document>(&fax()).await.unwrap().id;
    practice.commit().await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let team = async |id| -> CareTeam {
        let this = Filter::default().is("id", id);
        demo.rows(&this).await.unwrap().pop().unwrap()
    };

    let before = demo.trail().await.unwrap().len();
    let refused = clinician
        .patch(&one::<CareTeam>(closed), &json!({ "name": "Mine now" }))
        .await;
    assert_eq!(refused.status, 404);
    assert_eq!(refused.problem().unwrap().detail, "No such care team.");
    assert_eq!(team(closed).await.name.as_deref(), Some("Diabetes"));
    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["chart.access.denied"]);
    assert_eq!(entries[0].patient_id, Some(stranger));

    let before = demo.trail().await.unwrap().len();
    let moved = clinician
        .patch(&one::<CareTeam>(open), &json!({ "patientId": stranger }))
        .await;
    assert_eq!(moved.status, 404);
    assert_eq!(moved.problem().unwrap().detail, "No such patient.");
    assert_eq!(team(open).await.patient_id, known);
    // The reading and the refusal are true. The change that was undone never was.
    let entries = trail_since(&demo, before).await;
    assert_eq!(
        actions(&entries),
        ["chart.access", "chart.access.denied", "phi.read"]
    );

    let moved = clinician
        .patch(&one::<CareTeam>(open), &json!({ "patientId": friend }))
        .await;
    assert_eq!(moved.status, 200, "{moved}");
    assert_eq!(team(open).await.patient_id, friend);

    // Whoever files a letter does not know the patient, and may not look into the chart either.
    let into = json!({ "patientId": stranger, "status": "FILED" });
    assert_eq!(
        clinician.patch(&one::<Document>(fax), &into).await.status,
        404
    );
    let before = demo.trail().await.unwrap().len();
    let filed = clinician
        .post(&filing.replace("{id}", &fax.to_string()), &into)
        .await;
    assert_eq!(filed.status, 200, "{filed}");
    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["document.updated", "phi.read"]);
    assert_eq!(entries[0].patient_id, Some(stranger));
    assert_eq!(clinician.get(&one::<Document>(fax)).await.status, 404);
}

#[tokio::test]
async fn something_new_can_be_written_about_anybody_in_the_practice() {
    let demo = Demo::new(over::<CareTeam>()).await.unwrap();
    let practice = demo.open().await.unwrap();
    let stranger = newcomer(&practice).await;
    practice.commit().await.unwrap();
    let before = demo.trail().await.unwrap().len();
    let clinician = demo.signed_in_as("clinician");
    let answer = clinician
        .post(&all::<CareTeam>(), &json!({ "patientId": stranger }))
        .await;
    assert_eq!(answer.status, 200, "{answer}");
    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["careTeam.created"]);
    assert_eq!(entries[0].patient_id, Some(stranger));

    let nobody = clinician
        .post(&all::<CareTeam>(), &json!({ "patientId": Uuid::now_v7() }))
        .await;
    assert_eq!(nobody.status, 404);
    assert_eq!(nobody.problem().unwrap().detail, "No such patient.");
}

/// Reads the same patient twice, and what is in the chart.
async fn over_and_over(caller: &mut Caller, Id(id): Id) -> Result<Json<Value>, Problem> {
    caller.read::<Patient>(id).await?;
    let teams = Filter::default().is("patientId", id);
    caller.all::<CareTeam>(&teams, &[]).await?;
    told(caller.read::<Patient>(id).await?)
}

#[tokio::test]
async fn a_chart_that_is_open_stays_open_until_the_request_is_over() {
    let path = "/over-and-over/{id}";
    let route = Route::unlisted(Method::GET, path, signed_in(over_and_over));
    let demo = Demo::new(vec![route]).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let practice = demo.open().await.unwrap();
    let patient = newcomer(&practice).await;
    Given(json!({})).add(&practice, &there, patient).await;
    plan(&practice, patient).await;
    practice.commit().await.unwrap();

    let before = demo.trail().await.unwrap().len();
    let path = path.replace("{id}", &patient.to_string());
    for _ in 0..2 {
        assert_eq!(demo.signed_in_as("clinician").get(&path).await.status, 200);
    }
    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["chart.access", "phi.read"].repeat(2));
    assert_eq!(noted(&entries[1], "targetCount"), 3);
}
