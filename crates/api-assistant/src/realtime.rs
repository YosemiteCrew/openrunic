//! A session for dictation: a service of an operator's choice writes down what somebody says.
//!
//! The browser talks to that service by itself, and needs a credential for it. It is asked for here, so
//! that the key of the operator never gets into a browser. What a session may carry once it is open is up
//! to whoever opens it. Whether there is one at all is decided here, before a credential exists.
//!
//! Which service it is, and how it is asked, is in none of this. That is a [`Minter`], which whoever runs
//! this brings along.

use std::{
    collections::HashMap,
    error::Error,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, PoisonError},
};

use jiff::{SignedDuration, civil::Date};
use openrunic_agent_tools::Surface;
use openrunic_api_core::{
    About, Answer, Body, Caller, Described, Event, Json, Method, Outside, Permission, Problem,
    Response, Route, Shared,
    axum::http::{HeaderValue, header::CACHE_CONTROL},
    openapi::Operation,
    settings::{Misconfigured, Variables},
    signed_in,
};
use openrunic_database::tables::registration::Patient;
use openrunic_schema::{Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use url::Url;
use uuid::Uuid;

use crate::{TAG, path, session::asker, tools::DictationAnswer};

/// Somebody is about to dictate.
///
/// There is no word in here for a tool, an instruction, a model or a voice, and one that is there all the
/// same is refused and not left out quietly.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewSession {
    /// The language they will speak, such as `en-GB`. Only its first part has to be one of the service's.
    #[schemars(length(min = 2, max = 35))]
    pub language: String,
    /// The chart that is open on the screen. It is checked and written down, and the service is not told.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart_patient_id: Option<Uuid>,
}

impl Rules for NewSession {}

/// What a browser needs to open a session.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionAnswer {
    /// The address of the service.
    pub endpoint: String,
    /// What opens the session. It is handed out once and kept nowhere.
    pub credential: String,
    /// Until when it does.
    pub expires_at: Instant,
    /// The language, as the service is set up for it.
    pub language: String,
    /// Who says when somebody has finished speaking.
    pub turn_detection: TurnDetection,
    /// The agreement that was signed with whoever runs the service.
    pub agreement: String,
}

/// Who says when somebody has finished speaking.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TurnDetection {
    /// The service, when they pause.
    Server,
    /// They do, with a button.
    Manual,
}

const ENDPOINT: &str = "OPENRUNIC_REALTIME_ENDPOINT";
const AGREEMENT: &str = "OPENRUNIC_REALTIME_PHI_EGRESS_AGREEMENT";
const RESPONSIBLE: &str = "OPENRUNIC_REALTIME_PHI_EGRESS_RESPONSIBLE_PARTY";
const LANGUAGES: &str = "OPENRUNIC_REALTIME_LANGUAGES";
const TURN_DETECTION: &str = "OPENRUNIC_REALTIME_TURN_DETECTION";
const LONGEST: &str = "OPENRUNIC_REALTIME_MAX_TTL_SECONDS";
const DAILY: &str = "OPENRUNIC_REALTIME_DAILY_SESSIONS";

/// What an operator has said about the service for dictation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DictationSettings {
    /// Where it is.
    pub endpoint: String,
    /// The agreement that was signed with whoever runs it.
    pub agreement: String,
    /// Who answers for that.
    pub responsible_party: String,
    /// The languages it understands, such as `en-US`.
    pub languages: Vec<String>,
    /// Who says when somebody has finished speaking.
    pub turn_detection: TurnDetection,
    /// For how many seconds a credential may be good.
    pub longest: u32,
    /// How many sessions a practice may begin in a day. Each is paid for by the minute.
    pub daily_sessions: u32,
}

impl DictationSettings {
    /// Reads them, and finds none when no endpoint is written there. That is how openrunic comes.
    ///
    /// # Errors
    ///
    /// When anything is wrong or missing. One variable alone must not be able to send a patient's voice
    /// away, so the agreement and whoever answers for it have to be named as well.
    pub fn read(source: impl Fn(&str) -> Option<String>) -> Result<Option<Self>, Misconfigured> {
        let mut variables = Variables::new(source);
        let Some(endpoint) = variables.text(ENDPOINT) else {
            return Ok(None);
        };
        let is_private = |url: Url| matches!(url.scheme(), "https" | "wss");
        if !Url::parse(&endpoint).is_ok_and(is_private) {
            let what = "must be a URL that starts with https:// or wss://, because what somebody says \
                does not travel in the clear";
            variables.wrong(ENDPOINT, what);
        }
        let mut named = |name, what| {
            variables.text(name).unwrap_or_else(|| {
                variables.wrong(name, what);
                String::new()
            })
        };
        let agreement = named(
            AGREEMENT,
            "must name the agreement that covers sending what somebody says to that service",
        );
        let responsible_party = named(RESPONSIBLE, "must name who answers for that agreement");
        let languages = variables.list(LANGUAGES);
        if languages.is_empty() {
            let what = "must name the languages that the service understands, such as en-US,es-US";
            variables.wrong(LANGUAGES, what);
        }
        let turn_detection = match variables.text(TURN_DETECTION).as_deref() {
            None | Some("server") => TurnDetection::Server,
            Some("manual") => TurnDetection::Manual,
            Some(_) => {
                variables.wrong(TURN_DETECTION, "must be server or manual");
                TurnDetection::Server
            }
        };
        // Ten minutes. What is good for longer than that is not for one session.
        let longest = variables.number(LONGEST, 1..=600, 60);
        let daily_sessions = variables.number(DAILY, 1..=u32::MAX, 500);
        variables.finish()?;
        Ok(Some(Self {
            endpoint,
            agreement,
            responsible_party,
            languages,
            turn_detection,
            longest,
            daily_sessions,
        }))
    }

