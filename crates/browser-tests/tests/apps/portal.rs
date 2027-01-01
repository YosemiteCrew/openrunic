//! The patient portal: its gate, and the voice of its assistant.
//!
//! What the assistant may say and to whom is tested where it is decided. What only a browser can show is
//! whether the page asks it the right things: whether it can turn speech into writing by itself, which
//! voices it has, and which words it is given to read.
//!
//! Neither is a property of the portal. A computer may have no voice at all, and then a grey switch and a
//! sentence that explains it are correct. So a test asks the browser first and expects what that answer
//! calls for. One that took an answer for granted would find nothing on the computer where it is wrong.
//!
//! An assistant needs a model, which no test has. So the API is a stand-in that says there is one and
//! answers a question, and everything between it and the screen is the portal.

use crate::apps::PATIENT_TOKEN;
use crate::patient_record::{self, record};
use crate::support::{has_title, open, tests};
use openrunic_browser_tests::{
    Answer, Failure, Page, Request, StandIn, Test, button, field, link, matching, role, selector,
    text,
};
use serde_json::{Value, json};
use std::env;

/// Every test of the portal, against this stand-in for its API.
pub fn tests(api: &StandIn) -> Vec<Test<'_>> {
    tests![
        api;
        a_private_page_opens_for_somebody_who_is_signed_in,
        a_record_that_is_still_open_goes_when_somebody_comes_back_to_it_after_signing_out,
        the_microphone_says_what_this_browser_can_do_on_this_device,
        the_switch_for_reading_aloud_says_which_voices_this_device_has,
        an_answer_is_read_aloud_by_a_voice_of_this_device,
        a_practice_with_its_own_service_says_where_the_voice_goes,
    ]
}

/// What a window with little room can hide.
pub fn answers(api: &StandIn) -> Vec<Test<'_>> {
    tests![api; an_answer_arrives_where_somebody_sees_it]
}

/// The answer the assistant gives. It is a whole sentence and names where it comes from, because the
/// portal reads nothing aloud that does not.
const ANSWER: &str = "Your next appointment is on Tuesday the fourteenth at ten in the morning.";

/// What the practice has signed with whoever runs its service for dictation.
const AGREEMENT: &str = "the drill agreement with a fictional provider";

/// What the API says of an assistant that reads appointments, in a practice that has no service for
/// dictation.
pub fn capabilities() -> Value {
    json!({
        "model": {
            "modelId": "drill-model",
            "endpointHost": "models.drill.invalid",
            "remote": false,
            "dataLeavesDeployment": false,
        },
        "tools": [{
            "id": "appointments",
            "tier": "READ",
            "summary": "Your appointments",
            "requiredScopes": ["appointment.read"],
            "approval": "never",
        }],
    })
}

/// The same in a practice that has such a service.
pub fn capabilities_with_dictation() -> Value {
    let dictation = json!({
        "endpoint": "https://speech.drill.invalid/v1/realtime",
        "agreement": AGREEMENT,
        "languages": ["en-US", "es"],
        "turnDetection": "server",
    });
    let mut capabilities = capabilities();
    if let Some(all) = capabilities.as_object_mut() {
        all.insert("dictation".to_owned(), dictation);
    }
    capabilities
}

/// The answer in pieces, in which the API sends it while a model is still writing.
pub fn pieces() -> [Value; 3] {
    let source = json!({
        "resourceType": "Appointment",
        "resourceId": "appt-drill-1",
        "label": "Next appointment",
        "untrusted": false,
    });
    let usage = json!({ "inputTokens": 40, "outputTokens": 16, "costCents": 1 });
    [
        json!({ "type": "text-delta", "text": ANSWER }),
        json!({ "type": "sources", "entries": [source] }),
        json!({ "type": "turn-finished", "outcome": "completed", "usage": usage }),
    ]
}

