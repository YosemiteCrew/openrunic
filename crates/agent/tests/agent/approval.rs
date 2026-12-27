//! What it takes until a prepared change is made.
//!
//! What must not happen is that somebody is shown one change, says yes, and another one is made. Every
//! test in here is one way that could come about.

use std::{error::Error as _, sync::Arc};

use aws_lc_rs::hmac;
use openrunic_agent::{
    ApprovalError, Assistant, Confirmation, Mode, Outcome, Parts, SigningKey, Turn, TurnEvent,
    testing::{RecordedAudit, ScriptedModel, Step},
};
use openrunic_agent_tools::{
    Credential, Error, Method, Principal, Tier,
    testing::{self, OTHER_PRACTICE, PATIENT, RecordedApi, USER},
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::support::{
    Came, Clock, LOCAL, api, asks, clinician, new_secret, parts as parts_of, prepares_a_change,
    probe, probes, proposal, run, secret, shows_a_row, source, turn,
};

/// A change that waits, as the person sees it.
struct Waiting {
    came: Came,
    clock: Clock,
    proposal: Uuid,
    signature: String,
}

/// What the tool was sent.
fn sent() -> Value {
    json!({ "title": "Call the patient", "due": { "on": "2026-03-04", "by": 12 } })
}

async fn waiting(change: impl FnOnce(&mut Parts)) -> Waiting {
    let steps = vec![Step::says("Read."), Step::calls("probe.draft", sent())];
    let mut clock = None;
    let came = run(steps, turn("Prepare a call.", Mode::Propose), |parts| {
        parts.registry = probes(vec![shows_a_row(), prepares_a_change()]);
        clock = Some(Clock::set_up(parts));
        change(parts);
    });
    let came = came.await;
    let shown = came.events.iter().find_map(|event| match event {
        TurnEvent::Proposal {
            proposal_id,
            approval_signature,
            ..
        } => Some((*proposal_id, approval_signature.clone())),
        _ => None,
    });
    let (proposal, signature) = shown.unwrap();
    Waiting {
        came,
        clock: clock.unwrap(),
        proposal,
        signature,
    }
}

impl Waiting {
    /// A confirmation with nothing wrong with it.
    fn confirmation(&self) -> Confirmation {
        Confirmation {
            proposal: self.proposal,
            signature: self.signature.clone(),
            input: sent(),
            approver: clinician(),
            credential: testing::credential(),
        }
    }

    fn assistant(&self) -> &Assistant {
        &self.came.assistant
    }

    async fn confirm(&self, confirmation: Confirmation) -> Result<Value, ApprovalError> {
        let audit = RecordedAudit::new();
        self.assistant().approve(confirmation, &*audit).await
    }

    /// What is in the way of a confirmation that was changed like this.
    async fn refused(&self, change: impl FnOnce(&mut Confirmation)) -> &'static str {
        let mut confirmation = self.confirmation();
        change(&mut confirmation);
        match self.confirm(confirmation).await {
            Err(ApprovalError::Refused(rule)) => rule,
            Err(other) => panic!("{other}"),
            Ok(_) => "accepted",
        }
    }

    /// The changes the API was asked to make.
    fn made(&self) -> Vec<testing::Call> {
        let calls = self.came.api.calls().into_iter();
        calls
            .filter(|call| call.request.method != Method::Get)
            .collect()
    }
}

