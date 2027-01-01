//! Speaking a question, and having an answer read aloud.
//!
//! The program in the browser does both. Its README, crates/client, says when a microphone may open and what may be read.
//! What is said here is where the sound goes, and the sentences about it.

use maud::{Output, ToHtml, html};
use openrunic_api_assistant::path;
use openrunic_api_assistant::realtime::{NewSession, SessionAnswer, TurnDetection};
use openrunic_api_assistant::tools::DictationAnswer;
use openrunic_app_core::{Answer, Change, Reply, Voice};
use openrunic_ui::{Button, ButtonVariant, Icon, Press, Switch};
use serde::{Deserialize, Serialize};

use crate::conversation::TURNS;

/// The microphone, below the field that it writes into. What was heard only stands there: whoever has spoken reads it,
/// puts it right and sends it like anything they have typed.
///
/// ```
/// use openrunic_assistant_panel::{Dictation, DictationWords};
/// # use maud::html;
///
/// let words = DictationWords {
///     speak: "Speak your question",
///     hint: "Your device does it by itself.",
///     ..DictationWords::default()
/// };
/// let control = html! {
///     (Dictation {
///         field: "assistant-composer-question",
///         record: "",
///         service: None,
///         pass: "/assistant/dictation",
///         class: "portal-assistant__dictation",
///         text: "",
///         words,
///     })
/// };
/// # assert!(control.into_string().contains(r##"data-dictate="#assistant-composer-question""##));
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Dictation<'a> {
    /// The id of the field.
    pub field: &'a str,
    /// Whose record the question is about, and `""` for nobody's. The microphone closes when it is another one.
    pub record: &'a str,
    /// The service of the practice that writes down what is said, when it has one. Otherwise the device does.
    pub service: Option<&'a DictationAnswer>,
    /// Our address with [`pass`] behind it.
    pub pass: &'a str,
    /// The class of the control. Its parts are called the same with `-live`, `-status`, `-heard` and `-note` behind it.
    pub class: &'a str,
    /// A class for everything in it that somebody reads.
    pub text: &'a str,
    /// What it says.
    pub words: DictationWords<'a>,
}

/// What a [`Dictation`] says.
#[derive(Clone, Copy, Debug, Default)]
pub struct DictationWords<'a> {
    /// The button that opens the microphone.
    pub speak: &'a str,
    /// The button that closes it.
    pub stop: &'a str,
    /// What happens to the sound when the device writes it down.
    pub hint: &'a str,
    /// The same for the service of the practice. It names [the host](host) and the agreement.
    pub hint_service: &'a str,
    /// The browser is asking whether it may.
    pub starting: &'a str,
    /// The microphone is on.
    pub listening: &'a str,
    /// It was not allowed.
    pub denied: &'a str,
    /// Nobody has said anything.
    pub no_speech: &'a str,
    /// There is no microphone.
    pub no_audio: &'a str,
    /// The device would have sent the sound away.
    pub off_device: &'a str,
    /// It broke off.
    pub failed: &'a str,
    /// The device cannot write this language.
    pub no_language: &'a str,
    /// The service cannot.
    pub no_language_service: &'a str,
    /// The device could, if somebody installed it.
    pub not_installed: &'a str,
}

/// Where a service is, without the way to it: `voice.example.org`.
#[must_use]
pub fn host(endpoint: &str) -> &str {
    let rest = endpoint
        .split_once("://")
        .map_or(endpoint, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or_default()
}

const fn turns(detection: TurnDetection) -> &'static str {
    match detection {
        TurnDetection::Server => "server",
        TurnDetection::Manual => "manual",
    }
}

/// One of the two buttons of a control: the one that begins, or the one that ends it.
fn button<'a>(label: &'a str, icon: Icon, part: &'a str) -> Button<'a> {
    Button {
        label,
        icon: Some(icon),
        variant: ButtonVariant::Secondary,
        press: Press::Part(part),
        ..Button::default()
    }
}

