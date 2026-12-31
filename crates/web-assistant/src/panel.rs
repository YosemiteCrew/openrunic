//! What the assistant looks like: the button in the top bar, the panel beside a page, and the page without the program in
//! the browser.

use maud::{Html, html};
use openrunic_api_assistant::{
    tools::{DictationAnswer, ModelAnswer, ToolsAnswer},
    turns::LONGEST_MESSAGE,
};
use openrunic_app_core::{Form, Page, PostForm, Visit, field};
use openrunic_assistant_panel::{
    COMPOSER, Conversation, Dictation, DictationWords, Question, ReadAloud, ReadAloudWords, Turn,
    host,
};
use openrunic_i18n::{Language, say};
use openrunic_ui::{Button, ButtonVariant, Icon, IconButton, Press, Textarea};
use uuid::Uuid;

use crate::turn::{CONVERSATION, unreached};
use crate::{ASSISTANT, About, CLOSE, OPEN, PASS};

/// The ids of what changes when somebody opens the panel or closes it: the button in the top bar, and the place beside
/// the page.
pub(crate) const OPENER: &str = "assistant-opener";
pub(crate) const PLACE: &str = "assistant-place";

/// The id of the form that opens the panel.
pub(crate) const OPENING: &str = "assistant-opening";
const CLOSING: &str = "assistant-closing";

const PANEL: &str = "or-assistant-panel";

/// The field for a question.
const FIELD: &str = "assistant-composer-question";

/// The class of the conversation.
const TRANSCRIPT: &str = "or-assistant__transcript";

/// Something that stays as it is while the page around it changes, as long as somebody has the same screen open.
///
/// The server does not know whether the panel is open. The program in the browser puts it into the inner element and
/// keeps what is in the outer one, on every page that has an element of the same name.
///
/// `content` is `None` on a page that does not know what belongs there. If the program has nothing to keep either, the
/// next page that knows it fills the place.
pub(crate) fn kept(what: &str, screen: &str, content: Option<&Html>) -> Html {
    html! {
        div class="or-assistant-place" id={ (what) "-beside-" (screen) } data-keep {
            @if let Some(content) = content { div class="or-assistant-place" id=(what) { (content) } }
        }
    }
}

/// The button in the top bar. It opens the panel, and closes it when it is open.
///
/// The focus goes back to it when the panel closes. The screen is a part of its id, so that nobody who goes on to
/// another screen finds themselves on the button there: the panel is gone, and they have not closed it.
pub(crate) fn opener(t: Language, about: &About, is_open: bool) -> Html {
    let (id, action) = if is_open {
        (CLOSING, CLOSE)
    } else {
        (OPENING, OPEN)
    };
    let form = Form::new(about).named(id);
    let body = html! {
        (field!(form.chart).hidden())
        (field!(form.screen).hidden())
        // What it opens is only named while it is on the page.
        button class="or-topbar__command or-assistant__launch" id={ "assistant-launcher" (about.screen) } type="submit"
            aria-expanded=(is_open) aria-controls=[is_open.then_some(PANEL)] { (say!(t, "assistant.name")) }
    };
    html! {
        (PostForm { stream: true, ..PostForm::new(t, &form, action, body) })
        // The line in the command palette belongs to the form that opens the panel. While the panel is open there is
        // nothing to do for it, and a form for a dialog that stands in none is sent nowhere.
        @if is_open { form id=(OPENING) method="dialog" hidden {} }
    }
}

/// The panel. It stands beside the page and never in front of it: whoever asks about a chart goes on reading the chart,
/// so everything around it can be used as before. `tools` is `None` when the API has not said what the assistant is, or
/// says that there is none for whoever asks.
pub(crate) fn open(visit: &Visit, tools: Option<&ToolsAnswer>, chart: Option<Uuid>) -> Html {
    let t = visit.t;
    let close = IconButton {
        form: CLOSING,
        press: Press::Submit,
        closes: true,
        ..IconButton::new(Icon::X, say!(t, "assistant.close"))
    };
    html! {
        aside class="or-assistant" id=(PANEL) data-panel tabindex="-1" aria-label=(say!(t, "assistant.name")) {
            // The panel scrolls from its end, so it has one child: a second one would stand above the first.
            div class="or-assistant__inside" {
                header class="or-assistant__head" {
                    h2 class="or-h3" { (say!(t, "assistant.name")) }
                    (close)
                }
                (content(visit, tools, chart, None, 0, true))
            }
        }
    }
}