#[tokio::test]
async fn a_change_is_made_with_the_request_the_screens_send_as_the_person_who_confirms_it() {
    let waiting = waiting(|_| {}).await;
    assert!(waiting.made().is_empty());

    let mut confirmation = waiting.confirmation();
    confirmation.approver.user = PATIENT;
    confirmation.credential = Credential::new("Bearer another-token");
    let audit = RecordedAudit::new();
    let answer = waiting.assistant().approve(confirmation, &*audit).await;
    assert_eq!(answer.unwrap(), json!({ "id": "created" }));

    let made = waiting.made();
    let [call] = made.as_slice() else {
        panic!("{made:?}")
    };
    let commit = &proposal()["commit"];
    assert_eq!(call.request.method, Method::Post);
    assert_eq!(call.request.path, commit["path"].as_str().unwrap());
    assert_eq!(call.request.body.as_ref(), Some(&commit["body"]));
    assert_eq!(call.principal.user, PATIENT);
    assert_eq!(call.credential.authorization(), "Bearer another-token");

    // Who confirmed it and when stands in the trail, with the run that prepared it.
    let [entry] = audit.events().try_into().unwrap();
    assert_eq!(
        (entry.action, entry.target),
        ("agent.toolCall", "AgentToolCall")
    );
    assert_eq!(entry.outcome, Outcome::Success);
    assert_eq!(
        entry.metadata,
        json!({
            "viaAgent": {
                "agentRunId": "00000000-0000-0000-0000-000000000001",
                "model": "a-local-model",
                "surface": "staff",
                "mode": "execute",
                "endpointHost": "model:8000",
                "egressed": false,
            },
            "toolId": "probe.draft",
            "toolArgsHash": entry.id,
            "resultCount": 1,
            "resultIds": [PATIENT],
            "decision": "approved",
            "purposeOfUse": "TREAT",
            "proposalKind": "task.create",
            "approverUserId": PATIENT,
            "approvedAt": 1_772_442_000_000_i64,
        })
    );
}

#[tokio::test]
async fn a_confirmation_works_once() {
    let waiting = waiting(|_| {}).await;
    assert!(waiting.confirm(waiting.confirmation()).await.is_ok());
    assert_eq!(waiting.refused(|_| {}).await, "already-used");
    assert_eq!(waiting.made().len(), 1);
}

#[tokio::test]
async fn two_people_who_confirm_at_once_make_one_change() {
    let waiting = Arc::new(waiting(|_| {}).await);
    let confirms = || {
        let waiting = Arc::clone(&waiting);
        tokio::spawn(async move { waiting.confirm(waiting.confirmation()).await.is_ok() })
    };
    let (first, second) = tokio::join!(confirms(), confirms());
    assert_ne!(first.unwrap(), second.unwrap());
    assert_eq!(waiting.made().len(), 1);
}

#[tokio::test]
async fn a_confirmation_fits_only_what_was_shown() {
    let waiting = waiting(|_| {}).await;
    for (place, other) in [
        ("/title", json!("Call another patient")),
        ("/due/by", json!(13)),
        ("/due/by", json!("12")),
        ("/due", json!(null)),
    ] {
        let rule = waiting.refused(|confirmation| {
            *confirmation.input.pointer_mut(place).unwrap() = other;
        });
        assert_eq!(rule.await, "input-changed");
    }
    // One field more is another change as well, and so is none at all.
    let more = waiting.refused(|confirmation| confirmation.input["urgent"] = json!(true));
    assert_eq!(more.await, "input-changed");
    let none = waiting.refused(|confirmation| confirmation.input = Value::Null);
    assert_eq!(none.await, "input-changed");
    assert!(waiting.made().is_empty());
    // None of that has used it up.
    assert_eq!(waiting.refused(|_| {}).await, "accepted");
}

#[tokio::test]
async fn the_order_of_the_fields_makes_no_difference() {
    let waiting = waiting(|_| {}).await;
    let other = r#"{ "due": { "by": 12.0, "on": "2026-03-04" }, "title": "Call the patient" }"#;
    let rule = waiting.refused(|confirmation| {
        confirmation.input = serde_json::from_str(other).unwrap();
    });
    assert_eq!(rule.await, "accepted");
}

#[tokio::test]
async fn a_signature_that_was_changed_is_refused() {
    let waiting = waiting(|_| {}).await;
    let good = waiting.signature.clone();
    let first = if good.starts_with('0') { "1" } else { "0" };
    for signature in [
        format!("{first}{}", &good[1..]),
        good[..63].to_owned(),
        format!("{good}0"),
        good.to_uppercase(),
        String::new(),
    ] {
        let rule = waiting.refused(|confirmation| confirmation.signature = signature);
        assert_eq!(rule.await, "signature-mismatch");
    }
    assert!(waiting.made().is_empty());
}

#[tokio::test]
async fn a_change_nobody_prepared_cannot_be_confirmed() {
    let waiting = waiting(|_| {}).await;
    let rule = waiting.refused(|confirmation| confirmation.proposal = Uuid::from_u128(99));
    assert_eq!(rule.await, "unknown-proposal");
}

