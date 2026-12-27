//! One question and its answer, as a patient reads them.
//!
//! They stand in the order in which it happened: what was looked for, what the assistant says, and which records that was
//! drawn from. The records stand below the words because they are what somebody checks the words against, and nobody
//! opens a remark at the side.

use std::borrow::Cow;

use maud::{Html, html};
use openrunic_api_assistant::turns::Source;
use openrunic_app_core::format;
use openrunic_assistant_panel::{
    Conversation, Deferral, Outcome, Reader, Step, Trouble, Turn, UNEXPECTED_DRAFT, UNREACHED,
    Withheld,
};
use openrunic_i18n::{Language, Message, counted, message, say};
use openrunic_schema::Day;
use openrunic_ui::{Icon, Symbol};

use crate::MESSAGES;

pub(crate) const CONVERSATION: Conversation = Conversation {
    reader: Reader::Patient,
    list: "portal-assistant__turns",
    item: "portal-assistant__turn",
    draw,
    announce,
};

pub(crate) fn draw(t: Language, turn: &Turn) -> Html {
    html! {
        p class="portal-assistant__question" {
            span class="or-visually-hidden" { (say!(t, "portal.assistant.turn.youAsked")) " " }
            (turn.question)
        }
        @let is_over = turn.is_over();
        @if !turn.steps.is_empty() {
            ul class="portal-assistant__steps" { @for step in &turn.steps { (self::step(t, step, is_over)) } }
        }
        (turn.paragraphs("portal-assistant__answer"))
        @if let Some(why) = missing(t, turn) { p class="portal-assistant__withheld" { (why) } }
        @for Deferral { reason, .. } in &turn.deferrals {
            p class="portal-assistant__withheld" { (say!(t, "portal.assistant.deferral", reason = reason)) }
        }
        @for sentence in failures(t, &turn.failures) {
            p class="portal-assistant__withheld" role="alert" { (sentence) }
        }
        @if !turn.sources.is_empty() {
            div class="portal-assistant__sources" {
                p class="or-overline portal-assistant__sources-head" { (say!(t, "portal.assistant.sources.head")) }
                ul class="portal-assistant__source-list" { @for source in &turn.sources { (self::source(t, source)) } }
            }
        }
        @if is_left_open(turn) { (care_team(t)) }
        // The words come all at once in the end, and until then nothing else says that somebody is at work.
        @if !turn.is_over() {
            p class="portal-assistant__waiting" { (say!(t, "portal.assistant.turn.stillLooking")) }
        }
    }
}

/// Nobody hears that an answer is ready when there is none, whatever the reason.
fn announce(t: Language, turn: &Turn) -> String {
    match turn.outcome {
        None => say!(t, "portal.assistant.announce.looking").to_owned(),
        Some(Outcome::Redirected) => say!(t, "portal.assistant.announce.careTeam").to_owned(),
        Some(Outcome::Failed) => say!(t, "portal.assistant.announce.failed").to_owned(),
        Some(_) if turn.answer.is_empty() => {
            say!(t, "portal.assistant.announce.withheld").to_owned()
        }
        Some(_) => counted!(
            t,
            "portal.assistant.announce.ready.one",
            "portal.assistant.announce.ready.other",
            turn.sources.len()
        ),
    }
}

/// The word says as well how it is with a step, because nobody hears the icon. In a turn that is over none is running.
fn step(t: Language, step: &Step, is_over: bool) -> Html {
    let (icon, state) = match (step.is_done, is_over) {
        (true, _) => (Icon::Check, say!(t, "portal.assistant.step.done")),
        (false, false) => (Icon::Ellipsis, say!(t, "portal.assistant.step.stillGoing")),
        (false, true) => (Icon::Ellipsis, say!(t, "portal.assistant.step.notFinished")),
    };
    html! {
        li class="portal-assistant__step" {
            (Symbol { size: 16, class: "portal-assistant__step-icon", ..Symbol::new(icon) })
            span { (translated(t, &step.label)) (state) }
        }
    }
}

/// What the API says to a patient about its tools: what each of them looks for, and what it is doing.
const SAID_BY_THE_API: [Message; 6] = [
    message!("portal.assistant.reach.record"),
    message!("portal.assistant.reach.visits"),
    message!("portal.assistant.reach.bills"),
    message!("portal.assistant.step.record"),
    message!("portal.assistant.step.visits"),
    message!("portal.assistant.step.bills"),
];

/// The same in the language of the page. The API has English only.
///
/// A sentence that is not among them stands as it came. It says what the assistant may look at, and the page must not go on
/// promising the old one when the API has a new one.
pub(crate) fn translated(t: Language, said: &str) -> &str {
    let is_this = |message: &&Message| Language::En.text(**message) == said;
    let message = SAID_BY_THE_API.iter().find(is_this);
    message.map_or(said, |message| t.text(*message))
}

/// Why there is no answer, when nothing has gone wrong.
fn missing(t: Language, turn: &Turn) -> Option<&'static str> {
    let is_empty = turn.answer.is_empty();
    match turn.outcome? {
        // The records come last, so this is not an answer that has come without them.
        Outcome::Stopped if is_empty => Some(say!(t, "portal.assistant.withheld.incomplete")),
        _ if turn.withheld == Some(Withheld::Unsourced) => {
            Some(say!(t, "portal.assistant.withheld.unsourced"))
        }
        Outcome::Completed if is_empty && turn.failures.is_empty() && turn.deferrals.is_empty() => {
            Some(say!(t, "portal.assistant.announce.failed"))
        }
        Outcome::Redirected => Some(say!(t, "portal.assistant.withheld.careTeam")),
        _ => None,
    }
}

