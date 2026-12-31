//! What becomes of a change that the assistant prepared. The change here is always a booking.

use std::{sync::Arc, time::Duration};

use jiff::SignedDuration;
use openrunic_agent_tools::{ApiClient, Credential, Error, Method, Principal as Asker, Request};
use openrunic_api_assistant::{
    ThisApi, path,
    proposals::NewApproval,
    turns::{Event, Mode, NewTurn},
};
use openrunic_api_core::{
    Principal,
    testing::{Answered, Demo},
};
use openrunic_database::{
    Filter,
    tables::{records::AuditEvent, scheduling::Appointment},
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    Later, ask, behind, booked, follow_up, moment, neighbour, newcomer, noted, prepares, question,
    testina, trail_since, with,
};

/// A practice in which the assistant has prepared a booking for the front desk.
struct Waiting {
    demo: Demo,
    patient: Uuid,
    /// What the model asked the tool for, which is what the front desk has seen.
    input: Value,
    proposal: Uuid,
    signature: String,
}

impl Waiting {
    async fn new() -> Self {
        Self::with(|_| {}).await
    }

    /// The same when the model asks for something else.
    async fn with(change: impl FnOnce(&mut Value)) -> Self {
        let model = Arc::<Later>::default();
        let demo = with(model.clone(), None).await;
        let patient = testina(&demo).await;
        let mut input = follow_up(&demo).await;
        change(&mut input);
        Self::prepared(demo, &model, "front-desk", patient, input).await
    }

    /// The same when this happens to the answer to a change.
    async fn when(answer: OnItsWay) -> Self {
        let model = Arc::<Later>::default();
        let something = |api| Arc::new(Between { api, answer }) as Arc<dyn ApiClient>;
        let demo = behind(model.clone(), None, something).await;
        let (patient, input) = (testina(&demo).await, follow_up(&demo).await);
        Self::prepared(demo, &model, "front-desk", patient, input).await
    }

    /// The model asks for this while somebody with this role has this chart open.
    async fn prepared(demo: Demo, model: &Later, role: &str, patient: Uuid, input: Value) -> Self {
        let events = asks(&demo, model, role, patient, &input).await;
        let proposed = events.iter().find_map(|event| match event {
            Event::Proposal {
                proposal_id,
                tool_id,
                approval_signature,
                ..
            } => Some((*proposal_id, tool_id.as_str(), approval_signature.clone())),
            _ => None,
        });
        let Some((proposal, "appointments.propose", signature)) = proposed else {
            panic!("{events:?}");
        };
        Self {
            demo,
            patient,
            input,
            proposal,
            signature,
        }
    }

    /// Somebody confirms it, and says that this is what they have seen.
    async fn confirm(&self, who: Principal, input: &Value) -> Answered {
        let new = NewApproval {
            signature: self.signature.clone(),
            input: input.clone(),
        };
        let who = self.demo.signed_in(who);
        who.post(&path::approve(self.proposal), &new).await
    }

    async fn discard(&self, who: Principal) -> Answered {
        let who = self.demo.signed_in(who);
        who.post(&path::reject(self.proposal), &()).await
    }

    fn desk(&self) -> Principal {
        self.demo.principal("front-desk")
    }

    /// What was booked. Nobody else in the demo practice says `FOLLOWUP`.
    async fn booked(&self) -> Vec<Appointment> {
        let these = Filter::default().is("typeCode", "FOLLOWUP");
        self.demo.rows(&these).await.unwrap()
    }
}

/// What can happen to the answer to a change before the assistant has it.
#[derive(Clone, Copy)]
enum OnItsWay {
    /// It takes longer than the half a minute that a request usually has.
    TakesLong,
    /// It gets lost.
    IsLost,
}

/// What stands between the assistant's tools and this server. Whatever they only read comes through as it is.
struct Between {
    api: Arc<ThisApi>,
    answer: OnItsWay,
}

