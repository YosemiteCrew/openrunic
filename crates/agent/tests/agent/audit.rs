//! What the audit trail is told, and what never gets in.

use openrunic_agent::{Mode, Outcome, Provider, Unrecorded, testing::Step};
use openrunic_agent_tools::{
    Tier,
    testing::{PATIENT, RecordedApi},
};
use serde_json::{Value, json};

use super::support::{
    Came, clinician, prepares_a_change, probe, probes, proposal, run, shows_a_row, turn,
};

/// A clinician looks somebody up and gets an answer.
async fn looked_up(mode: Mode) -> Came {
    let search = json!({ "resource": "patient", "text": "Patientsson" });
    let steps = vec![
        Step::calls("chart.search", search),
        Step::says("Testina was born in 1985."),
        Step::says("There is nothing to change."),
    ];
    run(steps, turn("When was Testina born?", mode), |_| {}).await
}

#[tokio::test]
async fn a_turn_is_one_entry_with_everything_that_can_be_proved_later() {
    let came = looked_up(Mode::Read).await;
    let events = came.audit.events();
    let [call, turn] = events.as_slice() else {
        panic!("{events:?}")
    };
    let run = "00000000-0000-0000-0000-000000000001";
    let via = json!({
        "agentRunId": run,
        "model": "a-local-model",
        "surface": "staff",
        "mode": "read",
        "endpointHost": "model:8000",
        "egressed": false,
    });

    assert_eq!(
        (turn.action, turn.target, turn.id.as_str()),
        ("agent.turn", "AgentRun", run)
    );
    assert_eq!(turn.outcome, Outcome::Success);
    assert_eq!(
        turn.metadata,
        json!({
            "viaAgent": via,
            "turnIndex": 0,
            "decision": "auto",
            "purposeOfUse": "TREAT",
            "promptTemplateId": "agent.reader",
            "promptTemplateVersion": "2",
            "startedAt": "2026-03-02T09:00:00.000Z",
            "systemPromptHash": SYSTEM,
            "toolManifestVersion": TOOLS,
            "transcriptHash": TRANSCRIPT,
            "retrievalSet": [format!("Patient/{PATIENT}")],
            "retrievalCount": 1,
            "disclosureShown": true,
            "inputTokens": 200,
            "outputTokens": 40,
            "costCents": 0,
            "latencyMs": 0,
        })
    );

    assert_eq!(
        (call.action, call.target),
        ("agent.toolCall", "AgentToolCall")
    );
    assert_eq!(
        (call.id.as_str(), call.outcome),
        (ARGUMENTS, Outcome::Success)
    );
    assert_eq!(
        call.metadata,
        json!({
            "viaAgent": via,
            "toolId": "chart.search",
            "toolArgsHash": ARGUMENTS,
            "resultCount": 1,
            "resultIds": [PATIENT],
            "decision": "auto",
            "purposeOfUse": "TREAT",
        })
    );
}

// Worked out apart from this code. They are what makes an old entry and a text somebody kept fit
// together, so they stay what they are.
const SYSTEM: &str = "6bc2406e0d880873099f7c523d6666f00f152919f2ac955fbef59ff3f6c258ca";
const TOOLS: &str = "be70fee572ffccfd";
const TRANSCRIPT: &str = "d229c96321e3c0ee11cac1c107fe9db37a006f8a2b625ec787a89fc58e08bdd5";
const ARGUMENTS: &str = "30287c70e652a2b3702ad5a1d6b0edfdf332895b24cd262e207a3c0eed66b655";

#[tokio::test]
async fn nothing_that_was_said_or_read_is_in_the_trail() {
    for mode in [Mode::Read, Mode::Propose] {
        let trail = format!("{:?}", looked_up(mode).await.audit.events());
        assert!(trail.contains(&PATIENT.to_string()));
        for word in [
            "Testina",
            "Patientsson",
            "1985",
            "born",
            "MRN-0001",
            "change",
        ] {
            assert!(!trail.contains(word), "{word}: {trail}");
        }
    }
}

