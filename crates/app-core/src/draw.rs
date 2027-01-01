//! What stands on every page of both apps, whatever the page is about: the head, the link past the
//! navigation, the state of the connection, the message about what was just done, and the clock that
//! signs out an empty room.

use maud::{DOCTYPE, Html, html};
use openrunic_i18n::{Language, counted, say};
use openrunic_ui::{Button, ButtonVariant, Card, FOLDER, Icon, Press, Size, Toast, ToastTone};

use crate::address::{Reason, sign_in};
use crate::failure::{Failure, FailureKind};
use crate::form::{Form, PostForm};
use crate::kept::KEPT;
use crate::page::{Answer, Message, Page, Tone};
use crate::serve::Server;
use crate::session::IDLE;
use crate::signing;
use crate::visit::Visit;

/// For how many seconds a message stays that has nothing to press in it.
const READ_IN: u32 = 5;

/// The same for one that leads somewhere: as long as a session without anybody there. It needs a number, because
/// the program in the browser takes a message without one away as soon as it hears what is wrong with the next form.
const WAITS_FOR: u32 = 15 * 60;

/// The whole document around the body of a page.
pub(crate) fn document(
    server: &Server,
    t: Language,
    page: &Page,
    message: Option<&Message>,
    visit: Option<&Visit>,
) -> Html {
    let public = page.public.as_ref();
    let t = public.map_or(t, |public| public.language);
    let tab = if page.tab.is_empty() {
        &page.title
    } else {
        &page.tab
    };
    let title = public.map_or_else(|| (server.app.tab)(t, tab), |public| public.title.clone());
    let description = match public {
        Some(public) => &public.description,
        None if page.for_patients => say!(t, "portal.app.description"),
        None => say!(t, "shell.metaDescription"),
    };
    // Somebody who looks for a practice must not find a chart, and not a demonstration either.
    let may_be_found = public.is_some() && !server.settings.demonstration;
    let here = say!(t, "downtime.failed.thisScreen");
    html! {
        (DOCTYPE)
        html lang=(t.tag()) {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { (title) }
                meta name="description" content=(description);
                meta name="application-name" content="openrunic";
                @if !may_be_found { meta name="robots" content="noindex, nofollow"; }
                meta name="theme-color" content="#f5efe6";
                link rel="stylesheet" href={ (FOLDER) (server.style) };
                script type="module" src={ (FOLDER) (openrunic_client_files::SCRIPT.name) } {}
                @if let Some(head) = public.and_then(|public| public.head.as_ref()) { (head) }
            }
            body data-wait=(say!(t, "common.loading", subject = here)) {
                a class="or-skip-link" href={ "#" (server.app.main) } {
                    (say!(t, "shell.skipToContent"))
                }
                (connection(t, page.for_patients))
                // It is there without a message as well: a screen reader only says what is put into
                // something that it knows already.
                div class="or-messages" id="messages" aria-live="polite" {
                    @if let Some(message) = message { (said(t, message)) }
                }
                (page.body)
                @if let Some(visit) = visit {
                    form id="idle" method="post" action=(signing::SIGN_OUT)
                        data-idle=(IDLE.as_secs()) data-present=(signing::PRESENT) data-who=(visit.person.subject)
                        data-ends=((visit.ends - visit.now).as_secs()) {
                        input type="hidden" name="reason" value="idle";
                        input type="hidden" name="who" value=(visit.person.subject);
                    }
                }
            }
        }
    }
}