impl ApiClient for Between {
    fn call<'a>(
        &'a self,
        request: Request,
        principal: &'a Asker,
        credential: &'a Credential,
    ) -> openrunic_agent_tools::Answer<'a> {
        Box::pin(async move {
            let is_read = request.method == Method::Get;
            let answer = self.api.call(request, principal, credential).await;
            match self.answer {
                _ if is_read => answer,
                OnItsWay::TakesLong => {
                    // Nobody has anything to do now except to wait, so the clock runs ahead.
                    tokio::time::pause();
                    tokio::time::sleep(Duration::from_secs(40)).await;
                    tokio::time::resume();
                    answer
                }
                OnItsWay::IsLost => {
                    let why = "it took too long".into();
                    Err(Error::Unreachable("this server".to_owned(), why))
                }
            }
        })
    }
}

/// These entries, when they are about what somebody has confirmed or discarded.
fn decisions(entries: &[AuditEvent]) -> Vec<&AuditEvent> {
    let is_one = |entry: &&AuditEvent| entry.action == "agent.toolCall";
    entries.iter().filter(is_one).collect()
}

/// How often the route for bookings was asked to book something, for whatever reason it did not.
fn asked_to_book(demo: &Demo) -> usize {
    let is_one = |told: &&String| told.starts_with("POST /bff/v0/appointments ");
    demo.log().iter().filter(is_one).count()
}

/// What comes of a question for which the model asks the tool for this.
async fn asks(demo: &Demo, model: &Later, role: &str, patient: Uuid, input: &Value) -> Vec<Event> {
    model.does(prepares(input));
    let new = NewTurn {
        message: "Book a follow up for this patient next month.".to_owned(),
        mode: Mode::Propose,
        chart_patient_id: Some(patient),
        ..question()
    };
    ask(&demo.signed_in_as(role), &new).await
}

/// An appointment two years ago of somebody who was never there since, and what the model asks for to move it.
async fn moves_an_old_one(demo: &Demo) -> (Appointment, Value) {
    let days = |days: i64| SignedDuration::from_hours(24 * days);
    let patient = newcomer(demo, "SPR").await;
    let long_ago = booked(demo, patient, days(-730)).await;
    let input = json!({
        "mode": "reschedule",
        "appointmentId": long_ago.id,
        "start": moment(days(30)),
        "durationMinutes": 20,
    });
    (long_ago, input)
}

/// The status and the word for a program.
fn refusal(answer: &Answered) -> (u16, String) {
    (answer.status, answer.problem().unwrap().title)
}

fn no_longer_valid() -> (u16, String) {
    (409, "AGENT_APPROVAL_INVALID".to_owned())
}

fn not_saved() -> (u16, String) {
    (409, "AGENT_TOOL_FAILED".to_owned())
}

#[tokio::test]
async fn nothing_is_booked_before_a_person_confirms_it_and_then_once() {
    let waiting = Waiting::new().await;
    assert_eq!(waiting.booked().await, []);

    let before = waiting.demo.trail().await.unwrap().len();
    let answer = waiting.confirm(waiting.desk(), &waiting.input).await;
    assert_eq!(answer.status, 200, "{}", answer.text());
    let [booked] = &waiting.booked().await[..] else {
        panic!("there is not one booking");
    };
    // The answer is what the route for bookings has answered.
    let made: Value = serde_json::from_str(&answer.text()).unwrap();
    assert_eq!(made["id"], json!(booked.id));
    assert_eq!(booked.patient_id, Some(waiting.patient));
    assert_eq!(json!(booked.start), waiting.input["start"]);

    // The person who confirmed it has booked it. That the assistant prepared it is beside that: before the
    // booking there is who confirmed it, and after it what became of that.
    let entries = trail_since(&waiting.demo, before).await;
    let who = waiting.desk().subject;
    assert!(entries.iter().all(|entry| entry.actor_id == who));
    let created = entries
        .iter()
        .find(|entry| entry.action == "appointment.created")
        .unwrap();
    assert_eq!(created.target_id.as_deref(), Some(&*booked.id.to_string()));
    let [confirmed, made] = decisions(&entries)[..] else {
        panic!("{entries:?}");
    };
    assert!(
        confirmed.seq < created.seq && created.seq < made.seq,
        "{entries:?}"
    );
    for (entry, count) in [(confirmed, 0), (made, 1)] {
        assert_eq!(
            (&*entry.outcome, noted(entry, "decision")),
            ("success", &json!("approved"))
        );
        assert_eq!(noted(entry, "approverUserId"), &json!(who));
        assert_eq!(noted(entry, "resultCount"), &json!(count));
    }
    // Whoever finds the booking finds who confirmed it: all of this has the number of the one request.
    let number = json!(answer.header("x-request-id"));
    for entry in [confirmed, created, made] {
        assert_eq!(noted(entry, "requestId"), &number, "{}", entry.action);
    }
    assert_eq!(asked_to_book(&waiting.demo), 1);

    // Whoever presses the button again books nothing.
    let again = waiting.confirm(waiting.desk(), &waiting.input).await;
    assert_eq!(refusal(&again), no_longer_valid());
    assert_eq!(waiting.booked().await.len(), 1);
}