/// What is left of the panel when it is closed: the conversation and what somebody has begun to ask, which are there again
/// when they open it once more. The microphone and the voice are gone, because neither may go on without the words beside
/// it.
pub(crate) fn closed(t: Language, chart: Option<Uuid>) -> Html {
    html! {
        aside class="or-assistant" id=(PANEL) hidden {
            div class="or-assistant__inside" { (rest(t, chart)) }
        }
    }
}

/// What stays while nobody can ask anything: the conversation, and what somebody has begun to ask. The program in the
/// browser finds both again, because everything stands in as many elements as when the field is there.
fn rest(t: Language, chart: Option<Uuid>) -> Html {
    html! {
        (Conversation::transcript_so_far(TRANSCRIPT))
        div hidden { (composer(t, chart, &Html::default(), false)) }
    }
}

/// The assistant as a page, with the turn that was just answered. This is what a browser without our program gets.
pub(crate) fn page(
    visit: &Visit,
    tools: Option<&ToolsAnswer>,
    chart: Option<Uuid>,
    turn: Option<&Turn>,
    next: u32,
) -> Page {
    let body = html! { div class="or-assistant-page" { (content(visit, tools, chart, turn, next, false)) } };
    Page::new(say!(visit.t, "assistant.name"), body)
}

/// Everything below the name of the panel.
///
/// What the assistant is for, which model answers and where a question goes stand above the field and not behind a link,
/// because whoever types is the one whose words are sent. When the API has not said that, there is no field.
fn content(
    visit: &Visit,
    tools: Option<&ToolsAnswer>,
    chart: Option<Uuid>,
    turn: Option<&Turn>,
    next: u32,
    is_beside: bool,
) -> Html {
    let t = visit.t;
    let status = CONVERSATION.status(t, "or-visually-hidden", turn);
    let Some(tools) = tools else {
        return html! { (unreached(t)) (status) (rest(t, chart)) };
    };
    let count = t.number(tools.tools.len());
    let record = chart.map(|chart| chart.to_string()).unwrap_or_default();
    let dictation = dictation(t, tools.dictation.as_ref(), &record);
    html! {
        p class="or-caption or-assistant__purpose" { (say!(t, "assistant.panel.purpose")) }
        (model(t, &tools.model))
        @if chart.is_some() {
            p class="or-caption or-assistant__scope" { (say!(t, "assistant.panel.scope")) }
        }
        details class="or-assistant__capabilities" {
            summary class="or-caption" { (say!(t, "assistant.panel.capabilities", count = count)) }
            ul { @for tool in &tools.tools { li class="or-caption" { (tool.summary) } } }
        }
        (status)
        (transcript(t, turn, next))
        (voice(visit, &record))
        // Whoever opens the panel wants to write. On a page of its own there is something to read first.
        div { (composer(t, chart, &dictation, is_beside)) }
    }
}

/// Which model answers, and whether a question leaves the practice for it.
fn model(t: Language, model: &ModelAnswer) -> Html {
    let source = say!(
        t,
        "assistant.model.source",
        model = &model.model_id,
        host = &model.endpoint_host
    );
    html! {
        p class="or-caption or-assistant__model" {
            (source) " "
            @if model.data_leaves_deployment { (say!(t, "assistant.model.leaves")) }
            @else { (say!(t, "assistant.model.stays")) }
        }
    }
}

fn transcript(t: Language, turn: Option<&Turn>, next: u32) -> Html {
    let intro =
        html! { p class="or-body or-assistant__intro" { (say!(t, "assistant.panel.intro")) } };
    CONVERSATION.transcript(t, TRANSCRIPT, &intro, turn, next)
}