    /// What anybody who is about to dictate can see beforehand.
    pub(crate) fn told(&self) -> DictationAnswer {
        DictationAnswer {
            endpoint: self.endpoint.clone(),
            agreement: self.agreement.clone(),
            languages: self.languages.clone(),
            turn_detection: self.turn_detection,
        }
    }

    /// The service's own word for a language. Whoever speaks British English is understood by a service
    /// that was set up for American.
    fn language(&self, wanted: &str) -> Option<&String> {
        let first = |tag: &str| tag.split('-').next().unwrap_or_default().to_lowercase();
        self.languages
            .iter()
            .find(|known| first(known) == first(wanted))
    }
}

/// Dictation, set up.
pub struct Dictation {
    /// What the operator has said about it.
    pub settings: DictationSettings,
    /// What asks the service.
    pub minter: Arc<dyn Minter>,
    /// What time it is.
    pub now: Box<dyn Fn() -> Instant + Send + Sync>,
}

impl Dictation {
    /// By the clock of this machine.
    #[must_use]
    pub fn new(settings: DictationSettings, minter: Arc<dyn Minter>) -> Self {
        Self {
            settings,
            minter,
            now: Box::new(Instant::now),
        }
    }
}

/// Something that asks the service for a session. It holds the operator's key.
pub trait Minter: Send + Sync {
    /// Asks for one.
    fn mint(&self, wanted: Wanted) -> Minting<'_>;
}

/// A session on its way. What went wrong is for the log of the operator, and nobody else is told.
pub type Minting<'a> =
    Pin<Box<dyn Future<Output = Result<Minted, Box<dyn Error + Send + Sync>>> + Send + 'a>>;

/// The session that is wanted.
///
/// That is all a service is ever told. Who is asking and whose chart is open is not in here, and neither is
/// a tool, because there is no field for it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Wanted {
    /// The language, as the service is set up for it.
    pub language: String,
    /// Which product they are using.
    pub surface: Surface,
    /// For how many seconds the credential may be good. A service may make it shorter.
    pub longest: u32,
}

/// A session that a service has opened.
#[derive(Clone)]
pub struct Minted {
    /// What the browser opens it with.
    pub credential: String,
    /// Until when it does.
    pub expires_at: Instant,
}

/// How many sessions every practice has begun, and on which day. It is counted here and not in the
/// database, like what the assistant costs: whoever runs several servers has as many allowances.
struct Ledger {
    settings: DictationSettings,
    now: Box<dyn Fn() -> Instant + Send + Sync>,
    begun: Mutex<HashMap<Uuid, (Date, u32)>>,
}

impl Ledger {
    /// Takes one session of this day's allowance, if there is one left.
    fn take(&self, practice: Uuid, day: Date) -> Option<Taken<'_>> {
        self.count(practice, |begun| {
            if begun.0 != day {
                *begun = (day, 0);
            }
            let is_left = begun.1 < self.settings.daily_sessions;
            begun.1 += u32::from(is_left);
            is_left
        })
        // Made only when there is one, because it gives one back when it is dropped.
        .then(|| Taken {
            ledger: self,
            practice,
            day,
            is_spent: false,
        })
    }

    fn count<T>(&self, practice: Uuid, change: impl FnOnce(&mut (Date, u32)) -> T) -> T {
        // Nothing can fail while this is locked, so what is in it is good.
        let mut begun = self.begun.lock().unwrap_or_else(PoisonError::into_inner);
        change(begun.entry(practice).or_default())
    }
}

/// One session of a day's allowance. It goes back when no credential goes out, whatever the reason: also
/// when the service takes so long that the request ends without it.
///
/// It is taken before the service is asked. If it were counted afterwards, everybody who asks while a slow
/// service thinks about it would see the same number, and there would be no limit when it matters.
struct Taken<'a> {
    ledger: &'a Ledger,
    practice: Uuid,
    day: Date,
    /// Whether the credential has gone out.
    is_spent: bool,
}

impl Taken<'_> {
    fn spend(mut self) {
        self.is_spent = true;
    }
}