#[tokio::test]
async fn a_signature_of_another_server_is_refused() {
    let ours = waiting(|_| {}).await;
    let key = SigningKey::new(&new_secret()).unwrap();
    let theirs = waiting(|parts| parts.signing = key).await;
    // The same change, for the same person, under the same id.
    assert_eq!(ours.proposal, theirs.proposal);
    let rule = ours.refused(|confirmation| confirmation.signature = theirs.signature.clone());
    assert_eq!(rule.await, "signature-mismatch");
}

#[tokio::test]
async fn a_signature_is_bound_to_everything_that_makes_the_change_what_it_is() {
    let signature = async |change: fn(&mut Turn, &mut Parts), input: Value| {
        let steps = vec![Step::says("Read."), Step::calls("probe.draft", input)];
        let model = ScriptedModel::new(steps);
        let mut parts = parts_of(model, RecordedApi::new(api));
        parts.registry = probes(vec![shows_a_row(), prepares_a_change()]);
        let mut asked = turn("Prepare a call.", Mode::Propose);
        change(&mut asked, &mut parts);
        let events = asks(&Assistant::new(parts), asked).await;
        let shown = events.iter().find(|event| event.name() == "proposal");
        json!(shown)["approvalSignature"].clone()
    };
    let usual = signature(|_, _| {}, sent()).await;
    // Today, tomorrow and on every server with this secret it is this one.
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret().as_bytes());
    let expected = hmac::sign(&key, SIGNED.join("\n").as_bytes());
    let expected = expected.as_ref().iter().map(|byte| format!("{byte:02x}"));
    assert_eq!(usual, json!(expected.collect::<String>()));
    assert_eq!(signature(|_, _| {}, sent()).await, usual);
    let others: [fn(&mut Turn, &mut Parts); 5] = [
        |turn, _| turn.principal.practice = OTHER_PRACTICE,
        |turn, _| turn.principal.user = PATIENT,
        |_, parts| parts.new_id = Box::new(|| Uuid::from_u128(7)),
        |_, parts| parts.now = Box::new(|| "2026-03-02T09:00:00.001Z".parse().unwrap()),
        |_, parts| {
            let mut other = proposal();
            other["commit"]["body"]["title"] = json!("Call somebody else");
            let prepared = json!({ "status": "pending", "proposal": other });
            let other = probe("probe.draft", Tier::Draft, prepared);
            parts.registry = probes(vec![shows_a_row(), other]);
        },
    ];
    for other in others {
        assert_ne!(signature(other, sent()).await, usual);
    }
    assert_ne!(signature(|_, _| {}, json!({})).await, usual);
}

/// What is signed of the change in here, line by line and worked out apart from this code: its id, the
/// practice, who asked, the tool, the SHA-256 of what that was sent, the SHA-256 of the change, and until when
/// it waits.
const SIGNED: [&str; 7] = [
    "00000000-0000-0000-0000-000000000002",
    "018f2b40-0000-7000-8000-000000000001",
    "018f2b40-0000-7000-8000-000000000002",
    "probe.draft",
    "974ca9c52b4ee719d89938f00928c84991bb45a80f812039163a2fc1e9b518ed",
    "b9e3e3f0d34dfc108c86086a64ec8e57fdc9d9d072a000647656c75f1b42544a",
    "1772442900000",
];

#[tokio::test]
async fn whoever_confirms_needs_the_permission_themselves_and_in_that_practice() {
    let waiting = waiting(|_| {}).await;
    let rule = waiting.refused(|confirmation| confirmation.approver.practice = OTHER_PRACTICE);
    assert_eq!(rule.await, "wrong-tenant");
    // That the person who asked had it is not enough.
    let rule = waiting.refused(|confirmation| {
        confirmation
            .approver
            .scopes
            .retain(|scope| scope != "patient.read");
    });
    assert_eq!(rule.await, "approver-lacks-permission");
    assert!(waiting.made().is_empty());
}

#[tokio::test]
async fn a_change_waits_for_a_quarter_of_an_hour() {
    let first = waiting(|_| {}).await;
    first.clock.show("2026-03-02T09:15:00Z");
    assert_eq!(first.refused(|_| {}).await, "accepted");

    let late = waiting(|_| {}).await;
    late.clock.show("2026-03-02T09:15:00.001Z");
    assert_eq!(late.refused(|_| {}).await, "expired");
    // Somebody who comes back the next morning is told the same.
    late.clock.show("2026-03-03T09:14:59Z");
    assert_eq!(late.refused(|_| {}).await, "expired");
    assert!(late.made().is_empty());
}