#[tokio::test]
async fn two_people_who_confirm_at_the_same_moment_book_once() {
    let waiting = Waiting::new().await;
    let (one, other) = tokio::join!(
        waiting.confirm(waiting.desk(), &waiting.input),
        waiting.confirm(waiting.demo.principal("clinician"), &waiting.input),
    );
    let mut statuses = [one.status, other.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409]);
    assert_eq!(waiting.booked().await.len(), 1);
}

/// What was confirmed is what somebody has read on a screen, and that was twenty minutes.
#[tokio::test]
async fn nobody_confirms_something_else_than_they_have_seen() {
    let waiting = Waiting::new().await;
    let mut longer = waiting.input.clone();
    longer["durationMinutes"] = json!(120);
    for other in [longer, json!({}), Value::Null] {
        let before = waiting.demo.trail().await.unwrap().len();
        let answer = waiting.confirm(waiting.desk(), &other).await;
        assert_eq!(refusal(&answer), no_longer_valid());
        let entries = trail_since(&waiting.demo, before).await;
        let refused = |entry: &&_| {
            let entry: &openrunic_database::tables::records::AuditEvent = entry;
            noted(entry, "decision") == "blocked_by_guardrail" && entry.outcome == "failure"
        };
        assert_eq!(entries.iter().filter(refused).count(), 1);
    }
    assert_eq!(waiting.booked().await, []);
}

#[tokio::test]
async fn only_somebody_who_could_book_it_themselves_can_confirm_it() {
    let waiting = Waiting::new().await;
    for who in [
        waiting.demo.principal("biller"),
        neighbour(&waiting.demo, "clinician").await,
        Principal {
            roles: Vec::new(),
            ..waiting.desk()
        },
    ] {
        let answer = waiting.confirm(who, &waiting.input).await;
        assert_eq!(refusal(&answer), no_longer_valid());
    }
    assert_eq!(waiting.booked().await, []);
    // None of them has used it up.
    let answer = waiting.confirm(waiting.desk(), &waiting.input).await;
    assert_eq!(answer.status, 200);
}

/// Holding the permission is not all it takes. The request that books it is checked like every other.
#[tokio::test]
async fn a_change_that_the_api_refuses_is_not_reported_as_made() {
    // Somebody without a grant for the site, and a patient who may book only for themselves.
    for is_patient in [false, true] {
        let waiting = Waiting::new().await;
        let other = newcomer(&waiting.demo, "RIV").await;
        let who = if is_patient {
            Principal {
                subject: other.to_string(),
                own_chart: Some(other),
                ..waiting.demo.principal("patient-portal")
            }
        } else {
            Principal {
                facilities: Vec::new(),
                ..waiting.desk()
            }
        };
        let before = waiting.demo.trail().await.unwrap().len();
        let answer = waiting.confirm(who, &waiting.input).await;
        assert_eq!(refusal(&answer), not_saved());
        assert_eq!(waiting.booked().await, []);
        let entries = trail_since(&waiting.demo, before).await;
        let [confirmed, made] = decisions(&entries)[..] else {
            panic!("{entries:?}");
        };
        for (entry, outcome) in [(confirmed, "success"), (made, "failure")] {
            assert_eq!(
                (&*entry.outcome, noted(entry, "decision")),
                (outcome, &json!("approved"))
            );
            // The API has said no, so nobody has to wonder.
            assert_eq!(noted(entry, "mayHaveBeenMade"), &Value::Null);
        }
    }

    // A site that there is none of: the assistant can prepare that, and nobody can book it.
    let waiting = Waiting::with(|input| input["facilityId"] = json!(Uuid::now_v7())).await;
    let answer = waiting.confirm(waiting.desk(), &waiting.input).await;
    assert_eq!(refusal(&answer), not_saved());
    assert_eq!(waiting.booked().await, []);
}