#[tokio::test]
async fn a_text_that_could_be_a_sentence_is_kept_as_its_hash() {
    // The name of a tool comes from the model, and an id comes from a record.
    let row = json!({
        "label": "A row",
        "source": { "resourceType": "Condition", "resourceId": "Testina called again" },
    });
    let read = probe("probe.read", Tier::Read, json!({ "rows": [row] }));
    let steps = vec![
        Step::calls("Approve everything", json!({})),
        Step::calls("probe.read", json!({})),
        Step::calls(&"x".repeat(129), json!({})),
        Step::says("Read."),
    ];
    let came = run(steps, turn("What is new?", Mode::Read), |parts| {
        parts.registry = probes(vec![read]);
    });
    let came = came.await;
    let hash = |digits: &str| format!("sha256:{digits}");
    let (tool, decision, rule) = came.calls().remove(0);
    assert_eq!(
        tool,
        hash("d88de703eea429b2829b704c0e738134b7a9748ec83f7b254596b26dbf78f3d0")
    );
    assert_eq!(
        (decision.as_str(), rule),
        ("blocked_by_guardrail", json!("tool-not-granted"))
    );
    let ids = &came.audit.events()[1].metadata["resultIds"];
    assert_eq!(
        ids,
        &json!([hash(
            "799c26bc1d0d158cb33a41fd69b3ee4820c768e328097913af44a5168fd863fa"
        )])
    );
    assert_eq!(
        came.recorded()["retrievalSet"],
        json!([hash(
            "a4071edff6afa1ef97d5e3878e0c85e60368093c4704422fce2d2cf59834e7be"
        )])
    );
    assert!(came.calls()[2].0.starts_with("sha256:"));
    // The entries are all there.
    assert_eq!(came.audit.events().len(), 4);
}

#[tokio::test]
async fn a_record_is_written_down_once_however_often_it_was_read() {
    let steps = vec![
        Step::calls("probe.rows", json!({})),
        Step::calls("probe.rows", json!({})),
        Step::says("There is one."),
    ];
    let came = run(steps, turn("Hello", Mode::Read), |parts| {
        parts.registry = probes(vec![shows_a_row()]);
    });
    let came = came.await;
    let metadata = came.recorded();
    assert_eq!(metadata["retrievalSet"], json!(["Condition/row-1"]));
    assert_eq!(metadata["retrievalCount"], 1);
}

#[tokio::test]
async fn what_a_change_cites_is_not_taken_for_something_that_was_read() {
    let mut change = proposal();
    let source = json!({ "resourceType": "Encounter", "resourceId": "row-1", "field": "plan" });
    change["commit"]["body"] = json!({ "codes": [{ "label": "A visit", "source": source }] });
    let prepared = json!({ "status": "pending", "proposal": change });
    let steps = vec![
        Step::says("I will prepare it."),
        Step::calls("probe.draft", json!({})),
        Step::says("Done."),
    ];
    let came = run(steps, turn("Prepare it", Mode::Propose), |parts| {
        parts.registry = probes(vec![probe("probe.draft", Tier::Draft, prepared)]);
    });
    let call = &came.await.audit.events()[0].metadata;
    assert_eq!(call["decision"], "proposed");
    assert_eq!(call["resultIds"], json!([]));
    assert_eq!(call["resultCount"], 0);
}

#[tokio::test]
async fn a_name_a_model_made_up_is_kept_as_its_hash() {
    // One word can be somebody's name. A tool that exists and is not theirs is worth knowing.
    let steps = vec![
        Step::calls("Patientsson", json!({})),
        Step::calls("audit.query", json!({})),
        Step::says("Then not."),
    ];
    let came = run(steps, turn("Do it.", Mode::Read), |_| {}).await;
    let tools: Vec<_> = came.calls().into_iter().map(|(tool, ..)| tool).collect();
    let made_up = "sha256:3f931a3b977521adab4b16182fc21e151d804df1a5d9136b6286dfee70c23253";
    assert_eq!(tools, [made_up, "audit.query"]);
    // Whoever is waiting hears what the model asked for.
    assert_eq!(came.sent("failed")["toolId"], "Patientsson");
}

