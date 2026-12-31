//! One question and its answer, as the staff read them.
//!
//! They stand in the order in which it happened: what was read, what the assistant says, and what that was drawn from.
//! The records stand below the words because they are what somebody checks the words against, and nobody opens a remark
//! at the side.

use maud::{Html, html};
use openrunic_api_assistant::turns::Source;
use openrunic_assistant_panel::{
    Conversation, Deferral, Draft, Outcome, Reader, Step, Trouble, Turn, UNREACHED, Withheld,
};
use openrunic_i18n::{Language, Message, counted, message, say};
use openrunic_ui::{Alert, AlertTone, Icon, Symbol, Tag};
use uuid::Uuid;

pub(crate) const CONVERSATION: Conversation = Conversation {
    reader: Reader::Staff,
    list: "or-assistant__turns",
    item: "or-assistant__turn",
    draw,
    announce,
};

fn draw(t: Language, turn: &Turn) -> Html {
    html! {
        p class="or-assistant__question" {
            span class="or-visually-hidden" { (say!(t, "assistant.turn.youAsked")) " " }
            (turn.question)
        }
        @if !turn.steps.is_empty() {
            ul class="or-assistant__steps" { @for step in &turn.steps { (self::step(t, step, turn.is_over())) } }
        }
        (turn.paragraphs("or-body or-assistant__answer"))
        @if let Some(why) = missing(t, turn) { p class="or-assistant__withheld or-body" { (why) } }
        @for draft in &turn.drafts { (self::draft(t, draft)) }
        @for Deferral { tool, reason } in &turn.deferrals {
            p class="or-caption or-assistant__deferred" {
                (say!(t, "assistant.turn.deferred", tool = tool, reason = reason))
            }
        }
        @for trouble in &turn.failures { (failure(t, trouble)) }
        @if !turn.sources.is_empty() {
            div class="or-assistant__sources" {
                p class="or-overline" { (say!(t, "assistant.sources.heading")) }
                ul { @for source in &turn.sources { (self::source(t, source)) } }
            }
        }
        @if turn.outcome == Some(Outcome::Stopped) {
            p class="or-caption or-assistant__stopped" { (say!(t, "assistant.turn.stopped")) }
        }
        @if !turn.is_over() {
            span class="or-visually-hidden" { (say!(t, "assistant.turn.stillAnswering")) }
        }
    }
}

/// Nobody hears that an answer is ready when there is none, whatever the reason.
fn announce(t: Language, turn: &Turn) -> String {
    let count = turn.sources.len();
    let has_answer = !turn.answer.is_empty();
    match turn.outcome {
        None => say!(t, "assistant.announce.answering").to_owned(),
        Some(Outcome::Stopped) if has_answer => counted!(
            t,
            "assistant.announce.stoppedPartialOne",
            "assistant.announce.stoppedPartial",
            count
        ),
        Some(Outcome::Stopped) => say!(t, "assistant.announce.stoppedNoAnswer").to_owned(),
        Some(Outcome::Failed) => say!(t, "assistant.announce.failed").to_owned(),
        Some(_) if has_answer => counted!(
            t,
            "assistant.announce.readyOne",
            "assistant.announce.ready",
            count
        ),
        Some(_) if turn.withheld.is_some() => say!(t, "assistant.announce.unsourced").to_owned(),
        Some(_) => say!(t, "assistant.announce.failed").to_owned(),
    }
}

/// The word says as well how it is with a step, because nobody hears the icon. In a turn that is over none is running.
fn step(t: Language, step: &Step, is_over: bool) -> Html {
    let (icon, says) = match (step.is_done, is_over) {
        (true, _) => (
            Icon::Check,
            say!(t, "assistant.turn.stepDone", step = &step.label),
        ),
        (false, false) => (
            Icon::Ellipsis,
            say!(t, "assistant.turn.stepRunning", step = &step.label),
        ),
        (false, true) => (
            Icon::Minus,
            say!(t, "assistant.turn.stepLeft", step = &step.label),
        ),
    };
    html! {
        li class="or-assistant__step" data-done[step.is_done] {
            (Symbol { size: 14, class: "or-assistant__step-icon", ..Symbol::new(icon) })
            span { (says) }
        }
    }
}

/// Why there is no answer, when nothing else in the turn says so.
fn missing(t: Language, turn: &Turn) -> Option<&'static str> {
    let is_empty = turn.answer.is_empty()
        && turn.failures.is_empty()
        && turn.deferrals.is_empty()
        && turn.drafts.is_empty();
    match turn.withheld {
        Some(Withheld::Unsourced) => Some(say!(t, "assistant.withheld.unsourced")),
        Some(Withheld::Incomplete) => Some(say!(t, "assistant.withheld.incomplete")),
        // A model can be done without having said a word.
        None if is_empty && turn.outcome == Some(Outcome::Completed) => {
            Some(say!(t, "assistant.withheld.nothing"))
        }
        None => None,
    }
}