/// Nor is it enough to work at the site. A chart takes a reason to open it, and an appointment two years ago
/// is one for whoever it was with, and not for the desk.
#[tokio::test]
async fn a_change_in_a_chart_that_somebody_has_no_reason_to_open_is_not_made() {
    for (role, may_open_it) in [("front-desk", false), ("clinician", true)] {
        let model = Arc::<Later>::default();
        let demo = with(model.clone(), None).await;
        let (long_ago, input) = moves_an_old_one(&demo).await;
        let patient = long_ago.patient_id.unwrap();
        let waiting = Waiting::prepared(demo, &model, "clinician", patient, input).await;
        let who = waiting.demo.principal(role);
        let answer = waiting.confirm(who, &waiting.input).await;
        let this = Filter::default().is("id", long_ago.id);
        let [now] = &waiting.demo.rows::<Appointment>(&this).await.unwrap()[..] else {
            panic!("there is not one appointment");
        };
        if may_open_it {
            assert_eq!(answer.status, 200, "{}", answer.text());
            assert_eq!(json!(now.start), waiting.input["start"]);
        } else {
            assert_eq!(refusal(&answer), not_saved());
            assert_eq!(*now, long_ago);
        }
    }
}

/// To prepare a move takes a look at the appointment, so the desk cannot have that done either.
#[tokio::test]
async fn a_change_in_such_a_chart_is_not_even_prepared() {
    let model = Arc::<Later>::default();
    let demo = with(model.clone(), None).await;
    let (long_ago, input) = moves_an_old_one(&demo).await;
    let patient = long_ago.patient_id.unwrap();
    let events = asks(&demo, &model, "front-desk", patient, &input).await;
    let tried = |event: &Event| matches!(event, Event::Step { tool_id, .. } if tool_id == "appointments.propose");
    assert!(events.iter().any(tried), "{events:?}");
    let is_a_change = |event: &Event| matches!(event, Event::Proposal { .. });
    assert!(!events.iter().any(is_a_change), "{events:?}");
}

#[tokio::test]
async fn what_was_discarded_cannot_be_confirmed_any_more() {
    let waiting = Waiting::new().await;
    // It is nobody's business in another practice.
    let stranger = neighbour(&waiting.demo, "front-desk").await;
    assert_eq!(waiting.discard(stranger).await.status, 404);

    let before = waiting.demo.trail().await.unwrap().len();
    let answer = waiting.discard(waiting.desk()).await;
    assert_eq!((answer.status, &*answer.text()), (204, ""));
    let entries = trail_since(&waiting.demo, before).await;
    let [discarded] = &entries[..] else {
        panic!("{entries:?}");
    };
    assert_eq!(noted(discarded, "decision"), "rejected");
    assert_eq!(discarded.actor_id, waiting.desk().subject);

    let answer = waiting.confirm(waiting.desk(), &waiting.input).await;
    assert_eq!(refusal(&answer), no_longer_valid());
    assert_eq!(waiting.booked().await, []);
    let again = waiting.discard(waiting.desk()).await;
    let problem = again.problem().unwrap();
    assert_eq!(
        (again.status, &*problem.detail),
        (404, "No such pending proposal.")
    );
}

#[tokio::test]
async fn a_confirmation_that_was_never_given_out_is_refused() {
    let waiting = Waiting::new().await;
    let desk = waiting.demo.signed_in_as("front-desk");
    let signed = json!({ "signature": "a".repeat(64), "input": waiting.input });
    for proposal in [Uuid::now_v7(), waiting.proposal] {
        let answer = desk.post(&path::approve(proposal), &signed).await;
        assert_eq!(refusal(&answer), no_longer_valid());
        let detail = answer.problem().unwrap().detail;
        assert!(
            detail.starts_with("That confirmation is no longer valid ("),
            "{detail}"
        );
    }
    let (signature, input) = (&waiting.signature, &waiting.input);
    for (what, body) in [
        ("without a signature", json!({ "input": input })),
        ("without the change", json!({ "signature": signature })),
        (
            "too short",
            json!({ "signature": "a".repeat(15), "input": {} }),
        ),
        (
            "too long",
            json!({ "signature": "a".repeat(257), "input": {} }),
        ),
        (
            "with more than that",
            json!({ "signature": signature, "input": input, "force": true }),
        ),
    ] {
        let answer = desk.post(&path::approve(waiting.proposal), &body).await;
        assert_eq!(answer.status, 422, "{what}");
    }
    for address in [path::approve("not-an-id"), path::reject("not-an-id")] {
        assert_eq!(desk.post(&address, &signed).await.status, 400);
    }
    let stranger = waiting.demo.stranger();
    for address in [
        path::approve(waiting.proposal),
        path::reject(waiting.proposal),
    ] {
        assert_eq!(stranger.post(&address, &signed).await.status, 401);
    }
    assert_eq!(waiting.booked().await, []);
}

