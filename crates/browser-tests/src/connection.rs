//! Talking to a browser through its debugging pipe.
//!
//! A message is a JSON object with a zero byte after it. A command carries a number, and its answer
//! repeats the number; in between the browser tells what happens on its pages.

use crate::Failure;
use crate::kept::Kept;
use crate::told::{at, word};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, PipeReader, Read};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

/// How long the browser may take to answer.
pub(crate) const ANSWERS_WITHIN: Duration = Duration::from_secs(30);

/// How long it may take until it answers for the first time. A computer that has not run one before reads all of it from
/// its disk, and several can start at once.
pub(crate) const STARTS_WITHIN: Duration = Duration::from_secs(120);

pub(crate) struct Connection {
    browser: Kept,
    messages: Receiver<Value>,
    sent: u64,
}

impl Connection {
    pub(crate) fn new((browser, output): (Kept, PipeReader)) -> Self {
        let (heard, messages) = mpsc::channel();
        thread::spawn(move || listen(output, &heard));
        Self {
            browser,
            messages,
            sent: 0,
        }
    }

    /// Sends a command, to a page or to the browser itself, and gives the number its answer carries.
    pub(crate) fn send(
        &mut self,
        session: Option<&str>,
        method: &str,
        parameters: Value,
    ) -> Result<u64, Failure> {
        self.sent += 1;
        let number = self.sent;
        let message = match session {
            None => json!({ "id": number, "method": method, "params": parameters }),
            Some(session) => json!({
                "id": number, "method": method, "params": parameters, "sessionId": session,
            }),
        };
        let mut bytes = message.to_string().into_bytes();
        bytes.push(0);
        match self.browser.tell(&bytes) {
            Ok(()) => Ok(number),
            Err(_) => Err(self.gone()),
        }
    }

    /// The next message, or nothing if none came until then.
    pub(crate) fn next(&mut self, until: Instant) -> Result<Option<Value>, Failure> {
        let patience = until.saturating_duration_since(Instant::now());
        match self.messages.recv_timeout(patience) {
            Ok(message) => Ok(Some(message)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(self.gone()),
        }
    }

    fn gone(&mut self) -> Failure {
        let words = self.browser.last_words();
        Failure::CouldNotRun(format!("the browser went away, and {words}"))
    }
}

/// Reads messages until the browser or whoever listens has gone.
fn listen(output: impl Read, heard: &Sender<Value>) {
    let mut output = BufReader::new(output);
    let mut message = Vec::new();
    while matches!(output.read_until(0, &mut message), Ok(1..)) {
        message.pop();
        let told = serde_json::from_slice(&message).is_ok_and(|told| heard.send(told).is_ok());
        if !told {
            break;
        }
        message.clear();
    }
}

/// What came back for a command, or in the browser's own words why it did not follow it.
pub(crate) fn answer(method: &str, message: &Value) -> Result<Value, String> {
    match message.get("error") {
        None => Ok(at(message, "/result").clone()),
        Some(error) => Err(format!(
            "the browser refused {method}: {}",
            word(error, "/message")
        )),
    }
}

pub(crate) fn silent(method: &str, patience: Duration) -> Failure {
    Failure::CouldNotRun(format!(
        "the browser did not answer {method} within {patience:?}"
    ))
}