/// The banner for when this server or the API is gone. The program in the browser asks every few
/// seconds and shows one of its texts, which have to be on the page before there is no server to ask
/// for them. The third and the fourth are for a change that was sent and got no answer, and for one that was refused, or
/// led to a question, after whoever sent it had gone on. They read it on the next page, so neither says that what they
/// typed is still there. The fifth is for a page that stays, with everything that was typed on it, although another one
/// has come.
fn connection(t: Language, for_patients: bool) -> Html {
    let (offline, degraded) = if for_patients {
        (
            [
                say!(t, "downtime.patients.offline.title"),
                say!(t, "downtime.patients.offline.detail"),
                say!(t, "downtime.patients.offline.action"),
            ],
            [
                say!(t, "downtime.patients.degraded.title"),
                say!(t, "downtime.patients.degraded.detail"),
                say!(t, "downtime.patients.degraded.action"),
            ],
        )
    } else {
        (
            [
                say!(t, "downtime.offline.title"),
                say!(t, "downtime.offline.detail"),
                say!(t, "downtime.offline.action"),
            ],
            [
                say!(t, "downtime.degraded.title"),
                say!(t, "downtime.degraded.detail"),
                say!(t, "downtime.degraded.action"),
            ],
        )
    };
    let unanswered = [
        say!(t, "common.unanswered.title"),
        say!(t, "downtime.unanswered.detail"),
        "",
    ];
    let unfinished = [
        say!(t, "downtime.unfinished.title"),
        say!(t, "downtime.unfinished.detail"),
        "",
    ];
    let held_back = [
        say!(t, "downtime.heldBack.title"),
        say!(t, "downtime.heldBack.detail"),
        "",
    ];
    let states = [
        ("offline", offline),
        ("degraded", degraded),
        ("unanswered", unanswered),
        ("unfinished", unfinished),
        ("held-back", held_back),
    ];
    html! {
        div class="or-connection" id="connection" role="alert" data-connection=(signing::HEALTH) {
            @for (state, [title, detail, action]) in states {
                template data-state=(state) {
                    div class="or-connection__body" {
                        p class="or-connection__title" { (title) }
                        p class="or-connection__detail" { (detail) }
                        @if !action.is_empty() { p class="or-connection__action" { (action) } }
                    }
                    button class="or-connection__check" type="button" data-check {
                        (say!(t, "downtime.checkAgain"))
                    }
                }
            }
        }
    }
}

fn said(t: Language, message: &Message) -> Html {
    let (tone, tone_label) = match message.tone {
        Tone::Success => (ToastTone::Success, say!(t, "common.tone.success")),
        Tone::Info => (ToastTone::Info, say!(t, "common.tone.info")),
        Tone::Danger => (ToastTone::Danger, say!(t, "common.tone.danger")),
    };
    let button = |label, press| Button {
        label,
        variant: ButtonVariant::Inverse,
        size: Size::Small,
        press,
        ..Button::default()
    };
    let link = message.link.as_ref();
    let link = link.map(|link| html! { (button(&link.label, Press::Open(&link.address))) });
    let undo = message.undo.as_ref().map(|undo| {
        let body = html! {
            @for (name, value) in &undo.fields { input type="hidden" name=(name) value=(value); }
            (button(&undo.label, Press::Submit))
        };
        let form = Form::new(&()).named("undo");
        html! { (PostForm::new(t, &form, &undo.address, body)) }
    });
    let action = undo.or(link);
    html! {
        (Toast {
            title: &message.title,
            message: &message.text,
            dismiss_after: Some(action.as_ref().map_or(READ_IN, |_| WAITS_FOR)),
            action,
            close: say!(t, "common.dismiss"),
            id: "message",
            ..Toast::new(tone, tone_label)
        })
    }
}