/// An API with an assistant that can do this.
fn with_assistant(api: &StandIn, capabilities: Value, sessions: Answer) {
    let record = record();
    api.answers(move |request: &Request| match request.address.as_str() {
        "/bff/v0/agent/tools" => Answer::json(200, &capabilities),
        "/bff/v0/agent/turns" => Answer::Gives {
            status: 200,
            kind: "text/event-stream".to_owned(),
            body: pieces().map(|piece| format!("data: {piece}\n\n")).concat(),
        },
        "/bff/v0/agent/realtime/sessions" => sessions.clone(),
        _ => patient_record::answer(&record, request),
    });
}

fn open_assistant(page: &mut Page<'_>) -> Result<(), Failure> {
    open(page, "/assistant")?;
    has_title(page, "Assistant")
}

/// The language the page says it is in.
fn language(page: &mut Page<'_>) -> Result<String, Failure> {
    let language = page.attribute_of(&selector("html"), "lang")?;
    Ok(first_part(&language.unwrap_or_default()))
}

/// The language without the country, such as `en` of `en-GB`.
fn first_part(language: &str) -> String {
    language
        .split('-')
        .next()
        .unwrap_or_default()
        .to_lowercase()
}

/// The languages of the voices this device has, or nothing if this browser cannot speak.
///
/// A browser says at first that there are none, and corrects itself a moment later. It is given two
/// seconds, and because none after that may still be a voice that is late, whoever relies on the list
/// asks again at the end.
fn voices(page: &mut Page<'_>) -> Result<Option<Vec<String>>, Failure> {
    let voices = page.evaluate(
        "new Promise(done=>{\
           if(!globalThis.speechSynthesis)return done(null);\
           const all=()=>done(speechSynthesis.getVoices().map(voice=>voice.lang));\
           if(speechSynthesis.getVoices().length)return all();\
           speechSynthesis.addEventListener('voiceschanged',all,{once:true});\
           setTimeout(all,2000)})",
    )?;
    let voices = voices.as_array().map(|voices| {
        let languages = voices.iter().filter_map(Value::as_str);
        languages.map(str::to_owned).collect()
    });
    Ok(voices)
}

fn has_voice_for(voices: &[String], language: &str) -> bool {
    voices.iter().any(|voice| first_part(voice) == language)
}

fn a_private_page_opens_for_somebody_who_is_signed_in(
    page: &mut Page<'_>,
    api: &StandIn,
) -> Result<(), Failure> {
    let record = record();
    api.answers(move |request| patient_record::answer(&record, request));
    open(page, "/messages")?;
    page.arrives_at(matching("/messages$"))?;
    has_title(page, "Messages")?;
    page.does_not_see(&link("Sign in"))?;
    page.sees(&text("Thyroid result").first())?;
    // Whoever asks the API for anything of a practice is the patient of this session and nobody else.
    let shown = format!("Bearer {PATIENT_TOKEN}");
    let mut asked = api.asked();
    asked.retain(|request| request.address.starts_with("/bff/"));
    let is_known = |request: &Request| request.header("authorization") == Some(shown.as_str());
    match !asked.is_empty() && asked.iter().all(is_known) {
        true => Ok(()),
        false => Err(Failure::Found(format!(
            "of {} requests to the API not every one showed who asks",
            asked.len()
        ))),
    }
}

/// Somebody signs out in one tab, and the record is still open in another. What the page asks the server then, and
/// what it makes of the answer, is only right when the portal and the program in the browser agree on it.
fn a_record_that_is_still_open_goes_when_somebody_comes_back_to_it_after_signing_out(
    page: &mut Page<'_>,
    api: &StandIn,
) -> Result<(), Failure> {
    let record = record();
    api.answers(move |request| patient_record::answer(&record, request));
    page.tolerates("/session answered 401")?;
    open(page, "/messages")?;
    let result = text("Thyroid result").first();
    page.sees(&result)?;
    // They were away for a minute.
    let comes_back = "{ const later = Date.now() + 60000; Date.now = () => later }
        dispatchEvent(new Event('focus'))";
    page.evaluate(comes_back)?;
    page.wait_until("hear that the session is still there", |page| {
        let answered = "performance.getEntriesByType('resource')
            .some(asked => asked.name.endsWith('/session') && asked.responseStatus === 204)";
        Ok(page.evaluate(answered)? == true)
    })?;
    page.sees(&result)?;
    // Signing out takes the session out of the browser. On the server it stays, because the other tests have the same.
    page.command("Network.clearBrowserCookies", json!({}))?;
    page.sees(&result)?;
    page.evaluate(comes_back)?;
    page.arrives_at(matching("/sign-in"))?;
    page.does_not_see(&result)
}