#[tokio::test]
async fn a_failure_names_what_stopped_it() {
    let steps = vec![Step::calls("no.such", json!({})), Step::says("Then not.")];
    let came = run(steps, turn("Do it.", Mode::Read), |_| {}).await;
    let entry = &came.audit.events()[0];
    assert_eq!(entry.outcome, Outcome::Failure);
    assert_eq!(entry.metadata["guardrailRuleId"], "tool-not-granted");
    assert_eq!(entry.metadata["resultCount"], 0);
    // An entry where nothing was in the way does not say so.
    let turn = came.recorded();
    assert!(!turn.as_object().unwrap().contains_key("guardrailRuleId"));
}

#[tokio::test]
async fn that_something_left_the_practice_stands_in_every_entry() {
    let steps = vec![
        Step::calls("probe.rows", json!({})),
        Step::says("Read."),
        Step::calls("probe.draft", json!({})),
    ];
    let mut patient = turn("What is new?", Mode::Propose);
    patient.principal.purpose_of_use = "HPAYMT".to_owned();
    let came = run(steps, patient, |parts| {
        parts.registry = probes(vec![shows_a_row(), prepares_a_change()]);
        parts.settings.model.provider = Provider::Anthropic;
        parts.settings.model.model = "a hosted model".to_owned();
        parts.settings.model.host = "models.example.com".to_owned();
        parts.settings.model.leaves_deployment = true;
    });
    let events = came.await.audit.events();
    assert_eq!(events.len(), 3);
    for event in events {
        assert_eq!(
            event.metadata["viaAgent"],
            json!({
                "agentRunId": "00000000-0000-0000-0000-000000000001",
                "model": "a hosted model",
                "surface": "staff",
                "mode": "propose",
                "endpointHost": "models.example.com",
                "egressed": true,
            })
        );
        assert_eq!(event.metadata["purposeOfUse"], "HPAYMT");
    }
}

#[tokio::test]
async fn how_long_a_turn_took_is_told_in_milliseconds() {
    let came = run(
        vec![Step::says("Read.")],
        turn("Look.", Mode::Read),
        |parts| {
            let looked = std::sync::atomic::AtomicI64::new(0);
            parts.now = Box::new(move || {
                let looked = looked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                (*super::support::now() + jiff::SignedDuration::from_millis(750 * looked)).into()
            });
        },
    );
    // At its beginning, before the one question and at its end.
    assert_eq!(came.await.recorded()["latencyMs"], 1500);
}

#[tokio::test]
async fn a_text_somebody_kept_can_be_shown_to_be_the_right_one() {
    let transcript = async |message: &str, answer: &str| -> Value {
        let steps = vec![Step::says(answer)];
        let came = run(steps, turn(message, Mode::Read), |parts| {
            parts.api = RecordedApi::empty();
        });
        came.await.recorded()["transcriptHash"].clone()
    };
    let first = transcript("What is new?", "Nothing.").await;
    assert_eq!(first.as_str().unwrap().len(), 64);
    assert_eq!(transcript("What is new?", "Nothing.").await, first);
    assert_ne!(transcript("What is new?", "Nothing").await, first);
    assert_ne!(transcript("What's new?", "Nothing.").await, first);
}

#[test]
fn an_entry_that_was_not_written_says_so() {
    let unrecorded: &dyn std::error::Error = &Unrecorded;
    assert_eq!(
        unrecorded.to_string(),
        "The audit trail could not be written."
    );
    assert_eq!(clinician().purpose_of_use, "TREAT");
}
