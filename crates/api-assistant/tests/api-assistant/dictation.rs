//! Sessions for dictation: who gets one, what the service is told, and how many there are.

use std::{
    error::Error,
    sync::{Arc, Mutex},
    time::Duration,
};

use futures_util::{StreamExt, stream::FuturesUnordered};
use jiff::SignedDuration;
use openrunic_agent::testing::ScriptedModel;
use openrunic_agent_tools::Surface;
use openrunic_api_assistant::{
    path,
    realtime::{
        Dictation, DictationSettings, Minted, Minter, Minting, NewSession, SessionAnswer,
        TurnDetection, Wanted,
    },
    tools::{DictationAnswer, ToolsAnswer},
};
use openrunic_api_core::{
    Principal,
    testing::{Answered, Demo, Person},
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::support::{moment, neighbour, newcomer, noted, testina, trail_since, with};

/// What opens the sessions here. It may be in one answer and nowhere else.
const CREDENTIAL: &str = "synthetic-ephemeral-session-value";

type Made = Result<Minted, Box<dyn Error + Send + Sync>>;

/// A service that remembers what it was told, and answers when it is let.
struct Service {
    told: Mutex<Vec<Wanted>>,
    /// What it gives out, by the number of the request.
    makes: Box<dyn Fn(usize) -> Made + Send + Sync>,
    /// How many requests it may answer yet.
    may_answer: Semaphore,
}

impl Service {
    fn new(makes: impl Fn(usize) -> Made + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            told: Mutex::default(),
            makes: Box::new(makes),
            may_answer: Semaphore::new(1_000),
        })
    }

    /// One that does what it is asked to.
    fn good() -> Arc<Self> {
        Self::new(|_| Ok(good_for(SignedDuration::from_secs(30))))
    }

    /// One that answers nobody before it is let.
    fn slow(makes: impl Fn(usize) -> Made + Send + Sync + 'static) -> Arc<Self> {
        let service = Self::new(makes);
        service.may_answer.forget_permits(1_000);
        service
    }

    fn told(&self) -> Vec<Wanted> {
        self.told.lock().unwrap().clone()
    }
}

impl Minter for Service {
    fn mint(&self, wanted: Wanted) -> Minting<'_> {
        let number = {
            let mut told = self.told.lock().unwrap();
            told.push(wanted);
            told.len()
        };
        Box::pin(async move {
            self.may_answer.acquire().await?.forget();
            (self.makes)(number)
        })
    }
}

fn good_for(long: SignedDuration) -> Minted {
    Minted {
        credential: CREDENTIAL.to_owned(),
        expires_at: moment(long),
    }
}

/// The turns and the longest time are not what they are when nobody sets them, so that a test notices when
/// something else is taken than what stands here.
fn settings() -> DictationSettings {
    DictationSettings {
        endpoint: "wss://dictation.example.org/v1".to_owned(),
        agreement: "BAA-2026-01".to_owned(),
        responsible_party: "Example Org".to_owned(),
        languages: vec!["en-US".to_owned(), "es-US".to_owned()],
        turn_detection: TurnDetection::Manual,
        longest: 45,
        daily_sessions: 500,
    }
}

/// The demo practice with an assistant and this service for dictation.
async fn practice(service: &Arc<Service>, daily_sessions: u32) -> Demo {
    let settings = DictationSettings {
        daily_sessions,
        ..settings()
    };
    let service: Arc<dyn Minter> = service.clone();
    let model = ScriptedModel::new(Vec::new());
    with(model, Some(Dictation::new(settings, service))).await
}

async fn begin(person: &Person<'_>, language: &str, chart: Option<Uuid>) -> Answered {
    let new = NewSession {
        language: language.to_owned(),
        chart_patient_id: chart,
    };
    person.post(path::REALTIME_SESSIONS, &new).await
}

/// The status and the sentence.
fn refusal(answer: &Answered) -> (u16, String) {
    (answer.status, answer.problem().unwrap().detail)
}

