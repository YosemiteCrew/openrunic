//! The page: what the assistant can and cannot do, which model answers, the conversation, and the field for a question.

use maud::{Html, html};
use openrunic_api_assistant::tools::{DictationAnswer, ModelAnswer, ToolAnswer};
use openrunic_app_core::{Form, Page, PostForm, Visit, field};
use openrunic_assistant_panel::{
    COMPOSER, Dictation, DictationWords, Question, ReadAloud, ReadAloudWords, TURNS, Turn, host,
};
use openrunic_i18n::{Language, say};
use openrunic_ui::{Button, ButtonVariant, Icon, Press, Symbol, Textarea};

use crate::turn::{self, CONVERSATION, translated};
use crate::{ASSISTANT, MESSAGES, PASS, Ready};

/// The field for a question.
const FIELD: &str = "assistant-composer-question";

/// The API takes no longer question.
const LONGEST: usize = 8000;

/// The page, with the turn that was just answered. `question` stands in the field, and `next` is the number of the next
/// one.
///
/// Without `ready` nobody knows where a question goes. The page has to say that above the field, so then there is no
/// field either: only what has become of the last question.
pub(crate) fn draw(
    visit: &Visit,
    ready: Option<&Ready>,
    question: &str,
    turn: Option<&Turn>,
    next: u32,
) -> Page {
    let t = visit.t;
    let body = html! {
        (notice(t))
        @if let Some(ready) = ready { (model(t, &ready.tools.model)) }
        section class="portal-section portal-assistant" aria-label=(say!(t, "portal.assistant.section.label")) {
            @if let Some(Ready { tools, patient }) = ready {
                @let record = patient.id.to_string();
                (reach(t, &tools.tools))
                (CONVERSATION.status(t, "or-visually-hidden", turn))
                (CONVERSATION.transcript(t, "portal-assistant__transcript", &intro(t), turn, next))
                (voice(visit, &record))
                (composer(t, question, &dictation(t, tools.dictation.as_ref(), &record)))
            } @else if let Some(turn) = turn {
                div class="portal-assistant__turn" { (turn::draw(t, turn)) }
            }
        }
    };
    Page {
        description: say!(t, "portal.assistant.lede").into(),
        ..Page::new(say!(t, "portal.assistant.title"), body)
    }
}

/// What the assistant can and cannot do, and who can. It stands above the field, because below it somebody reads it after
/// they have asked.
fn notice(t: Language) -> Html {
    let title = say!(t, "portal.assistant.notice.title");
    html! {
        aside class="portal-notice" aria-label=(title) {
            (Symbol { class: "portal-notice__icon", ..Symbol::new(Icon::TriangleAlert) })
            div class="portal-notice__body" {
                p class="portal-notice__title" { (title) }
                p class="or-small portal-notice__text" {
                    (say!(t, "portal.assistant.notice.body")) " "
                    a href=(MESSAGES) { (say!(t, "portal.assistant.notice.careTeam")) } ". "
                    (say!(t, "portal.assistant.notice.emergency"))
                }
            }
        }
    }
}

/// Which model answers, and whether a question leaves the practice for it. Whoever types is the one whose words are sent.
fn model(t: Language, model: &ModelAnswer) -> Html {
    let line = say!(
        t,
        "portal.assistant.service.line",
        model = &model.model_id,
        host = &model.endpoint_host
    );
    html! {
        p class="portal-assistant__service" {
            (line) " "
            @if model.data_leaves_deployment { (say!(t, "portal.assistant.service.leaves")) }
            @else { (say!(t, "portal.assistant.service.stays")) }
        }
    }
}

fn reach(t: Language, tools: &[ToolAnswer]) -> Html {
    html! {
        details class="portal-assistant__reach" {
            summary { (say!(t, "portal.assistant.reach.summary")) }
            ul class="portal-inline-list" { @for tool in tools { li { (translated(t, &tool.summary)) } } }
        }
    }
}

/// What to ask for. It stands there until somebody has asked something.
fn intro(t: Language) -> Html {
    html! {
        p class="portal-assistant__intro" {
            (say!(t, "portal.assistant.intro")) " "
            a href=(MESSAGES) { (say!(t, "portal.assistant.intro.careTeam")) } " "
            (say!(t, "portal.assistant.intro.forAnythingElse"))
        }
    }
}

