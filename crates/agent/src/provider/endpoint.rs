//! The one address anything is sent to, and what happens when it does not answer.

use std::{collections::VecDeque, time::Duration};

use futures_util::{Stream, stream};
use reqwest::{
    Client, Response, Url,
    header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue},
    redirect::Policy,
};
use serde_json::Value;
use tokio::time::{Instant, sleep};

use super::arriving::Arriving;
use crate::{
    Answer, Misconfigured, ModelError, ModelSettings, Piece, Usage,
    hash::written,
    settings::{ADDRESS, KEY},
};

/// How long it may take until there is a connection.
const TO_CONNECT: Duration = Duration::from_secs(10);

/// How long an endpoint may be silent, before its answer and in the middle of it. A model on the
/// practice's own machine can take minutes to read a long chart before it says the first word.
const SILENCE: Duration = Duration::from_secs(300);

/// How long to wait before the second and before the third try. There is no fourth.
const WAITS: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(4)];

/// For how long the same thing is asked again, with the time an endpoint wants to be left alone. Beyond it nobody
/// would still be there.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// How much of a refusal is read, in bytes. The words that are looked for are at its beginning.
const MOST_OF_A_REFUSAL: usize = 64 * 1024;

/// The words endpoints have for what went wrong, and the status that goes with each.
///
/// Only these are repeated. An endpoint that puts something else in their place could have taken it
/// from what it was sent, and that was a patient's.
const KINDS: [(&str, u16); 17] = [
    ("api_error", 500),
    ("authentication_error", 401),
    ("billing_error", 402),
    ("conflict_error", 409),
    ("context_length_exceeded", 400),
    ("insufficient_quota", 429),
    ("invalid_api_key", 401),
    ("invalid_request_error", 400),
    ("model_not_found", 404),
    ("not_found_error", 404),
    ("overloaded_error", 529),
    ("permission_error", 403),
    ("rate_limit_error", 429),
    ("rate_limit_exceeded", 429),
    ("request_too_large", 413),
    ("server_error", 500),
    ("timeout_error", 504),
];

/// Puts an answer together out of the events of one format.
pub(super) trait Decoder: Send {
    /// Takes in one event, adds what can be handed on, and says whether it was the last.
    fn take(&mut self, data: &str, ready: &mut VecDeque<Piece>) -> Result<bool, ModelError>;

    /// The answer, when it got to its end.
    fn finish(&mut self) -> Result<Answer, ModelError>;
}

/// The address somebody configured, with what every request to it carries.
pub(super) struct Endpoint {
    client: Client,
    url: Url,
    headers: HeaderMap,
}

impl Endpoint {
    pub fn new(
        model: &ModelSettings,
        path: &str,
        headers: impl IntoIterator<Item = (HeaderName, String)>,
    ) -> Result<Self, Misconfigured> {
        let mut all =
            HeaderMap::from_iter([(CONTENT_TYPE, HeaderValue::from_static("application/json"))]);
        for (name, value) in headers {
            let mut value = HeaderValue::try_from(value).map_err(|_| {
                Misconfigured::new(format!("{KEY} has a character in it that cannot be sent."))
            })?;
            value.set_sensitive(true);
            all.insert(name, value);
        }

        let url = Url::parse(&format!("{}{path}", model.address))
            .map_err(|_| Misconfigured::new(format!("{ADDRESS} is not a URL.")))?;
        // Everything goes to the address that was written down and nowhere else: not through a proxy
        // the environment names, and not on to wherever the endpoint points. A deployer agreed to
        // one place.
        let mut client = Client::builder()
            .connect_timeout(TO_CONNECT)
            .read_timeout(SILENCE)
            .redirect(Policy::none())
            .no_proxy()
            .referer(false)
            .user_agent("openrunic");
        if url.scheme() != "https" {
            // Reading the system's certificates fails where there are none, and a model on the
            // practice's own network may be used without.
            client = client.tls_certs_only([]);
        }

        let client = client.build();
        let client = client.map_err(|error| Misconfigured::new(unreachable(error).to_string()))?;
        Ok(Self {
            client,
            url,
            headers: all,
        })
    }

    /// Asks until something answers, at most three times and not again after a minute.
    ///
    /// It is only asked again when nothing of an answer has arrived. After that the person has begun
    /// to read, and a second answer would not go on where the first one stopped.
    pub async fn open<D: Decoder>(
        &self,
        body: &Value,
        begin: impl Fn() -> D,
    ) -> Result<Reading<D>, ModelError> {
        let began = Instant::now();
        let mut waits = WAITS.into_iter();
        loop {
            let (error, asked_for) = match self.attempt(body, begin()).await {
                Ok(reading) => return Ok(reading),
                Err(failed) => failed,
            };
            let wait = waits.next().map(|wait| asked_for.unwrap_or(wait));
            let in_time = |wait: &Duration| began.elapsed() + *wait < LONGEST_WAIT;
            let Some(wait) = wait.filter(|wait| may_pass(&error) && in_time(wait)) else {
                return Err(error);
            };
            sleep(wait).await;
        }
    }

