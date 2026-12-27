//! The conversations of a patient with their care team, one of them open, and the box to answer in.

use maud::{Html, html};
use openrunic_api_inbox::path::read_message;
use openrunic_api_portal::messages::{Author, MessageAnswer, NewReply, ThreadAnswer};
use openrunic_api_portal::path;
use openrunic_app_core::{
    Answer, Change, Failure, FailureKind, Form, Id, Message, Mistakes, Page, PostForm, Reply,
    Visit, field, name,
};
use openrunic_i18n::{Language, say};
use openrunic_ui::{Badge, BadgeTone, Button, Card, EmptyState, Icon, Symbol, Textarea};
use serde::Deserialize;
use uuid::Uuid;

use crate::sections::MESSAGES;
use crate::words;

/// The most signs that the API takes in one message. What it says about more is for a program.
const LONGEST: usize = 10_000;

/// What somebody writes.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Draft {
    body: String,
}

/// The newest conversation is open until somebody opens another one.
pub(crate) async fn show_first(visit: Visit) -> Answer {
    let t = visit.t;
    let threads: Vec<ThreadAnswer> = visit.get(path::MESSAGES).await?;
    if let Some(open) = threads.first() {
        return Ok(opened(&visit, &threads, open).await);
    }
    let nothing = html! {
        (EmptyState {
            title: say!(t, "portal.messages.empty.title"),
            message: say!(t, "portal.messages.empty.message"),
            icon: Some(Icon::Inbox),
            action: None,
        })
    };
    Ok(page(t, nothing))
}

pub(crate) async fn show(Id(id): Id, visit: Visit) -> Answer {
    let threads: Vec<ThreadAnswer> = visit.get(path::MESSAGES).await?;
    let open = find(&threads, id)?;
    Ok(opened(&visit, &threads, open).await)
}

/// The conversations with this one open. What the practice has said in it is read by that.
async fn opened(visit: &Visit, threads: &[ThreadAnswer], open: &ThreadAnswer) -> Page {
    for message in open.messages.iter().filter(|message| message.unread) {
        visit.seen(&read_message(message.id)).await;
    }
    page(visit.t, conversations(visit.t, threads, open, &blank()))
}

pub(crate) async fn reply(Id(id): Id, change: Change<Draft>) -> Answer<Reply> {
    let t = change.t;
    let draft = &change.values;
    let mut mistakes = Mistakes::default();
    // The API counts the blanks around a message before it takes them away, so it does not get them.
    let body = draft.body.trim();
    let wrong = match body {
        "" => Some(say!(t, "portal.messages.compose.empty")),
        long if long.chars().count() > LONGEST => Some(say!(t, "portal.messages.compose.tooLong")),
        _ => None,
    };
    if let Some(wrong) = wrong {
        mistakes.at(name!(draft.body), wrong);
    } else {
        let reply = NewReply {
            body: body.to_owned(),
        };
        let sent = change
            .post::<MessageAnswer>(&path::replies(id), &reply)
            .await;
        match sent {
            Ok(message) => {
                let message = message.id;
                return change.done(
                    format!("{MESSAGES}/{id}#message-{message}"),
                    Message::done("", say!(t, "portal.messages.compose.sent")),
                );
            }
            // The API has said no, so it is certain that nothing was sent. Why is said in words for the staff.
            Err(refused) if refused.failure().is_some_and(|no| no.kind.is_a_no()) => {
                let words = say!(t, "portal.messages.compose.notSent");
                mistakes.at(name!(draft.body), words);
            }
            Err(unanswered) => mistakes = unanswered,
        }
    }
    let form = change.form(&mistakes).named(FORM);
    let loaded: Answer<Vec<ThreadAnswer>> = change.get(path::MESSAGES).await;
    let (did_load, threads) = (loaded.is_ok(), loaded.unwrap_or_default());
    let body = match find(&threads, id) {
        Ok(open) => conversations(t, &threads, open, &form),
        // What somebody has written must not be lost with the conversation, so the box comes back without it. It does
        // when the session is over by now, too: the page for that would not say that the message may have arrived.
        Err(_) => html! {
            div class="portal-stack" {
                @if !did_load { p class="or-body" { (say!(t, "portal.messages.async.error")) } }
                (Card {
                    title: say!(t, "portal.messages.compose.label"),
                    body: compose(t, id, &form),
                    ..Card::default()
                })
            }
        },
    };
    change.again(&mistakes, page(t, body))
}

/// The id of the box, and the beginning of the ids in it.
const FORM: &str = "compose";

fn blank() -> Form<'static, Draft> {
    static NOTHING: Draft = Draft {
        body: String::new(),
    };
    Form::new(&NOTHING).named(FORM)
}

/// The API gives a patient their own conversations and no others, so one that is not among them does not exist here,
/// whoever has it.
fn find(threads: &[ThreadAnswer], id: Uuid) -> Answer<&ThreadAnswer> {
    let found = threads.iter().find(|thread| thread.id == id);
    found.ok_or_else(|| Failure::new(FailureKind::NotFound))
}