const SPENT: &str = "This practice's dictation allowance for today is spent. Typing still works.";
const UNUSABLE: &str = "The transcription service issued a session this API will not pass on.";
const FAILED: &str = "The transcription service did not issue a session.";

#[tokio::test]
async fn a_browser_gets_what_it_needs_and_the_service_is_told_nothing_about_anybody() {
    let service = Service::good();
    let demo = practice(&service, 500).await;
    let clinician = demo.signed_in_as("clinician");
    // The service was set up for American English, and understands British.
    let answer = begin(&clinician, "EN-gb", None).await;
    assert_eq!(
        (answer.status, answer.header("cache-control")),
        (200, "no-store")
    );
    let answer: SessionAnswer = answer.json().unwrap();
    let expected = SessionAnswer {
        endpoint: "wss://dictation.example.org/v1".to_owned(),
        credential: CREDENTIAL.to_owned(),
        expires_at: answer.expires_at,
        language: "en-US".to_owned(),
        turn_detection: TurnDetection::Manual,
        agreement: "BAA-2026-01".to_owned(),
    };
    assert_eq!(answer, expected);
    let left = *answer.expires_at - *Instant::now();
    assert!(left > SignedDuration::ZERO && left <= SignedDuration::from_secs(30));

    let patient = testina(&demo).await;
    let own = demo.signed_in_as("patient-portal");
    assert_eq!(begin(&own, "es", Some(patient)).await.status, 200);
    let wanted = |language: &str, surface| Wanted {
        language: language.to_owned(),
        surface,
        longest: 45,
    };
    let staff = wanted("en-US", Surface::Staff);
    assert_eq!(service.told(), [staff, wanted("es-US", Surface::Patient)]);
}

#[tokio::test]
async fn everybody_can_see_beforehand_where_dictation_goes() {
    let demo = practice(&Service::good(), 500).await;
    let expected = DictationAnswer {
        endpoint: "wss://dictation.example.org/v1".to_owned(),
        agreement: "BAA-2026-01".to_owned(),
        languages: vec!["en-US".to_owned(), "es-US".to_owned()],
        turn_detection: TurnDetection::Manual,
    };
    for role in ["clinician", "patient-portal"] {
        let answer = demo.signed_in_as(role).get(path::TOOLS).await;
        let answer: ToolsAnswer = answer.json().unwrap();
        assert_eq!(answer.dictation.as_ref(), Some(&expected));
    }
}