fn the_microphone_says_what_this_browser_can_do_on_this_device(
    page: &mut Page<'_>,
    api: &StandIn,
) -> Result<(), Failure> {
    with_assistant(api, capabilities(), Answer::BreaksOff);
    open_assistant(page)?;
    let language = language(page)?;
    // The same question the page asks.
    let answer = page.evaluate(&format!(
        "(async()=>{{const known=globalThis.SpeechRecognition??globalThis.webkitSpeechRecognition;\
         return await known?.available?.({{langs:['{language}'],processLocally:true}})??null}})()"
    ))?;
    let microphone = button("Speak your question");
    let explanation = match answer.as_str() {
        None => {
            return Err(Failure::Found(
                "this browser cannot be asked what it does on this device, so the page shows no \
                 microphone and there is nothing to test"
                    .to_owned(),
            ));
        }
        Some("available") => "Your device turns your speech into writing on the device itself",
        Some("downloadable" | "downloading") => {
            "This device could do this once its language pack for this page is installed"
        }
        Some(_) => "This device cannot turn speech into writing in the language this page is in",
    };
    page.sees(&text(explanation))?;
    match answer == "available" {
        true => page.sees_enabled(&microphone),
        false => page.sees_disabled(&microphone),
    }
}

fn the_switch_for_reading_aloud_says_which_voices_this_device_has(
    page: &mut Page<'_>,
    api: &StandIn,
) -> Result<(), Failure> {
    with_assistant(api, capabilities(), Answer::BreaksOff);
    open_assistant(page)?;
    let language = language(page)?;
    let Some(before) = voices(page)? else {
        return Err(Failure::Found(
            "this browser cannot speak, so the page shows no switch and there is nothing to test"
                .to_owned(),
        ));
    };
    let aloud = role("switch", "Read answers aloud");
    match (before.is_empty(), has_voice_for(&before, &language)) {
        (true, _) => {
            page.sees(&text("This device has no voice installed"))?;
            page.sees_disabled(&aloud)?;
        }
        (false, true) => page.sees_enabled(&aloud)?,
        (false, false) => {
            page.sees(&text(
                "This device has no voice for the language this page is in",
            ))?;
            page.sees_disabled(&aloud)?;
        }
    }
    // If one came late, the page has it and this list has not.
    match voices(page)? == Some(before) {
        true => Ok(()),
        false => Err(Failure::Found(
            "the voices of this device changed while the page was looked at".to_owned(),
        )),
    }
}

/// Writes down what the page gives the device to read, in which language and to which voice. The device
/// reads it all the same.
const LISTEN_IN: &str = "globalThis.spoken=[];if(globalThis.speechSynthesis){\
    const speak=speechSynthesis.speak.bind(speechSynthesis);\
    speechSynthesis.speak=words=>{\
      spoken.push([words.text,words.lang,words.voice?.lang??'']);speak(words)}}";