fn page(t: Language, body: Html) -> Page {
    Page {
        description: say!(t, "portal.messages.lede").into(),
        ..Page::new(say!(t, "portal.messages.title"), body)
    }
}

fn conversations(
    t: Language,
    threads: &[ThreadAnswer],
    open: &ThreadAnswer,
    form: &Form<Draft>,
) -> Html {
    html! {
        div class="portal-messages" {
            section class="portal-section" aria-label=(say!(t, "portal.messages.threads.label")) {
                h2 class="or-h3 portal-section__heading" {
                    (say!(t, "portal.messages.threads.heading"))
                }
                ul class="portal-threads" {
                    @for thread in threads {
                        li id={ "thread-" (thread.id) } { (line(t, thread, thread.id == open.id)) }
                    }
                }
            }
            (conversation(t, open, form))
        }
    }
}

fn line(t: Language, thread: &ThreadAnswer, is_open: bool) -> Html {
    let correspondent = thread.correspondent.as_deref();
    let about = say!(
        t,
        "portal.messages.threads.meta",
        correspondent = correspondent.unwrap_or(say!(t, "portal.messages.careTeam")),
        when = words::moment(t, thread.last_message_at)
    );
    html! {
        a class="portal-thread-button" href={ (MESSAGES) "/" (thread.id) }
            aria-current=[is_open.then_some("true")] {
            span class="portal-thread-button__subject" {
                (thread.subject)
                // Whoever looks at the one that is open is reading it.
                @if thread.unread && !is_open {
                    " "
                    (Badge {
                        label: say!(t, "portal.messages.threads.unread"),
                        tone: BadgeTone::Accent,
                        ..Badge::default()
                    })
                }
            }
            " "
            span class="portal-thread-button__meta" { (about) }
        }
    }
}

fn conversation(t: Language, thread: &ThreadAnswer, form: &Form<Draft>) -> Html {
    html! {
        (Card {
            overline: say!(t, "portal.messages.conversation.overline"),
            title: &thread.subject,
            body: html! {
                ul class="portal-conversation" {
                    @for message in &thread.messages { (said(t, message)) }
                }
                @if thread.reply_supported {
                    (compose(t, thread.id, form))
                } @else {
                    (closed(t, form))
                }
            },
            ..Card::default()
        })
    }
}

fn said(t: Language, message: &MessageAnswer) -> Html {
    let author = message.author_name.as_deref();
    let who = say!(
        t,
        "portal.messages.conversation.who",
        author = author.unwrap_or(say!(t, "portal.messages.careTeam")),
        when = words::moment(t, message.sent_at)
    );
    let side = match message.author {
        Author::Patient => "patient",
        Author::CareTeam => "care-team",
    };
    html! {
        li class={ "portal-message portal-message--" (side) } id={ "message-" (message.id) } {
            p class="portal-message__who" { (who) }
            p class="portal-message__body" { (message.body) }
        }
    }
}

/// The box to answer in. That it is not for emergencies stands above it, where somebody reads it before they write.
fn compose(t: Language, thread: Uuid, form: &Form<Draft>) -> Html {
    let title = say!(t, "portal.messages.notice.title");
    let body = field!(form.body);
    html! {
        aside class="portal-notice" aria-label=(title) {
            (Symbol { class: "portal-notice__icon", ..Symbol::new(Icon::TriangleAlert) })
            div class="portal-notice__body" {
                p class="portal-notice__title" { (title) }
                p class="or-small portal-notice__text" { (say!(t, "portal.messages.notice.body")) }
            }
        }
        (PostForm {
            class: "portal-compose",
            kept: true,
            ..PostForm::new(t, form, &format!("{MESSAGES}/{thread}"), html! {
                (Textarea {
                    placeholder: say!(t, "portal.messages.compose.placeholder"),
                    ..body.textarea(say!(t, "portal.messages.compose.label"))
                })
                div class="portal-actions" {
                    (Button {
                        label: say!(t, "portal.messages.compose.send"),
                        icon: Some(Icon::Send),
                        busy: say!(t, "portal.messages.compose.sending"),
                        needs: &body.id,
                        ..Button::default()
                    })
                }
            })
        })
    }
}

/// What stands in the place of the box when the practice has closed the conversation. That can happen while somebody
/// is writing, and then they get their words back, because there is somewhere else to send them.
fn closed(t: Language, form: &Form<Draft>) -> Html {
    let body = field!(form.body);
    let words = Textarea {
        // Whatever was wrong with them, all that anybody can do here is to copy them.
        error: body
            .mistake
            .map_or("", |_| say!(t, "portal.messages.compose.notSent")),
        read_only: true,
        autofocus: body.mistake.is_some(),
        ..body.textarea(say!(t, "portal.messages.compose.label"))
    };
    html! {
        p class="portal-record__meta" { (say!(t, "portal.messages.conversation.closed")) }
        @if !form.values.body.is_empty() {
            // Without an answer it says that nobody knows whether they were sent.
            (form.summary(t))
            div class="portal-compose" { (words) }
        }
    }
}