/// The switch that has answers read aloud, and where the words go for it.
fn voice(visit: &Visit, record: &str) -> Html {
    let t = visit.t;
    let service = visit.settings().voice.as_ref();
    let hint = service.map(|service| {
        let host = host(&service.endpoint);
        say!(
            t,
            "portal.assistant.readback.hintHosted",
            host = host,
            agreement = &service.agreement
        )
    });
    let words = ReadAloudWords {
        no_voice: say!(t, "portal.assistant.readback.noVoice"),
        // Where there is a service nobody asks the device.
        no_language: if service.is_some() {
            say!(t, "portal.assistant.readback.noLanguageHosted")
        } else {
            say!(t, "portal.assistant.readback.noLanguage")
        },
        failed: say!(t, "portal.assistant.readback.failed"),
        interrupted: say!(t, "portal.assistant.readback.interrupted"),
        label: say!(t, "portal.assistant.readback.label"),
        hint: hint
            .as_deref()
            .unwrap_or(say!(t, "portal.assistant.readback.hint")),
        stop: say!(t, "portal.assistant.readback.stop"),
        reading: say!(t, "portal.assistant.readback.reading"),
    };
    html! {
        (ReadAloud {
            record,
            service,
            class: "portal-assistant__readback",
            text: "",
            words,
        })
    }
}

/// Where a question is written, and what stops the answer.
///
/// Enter starts a new line here, because people write to this page as they write a letter. The field can be used while an
/// answer arrives, and asking something else then ends that answer.
///
/// What to do in an emergency stands here once more. Whoever writes about a pain on a phone has the notice above out of
/// sight, and nothing here looks at what a question is about.
fn composer(t: Language, question: &str, dictation: &Html) -> Html {
    let question = Question {
        question: question.to_owned(),
        ..Question::default()
    };
    let form = Form::new(&question).named(COMPOSER);
    let body = html! {
        (Textarea {
            placeholder: say!(t, "portal.assistant.compose.placeholder"),
            hint: say!(t, "portal.assistant.notice.emergency"),
            max_length: Some(LONGEST),
            uncounted: true,
            ..field!(form.question).textarea(say!(t, "portal.assistant.compose.label"))
        })
        (dictation)
        div class="portal-actions" {
            (Button {
                label: say!(t, "portal.assistant.compose.stop"),
                icon: Some(Icon::Square),
                variant: ButtonVariant::Secondary,
                press: Press::Stop,
                ..Button::default()
            })
            (Button {
                label: say!(t, "portal.assistant.compose.ask"),
                icon: Some(Icon::CornerDownLeft),
                needs: FIELD,
                ..Button::default()
            })
        }
    };
    // Without the program the answer is a new page. It begins with the answer, which would be out of sight on a phone.
    let action = format!("{ASSISTANT}#{TURNS}");
    html! {
        (PostForm {
            class: "portal-compose portal-assistant__compose",
            stream: true,
            kept: true,
            ..PostForm::new(t, &form, &action, body)
        })
    }
}

/// The microphone, and who writes down what is said into it.
fn dictation(t: Language, service: Option<&DictationAnswer>, record: &str) -> Html {
    let hint_service = service.map(|service| {
        let host = host(&service.endpoint);
        say!(
            t,
            "portal.assistant.dictation.hintHosted",
            host = host,
            agreement = &service.agreement
        )
    });
    let words = DictationWords {
        denied: say!(t, "portal.assistant.dictation.denied"),
        no_speech: say!(t, "portal.assistant.dictation.noSpeech"),
        no_audio: say!(t, "portal.assistant.dictation.noAudio"),
        off_device: say!(t, "portal.assistant.dictation.offDevice"),
        failed: say!(t, "portal.assistant.dictation.failed"),
        no_language: say!(t, "portal.assistant.dictation.noLanguage"),
        no_language_service: say!(t, "portal.assistant.dictation.noLanguageHosted"),
        not_installed: say!(t, "portal.assistant.dictation.notInstalled"),
        speak: say!(t, "portal.assistant.dictation.speak"),
        stop: say!(t, "portal.assistant.dictation.stop"),
        hint: say!(t, "portal.assistant.dictation.hint"),
        hint_service: hint_service.as_deref().unwrap_or_default(),
        starting: say!(t, "portal.assistant.dictation.starting"),
        listening: say!(t, "portal.assistant.dictation.listening"),
    };
    html! {
        (Dictation {
            field: FIELD,
            record,
            service,
            pass: PASS,
            class: "portal-assistant__dictation",
            text: "",
            words,
        })
    }
}