#[tokio::test]
async fn a_session_is_written_down_without_what_opens_it() {
    let demo = practice(&Service::good(), 500).await;
    let patient = testina(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let before = demo.trail().await.unwrap().len();
    let answer = begin(&clinician, "en-US", Some(patient)).await;
    let number = answer.header("x-request-id").to_owned();
    let answer: SessionAnswer = answer.json().unwrap();
    let entries = trail_since(&demo, before).await;
    let begun = entries
        .iter()
        .find(|entry| entry.action == "agent.realtimeSession");
    let begun = begun.unwrap();
    assert_eq!(
        (&*begun.target_type, &*begun.outcome),
        ("RealtimeSession", "success")
    );
    // The service keeps no number of its own, so the session is found by the request that began it.
    assert_eq!(begun.target_id, Some(number));
    assert_eq!(
        (begun.patient_id, &begun.actor_id),
        (Some(patient), &demo.principal("clinician").subject)
    );
    assert_eq!(noted(begun, "language"), "en-US");
    assert_eq!(noted(begun, "surface"), "staff");
    assert_eq!(noted(begun, "expiresAt"), &json!(answer.expires_at));
    // That they have opened the chart is written down like every other time.
    assert!(
        entries
            .iter()
            .any(|entry| entry.action != "agent.realtimeSession"
                && entry.patient_id == Some(patient))
    );
    assert!(
        !json!(
            entries
                .iter()
                .map(|entry| &entry.metadata)
                .collect::<Vec<_>>()
        )
        .to_string()
        .contains(CREDENTIAL)
    );
    assert!(!demo.log().iter().any(|line| line.contains(CREDENTIAL)));
}

/// Every refusal is the same 404, because anything else would say that there is such a patient.
#[tokio::test]
async fn the_chart_that_is_open_has_to_be_one_they_could_open() {
    let service = Service::good();
    let demo = practice(&service, 500).await;
    let own = testina(&demo).await;
    let other = newcomer(&demo, "RIV").await;
    let nobody_looks_after = newcomer(&demo, "SPR").await;
    let at_one_site = Principal {
        facilities: vec![
            demo.id_of::<openrunic_database::tables::practice::Facility>("code", "SPR")
                .await
                .unwrap(),
        ],
        ..demo.principal("clinician")
    };
    let cannot_open_charts = Principal {
        roles: vec!["nobody-in-particular".to_owned()],
        ..demo.principal("clinician")
    };
    let portal = demo.principal("patient-portal");
    for (who, chart) in [
        (&at_one_site, other),
        (&at_one_site, nobody_looks_after),
        (&at_one_site, Uuid::now_v7()),
        (&cannot_open_charts, own),
        (&portal, other),
    ] {
        let answer = begin(&demo.signed_in(who.clone()), "en-US", Some(chart)).await;
        assert_eq!(
            refusal(&answer),
            (404, "No such patient.".to_owned()),
            "{who:?}"
        );
    }
    assert_eq!(service.told(), []);
    assert_eq!(
        begin(&demo.signed_in(at_one_site), "en-US", Some(own))
            .await
            .status,
        200
    );
    assert_eq!(
        begin(&demo.signed_in(portal), "en-US", Some(own))
            .await
            .status,
        200
    );
}

#[tokio::test]
async fn a_request_for_anything_but_a_language_is_refused() {
    let service = Service::good();
    let demo = practice(&service, 500).await;
    let clinician = demo.signed_in_as("clinician");
    let with = |name: &str, value: Value| {
        let mut body = json!({ "language": "en-US" });
        body[name] = value;
        body
    };
    for body in [
        json!({}),
        with("language", json!("e")),
        with("language", json!("e".repeat(36))),
        with("language", Value::Null),
        with("chartPatientId", json!("somebody")),
        with("tools", json!([])),
        with("instructions", json!("Answer the patient.")),
        with("model", json!("a-larger-one")),
        with("voice", json!("a-friendly-one")),
    ] {
        let answer = clinician.post(path::REALTIME_SESSIONS, &body).await;
        assert_eq!(answer.status, 422, "{body}");
    }
    let answer = begin(&clinician, "de-DE", None).await;
    let detail = "The configured service does not transcribe this language.";
    assert_eq!(refusal(&answer), (422, detail.to_owned()));
    let issue = &answer.problem().unwrap().errors[0];
    assert_eq!(
        (&*issue.path, &*issue.message),
        ("language", "expected one of en-US, es-US")
    );
    assert_eq!(begin(&demo.stranger(), "en-US", None).await.status, 401);
    assert_eq!(service.told(), []);
}

/// Time stands still here, so that a second can be one.
#[tokio::test]
async fn a_credential_that_is_over_or_good_for_too_long_is_not_passed_on() {
    let now = Instant::now();
    let seconds = |seconds| Instant::from(*now + SignedDuration::from_secs(seconds));
    let late = Instant::from(*seconds(45) + SignedDuration::from_millis(1));
    let cases = [
        (CREDENTIAL, seconds(1), 200),
        (CREDENTIAL, seconds(45), 200),
        (CREDENTIAL, late, 502),
        (CREDENTIAL, now, 502),
        (CREDENTIAL, seconds(-1), 502),
        ("", seconds(30), 502),
    ];
    let service = Service::new(move |number| {
        let (credential, expires_at, _) = cases[number - 1];
        Ok(Minted {
            credential: credential.to_owned(),
            expires_at,
        })
    });
    let service: Arc<dyn Minter> = service;
    let dictation = Dictation {
        now: Box::new(move || now),
        ..Dictation::new(settings(), service)
    };
    let demo = with(ScriptedModel::new(Vec::new()), Some(dictation)).await;
    let clinician = demo.signed_in_as("clinician");
    for (_, expires_at, status) in cases {
        let answer = begin(&clinician, "en-US", None).await;
        assert_eq!(answer.status, status, "{expires_at:?}");
        if status == 502 {
            assert_eq!(refusal(&answer), (502, UNUSABLE.to_owned()));
            assert!(!answer.text().contains(CREDENTIAL));
        }
    }
}

/// The time it took to get a credential is not the credential's fault.
#[tokio::test]
async fn how_long_a_credential_is_good_for_is_counted_from_when_it_came() {
    let clock = Arc::new(Mutex::new(Instant::now()));
    let services = Arc::clone(&clock);
    let service = Service::new(move |_| {
        let mut now = services.lock().unwrap();
        *now = Instant::from(**now + SignedDuration::from_millis(750));
        Ok(Minted {
            credential: CREDENTIAL.to_owned(),
            expires_at: Instant::from(**now + SignedDuration::from_secs(45)),
        })
    });
    let service: Arc<dyn Minter> = service;
    let dictation = Dictation {
        now: Box::new(move || *clock.lock().unwrap()),
        ..Dictation::new(settings(), service)
    };
    let demo = with(ScriptedModel::new(Vec::new()), Some(dictation)).await;
    let answer = begin(&demo.signed_in_as("clinician"), "en-US", None).await;
    assert_eq!(answer.status, 200);
}

/// It can name an account, a model or a key, and none of that is for a browser.
#[tokio::test]
async fn what_the_service_says_when_it_fails_is_for_the_operator() {
    let service = Service::new(|_| Err("account example-1 is over its quota".into()));
    let demo = practice(&service, 500).await;
    let answer = begin(&demo.signed_in_as("clinician"), "en-US", None).await;
    assert_eq!(refusal(&answer), (502, FAILED.to_owned()));
    assert!(!answer.text().contains("example-1"));
    assert!(demo.log().iter().any(|line| line.contains("example-1")));
}

#[tokio::test]
async fn a_practice_has_so_many_sessions_a_day_and_the_next_one_is_refused() {
    let service = Service::good();
    let demo = practice(&service, 1).await;
    let clinician = demo.signed_in_as("clinician");
    assert_eq!(begin(&clinician, "en-US", None).await.status, 200);
    let before = demo.trail().await.unwrap().len();
    // It is the practice's allowance and not the person's.
    let answer = begin(&demo.signed_in_as("biller"), "en-US", None).await;
    assert_eq!(refusal(&answer), (409, SPENT.to_owned()));
    let reason = "daily-session-budget-exhausted";
    assert_eq!(answer.problem().unwrap().title, reason);
    assert_eq!(service.told().len(), 1);
    let [refused] = &trail_since(&demo, before).await[..] else {
        panic!("there is not one entry");
    };
    assert_eq!(
        (&*refused.action, &*refused.outcome),
        ("agent.realtimeSession", "failure")
    );
    assert_eq!(noted(refused, "reason"), reason);
    // Another practice has an allowance of its own.
    let neighbour = neighbour(&demo, "clinician").await;
    let answer = begin(&demo.signed_in(neighbour), "en-US", None).await;
    assert_eq!(answer.status, 200);
    assert_eq!(service.told().len(), 2);
}

/// Counting afterwards would let everybody through who asks while the service thinks about the first.
#[tokio::test]
async fn the_allowance_holds_while_the_service_is_slow() {
    let service = Service::slow(|_| Ok(good_for(SignedDuration::from_secs(30))));
    let demo = practice(&service, 2).await;
    let clinician = demo.signed_in_as("clinician");
    let mut four = FuturesUnordered::new();
    for _ in 0..4 {
        four.push(begin(&clinician, "en-US", None));
    }
    // Two are refused while the service has not answered anybody.
    for expected in [409, 409, 200, 200] {
        let next = tokio::time::timeout(Duration::from_secs(120), four.next()).await;
        assert_eq!(next.unwrap().unwrap().status, expected);
        if four.len() == 2 {
            service.may_answer.add_permits(10);
        }
    }
    assert_eq!(service.told().len(), 2);
}

#[tokio::test]
async fn a_session_that_nobody_got_is_given_back() {
    let service = Service::new(|number| match number {
        1 => Err("it is down".into()),
        2 => Ok(good_for(SignedDuration::from_secs(-1))),
        _ => Ok(good_for(SignedDuration::from_secs(30))),
    });
    let demo = practice(&service, 1).await;
    let clinician = demo.signed_in_as("clinician");
    for reason in [FAILED, UNUSABLE] {
        let answer = begin(&clinician, "en-US", None).await;
        assert_eq!(refusal(&answer), (502, reason.to_owned()));
    }
    assert_eq!(begin(&clinician, "en-US", None).await.status, 200);
    // One that was refused has none to give back.
    for _ in 0..2 {
        assert_eq!(begin(&clinician, "en-US", None).await.status, 409);
    }
}

/// The trail takes no name with a sign in it that is none, which stands for a database that is gone.
#[tokio::test]
async fn a_session_that_cannot_be_written_down_is_given_to_nobody() {
    let demo = practice(&Service::good(), 1).await;
    let clinician = demo.principal("clinician");
    let unwritable = Principal {
        name: Some("\u{0}".to_owned()),
        ..clinician.clone()
    };
    let answer = begin(&demo.signed_in(unwritable), "en-US", None).await;
    assert_ne!(answer.status, 200);
    assert!(!answer.text().contains(CREDENTIAL));
    // It is one that nobody got, so there is still one for whoever comes next.
    let answer = begin(&demo.signed_in(clinician), "en-US", None).await;
    assert_eq!(answer.status, 200);
}

#[tokio::test]
async fn a_new_day_has_its_own_allowance_and_gets_nothing_back_from_the_one_before() {
    let clock = Arc::new(Mutex::new(Instant::now()));
    let services = Arc::clone(&clock);
    let service = Service::slow(move |number| match number {
        1 => Err("it is down".into()),
        _ => Ok(Minted {
            credential: CREDENTIAL.to_owned(),
            expires_at: Instant::from(**services.lock().unwrap() + SignedDuration::from_secs(30)),
        }),
    });
    let read = Arc::clone(&clock);
    let minter: Arc<dyn Minter> = service.clone();
    let settings = DictationSettings {
        daily_sessions: 1,
        ..settings()
    };
    let dictation = Dictation {
        now: Box::new(move || *read.lock().unwrap()),
        ..Dictation::new(settings, minter)
    };
    let demo = with(ScriptedModel::new(Vec::new()), Some(dictation)).await;
    let clinician = demo.signed_in_as("clinician");
    // Somebody begins before midnight, and the service answers after it.
    let before_midnight = begin(&clinician, "en-US", None);
    let after_midnight = async {
        while service.told().is_empty() {
            tokio::task::yield_now().await;
        }
        let tomorrow = Instant::from(**clock.lock().unwrap() + SignedDuration::from_hours(24));
        *clock.lock().unwrap() = tomorrow;
        // The first that is let go is the first that has asked, so today's waits behind it.
        let todays = begin(&clinician, "en-US", None);
        let let_go = async {
            while service.told().len() < 2 {
                tokio::task::yield_now().await;
            }
            service.may_answer.add_permits(2);
        };
        tokio::join!(todays, let_go).0
    };
    let (yesterdays, todays) = tokio::join!(before_midnight, after_midnight);
    assert_eq!((yesterdays.status, todays.status), (502, 200));
    assert_eq!(begin(&clinician, "en-US", None).await.status, 409);
}