/// What went wrong, each thing once. The assistant may have tried the same five times, and somebody who is told so five
/// times knows no more.
fn failures(t: Language, troubles: &[Trouble]) -> Vec<&'static str> {
    let mut sentences = Vec::new();
    for sentence in troubles.iter().map(|trouble| failure(t, trouble)) {
        if !sentences.contains(&sentence) {
            sentences.push(sentence);
        }
    }
    sentences
}

/// What went wrong, in words of ours and with what still works. A code would say nothing to a patient, and what the API
/// says about it is for whoever runs it.
fn failure(t: Language, trouble: &Trouble) -> &'static str {
    match trouble.code.as_str() {
        UNREACHED => say!(t, "portal.assistant.failure.unreachable"),
        UNEXPECTED_DRAFT => say!(t, "portal.assistant.failure.unexpectedDraft"),
        "AGENT_UPSTREAM_UNREACHABLE" => say!(t, "portal.assistant.failure.upstreamUnreachable"),
        "AGENT_QUOTA_EXCEEDED" => say!(t, "portal.assistant.failure.quotaExceeded"),
        // Half a dozen limits have this code, and the words have to be true for each of them.
        "AGENT_TURN_LIMIT" => say!(t, "portal.assistant.failure.turnLimit"),
        "AGENT_SCOPE_DENIED" => say!(t, "portal.assistant.failure.scopeDenied"),
        "AGENT_COMPARTMENT_VIOLATION" => say!(t, "portal.assistant.failure.compartmentViolation"),
        "AGENT_RESPONSE_INVALID" => say!(t, "portal.assistant.failure.responseInvalid"),
        "AGENT_TOOL_FAILED" => say!(t, "portal.assistant.failure.toolFailed"),
        _ => say!(t, "portal.assistant.failure.unknown"),
    }
}

/// Whether the question is still open: there is no answer, or not all of one.
fn is_left_open(turn: &Turn) -> bool {
    let is_whole = !turn.answer.is_empty() && turn.failures.is_empty() && turn.deferrals.is_empty();
    turn.is_over() && !is_whole
}

/// The way to a person. It is the same whatever has happened: a page that sounded different each time would tell somebody
/// how worried to be, and it does not know that.
///
/// It says as well that nobody answers a message at once, and what to do instead. On a phone the notice above the
/// conversation is out of sight by then, and whoever needs help now must not be left with a message to write.
fn care_team(t: Language) -> Html {
    html! {
        div class="portal-assistant__care-team" {
            (Symbol { size: 20, class: "portal-assistant__care-team-icon", ..Symbol::new(Icon::MessageSquare) })
            p class="portal-assistant__care-team-text" {
                (say!(t, "portal.assistant.careTeam.text")) " "
                a href=(MESSAGES) { (say!(t, "portal.assistant.careTeam.link")) } ". "
                (say!(t, "portal.messages.notice.body"))
            }
        }
    }
}

/// What a record is called. A bill has only its day, and the API says that in English and as computers write it.
fn label(t: Language, said: &str) -> Cow<'_, str> {
    let day = said
        .strip_prefix("Bill dated ")
        .and_then(|day| day.parse::<Day>().ok());
    match day {
        Some(day) => say!(
            t,
            "portal.assistant.sources.bill",
            date = format::date(t, day)
        )
        .into(),
        None => said.into(),
    }
}

/// A record that the answer was drawn from, and the way to the section that has it.
///
/// The way never names the record. The portal has no page for a single one, and a link that somebody could change would lead
/// into somebody's record. What stands on no page is named without a link, because one that leads somewhere else is
/// worse than none.
///
/// What the patient or somebody outside of the practice wrote is marked, because the assistant has read it like everything
/// else, and whoever reads the answer is the last one who can tell.
fn source(t: Language, source: &Source) -> Html {
    let health_record = Some((
        "/health-record",
        say!(t, "portal.assistant.destination.healthRecord"),
    ));
    let (name, place) = match source.resource_type.as_str() {
        "Condition" => (say!(t, "portal.assistant.record.condition"), health_record),
        "Medicine" => (say!(t, "portal.assistant.record.medicine"), health_record),
        "Allergy" => (say!(t, "portal.assistant.record.allergy"), health_record),
        "Vaccination" => (
            say!(t, "portal.assistant.record.vaccination"),
            health_record,
        ),
        "Appointment" => (
            say!(t, "portal.assistant.record.appointment"),
            Some((
                "/appointments",
                say!(t, "portal.assistant.destination.appointments"),
            )),
        ),
        "Bill" => (
            say!(t, "portal.assistant.record.bill"),
            Some(("/bills", say!(t, "portal.assistant.destination.bills"))),
        ),
        _ => (say!(t, "portal.assistant.record.other"), None),
    };
    let label = label(t, &source.label);
    html! {
        li class="portal-assistant__source" {
            span {
                @if let Some((address, destination)) = place {
                    (say!(t, "portal.assistant.sources.lineBeforeLink", name = name, label = label)) " "
                    a href=(address) { (say!(t, "portal.assistant.sources.seeIn", destination = destination)) }
                } @else {
                    (say!(t, "portal.assistant.sources.line", name = name, label = label))
                }
            }
            @if source.untrusted {
                // Without the space a screen reader makes one word of the two lines.
                " "
                span class="portal-assistant__source-note" { (say!(t, "portal.assistant.sources.untrusted")) }
            }
        }
    }
}