/// How somebody can try once more.
pub(crate) enum Again<'a> {
    /// By opening this address.
    Open(&'a str),
    /// By sending the form with this id.
    Send(&'a str),
}

/// Something that was asked for, or what stands in its place. Without a session there is no page either.
pub(crate) fn part<T>(
    t: Language,
    subject: &str,
    answer: Answer<T>,
    draw: impl FnOnce(T) -> Html,
    how: Option<&Again>,
) -> Answer<Html> {
    match answer {
        Ok(found) => Ok(draw(found)),
        Err(failure) if failure.kind == FailureKind::SignedOut => Err(failure),
        Err(failure) => Ok(self::failure(t, &failure, subject, how)),
    }
}

/// What stands in the place of `subject` when it did not come.
pub(crate) fn failure(t: Language, failure: &Failure, subject: &str, how: Option<&Again>) -> Html {
    let (title, text) = failure.explained(t, subject);
    html! {
        (Card {
            class: "or-error-state",
            body: html! {
                div class="or-error-state__body" role="alert" {
                    // It can stand right below the heading of the page, and a level must not be left out.
                    h2 class="or-h3" { (title) }
                    p class="or-body" { (text) }
                    (request(t, failure))
                }
                (again(t, failure, how))
            },
            ..Card::default()
        })
    }
}

/// What the entries of a list belong to, which decides who can open them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closed {
    /// Charts: visits, notes, results, orders, tasks, forms.
    Charts,
    /// Accounts: claims, statements, payments, coverage.
    Accounts,
}

/// Below a list that was asked for without what is closed to whoever looks at it: how much that is, and who can open it.
/// There is nothing to say when the list is whole.
///
/// ```
/// # use openrunic_app_core::{Closed, closed};
/// # use openrunic_i18n::Language;
/// let line = closed(Language::En, Closed::Charts, 2).into_string();
/// assert!(line.contains("2 more entries are in charts that are closed to you"));
/// assert_eq!(closed(Language::En, Closed::Charts, 0).into_string(), "");
/// ```
#[must_use]
pub fn closed(t: Language, what: Closed, count: u64) -> Html {
    let (many, who) = match what {
        Closed::Charts => (
            counted!(
                t,
                "common.closed.charts.one",
                "common.closed.charts.other",
                count
            ),
            say!(t, "common.closed.charts.who"),
        ),
        Closed::Accounts => (
            counted!(
                t,
                "common.closed.accounts.one",
                "common.closed.accounts.other",
                count
            ),
            say!(t, "common.closed.accounts.who"),
        ),
    };
    html! {
        @if count > 0 { p class="or-caption" { strong { (many) } " " (who) } }
    }
}

/// The page when there is nothing else to show.
pub(crate) fn failed(t: Language, failure: &Failure, address: Option<&str>) -> Page {
    let subject = failure.subject.as_deref();
    let subject = subject.unwrap_or(say!(t, "downtime.failed.thisScreen"));
    let (title, text) = failure.explained(t, subject);
    let body = html! {
        div class="or-failed" role="alert" {
            p class="or-body" { (text) }
            (request(t, failure))
            (again(t, failure, address.map(Again::Open).as_ref()))
        }
    };
    Page {
        failure: Some(failure.clone()),
        again: address.filter(|_| failure.may_pass()).map(str::to_owned),
        ..Page::new(title, body)
    }
}

/// The number that whoever reads the log of the API needs.
pub(crate) fn request(t: Language, failure: &Failure) -> Html {
    html! {
        @if let Some(request) = &failure.request {
            p class="or-caption or-error-state__meta" {
                (say!(t, "common.requestId")) " " span class="or-mono" { (request) }
            }
        }
    }
}

/// The way to try once more, where that can help.
fn again(t: Language, failure: &Failure, how: Option<&Again>) -> Html {
    let Some(how) = how.filter(|_| failure.may_pass()) else {
        return Html::default();
    };
    let (press, form) = match how {
        Again::Open(address) => (Press::Open(address), ""),
        Again::Send(form) => (Press::Submit, *form),
    };
    html! {
        (Button {
            label: say!(t, "common.tryAgain"),
            variant: ButtonVariant::Secondary,
            icon: Some(Icon::RotateCcw),
            press,
            form,
            ..Button::default()
        })
    }
}

