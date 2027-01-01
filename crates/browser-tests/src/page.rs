//! A page: opening it, waiting for it, and asking it things.

use crate::answers::{Answer, Request};
use crate::browser::Browser;
use crate::connection::{ANSWERS_WITHIN, answer, silent};
use crate::failure::Trouble;
use crate::find::Words;
use crate::hearing::{Hearing, exception};
use crate::told::{at, word};
use crate::{Failure, Situation};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::{Value, json};
use std::any::Any;
use std::time::{Duration, Instant};

/// How long to wait before looking again.
const PAUSE: Duration = Duration::from_millis(50);

/// What came back for a request of the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Received {
    /// Where the answer came from.
    pub address: String,
    /// The HTTP status.
    pub status: u16,
    /// What was in it.
    pub body: String,
}

/// One page in a browser, with everything that belongs to it: its cookies, its size, and what went
/// wrong on it. It is closed when this is dropped.
///
/// Whatever is asked of it waits for the page to get there, as long as the [`Situation`] says, and tells
/// then what was there instead.
pub struct Page<'browser> {
    browser: &'browser mut Browser,
    context: String,
    session: String,
    pub(crate) situation: Situation,
    deadline: Instant,
    pub(crate) hearing: Hearing,
    steps: Vec<String>,
    /// What was checked and is written into the report, whether it failed or not.
    pub(crate) notes: Vec<Value>,
    needed: Vec<Box<dyn Any>>,
}

impl<'browser> Page<'browser> {
    pub(crate) fn new(
        browser: &'browser mut Browser,
        situation: &Situation,
    ) -> Result<Self, Failure> {
        let context = browser.ask(
            "Target.createBrowserContext",
            json!({ "disposeOnDetach": true }),
        )?;
        let context = word(&context, "/browserContextId").to_owned();
        let blank = json!({ "url": "about:blank", "browserContextId": context });
        let target = browser.ask("Target.createTarget", blank)?;
        let target = word(&target, "/targetId").to_owned();
        let attach = json!({ "targetId": target, "flatten": true });
        let session = browser.ask("Target.attachToTarget", attach)?;
        let name = browser.name().to_owned();
        let mut page = Self {
            browser,
            context,
            session: word(&session, "/sessionId").to_owned(),
            situation: situation.clone(),
            deadline: Instant::now() + situation.limit,
            hearing: Hearing::of(&target),
            steps: Vec::new(),
            notes: Vec::new(),
            needed: Vec::new(),
        };
        for (method, parameters) in surroundings(situation, &name) {
            page.command(method, parameters)?;
        }
        Ok(page)
    }

    /// Tells the browser to do something with this page that nothing else here does, in the words of its
    /// debugging protocol, and gives what it answers.
    pub fn command(&mut self, method: &str, parameters: Value) -> Result<Value, Failure> {
        self.ask(method, parameters)
            .map_err(|trouble| match trouble {
                Trouble::NotYet(why) => Failure::CouldNotRun(why),
                Trouble::Never(failure) => failure,
            })
    }

    /// As [`command`](Self::command), where a refusal may only mean that the page is not there yet.
    pub(crate) fn ask(&mut self, method: &str, parameters: Value) -> Result<Value, Trouble> {
        let page = Some(self.session.as_str());
        let number = self.browser.connection.send(page, method, parameters)?;
        let until = Instant::now() + ANSWERS_WITHIN;
        // A page that has crashed answers nothing any more, however long anybody waits.
        while !self.hearing.has_crashed {
            let Some(message) = self.browser.connection.next(until)? else {
                return Err(silent(method, ANSWERS_WITHIN).into());
            };
            if *at(&message, "/id") == number {
                return answer(method, &message).map_err(Trouble::NotYet);
            }
            self.heard(&message);
        }
        Err(Failure::Found("the page crashed".to_owned()).into())
    }

    fn heard(&mut self, message: &Value) {
        if word(message, "/sessionId") != self.session {
            return;
        }
        if let Some((method, parameters)) = self.hearing.take_in(message) {
            // If the browser has gone, whatever is asked next says so.
            let page = Some(self.session.as_str());
            let _ = self.browser.connection.send(page, method, parameters);
        }
    }