    /// Asks once. A failure comes with how long the endpoint wants to be left alone.
    async fn attempt<D: Decoder>(
        &self,
        body: &Value,
        decoder: D,
    ) -> Result<Reading<D>, (ModelError, Option<Duration>)> {
        let sent = written(body);
        // An endpoint need not say what an answer came to, and an answer that breaks off has mostly not
        // said it yet. A budget is never used up by what counts as nothing. So a guess on the high side
        // comes first, and whatever the endpoint says takes its place: a token for every two bytes that
        // it is sent, and all that it may write.
        let at_most = Usage {
            input_tokens: u64::try_from(sent.len().div_ceil(2)).unwrap_or(u64::MAX),
            output_tokens: body["max_tokens"].as_u64().unwrap_or_default(),
        };
        let asked = self.client.post(self.url.clone());
        let asked = asked.headers(self.headers.clone()).body(sent);
        let alone = |error| (error, None);
        let response = asked
            .send()
            .await
            .map_err(|error| alone(unreachable(error)))?;
        if !response.status().is_success() {
            let wait = wait(response.headers());
            return Err((refused(response).await, wait));
        }
        let is_json = |kind: &HeaderValue| kind.as_bytes().starts_with(b"application/json");
        if response.headers().get(CONTENT_TYPE).is_some_and(is_json) {
            let whole = "it came as one document and not as a stream";
            return Err(alone(ModelError::Unreadable(whole)));
        }
        let mut reading = Reading {
            arriving: Arriving::new(response),
            decoder,
            ready: VecDeque::from([Piece::Usage(at_most)]),
            over: false,
        };
        // An endpoint that is overloaded may say so in the first event of a stream it had already
        // begun. That is as good as a refusal, and as good a reason to ask again.
        reading.advance().await.map_err(alone)?;
        Ok(reading)
    }
}

/// An answer that has begun to arrive.
pub(super) struct Reading<D> {
    arriving: Arriving,
    decoder: D,
    ready: VecDeque<Piece>,
    over: bool,
}

impl<D: Decoder> Reading<D> {
    /// The pieces of the answer, as they arrive.
    pub fn pieces(self) -> impl Stream<Item = Result<Piece, ModelError>> {
        stream::try_unfold(self, |mut reading| async move {
            while reading.ready.is_empty() && !reading.over {
                reading.advance().await?;
            }
            Ok(reading.ready.pop_front().map(|piece| (piece, reading)))
        })
    }

    /// Takes in one more event.
    async fn advance(&mut self) -> Result<(), ModelError> {
        let answer = match self.arriving.next().await {
            Ok(Some(data)) => {
                if !self.decoder.take(&data, &mut self.ready)? {
                    return Ok(());
                }
                self.decoder.finish()?
            }
            Ok(None) => self.decoder.finish()?,
            // An answer that had got to its end is whole, however the connection ended after it.
            Err(error) => self.decoder.finish().map_err(|_| error)?,
        };
        self.over = true;
        self.ready.push_back(Piece::Answer(answer));
        Ok(())
    }
}

/// Whether the same request may well be answered a little later.
fn may_pass(error: &ModelError) -> bool {
    match error {
        ModelError::Unreachable(_) => true,
        ModelError::Refused { status, .. } => matches!(status, 408 | 409 | 429 | 500..),
        ModelError::Unreadable(_) | ModelError::BrokeOff => false,
    }
}

/// How long an endpoint wants to be left alone.
fn wait(headers: &HeaderMap) -> Option<Duration> {
    let number = |name| headers.get(name)?.to_str().ok()?.trim().parse::<f64>().ok();
    let milliseconds = number("retry-after-ms").map(|milliseconds| milliseconds / 1000.0);
    let seconds = milliseconds.or_else(|| number("retry-after"))?;
    let wait = Duration::try_from_secs_f64(seconds).ok()?;
    (wait < LONGEST_WAIT).then_some(wait)
}

async fn refused(mut response: Response) -> ModelError {
    let status = response.status().as_u16();
    let mut body = Vec::new();
    while body.len() < MOST_OF_A_REFUSAL
        && let Ok(Some(bytes)) = response.chunk().await
    {
        body.extend_from_slice(&bytes);
    }
    // The status says enough where there is no JSON, or only half of it.
    refusal(
        Some(status),
        &serde_json::from_slice(&body).unwrap_or_default(),
    )
}

/// What an endpoint says went wrong, without a word that is its own.
pub(super) fn refusal(status: Option<u16>, said: &Value) -> ModelError {
    let error = said.get("error").unwrap_or(said);
    let words = [&error["code"], &error["type"]];
    let mut words = words.into_iter().filter_map(Value::as_str);
    let known = words.find_map(|word| KINDS.iter().find(|(kind, _)| *kind == word));
    let code = error["code"].as_u64().and_then(|code| code.try_into().ok());
    let code = code.filter(|code| (400..600).contains(code));
    let status = status.or(code).or(known.map(|&(_, status)| status));
    ModelError::Refused {
        status: status.unwrap_or(500),
        kind: known.map(|&(kind, _)| kind),
    }
}

/// What the network says went wrong. The innermost cause does. What is around it names the address.
pub(super) fn unreachable(error: reqwest::Error) -> ModelError {
    let error = error.without_url();
    let mut cause: &dyn std::error::Error = &error;
    while let Some(deeper) = cause.source() {
        cause = deeper;
    }
    ModelError::Unreachable(cause.to_string())
}