/// Why a page keeps what somebody has typed.
pub(crate) enum Keeps<'a> {
    /// Their session is over.
    SignedOut,
    /// Somebody else has signed in since.
    ForSomebodyElse,
    /// It was not saved, and sending it again may help.
    Unsaved(&'a Failure),
    /// Nobody knows whether it was saved. Sending it again brings the form back and saves nothing a second time.
    Unsure(&'a Failure),
}

/// The page that has everything somebody has typed, and shows none of it: whoever comes to this screen next may not be
/// allowed to read it.
///
/// Signing in happens beside it, because this page is the only place where the text is.
pub(crate) fn kept(t: Language, action: &str, closed: &str, why: &Keeps<'_>) -> Page {
    let failed = |failure: &Failure| {
        failure
            .explained(t, say!(t, "downtime.failed.thisScreen"))
            .0
    };
    let (title, text) = match why {
        Keeps::SignedOut => (
            say!(t, "auth.signedOut.expired.title"),
            say!(t, "auth.signedOut.kept.body"),
        ),
        Keeps::ForSomebodyElse => (
            say!(t, "auth.signedOut.kept.other.title"),
            say!(t, "auth.signedOut.kept.other.body"),
        ),
        Keeps::Unsaved(failure) => (failed(failure), say!(t, "auth.signedOut.kept.unsaved.body")),
        Keeps::Unsure(failure) => (failed(failure), say!(t, "auth.signedOut.kept.unsure.body")),
    };
    let label = match why {
        Keeps::Unsure(_) => say!(t, "auth.signedOut.kept.open"),
        _ => say!(t, "auth.signedOut.kept.send"),
    };
    let fields = html! {
        input type="hidden" name=(KEPT) value=(closed) data-keeps;
        (Button {
            label,
            variant: ButtonVariant::Secondary,
            ..Button::default()
        })
    };
    let form = Form::new(&()).named("kept");
    let body = html! {
        div class="or-failed" role="alert" {
            p class="or-body" { (text) }
            @if let Keeps::Unsaved(failure) | Keeps::Unsure(failure) = why { (request(t, failure)) }
        }
        @if let Keeps::SignedOut = why {
            p class="or-body" {
                a href=(sign_in(None, Some(Reason::Expired))) target="_blank" {
                    (say!(t, "auth.signedOut.kept.signIn"))
                }
            }
        }
        (PostForm::new(t, &form, action, fields))
    };
    Page::new(title, body)
}

/// The page when drawing one broke.
pub(crate) fn broken(t: Language, main: &str, reference: &str) -> Page {
    let area = say!(t, "downtime.failed.thisScreen");
    let body = html! {
        p { (say!(t, "downtime.failed.reassurance")) }
        p { (say!(t, "downtime.failed.next")) }
        p class="or-alone__reference" {
            (say!(t, "downtime.failed.reference", reference = reference))
        }
    };
    let page = Page {
        // The heading gets its first capital from the stylesheet, and the tab has none.
        tab: say!(t, "common.error.unknown.title").to_owned(),
        ..Page::new(say!(t, "downtime.failed.title", area = area), body)
    };
    alone(main, page)
}

/// A page without the app around it, for whoever is not signed in or when the app is what broke. It has a
/// heading then, and a place for the link past the navigation to lead to.
pub(crate) fn alone(main: &str, page: Page) -> Page {
    let body = html! {
        main id=(main) class="or-alone" tabindex="-1" {
            h1 class="or-alone__title" { (page.title) }
            (page.body)
        }
    };
    Page { body, ..page }
}

/// Six letters and digits that somebody can read out on the telephone, to find the line in the log. They are
/// random and not counted, so two servers do not give the same ones to two different things.
pub(crate) fn reference() -> String {
    const SIGNS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut random = [0; 6];
    // Without random numbers nothing here works, and a reference is the last thing that matters then.
    let _ = aws_lc_rs::rand::fill(&mut random);
    let sign = |number: &u8| SIGNS.get(usize::from(number % 32)).copied().map(char::from);
    random.iter().filter_map(sign).collect()
}
