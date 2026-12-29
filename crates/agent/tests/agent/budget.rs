//! What stops a turn before a model is asked, and what a turn costs.

use std::sync::Arc;

use futures_util::{StreamExt, stream};
use openrunic_agent::{
    Assistant, Limits, Mode, ModelClient, ModelError, ModelRequest, Parts, Pieces, Rate, Turn,
    TurnEvent, Usage,
    testing::{RecordedAudit, ScriptedModel, Step},
};
use openrunic_agent_tools::{
    Principal, Surface,
    testing::{OTHER_PRACTICE, PATIENT, RecordedApi},
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::support::{
    AGREED, Clock, Listening, PRICES, REMOTE, asks, events, failures, parts, refusal, run, secret,
    source, stream as streamed, turn,
};

/// An assistant that says the same thing every time, for two cents.
fn costly(change: impl FnOnce(&mut Parts)) -> (Assistant, Clock) {
    let model = ScriptedModel::stubborn(Step::says("Nothing new."));
    let mut parts = parts(model, RecordedApi::empty());
    parts.settings.rate = Rate {
        input: 10_000,
        output: 50_000,
    };
    let clock = Clock::set_up(&mut parts);
    change(&mut parts);
    (Assistant::new(parts), clock)
}

fn asked() -> Turn {
    turn("What is new?", Mode::Read)
}

fn cost(events: &[TurnEvent]) -> Value {
    json!(events.last())["usage"]["costCents"].clone()
}

/// The sentence somebody gets when their turn may not begin, or nothing when it may.
async fn refused(assistant: &Assistant, turn: Turn) -> Option<(&'static str, String)> {
    let events = asks(assistant, turn).await;
    let refused = events.iter().find_map(|event| match event {
        TurnEvent::Failed { code, detail, .. } => Some((*code, detail.clone())),
        _ => None,
    });
    // Nothing else happens then.
    let names: Vec<_> = events.iter().map(TurnEvent::name).collect();
    assert_eq!(
        refused.is_some(),
        names == ["failed", "turn-finished"],
        "{names:?}"
    );
    refused
}

#[tokio::test]
async fn a_message_that_is_too_long_is_refused_and_not_cut() {
    let said = |message: String| run(vec![Step::says("Yes.")], turn(&message, Mode::Read), |_| {});
    assert_eq!(failures(&said("x".repeat(8000)).await.events), [""; 0]);

    let came = said("x".repeat(8001)).await;
    assert_eq!(
        came.sent("failed"),
        json!({
            "type": "failed",
            "code": "AGENT_TURN_LIMIT",
            "detail": "A message may be at most 8000 characters. Nothing was sent.",
        })
    );
    assert!(came.model.requests().is_empty());
    assert_eq!(came.names(), ["failed", "turn-finished"]);
    let recorded = came.recorded();
    assert_eq!(recorded["guardrailRuleId"], "message-too-long");
    assert_eq!(recorded["decision"], "refused");
    assert_eq!(recorded["transcriptHash"], "");

    // The API counts signs as well. The field on the screen counts some of them twice, so it never takes
    // more than this.
    assert_eq!(
        failures(&said("\u{1f600}".repeat(8000)).await.events),
        [""; 0]
    );
    assert_eq!(
        failures(&said("\u{1f600}".repeat(8001)).await.events),
        ["AGENT_TURN_LIMIT"]
    );
}

#[tokio::test]
async fn a_conversation_has_an_end() {
    let (assistant, _) = costly(|_| {});
    let at = |index| Turn { index, ..asked() };
    assert_eq!(refused(&assistant, at(39)).await, None);
    let detail = "A conversation may run to 40 turns. Start a new one.".to_owned();
    assert_eq!(
        refused(&assistant, at(40)).await,
        Some(("AGENT_TURN_LIMIT", detail))
    );
}

/// A model that is asked and does not answer.
struct Waits;

impl ModelClient for Waits {
    fn ask<'a>(&'a self, _: &'a ModelRequest) -> Pieces<'a> {
        Box::pin(stream::pending())
    }
}

#[tokio::test]
async fn a_person_has_one_turn_at_a_time() {
    let assistant = Assistant::new(parts(Arc::new(Waits), RecordedApi::empty()));
    let begins = async |change: fn(&mut Principal)| {
        let mut turn = asked();
        change(&mut turn.principal);
        let mut events = assistant.run(turn, RecordedAudit::new());
        (json!(events.next().await), events)
    };
    let (first, running) = begins(|_| {}).await;
    assert_eq!(first["type"], "turn-started");
    // The second is refused at once and does not wait for the first.
    let (second, _) = begins(|_| {}).await;
    let detail = "One turn at a time. The previous one is still running.";
    let refused = json!({ "type": "failed", "code": "AGENT_TURN_LIMIT", "detail": detail });
    assert_eq!(second, refused);
    // It is still the first that runs then.
    assert_eq!(begins(|_| {}).await.0, refused);
    // Nobody else has to wait, and neither do they in another practice.
    for other in [
        (|principal| principal.user = PATIENT) as fn(&mut Principal),
        |principal| principal.practice = OTHER_PRACTICE,
    ] {
        assert_eq!(begins(other).await.0["type"], "turn-started");
    }
    drop(running);
}

#[tokio::test]
async fn nothing_is_spent_on_a_model_that_costs_nothing() {
    let (assistant, _) = costly(|parts| {
        parts.settings.rate = Rate::default();
        parts.settings.limits.daily_cents = 1;
    });
    for _ in 0..5 {
        assert_eq!(cost(&asks(&assistant, asked()).await), 0);
    }
}

#[tokio::test]
async fn what_an_answer_costs_is_rounded_up() {
    // A hundred tokens are read and twenty written.
    for (input, output, cents) in [
        (0, 0, 0),
        (1, 0, 1),
        (10_000, 0, 1),
        (10_001, 0, 2),
        (0, 50_000, 1),
        (0, 50_001, 2),
        (10_000, 50_000, 2),
        (9_999, 50_000, 2),
        (4_999, 25_000, 1),
        (u64::MAX, u64::MAX, 2_213_609_288_845_147_u64),
    ] {
        let rate = Rate { input, output };
        let (assistant, _) = costly(|parts| parts.settings.rate = rate);
        assert_eq!(cost(&asks(&assistant, asked()).await), cents, "{rate:?}");
    }
}

#[tokio::test]
async fn an_answer_that_broke_off_has_cost_something_too() {
    let broken = Step::fails(ModelError::BrokeOff);
    let (assistant, _) = costly(|parts| {
        parts.client = ScriptedModel::stubborn(broken);
        parts.settings.limits.daily_cents = 2;
    });
    let events = asks(&assistant, asked()).await;
    assert_eq!(
        (failures(&events), cost(&events)),
        (vec!["AGENT_RESPONSE_INVALID"], json!(2))
    );
    assert_eq!(
        refused(&assistant, asked()).await.unwrap().0,
        "AGENT_QUOTA_EXCEEDED"
    );
}

#[tokio::test]
async fn no_number_a_model_says_it_used_is_too_large_to_count() {
    let boundless = Step {
        usage: Usage {
            input_tokens: u64::MAX,
            output_tokens: u64::MAX,
        },
        ..Step::calls("chart.search", json!({ "resource": "patient" }))
    };
    let (assistant, _) = costly(|parts| {
        parts.client = ScriptedModel::stubborn(boundless);
        parts.settings.rate = Rate {
            input: 1_000_000,
            output: 1_000_000,
        };
    });
    let events = asks(&assistant, asked()).await;
    let most = json!({ "inputTokens": u64::MAX, "outputTokens": u64::MAX, "costCents": u64::MAX });
    assert_eq!(json!(events.last())["usage"], most);
    assert_eq!(
        refused(&assistant, asked()).await.unwrap().0,
        "AGENT_QUOTA_EXCEEDED"
    );
}

#[tokio::test]
async fn when_the_day_is_spent_the_assistant_stops_until_the_next() {
    let (assistant, clock) = costly(|parts| parts.settings.limits.daily_cents = 4);
    let detail = "This server's assistant budget for today is used up. Nothing else is affected.";
    let spent = Some(("AGENT_QUOTA_EXCEEDED", detail.to_owned()));
    clock.show("2026-03-02T09:00:00Z");
    assert_eq!(refused(&assistant, asked()).await, None);
    assert_eq!(refused(&assistant, asked()).await, None);
    assert_eq!(refused(&assistant, asked()).await, spent);
    // For everybody in the practice.
    let mut colleague = asked();
    colleague.principal.user = PATIENT;
    assert_eq!(refused(&assistant, colleague).await, spent);
    // Another practice has a budget of its own.
    let mut elsewhere = asked();
    elsewhere.principal.practice = OTHER_PRACTICE;
    assert_eq!(refused(&assistant, elsewhere).await, None);

    clock.show("2026-03-02T23:59:59.999Z");
    assert_eq!(refused(&assistant, asked()).await, spent);
    clock.show("2026-03-03T00:00:00Z");
    assert_eq!(refused(&assistant, asked()).await, None);
}

/// A budget is only worth something when what an operator writes down leads to it.
#[tokio::test]
async fn a_price_and_a_budget_in_the_settings_stop_the_assistant() {
    let settings = [
        &REMOTE[..],
        &AGREED,
        &PRICES,
        &[("OPENRUNIC_AGENT_DAILY_BUDGET_CENTS", "500")],
    ];
    let mut settings = settings.concat();
    let secret = secret();
    settings.push(("OPENRUNIC_AGENT_APPROVAL_SECRET", &secret));
    let parts = Parts::read(source(&settings), RecordedApi::empty()).unwrap();
    let mut parts = parts.unwrap();
    // A million tokens are read and a million written, for three and for fifteen dollars.
    let million = Usage {
        input_tokens: 1_000_000,
        output_tokens: 1_000_000,
    };
    parts.client = ScriptedModel::stubborn(Step {
        usage: million,
        ..Step::says("Nothing new.")
    });
    let assistant = Assistant::new(parts);
    assert_eq!(cost(&asks(&assistant, asked()).await), 1_800);
    assert_eq!(
        refused(&assistant, asked()).await.unwrap().0,
        "AGENT_QUOTA_EXCEEDED"
    );
}

/// An endpoint that is paid for need not say how much it has read and written, and some refuse even to be
/// asked.
#[tokio::test]
async fn a_budget_is_used_up_as_well_where_the_endpoint_does_not_count() {
    let endpoint = Listening::with(|_, asked| {
        if asked.body.get("stream_options").is_some() {
            return refusal("400 Bad Request", "", "{}");
        }
        let says = json!({ "choices": [{ "delta": { "content": "Nothing new." } }] });
        streamed(&(events(&[says]) + "data: [DONE]\n\n"), 50)
    });
    let endpoint = endpoint.await;
    let secret = secret();
    let mut settings = vec![
        ("OPENRUNIC_AGENT_BASE_URL", endpoint.address.as_str()),
        ("OPENRUNIC_AGENT_MODEL", "a-model"),
        ("OPENRUNIC_AGENT_APPROVAL_SECRET", &secret),
        ("OPENRUNIC_AGENT_DAILY_BUDGET_CENTS", "4"),
    ];
    settings.extend(PRICES);
    let parts = Parts::read(source(&settings), RecordedApi::empty()).unwrap();
    let assistant = Assistant::new(parts.unwrap());
    let answered = asks(&assistant, asked()).await;
    assert_eq!(failures(&answered), [""; 0]);
    let [_, question] = endpoint.asked().try_into().unwrap();
    let Usage {
        input_tokens,
        output_tokens,
    } = question.at_most();
    let cents = (input_tokens * 300 + output_tokens * 1_500).div_ceil(1_000_000);
    assert!(cents >= 4, "{cents}");
    let spent =
        json!({ "inputTokens": input_tokens, "outputTokens": output_tokens, "costCents": cents });
    assert_eq!(json!(answered.last())["usage"], spent);
    assert_eq!(
        refused(&assistant, asked()).await.unwrap().0,
        "AGENT_QUOTA_EXCEEDED"
    );
}

#[tokio::test]
async fn patients_cannot_use_up_what_the_staff_needs() {
    const ANOTHER: Uuid = OTHER_PRACTICE;
    let patient = |user: Uuid| {
        let mut turn = asked();
        turn.principal.user = user;
        turn.principal.surface = Surface::Patient;
        turn
    };
    // Two cents for each answer, and half of what may be spent is three.
    for limit in [
        (|limits| limits.daily_cents = 5) as fn(&mut Limits),
        |limits| limits.monthly_cents = 5,
    ] {
        let (assistant, _) = costly(|parts| limit(&mut parts.settings.limits));
        let is_refused = async |turn| refused(&assistant, turn).await.is_some();
        assert!(!is_refused(patient(PATIENT)).await);
        // It is one half for all of them together.
        assert!(!is_refused(patient(ANOTHER)).await);
        assert!(is_refused(patient(PATIENT)).await);
        assert!(is_refused(patient(ANOTHER)).await);
        assert!(!is_refused(asked()).await);
        assert!(is_refused(asked()).await);
    }
    // What the staff has used up is not there for the patients either.
    let (assistant, _) = costly(|parts| parts.settings.limits.daily_cents = 2);
    assert_eq!(refused(&assistant, asked()).await, None);
    assert!(refused(&assistant, patient(PATIENT)).await.is_some());
    // And as long as something is left, their half does not get smaller by what the staff uses.
    let (assistant, _) = costly(|parts| parts.settings.limits.daily_cents = 5);
    assert_eq!(refused(&assistant, asked()).await, None);
    for _ in 0..2 {
        assert_eq!(refused(&assistant, patient(PATIENT)).await, None);
    }
}

#[tokio::test]
async fn when_the_month_is_spent_the_assistant_stops_until_the_next() {
    let (assistant, clock) = costly(|parts| parts.settings.limits.monthly_cents = 4);
    let detail =
        "This server's assistant budget for the month is used up. Nothing else is affected.";
    let spent = Some(("AGENT_QUOTA_EXCEEDED", detail.to_owned()));
    clock.show("2026-03-02T09:00:00Z");
    assert_eq!(refused(&assistant, asked()).await, None);
    // A new day begins and the month goes on.
    clock.show("2026-03-30T09:00:00Z");
    assert_eq!(refused(&assistant, asked()).await, None);
    clock.show("2026-03-31T23:59:59.999Z");
    assert_eq!(refused(&assistant, asked()).await, spent);
    clock.show("2026-04-01T00:00:00Z");
    assert_eq!(refused(&assistant, asked()).await, None);
    // The same month of another year is another month.
    clock.show("2026-04-02T00:00:00Z");
    assert_eq!(refused(&assistant, asked()).await, None);
    assert_eq!(refused(&assistant, asked()).await, spent);
    clock.show("2027-04-02T00:00:00Z");
    assert_eq!(refused(&assistant, asked()).await, None);
}