/// A change that the assistant proposes. There is no button that makes it.
///
/// Every question only asks to read, so the API proposes nothing today. ADR-0005 wants the records read again before a
/// person approves a change, and no page does that yet. Whoever adds one adds the button there.
fn draft(t: Language, draft: &Draft) -> Html {
    html! {
        div class="or-assistant__draft" {
            p class="or-overline" { (say!(t, "assistant.draft.heading")) }
            dl class="or-assistant__draft-fields" {
                @for (label, value) in &draft.effect { div { dt { (label) } dd { (value) } } }
            }
            p class="or-caption" { (say!(t, "assistant.draft.note")) }
            @if draft.is_from_outside { p class="or-caption" { (say!(t, "assistant.draft.untrusted")) } }
        }
    }
}

/// The codes we have words for: which one, what went wrong, and what still works.
const KNOWN: [(&str, Message, Message); 6] = [
    (
        UNREACHED,
        message!("assistant.failure.transport.title"),
        message!("assistant.failure.transport.message"),
    ),
    (
        "AGENT_UPSTREAM_UNREACHABLE",
        message!("assistant.failure.upstream.title"),
        message!("assistant.failure.upstream.message"),
    ),
    (
        "AGENT_QUOTA_EXCEEDED",
        message!("assistant.failure.quota.title"),
        message!("assistant.failure.quota.message"),
    ),
    (
        "AGENT_SCOPE_DENIED",
        message!("assistant.failure.scope.title"),
        message!("assistant.failure.scope.message"),
    ),
    (
        "AGENT_COMPARTMENT_VIOLATION",
        message!("assistant.failure.compartment.title"),
        message!("assistant.failure.compartment.message"),
    ),
    (
        "AGENT_RESPONSE_INVALID",
        message!("assistant.failure.invalid.title"),
        message!("assistant.failure.invalid.message"),
    ),
];

/// What went wrong, and what still works.
///
/// A code that is not known here comes with a sentence of the API. So does `AGENT_TURN_LIMIT`, which stands for half a
/// dozen limits: no words of ours would be true for every one of them, and the API says which one it was and what helps.
fn failure(t: Language, trouble: &Trouble) -> Html {
    let known = KNOWN.iter().find(|(code, ..)| *code == trouble.code);
    let (title, message) = known.map_or_else(
        || {
            (
                say!(t, "assistant.failure.unknown.title"),
                trouble.detail.as_str(),
            )
        },
        |(_, title, message)| (t.text(*title), t.text(*message)),
    );
    alert(t, title, message)
}

/// The same where there is no turn that could have failed, because the API has not even said what the assistant is. There
/// is no field then, so to ask again is not what helps.
pub(crate) fn unreached(t: Language) -> Html {
    let title = say!(t, "assistant.failure.transport.title");
    alert(t, title, say!(t, "assistant.failure.transport.noField"))
}

fn alert(t: Language, title: &str, message: &str) -> Html {
    html! {
        (Alert {
            title,
            message,
            class: "or-assistant__failure",
            ..Alert::new(AlertTone::Caution, say!(t, "common.tone.caution"))
        })
    }
}

/// A record that the answer was drawn from, with the way to it.
///
/// What a patient or somebody outside of the practice wrote is marked, because the assistant has read it like everything
/// else, and whoever reads the answer is the last one who can tell.
fn source(t: Language, source: &Source) -> Html {
    let kind = match source.resource_type.as_str() {
        "ClinicalNote" => say!(t, "assistant.citation.note"),
        "DiagnosticReport" => say!(t, "assistant.citation.result"),
        "ProblemList" => say!(t, "assistant.citation.problemList"),
        "User" => say!(t, "assistant.citation.colleague"),
        other => other,
    };
    html! {
        li class="or-assistant__source" {
            @if let Some(address) = address(source) {
                a class="or-assistant__source-link" href=(address) { (kind) " " (source.label) }
            } @else {
                span class="or-assistant__source-ref" {
                    (kind) " " (source.label)
                    span class="or-mono or-assistant__source-id" { " " (source.resource_id) }
                }
            }
            @if source.untrusted {
                // Without the space a screen reader makes one word of the number and the tag after it.
                " "
                (Tag {
                    label: say!(t, "assistant.sources.untrusted"),
                    class: "or-assistant__source-tag",
                    ..Tag::default()
                })
            }
        }
    }
}

/// The page of a record. Only patients, notes and claims have one that is found with their number. A visit is read on the
/// page of its note, and its own number leads nowhere. The others are named with theirs, because a link that leads
/// somewhere else is worse than none.
fn address(source: &Source) -> Option<String> {
    let id: Uuid = source.resource_id.parse().ok()?;
    match source.resource_type.as_str() {
        "Patient" => Some(format!("/patients/{id}")),
        "ClinicalNote" => Some(format!("/encounters/{id}")),
        "Claim" => Some(format!("/billing/claims?claim={id}")),
        _ => None,
    }
}