fn voice(visit: &Visit, record: &str) -> Html {
    let t = visit.t;
    let service = visit.settings().voice.as_ref();
    let hint = service.map(|service| {
        let host = host(&service.endpoint);
        say!(
            t,
            "assistant.readback.hintHosted",
            host = host,
            agreement = &service.agreement
        )
    });
    let words = ReadAloudWords {
        label: say!(t, "assistant.readback.label"),
        hint: hint
            .as_deref()
            .unwrap_or(say!(t, "assistant.readback.hint")),
        stop: say!(t, "assistant.readback.stop"),
        reading: say!(t, "assistant.readback.reading"),
        interrupted: say!(t, "assistant.readback.interrupted"),
        failed: say!(t, "assistant.readback.failed"),
        no_voice: say!(t, "assistant.readback.noVoice"),
        no_language: say!(t, "assistant.readback.noLanguage"),
    };
    html! {
        (ReadAloud {
            record,
            service,
            class: "or-assistant__readback",
            text: "or-caption",
            words,
        })
    }
}

/// Where a question is written, and what stops the answer.
///
/// The field can be used while an answer arrives. Asking something else then ends that answer, so nothing that somebody
/// types is lost.
fn composer(t: Language, chart: Option<Uuid>, dictation: &Html, takes_focus: bool) -> Html {
    let question = Question {
        chart,
        ..Question::default()
    };
    let form = Form::new(&question).named(COMPOSER);
    let body = html! {
        (field!(form.chart).hidden())
        div class="or-assistant__field" {
            (Textarea {
                placeholder: say!(t, "assistant.composer.placeholder"),
                hint: say!(t, "assistant.composer.hint"),
                rows: 2,
                max_length: Some(LONGEST_MESSAGE),
                grows: true,
                enter_sends: true,
                autofocus: takes_focus,
                ..field!(form.question).textarea(say!(t, "assistant.composer.label"))
            })
        }
        (dictation)
        div class="or-assistant__controls" {
            (Button {
                label: say!(t, "assistant.composer.stop"),
                icon: Some(Icon::Square),
                variant: ButtonVariant::Secondary,
                press: Press::Stop,
                ..Button::default()
            })
            (Button {
                label: say!(t, "assistant.composer.ask"),
                icon: Some(Icon::CornerDownLeft),
                needs: FIELD,
                ..Button::default()
            })
        }
    };
    html! {
        (PostForm {
            class: "or-assistant__composer",
            stream: true,
            kept: true,
            ..PostForm::new(t, &form, ASSISTANT, body)
        })
    }
}

fn dictation(t: Language, service: Option<&DictationAnswer>, record: &str) -> Html {
    let hint_service = service.map(|service| {
        let host = host(&service.endpoint);
        say!(
            t,
            "assistant.dictation.hintHosted",
            host = host,
            agreement = &service.agreement
        )
    });
    let words = DictationWords {
        speak: say!(t, "assistant.dictation.speak"),
        stop: say!(t, "assistant.dictation.stop"),
        hint: say!(t, "assistant.dictation.hint"),
        hint_service: hint_service.as_deref().unwrap_or_default(),
        starting: say!(t, "assistant.dictation.starting"),
        listening: say!(t, "assistant.dictation.listening"),
        denied: say!(t, "assistant.dictation.denied"),
        no_speech: say!(t, "assistant.dictation.noSpeech"),
        no_audio: say!(t, "assistant.dictation.noAudio"),
        off_device: say!(t, "assistant.dictation.offDevice"),
        failed: say!(t, "assistant.dictation.failed"),
        no_language: say!(t, "assistant.dictation.noLanguage"),
        no_language_service: say!(t, "assistant.dictation.noLanguageHosted"),
        not_installed: say!(t, "assistant.dictation.notInstalled"),
    };
    html! {
        (Dictation {
            field: FIELD,
            record,
            service,
            pass: PASS,
            class: "or-assistant__dictation",
            text: "or-caption",
            words,
        })
    }
}