impl Drop for Taken<'_> {
    fn drop(&mut self) {
        if self.is_spent {
            return;
        }
        self.ledger.count(self.practice, |begun| {
            // One that was taken yesterday is not a part of today's.
            if begun.0 == self.day {
                begun.1 = begun.1.saturating_sub(1);
            }
        });
    }
}

/// An answer with a credential in it, which nothing on the way may keep.
struct NotKept(Json<SessionAnswer>);

impl Described for NotKept {
    fn describe(operation: &mut Operation) {
        Json::<SessionAnswer>::describe(operation);
    }
}

impl Answer for NotKept {
    fn into_response(self) -> Result<Response, Problem> {
        let mut answer = self.0.into_response()?;
        let headers = answer.headers_mut();
        headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        Ok(answer)
    }
}

pub(crate) fn route(dictation: Dictation) -> Route {
    Route::new(
        Method::POST,
        path::REALTIME_SESSIONS,
        signed_in(begin),
        About {
            operation: "mintRealtimeSession",
            tag: TAG,
            summary: "Mint a short-lived credential for hosted realtime transcription.",
            description: "Transcription only. The request may name a language and the open chart and \
                nothing else; a request for tools, instructions or a model is refused. The credential \
                is short-lived and is not stored.",
            answers: &[(200, "A session credential.")],
        },
    )
    .says(404, "The named chart is not one this caller may open.")
    .says(409, "This practice's daily dictation allowance is spent.")
    .says(422, "The body failed validation.")
    .says(
        502,
        "The transcription service did not issue a usable credential.",
    )
    .with(dictation.minter)
    .with(Arc::new(Ledger {
        settings: dictation.settings,
        now: dictation.now,
        begun: Mutex::default(),
    }))
}

async fn begin(
    caller: &mut Caller,
    Shared(ledger): Shared<Ledger>,
    minter: Outside<dyn Minter>,
    Body(new): Body<NewSession>,
) -> Result<NotKept, Problem> {
    let asker = asker(caller, new.chart_patient_id)?;
    let settings = &ledger.settings;
    let language = settings.language(&new.language).ok_or_else(|| {
        let detail = "The configured service does not transcribe this language.";
        let known = settings.languages.join(", ");
        Problem::validation(detail, Vec::new()).at("language", format!("expected one of {known}"))
    })?;
    if let Some(chart) = new.chart_patient_id {
        check(caller, chart).await?;
    }
    let request = caller.request_id().to_owned();
    let entry = |metadata| Event {
        action: "agent.realtimeSession",
        target: "RealtimeSession",
        id: request.clone(),
        chart: asker.chart,
        facility: None,
        metadata,
    };
    let today = *(ledger.now)().day();
    let Some(taken) = ledger.take(asker.practice, today) else {
        let reason = "daily-session-budget-exhausted";
        let refused = entry(json!({ "reason": reason }));
        let problem = Problem::conflict(
            "This practice's dictation allowance for today is spent. Typing still works.",
        );
        return Err(caller.refuse(refused, problem.titled(reason)));
    };

    let wanted = Wanted {
        language: language.clone(),
        surface: asker.surface,
        longest: settings.longest,
    };
    let minter = minter
        .after(caller, "This installation has no service for dictation.")
        .await?;
    let minted = minter.mint(wanted).await.map_err(|error| {
        Problem::upstream("The transcription service did not issue a session.", error)
    })?;
    // Counted from now and not from when it was asked for: a service that grants exactly what it was told
    // does so by its own clock, and the time that took would make it look too long.
    let good_for = *minted.expires_at - *(ledger.now)();
    let longest = SignedDuration::from_secs(settings.longest.into());
    if minted.credential.is_empty() || good_for <= SignedDuration::ZERO || good_for > longest {
        return Err(Problem::upstream(
            "The transcription service issued a session this API will not pass on.",
            "it has no credential, or one that is over already or good for too long",
        ));
    }

    let expires_at = minted.expires_at;
    let begun = json!({ "language": language, "surface": asker.surface, "expiresAt": expires_at });
    // At once, because a session that cannot be written down is one that nobody gets.
    caller.trail().note(entry(begun)).await?;
    taken.spend();
    Ok(NotKept(Json(SessionAnswer {
        endpoint: settings.endpoint.clone(),
        credential: minted.credential,
        expires_at,
        language: language.clone(),
        turn_detection: settings.turn_detection,
        agreement: settings.agreement.clone(),
    })))
}

/// The chart that is open has to be one they could open anyway. Every refusal is the same 404, because
/// anything else would say that there is such a patient.
async fn check(caller: &mut Caller, chart: Uuid) -> Result<(), Problem> {
    let is_theirs = caller.principal().own_chart == Some(chart);
    let may_look = is_theirs || caller.may(Permission::PatientRead);
    if may_look && (is_theirs || caller.find::<Patient>(chart).await?.is_some()) {
        Ok(())
    } else {
        Err(Problem::not_found("No such patient."))
    }
}
