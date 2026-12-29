//! What is heard from a page while a test looks at it: its requests, its errors, and which document it
//! shows.

use crate::Failure;
use crate::answers::{Answer, Request};
use crate::told::{at, list, word};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use regex::Regex;
use serde_json::{Value, json};
use std::collections::HashSet;

/// What to tell the browser in return: the command, and what goes with it.
pub(crate) type Reply = (&'static str, Value);

/// A request of the page on its way.
pub(crate) struct Exchange {
    pub(crate) id: String,
    pub(crate) address: String,
    pub(crate) status: u16,
    is_complete: bool,
}

#[derive(Default)]
pub(crate) struct Hearing {
    /// The main frame. A browser calls it by the same name as the tab it is in.
    pub(crate) frame: String,
    /// Which document is there, and which one was last loaded completely.
    pub(crate) document: String,
    pub(crate) loaded: String,
    pub(crate) has_crashed: bool,
    pub(crate) asked: Vec<Request>,
    /// Whether somebody stays when the browser asks whether to leave the page.
    pub(crate) stays: bool,
    problems: Vec<String>,
    tolerated: Vec<Regex>,
    prepared: Vec<(Regex, Answer)>,
    /// The requests the test answered itself, by the browser's own name for them.
    answered_here: HashSet<String>,
    exchanges: Vec<Exchange>,
}

impl Hearing {
    /// Hears what happens in this frame.
    pub(crate) fn of(frame: &str) -> Self {
        Self {
            frame: frame.to_owned(),
            ..Self::default()
        }
    }

    /// Takes in what the browser tells of its own accord.
    pub(crate) fn take_in(&mut self, message: &Value) -> Option<Reply> {
        let told = at(message, "/params");
        let is_of_the_page = |place: &str| word(told, place) == self.frame;
        match word(message, "/method") {
            "Fetch.requestPaused" => return Some(self.settle(told)),
            "Network.requestWillBeSent" => self.exchanges.push(Exchange {
                id: word(told, "/requestId").to_owned(),
                address: word(told, "/request/url").to_owned(),
                status: 0,
                is_complete: false,
            }),
            "Network.responseReceived" => self.answered(told),
            "Network.loadingFinished" => {
                if let Some(exchange) = self.exchange(told) {
                    exchange.is_complete = true;
                }
            }
            "Network.loadingFailed" => self.failed(told),
            "Runtime.exceptionThrown" => {
                let details = at(told, "/exceptionDetails");
                self.object(format!("a script failed: {}", exception(details)));
            }
            "Runtime.consoleAPICalled" if matches!(word(told, "/type"), "error" | "assert") => {
                let said: Vec<String> = list(told, "/args").iter().map(remark).collect();
                self.object(format!("an error in the console: {}", said.join(" ")));
            }
            // What the network has to say arrives as a request that failed, with its address.
            "Log.entryAdded"
                if word(told, "/entry/level") == "error"
                    && word(told, "/entry/source") != "network" =>
            {
                let said = word(told, "/entry/text");
                self.object(format!("the browser reports an error: {said}"));
            }
            "Page.javascriptDialogOpening" => {
                let is_leaving = word(told, "/type") == "beforeunload";
                if !is_leaving {
                    let said = word(told, "/message");
                    self.object(format!("the browser asked in the page's place: {said}"));
                }
                // The page stands still until somebody answers.
                let agrees = json!({ "accept": !(is_leaving && self.stays) });
                return Some(("Page.handleJavaScriptDialog", agrees));
            }
            "Page.frameNavigated" if is_of_the_page("/frame/id") => {
                word(told, "/frame/loaderId").clone_into(&mut self.document);
            }
            "Page.lifecycleEvent"
                if word(told, "/name") == "load" && is_of_the_page("/frameId") =>
            {
                word(told, "/loaderId").clone_into(&mut self.loaded);
            }
            "Inspector.targetCrashed" => self.has_crashed = true,
            _ => {}
        }
        None
    }

    /// Answers a request the test has prepared something for, and lets every other one pass.
    fn settle(&mut self, told: &Value) -> Reply {
        let paused = at(told, "/requestId");
        let address = word(told, "/request/url");
        let mut prepared = self.prepared.iter();
        let Some((_, answer)) = prepared.rfind(|(fits, _)| fits.is_match(address)) else {
            return ("Fetch.continueRequest", json!({ "requestId": paused }));
        };
        self.answered_here
            .insert(word(told, "/networkId").to_owned());
        let headers = at(told, "/request/headers")
            .as_object()
            .into_iter()
            .flatten();
        self.asked.push(Request {
            method: word(told, "/request/method").to_owned(),
            address: address.to_owned(),
            headers: headers
                .map(|(name, value)| (name.to_lowercase(), word(value, "").to_owned()))
                .collect(),
            body: word(told, "/request/postData").to_owned(),
        });
        match answer {
            Answer::Gives { status, kind, body } => {
                let given = json!({
                    "requestId": paused,
                    "responseCode": status,
                    "responseHeaders": [
                        { "name": "content-type", "value": kind },
                        { "name": "access-control-allow-origin", "value": "*" },
                    ],
                    "body": BASE64_STANDARD.encode(body),
                });
                ("Fetch.fulfillRequest", given)
            }
            Answer::BreaksOff => {
                let broken = json!({ "requestId": paused, "errorReason": "Failed" });
                ("Fetch.failRequest", broken)
            }
        }
    }

    fn exchange(&mut self, told: &Value) -> Option<&mut Exchange> {
        let id = word(told, "/requestId");
        self.exchanges.iter_mut().rfind(|one| one.id == id)
    }

    fn answered(&mut self, told: &Value) {
        let status = at(told, "/response/status").as_u64();
        let status = status.and_then(|status| u16::try_from(status).ok());
        let status = status.unwrap_or_default();
        if let Some(exchange) = self.exchange(told) {
            exchange.status = status;
        }
        if status >= 400 && !self.is_answered_here(told) {
            let address = word(told, "/response/url");
            self.object(format!("{address} answered {status}"));
        }
    }

    fn failed(&mut self, told: &Value) {
        let address = self.exchange(told).map(|exchange| exchange.address.clone());
        // A page that is left behind takes its requests back. That is no failure.
        if *at(told, "/canceled") != true && !self.is_answered_here(told) {
            let address = address.unwrap_or_default();
            let why = word(told, "/errorText");
            self.object(format!("{address} was not answered: {why}"));
        }
    }

    fn is_answered_here(&self, told: &Value) -> bool {
        self.answered_here.contains(word(told, "/requestId"))
    }

    /// Something that is wrong and does not keep the test from going on. It fails at the end.
    pub(crate) fn object(&mut self, problem: String) {
        self.problems.push(problem);
    }

    /// Whether the browser has to ask before it sends a request, which it does not do by itself.
    pub(crate) fn prepare(&mut self, address: Regex, answer: Answer) -> bool {
        self.prepared.push((address, answer));
        self.prepared.len() == 1
    }

    pub(crate) fn tolerate(&mut self, problem: Regex) {
        self.tolerated.push(problem);
    }

    /// The first complete answer from such an address, which is given only once.
    pub(crate) fn received(&mut self, address: &Regex) -> Option<Exchange> {
        let mut exchanges = self.exchanges.iter();
        let found = exchanges.position(|one| one.is_complete && address.is_match(&one.address))?;
        Some(self.exchanges.remove(found))
    }

    /// Fails if there was a problem nobody expected. Once told, a problem is not told again.
    pub(crate) fn is_well(&mut self) -> Result<(), Failure> {
        let tolerated = &self.tolerated;
        let mut problems = std::mem::take(&mut self.problems);
        problems.retain(|problem| !tolerated.iter().any(|known| known.is_match(problem)));
        match problems.is_empty() {
            true => Ok(()),
            false => Err(Failure::Found(problems.join("\n\n"))),
        }
    }
}

/// What a script threw. That is an error as a rule, and may be anything.
pub(crate) fn exception(details: &Value) -> String {
    match at(details, "/exception") {
        Value::Null => word(details, "/text").to_owned(),
        thrown => remark(thrown),
    }
}

/// What a script threw or handed to the console, in words.
fn remark(argument: &Value) -> String {
    match (at(argument, "/value"), word(argument, "/description")) {
        (Value::String(words), _) => words.clone(),
        (value, "") => value.to_string(),
        (_, description) => description.to_owned(),
    }
}