    /// Lets the page go on until then.
    pub(crate) fn listen(&mut self, until: Instant) -> Result<(), Failure> {
        while let Some(message) = self.browser.connection.next(until)? {
            self.heard(&message);
        }
        Ok(())
    }

    /// Tries until it works, and says otherwise what was there instead.
    pub(crate) fn until<T>(
        &mut self,
        wanted: &str,
        mut attempt: impl FnMut(&mut Self) -> Result<T, Trouble>,
    ) -> Result<T, Failure> {
        self.note(wanted);
        let end = self.deadline.min(Instant::now() + self.situation.patience);
        loop {
            let instead = match attempt(self) {
                Ok(done) => return Ok(done),
                Err(Trouble::Never(failure)) => return Err(failure),
                Err(Trouble::NotYet(instead)) => instead,
            };
            if Instant::now() >= end {
                let too_late = match end == self.deadline {
                    true => format!(" (all of it may take {:?})", self.situation.limit),
                    false => String::new(),
                };
                return Err(Failure::Found(format!("{wanted}: {instead}{too_late}")));
            }
            self.listen(Instant::now() + PAUSE)?;
        }
    }

    /// Waits until something is so that no other method here waits for.
    pub fn wait_until(
        &mut self,
        wanted: &str,
        mut is_so: impl FnMut(&mut Self) -> Result<bool, Failure>,
    ) -> Result<(), Failure> {
        self.until(wanted, |page| match is_so(page)? {
            true => Ok(()),
            false => Err(Trouble::NotYet("it did not come to that".to_owned())),
        })
    }

    /// Opens an address, or a path of the app this page belongs to, and waits until it has loaded.
    pub fn open(&mut self, path: &str) -> Result<(), Failure> {
        let address = match path.contains("://") {
            true => path.to_owned(),
            false => format!("{}{path}", self.situation.address),
        };
        self.note(&format!("open {path}"));
        let before = self.hearing.document.clone();
        let opened = self.ask("Page.navigate", json!({ "url": address }))?;
        let why = word(&opened, "/errorText");
        if !why.is_empty() {
            return Err(Failure::Found(format!(
                "{address} could not be opened: {why}"
            )));
        }
        // Going to another place in the same document loads nothing.
        let is_another = !at(&opened, "/loaderId").is_null();
        while is_another && self.is_loading(&before) {
            if Instant::now() >= self.deadline {
                return Err(Failure::Found(format!(
                    "{address} had not finished loading when the time was over (all of it may take \
                     {:?})",
                    self.situation.limit
                )));
            }
            self.listen(Instant::now() + PAUSE)?;
        }
        Ok(())
    }

    fn is_loading(&self, before: &str) -> bool {
        let Hearing {
            document, loaded, ..
        } = &self.hearing;
        document == before || document != loaded
    }

    /// The address the page is at now.
    pub fn address(&mut self) -> Result<String, Failure> {
        let address = self.evaluate("location.href")?;
        Ok(word(&address, "").to_owned())
    }

    /// Waits until the page is at an address with this in it.
    pub fn arrives_at(&mut self, address: impl Into<Words>) -> Result<(), Failure> {
        let address = address.into();
        let pattern = address.pattern()?;
        self.until(&format!("arrive at {address}"), |page| {
            let at = page.address()?;
            match pattern.is_match(&at) {
                true => Ok(()),
                false => Err(Trouble::NotYet(format!("it is at {at}"))),
            }
        })
    }

    /// Asks the page's own scripts something the browser has no other way of telling, such as which
    /// voices it has. A promise is waited for.
    pub fn evaluate(&mut self, expression: &str) -> Result<Value, Failure> {
        self.run(json!({ "expression": expression, "userGesture": true }))
    }

    /// Runs a script beside the page's own, which see neither it nor what it leaves behind.
    pub(crate) fn apart(&mut self, script: &str) -> Result<Value, Failure> {
        let place = self.place_apart()?;
        self.run(json!({ "expression": script, "contextId": place }))
    }

    fn run(&mut self, mut question: Value) -> Result<Value, Failure> {
        if let Some(question) = question.as_object_mut() {
            question.insert("awaitPromise".to_owned(), true.into());
            question.insert("returnByValue".to_owned(), true.into());
        }
        let told = self.ask("Runtime.evaluate", question)?;
        outcome(&told).map_err(Failure::Found)
    }