fn an_answer_is_read_aloud_by_a_voice_of_this_device(
    page: &mut Page<'_>,
    api: &StandIn,
) -> Result<(), Failure> {
    with_assistant(api, capabilities(), Answer::BreaksOff);
    let before_the_page = json!({ "source": LISTEN_IN });
    page.command("Page.addScriptToEvaluateOnNewDocument", before_the_page)?;
    open_assistant(page)?;
    let language = language(page)?;
    let voices = voices(page)?.unwrap_or_default();
    if !has_voice_for(&voices, &language) {
        let why = format!("this computer has no voice that speaks {language}");
        // Where the pipeline runs one is installed, so there it is a fault and not a circumstance.
        return Err(match env::var("CI").as_deref() {
            Ok("true") => Failure::Found(format!(
                "{why}. Look at how the speech service is installed, and whether the browser was \
                 started with --enable-speech-dispatcher"
            )),
            _ => Failure::NotHere(why),
        });
    }
    // Before the question: an answer that is complete while the switch is off stays unread, because
    // nobody who turns it on wants to hear everything that was said so far.
    page.press(&role("switch", "Read answers aloud"))?;
    page.fill(&field("Your question"), "When is my next appointment?")?;
    page.press(&button("Ask"))?;
    page.sees(&text(ANSWER))?;

    page.wait_until("have the answer handed to the device once", |page| {
        Ok(page.evaluate("spoken.length")? == 1)
    })?;
    let spoken = page.evaluate("spoken[0]")?;
    let part = |place: &str| {
        let part = spoken.pointer(place).and_then(Value::as_str);
        part.unwrap_or_default().to_owned()
    };
    // What is read is what is written, in the language of the page, and by a voice that speaks it. The
    // voice a browser takes by itself speaks the language of the computer.
    let (words, spoken_in, voice) = (part("/0"), part("/1"), first_part(&part("/2")));
    match words == ANSWER && spoken_in == language && voice == language {
        true => Ok(()),
        false => Err(Failure::Found(format!(
            "the page is in {language} and says \"{ANSWER}\", and a voice for {voice} was given \
             \"{words}\" in {spoken_in}"
        ))),
    }
}

/// A practice can have a service of its own that turns speech into writing. The page then says where the
/// voice goes before anybody presses, and when the service refuses, it says that the microphone
/// stopped. The refusal comes before the microphone opens, so nothing is recorded and nobody is called.
fn a_practice_with_its_own_service_says_where_the_voice_goes(
    page: &mut Page<'_>,
    api: &StandIn,
) -> Result<(), Failure> {
    let spent = json!({ "title": "daily-session-budget-exhausted", "status": 409 });
    with_assistant(
        api,
        capabilities_with_dictation(),
        Answer::json(409, &spent),
    );
    page.tolerates("/assistant/dictation answered 400")?;
    page.tolerates("The answer was 400")?;
    page.prepare("https://speech.drill.invalid/", Answer::BreaksOff)?;

    open_assistant(page)?;
    page.sees(&text(
        "The microphone button sends what you say to speech.drill.invalid",
    ))?;
    page.sees(&text(AGREEMENT))?;
    let microphone = button("Speak your question");
    page.press(&microphone)?;
    page.sees(&text(
        "The microphone stopped. You can try again, or type your question.",
    ))?;
    page.sees_enabled(&microphone)?;

    let language = language(page)?;
    let asked = api.asked().into_iter();
    let asked: Vec<Value> = asked
        .filter(|request| request.address == "/bff/v0/agent/realtime/sessions")
        .map(|request| serde_json::from_str(&request.body).unwrap_or_default())
        .collect();
    if asked != [json!({ "language": language })] {
        return Err(Failure::Found(format!(
            "one session in {language} was to be asked for, and it was {asked:?}"
        )));
    }
    match page.asked() {
        [] => Ok(()),
        called => Err(Failure::Found(format!(
            "the service was called: {called:?}"
        ))),
    }
}

/// The answer grows above the field for the question. A browser likes to keep in its place what somebody looks at,
/// which is the field, and the answer would arrive above the window.
fn an_answer_arrives_where_somebody_sees_it(
    page: &mut Page<'_>,
    api: &StandIn,
) -> Result<(), Failure> {
    with_assistant(api, capabilities(), Answer::BreaksOff);
    open_assistant(page)?;
    page.fill(&field("Your question"), "When is my next appointment?")?;
    // Whoever has read what stands below the field asks from the end of the page, which gets shorter with the first
    // question.
    page.evaluate("scrollTo(0, document.documentElement.scrollHeight)")?;
    page.press(&button("Ask"))?;
    // The sources come after it, and then it moves no more.
    page.sees(&text("Appointment: Next appointment"))?;
    let answer = page.area_of(&text(ANSWER))?;
    let window = page.evaluate("innerHeight")?.as_f64().unwrap_or_default();
    match answer.top >= 0.0 && answer.top + answer.height <= window {
        true => Ok(()),
        false => Err(Failure::Found(format!(
            "the answer is {} high and begins at {} in a window of {window}",
            answer.height, answer.top
        ))),
    }
}