impl ToHtml for Dictation<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let (class, text, words) = (self.class, self.text, &self.words);
        let service = self.service;
        let part = |name: &str| format!("{text} {class}-{name}").trim_start().to_owned();
        output.push(html! {
            div class=(class) data-dictate={ "#" (self.field) } data-for=(self.record) hidden
                data-hint=(words.hint)
                data-hint-service=(words.hint_service)
                data-starting=(words.starting)
                data-listening=(words.listening)
                data-denied=(words.denied)
                data-no-speech=(words.no_speech)
                data-no-audio=(words.no_audio)
                data-off-device=(words.off_device)
                data-failed=(words.failed)
                data-no-language=(words.no_language)
                data-no-language-service=(words.no_language_service)
                data-not-installed=(words.not_installed)
                data-service=[service.map(|service| &service.endpoint)]
                data-agreement=[service.map(|service| &service.agreement)]
                data-languages=[service.map(|service| service.languages.join(","))]
                data-turns=[service.map(|service| turns(service.turn_detection))]
                data-mint=[service.map(|_| self.pass)] {
                div class={ (class) "-live" } {
                    (button(words.speak, Icon::Mic, "start"))
                    (button(words.stop, Icon::Square, "stop"))
                    // It is there from the beginning, because many screen readers do not read out what comes with a
                    // sentence in it already.
                    output class=(part("status")) data-part="status" {}
                }
                // This changes with every word. Nobody wants to hear it back while they are still speaking.
                p class=(part("heard")) data-part="heard" hidden {}
                p class=(part("note")) data-part="note" {}
            }
        });
    }
}

/// The switch that has answers read aloud. It is off until somebody turns it on, because a record that is read out can be
/// heard by everybody in the room.
#[derive(Clone, Copy, Debug)]
pub struct ReadAloud<'a> {
    /// Whose record the answers are about, and `""` for nobody's. The voice stops when it is another one.
    pub record: &'a str,
    /// The service of the practice that reads, when it has one. Otherwise the device does.
    pub service: Option<&'a Voice>,
    /// The class of the control. Its parts are called the same with `-live`, `-status` and `-note` behind it.
    pub class: &'a str,
    /// A class for everything in it that somebody reads.
    pub text: &'a str,
    /// What it says.
    pub words: ReadAloudWords<'a>,
}

/// What a [`ReadAloud`] says.
#[derive(Clone, Copy, Debug, Default)]
pub struct ReadAloudWords<'a> {
    /// The switch.
    pub label: &'a str,
    /// What is read, and where the words go for it.
    pub hint: &'a str,
    /// The button that ends it.
    pub stop: &'a str,
    /// An answer is being read.
    pub reading: &'a str,
    /// It was stopped before its end.
    pub interrupted: &'a str,
    /// It could not be read.
    pub failed: &'a str,
    /// The device has no voice.
    pub no_voice: &'a str,
    /// It has none for this language.
    pub no_language: &'a str,
}

impl ToHtml for ReadAloud<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let (class, text, words) = (self.class, self.text, &self.words);
        let service = self.service;
        let part = |name: &str| format!("{text} {class}-{name}").trim_start().to_owned();
        output.push(html! {
            div class=(class) data-read-aloud={ "#" (TURNS) } data-for=(self.record) hidden
                data-reading=(words.reading)
                data-interrupted=(words.interrupted)
                data-failed=(words.failed)
                data-no-voice=(words.no_voice)
                data-no-language=(words.no_language)
                data-service=[service.map(|service| &service.endpoint)]
                data-agreement=[service.map(|service| &service.agreement)]
                data-languages=[service.map(|service| service.languages.join(","))] {
                (Switch { label: words.label, hint: words.hint, part: "switch", ..Switch::default() })
                p class=(part("note")) data-part="note" hidden {}
                div class={ (class) "-live" } {
                    output class=(part("status")) data-part="status" {}
                    (button(words.stop, Icon::Square, "stop"))
                }
            }
        });
    }
}

/// What the program in the browser asks a [`pass`] for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Spoken {
    language: String,
}

/// The way to the service for one conversation with it.
#[derive(Serialize)]
struct Pass {
    endpoint: String,
    credential: String,
}

/// Lets somebody speak to the service of the practice once. It is a page of its own at [`Dictation::pass`], for the program
/// in the browser, which asks for it when somebody has pressed the button and never before.
///
/// The API is told the language and nothing else. Which record somebody has open is nobody's business who only writes
/// down what they say.
///
/// # Errors
///
/// When the API gives no pass. The program then says that it did not work.
pub async fn pass(change: Change<Spoken>) -> Answer<Reply> {
    let wanted = NewSession {
        language: change.values.language.clone(),
        chart_patient_id: None,
    };
    let session: SessionAnswer = change.check(path::REALTIME_SESSIONS, &wanted).await?;
    Reply::json(&Pass {
        endpoint: session.endpoint,
        credential: session.credential,
    })
}