    fn place_apart(&mut self) -> Result<Value, Trouble> {
        let place = json!({ "frameId": self.hearing.frame, "worldName": "test" });
        let place = self.ask("Page.createIsolatedWorld", place)?;
        Ok(at(&place, "/executionContextId").clone())
    }

    /// Runs a function on an element, out of the sight of the page's own scripts. For the few things
    /// the browser has no command for.
    pub(crate) fn on(
        &mut self,
        node: i64,
        function: &str,
        arguments: &[Value],
    ) -> Result<Value, Trouble> {
        let place = self.place_apart()?;
        let element = json!({ "backendNodeId": node, "executionContextId": place });
        let element = self.ask("DOM.resolveNode", element)?;
        let arguments: Vec<Value> = arguments
            .iter()
            .map(|value| json!({ "value": value }))
            .collect();
        let call = json!({
            "functionDeclaration": function,
            "objectId": at(&element, "/object/objectId"),
            "arguments": arguments,
            "returnByValue": true,
        });
        let told = self.ask("Runtime.callFunctionOn", call)?;
        outcome(&told).map_err(Trouble::NotYet)
    }

    /// Answers the page's requests to an address with this in it, in place of whoever would. Of two
    /// that fit, the later one counts.
    pub fn prepare(&mut self, address: impl Into<Words>, answer: Answer) -> Result<(), Failure> {
        let address = address.into().pattern()?;
        if self.hearing.prepare(address, answer) {
            let everything = json!({ "patterns": [{ "urlPattern": "*" }] });
            self.ask("Fetch.enable", everything)?;
        }
        Ok(())
    }

    /// Every request that was answered by [`prepare`](Self::prepare) so far.
    pub fn asked(&self) -> &[Request] {
        &self.hearing.asked
    }

    /// Somebody else sits down: from now on the page belongs to the app at this address, and the browser holds
    /// these cookies and no others.
    pub fn belongs_to(
        &mut self,
        address: &str,
        cookies: Vec<(String, String)>,
    ) -> Result<(), Failure> {
        address.clone_into(&mut self.situation.address);
        self.situation.cookies = cookies;
        self.command("Network.clearBrowserCookies", json!({}))?;
        let cookies = held(&self.situation);
        self.command("Network.setCookies", cookies).map(drop)
    }

    /// Keeps something until the page is closed, like the server it comes from. A browser still asks for one
    /// thing or another after the last step of a test, and would find nobody there.
    pub fn needs(&mut self, what: impl Any) {
        self.needed.push(Box::new(what));
    }

    /// Waits for an answer from an address with this in it. Each answer is given once, so asking
    /// again waits for the next.
    pub fn receives(&mut self, address: impl Into<Words>) -> Result<Received, Failure> {
        let address = address.into();
        let pattern = address.pattern()?;
        self.until(&format!("receive an answer from {address}"), |page| {
            let Some(exchange) = page.hearing.received(&pattern) else {
                return Err(Trouble::NotYet("none came".to_owned()));
            };
            let answer = json!({ "requestId": exchange.id });
            let answer = page.ask("Network.getResponseBody", answer)?;
            let body = word(&answer, "/body");
            Ok(Received {
                address: exchange.address,
                status: exchange.status,
                body: match *at(&answer, "/base64Encoded") == true {
                    true => String::from_utf8_lossy(&decoded(body)?).into_owned(),
                    false => body.to_owned(),
                },
            })
        })
    }

    /// Expects a problem that has this in it. Without that, an error in the console or a request that
    /// fails is a failure of the test.
    pub fn tolerates(&mut self, problem: impl Into<Words>) -> Result<(), Failure> {
        self.hearing.tolerate(problem.into().pattern()?);
        Ok(())
    }

    /// Whether somebody stays from here on when the browser asks them before it leaves the page. Without that,
    /// they leave.
    pub fn stays_when_asked(&mut self, stays: bool) {
        self.hearing.stays = stays;
    }

    /// Fails unless everything on this page went well, also what no step looked at. Once told, a
    /// problem is not told again.
    pub fn is_well(&mut self) -> Result<(), Failure> {
        self.listen(Instant::now())?;
        self.hearing.is_well()
    }