#[tokio::test]
async fn what_is_over_is_forgotten_after_a_day() {
    // Another change has to come for that.
    let another = async |waiting: &Waiting| {
        let mut turn = turn("Prepare another.", Mode::Propose);
        turn.index = 1;
        let events = asks(waiting.assistant(), turn).await;
        assert!(events.iter().any(|event| event.name() == "proposal"));
    };
    let steps = || {
        let step = Step::calls("probe.draft", sent());
        ScriptedModel::stubborn(step)
    };
    let used = waiting(|parts| {
        parts.client = steps();
        parts.settings.limits.steps = 1;
    });
    let used = used.await;
    assert_eq!(used.refused(|_| {}).await, "accepted");
    used.clock.show("2026-03-03T09:14:59.999Z");
    another(&used).await;
    assert_eq!(used.refused(|_| {}).await, "already-used");
    used.clock.show("2026-03-03T09:15:00Z");
    another(&used).await;
    assert_eq!(used.refused(|_| {}).await, "unknown-proposal");

    let late = waiting(|parts| {
        parts.client = steps();
        parts.settings.limits.steps = 1;
    });
    let late = late.await;
    late.clock.show("2026-03-03T09:14:59.999Z");
    another(&late).await;
    assert_eq!(late.refused(|_| {}).await, "expired");
    late.clock.show("2026-03-03T09:15:00Z");
    another(&late).await;
    assert_eq!(late.refused(|_| {}).await, "unknown-proposal");
}

#[tokio::test]
async fn a_refusal_is_recorded_under_the_rule_that_was_in_the_way() {
    let waiting = waiting(|_| {}).await;
    let audit = RecordedAudit::new();
    let mut confirmation = waiting.confirmation();
    confirmation.input = json!({ "title": "Call another patient" });
    let refused = waiting
        .assistant()
        .approve(confirmation, &*audit)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "AGENT_APPROVAL_INVALID");
    assert_eq!(
        refused.to_string(),
        "That confirmation is no longer valid (input-changed). Ask for it again."
    );
    assert!(refused.source().is_none());
    let [entry] = audit.events().try_into().unwrap();
    assert_eq!(entry.outcome, Outcome::Failure);
    assert_eq!(
        entry.metadata,
        json!({
            "viaAgent": {
                "agentRunId": "unattributed",
                "model": "a-local-model",
                "surface": "staff",
                "mode": "execute",
                "endpointHost": "model:8000",
                "egressed": false,
            },
            "toolId": "agent.approval",
            "toolArgsHash": entry.id,
            "resultCount": 0,
            "resultIds": [],
            "decision": "blocked_by_guardrail",
            "purposeOfUse": "TREAT",
            "guardrailRuleId": "input-changed",
        })
    );
}

#[tokio::test]
async fn a_change_the_api_does_not_make_is_not_said_to_be_made() {
    let waiting = waiting(|parts| {
        parts.api = RecordedApi::new(|request| match request.method {
            Method::Get => api(request),
            _ => Err(Error::Refused {
                status: 409,
                method: Method::Post,
                path: "/bff/v0/tasks".to_owned(),
            }),
        });
    });
    let waiting = waiting.await;
    let audit = RecordedAudit::new();
    let confirmation = waiting.confirmation();
    let failed = waiting
        .assistant()
        .approve(confirmation, &*audit)
        .await
        .unwrap_err();
    assert_eq!(failed.code(), "AGENT_TOOL_FAILED");
    assert_eq!(failed.to_string(), failed.source().unwrap().to_string());
    let [entry] = audit.events().try_into().unwrap();
    assert_eq!(entry.outcome, Outcome::Failure);
    assert_eq!(entry.metadata["decision"], "approved");
    assert_eq!(entry.metadata["resultCount"], 0);
    assert_eq!(entry.metadata["resultIds"], json!([]));
    // It may have been made all the same, so nobody can simply try again.
    assert_eq!(waiting.refused(|_| {}).await, "already-used");
}