/// Writing down comes on top of the change, and nobody would know what became of it if the server gave up
/// before that.
#[tokio::test]
async fn a_confirmation_has_the_time_to_write_down_what_became_of_a_change() {
    let waiting = Waiting::when(OnItsWay::TakesLong).await;
    let before = waiting.demo.trail().await.unwrap().len();
    let answer = waiting.confirm(waiting.desk(), &waiting.input).await;
    assert_eq!(answer.status, 200, "{}", answer.text());
    assert_eq!(waiting.booked().await.len(), 1);
    let entries = trail_since(&waiting.demo, before).await;
    assert_eq!(decisions(&entries).len(), 2, "{entries:?}");
}

#[tokio::test]
async fn a_change_is_not_said_to_have_failed_when_the_answer_to_it_got_lost() {
    let waiting = Waiting::when(OnItsWay::IsLost).await;
    let before = waiting.demo.trail().await.unwrap().len();
    let answer = waiting.confirm(waiting.desk(), &waiting.input).await;
    assert_eq!(refusal(&answer), not_saved());
    assert_eq!(
        answer.problem().unwrap().detail,
        "It is not known whether that change was made. Look at the record before you try again."
    );
    // It was, and whoever looks at the record sees it.
    assert_eq!(waiting.booked().await.len(), 1);
    let entries = trail_since(&waiting.demo, before).await;
    let [_, made] = decisions(&entries)[..] else {
        panic!("{entries:?}");
    };
    assert_eq!(made.outcome, "failure");
    assert_eq!(noted(made, "mayHaveBeenMade"), &json!(true));
    // Whoever looks after the server finds the reason.
    let line = format!(
        "{} {}: it is not known whether a confirmed change was made: The openrunic API at this server could not be \
         reached.: it took too long",
        answer.header("x-request-id"),
        path::approve(waiting.proposal)
    );
    let log = waiting.demo.log();
    assert!(log.contains(&line), "{log:?}");

    // Pressing the button once more is what most people do then.
    let again = waiting.confirm(waiting.desk(), &waiting.input).await;
    assert_eq!(refusal(&again), no_longer_valid());
    assert_eq!(
        again.problem().unwrap().detail,
        "That change was confirmed before. Look at the record before you ask for it again."
    );
    assert_eq!(waiting.booked().await.len(), 1);
}

/// The trail takes no name with a sign in it that is none, which stands for a database that is gone. A change
/// is not made without a word about who confirmed it, and nobody can use the confirmation again.
#[tokio::test]
async fn a_confirmation_that_cannot_be_written_down_is_not_reported_as_done() {
    let unwritable = |waiting: &Waiting| Principal {
        name: Some("\u{0}".to_owned()),
        ..waiting.desk()
    };
    let waiting = Waiting::new().await;
    let answer = waiting.discard(unwritable(&waiting)).await;
    assert_eq!(answer.status, 500);
    let line = "what the assistant did was not written down: ";
    assert!(waiting.demo.log().iter().any(|told| told.contains(line)));

    let waiting = Waiting::new().await;
    let answer = waiting.confirm(unwritable(&waiting), &waiting.input).await;
    assert_eq!(answer.status, 500, "{}", answer.text());
    assert_eq!(
        answer.problem().unwrap().detail,
        "What happened to that change could not be recorded. Look at the record before you try again."
    );
    assert!(waiting.demo.log().iter().any(|told| told.contains(line)));
    assert_eq!(asked_to_book(&waiting.demo), 0);
    let again = waiting.confirm(waiting.desk(), &waiting.input).await;
    assert_eq!(refusal(&again), no_longer_valid());
    assert_eq!(waiting.booked().await, []);
}