    /// A picture of the window, as a PNG file.
    pub fn picture(&mut self) -> Result<Vec<u8>, Failure> {
        let picture = self.ask("Page.captureScreenshot", json!({ "format": "png" }))?;
        decoded(word(&picture, "/data"))
    }

    /// What there is to say in the report about what was checked. It can be taken once.
    pub(crate) fn take_notes(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.notes)
    }

    /// What a failure leaves behind: the names of files, and what is in them. What cannot be had any
    /// more says so in its place, because the failure itself is what counts.
    pub(crate) fn evidence(&mut self, failure: &str) -> Vec<(&'static str, Vec<u8>)> {
        let steps: Vec<String> = self.steps.iter().map(|step| format!("- {step}")).collect();
        let steps = format!("{}\n\n{failure}\n", steps.join("\n"));
        let picture = match self.picture() {
            Ok(picture) => ("picture.png", picture),
            Err(why) => ("no-picture.txt", why.to_string().into_bytes()),
        };
        let read = "location.href+'\\n'+document.title+'\\n\\n'+document.body.innerText";
        let words = match self.evaluate(read) {
            Ok(words) => word(&words, "").to_owned(),
            Err(why) => format!("the page could not be read: {why}"),
        };
        vec![
            ("steps.txt", steps.into_bytes()),
            ("page.txt", words.into_bytes()),
            picture,
        ]
    }

    /// Writes down what the test does next.
    pub(crate) fn note(&mut self, step: &str) {
        self.steps.push(step.to_owned());
    }

    /// What the test has done so far.
    pub fn steps(&self) -> &[String] {
        &self.steps
    }
}

impl Drop for Page<'_> {
    fn drop(&mut self) {
        let context = json!({ "browserContextId": self.context });
        // If the browser has gone, so has the page.
        let connection = &mut self.browser.connection;
        let _ = connection.send(None, "Target.disposeBrowserContext", context);
    }
}

/// What a page is told before it opens anything.
fn surroundings(situation: &Situation, name: &str) -> Vec<(&'static str, Value)> {
    let (width, height) = situation.size;
    let motion = match situation.reduced_motion {
        true => "reduce",
        false => "no-preference",
    };
    let language = &situation.language;
    let first = language.split(',').next().unwrap_or_default();
    vec![
        ("Page.enable", json!({})),
        ("Page.setLifecycleEventsEnabled", json!({ "enabled": true })),
        ("Runtime.enable", json!({})),
        ("Log.enable", json!({})),
        ("Network.enable", json!({})),
        ("DOM.enable", json!({})),
        (
            "Emulation.setDeviceMetricsOverride",
            json!({ "width": width, "height": height, "deviceScaleFactor": 1, "mobile": false }),
        ),
        (
            "Emulation.setEmulatedMedia",
            json!({ "features": [{ "name": "prefers-reduced-motion", "value": motion }] }),
        ),
        (
            "Emulation.setUserAgentOverride",
            json!({ "userAgent": name, "acceptLanguage": language }),
        ),
        ("Emulation.setLocaleOverride", json!({ "locale": first })),
        ("Network.setCookies", held(situation)),
    ]
}

/// What the browser is to hold, the way it takes it.
fn held(situation: &Situation) -> Value {
    let cookies = situation.cookies.iter().map(|(name, value)| {
        json!({
            "url": situation.address,
            "name": name,
            "value": value,
            "httpOnly": true,
            "sameSite": "Lax",
        })
    });
    json!({ "cookies": cookies.collect::<Vec<_>>() })
}

/// What a script gave, or how it failed.
fn outcome(told: &Value) -> Result<Value, String> {
    match told.get("exceptionDetails") {
        None => Ok(at(told, "/result/value").clone()),
        Some(details) => Err(format!("a script failed: {}", exception(details))),
    }
}

/// What the browser wrapped into letters to get it through the pipe.
fn decoded(data: &str) -> Result<Vec<u8>, Failure> {
    BASE64_STANDARD
        .decode(data)
        .map_err(|error| Failure::CouldNotRun(format!("the browser sent garbled data: {error}")))
}