#[tokio::test]
async fn somebody_is_told_when_it_could_not_be_recorded_what_became_of_a_change() {
    let waiting = waiting(|_| {}).await;
    let broken = RecordedAudit::breaking_after(0);
    let mut confirmation = waiting.confirmation();
    confirmation.input = Value::Null;
    let refused = waiting.assistant().approve(confirmation, &*broken).await;
    assert!(matches!(refused, Err(ApprovalError::Unrecorded)));
    assert!(waiting.made().is_empty());

    let confirmation = waiting.confirmation();
    let made = waiting
        .assistant()
        .approve(confirmation, &*broken)
        .await
        .unwrap_err();
    assert_eq!(made.code(), "AGENT_TOOL_FAILED");
    assert_eq!(
        made.to_string(),
        "What happened to that change could not be recorded. Look at the record before you try again."
    );
    assert!(made.source().is_none());
    assert_eq!(waiting.made().len(), 1);
}

#[tokio::test]
async fn a_change_that_is_discarded_is_gone_and_that_is_recorded() {
    let waiting = waiting(|_| {}).await;
    let reject = async |principal: Principal, audit: &RecordedAudit| {
        let rejected = waiting
            .assistant()
            .reject(waiting.proposal, &principal, audit);
        rejected.await.map_err(|error| error.to_string())
    };
    let unknown = "That confirmation is no longer valid (unknown-proposal). Ask for it again.";
    let audit = RecordedAudit::new();

    // Somebody of another practice cannot do it, and is not told that there is one.
    let mut other = clinician();
    other.practice = OTHER_PRACTICE;
    assert_eq!(reject(other, &audit).await.unwrap_err(), unknown);
    assert!(audit.events().is_empty());

    assert_eq!(reject(clinician(), &audit).await, Ok(()));
    let [entry] = audit.events().try_into().unwrap();
    assert_eq!(entry.outcome, Outcome::Success);
    assert_eq!(
        entry.metadata,
        json!({
            "viaAgent": {
                "agentRunId": "00000000-0000-0000-0000-000000000001",
                "model": "a-local-model",
                "surface": "staff",
                "mode": "propose",
                "endpointHost": "model:8000",
                "egressed": false,
            },
            "toolId": "probe.draft",
            "toolArgsHash": entry.id,
            "resultCount": 0,
            "resultIds": [],
            "decision": "rejected",
            "purposeOfUse": "TREAT",
            "proposalKind": "task.create",
            "approverUserId": USER,
        })
    );
    assert_eq!(reject(clinician(), &audit).await.unwrap_err(), unknown);
    assert_eq!(waiting.refused(|_| {}).await, "unknown-proposal");
}

#[test]
fn a_secret_has_to_be_long_enough_to_be_one() {
    let reason = |secret: &str| SigningKey::new(secret).unwrap_err().to_string();
    assert_eq!(
        reason(""),
        "OPENRUNIC_AGENT_APPROVAL_SECRET is required to sign confirmations. Without it a confirmation \
         could not be bound to what it confirms."
    );
    let short = "OPENRUNIC_AGENT_APPROVAL_SECRET must be at least 32 characters.";
    assert_eq!(reason(&secret()[1..]), short);
    // Letters are counted and not bytes.
    assert_eq!(reason(&"é".repeat(31)), short);
    let key = SigningKey::new(&secret()).unwrap();
    assert_eq!(format!("{key:?}"), "SigningKey");
}

#[test]
fn an_assistant_without_a_secret_does_not_start() {
    let read = |settings: &[(&str, &str)]| {
        let parts = Parts::read(source(settings), RecordedApi::empty());
        parts
            .map(|parts| parts.is_some())
            .map_err(|reason| reason.to_string())
    };
    assert_eq!(read(&[]), Ok(false));
    assert!(
        read(&LOCAL)
            .unwrap_err()
            .contains("is required to sign confirmations")
    );
    let short = [
        LOCAL[0],
        LOCAL[1],
        ("OPENRUNIC_AGENT_APPROVAL_SECRET", " short "),
    ];
    assert!(
        read(&short)
            .unwrap_err()
            .ends_with("must be at least 32 characters.")
    );
    let secret = format!(" {} ", secret());
    let enough = [
        LOCAL[0],
        LOCAL[1],
        ("OPENRUNIC_AGENT_APPROVAL_SECRET", &secret),
    ];
    assert_eq!(read(&enough), Ok(true));
}
