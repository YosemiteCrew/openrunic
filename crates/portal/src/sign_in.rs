//! The page for signing in, with the token that the care team has given somebody.

use axum::Router;
use axum::routing::get;
use maud::{Html, html};
use openrunic_api_core::DEMO_PATIENT;
use openrunic_api_portal::{path::PATIENT, patient::PatientAnswer};
use openrunic_app_core::{
    Answer, Asked, Coming, Entry, FailureKind, Form, Guest, Mistakes, Page, Person, PostForm,
    Reason, Reply, SIGN_IN, TokenForm, WithToken, field, name,
};
use openrunic_i18n::say;
use openrunic_ui::{Button, ButtonVariant, Press};

use crate::frame::MAIN;

/// The id of the form with the token, and the beginning of the ids in it.
const FORM: &str = "sign-in";

/// The id of the heading, which is the name of the panel below it.
const TITLE: &str = "portal-sign-in-title";

pub(crate) fn pages() -> Router {
    Router::new().route(SIGN_IN, get(show).post(enter))
}

async fn show(guest: Guest, Asked(coming): Asked<Coming>) -> Answer {
    let draft = WithToken {
        next: coming.next,
        ..WithToken::default()
    };
    let form = Form::new(&draft).named(FORM);
    let t = guest.t;
    let reason = coming.reason.map(|reason| match reason {
        Reason::Idle => say!(t, "portal.auth.idle"),
        Reason::Expired => say!(t, "portal.auth.expired"),
        // The portal has no way in over a sign-in server. Whoever adds one has something to say already.
        Reason::Failed | Reason::Unreachable => say!(t, "portal.auth.unavailable"),
    });
    Ok(page(&guest, &form, reason, false))
}

/// Asks the API whose token it is. This server knows no tokens itself, and lets nobody in whom the API does not.
async fn enter(entry: Entry<WithToken>) -> Answer<Reply> {
    let WithToken { token, next } = &entry.values;
    // Whoever copies it from a letter or a message often takes a blank along, and that is no part of it.
    let token = token.trim();
    // No token has a sign in it that cannot stand in the head of a request, so there is nothing to ask about it.
    let can_be_one = !token.is_empty() && token.bytes().all(|sign| sign.is_ascii_graphic());
    let patient = if can_be_one {
        let patient = entry.get::<PatientAnswer>(token, PATIENT).await;
        patient.map_err(|failure| failure.kind)
    } else {
        Err(FailureKind::SignedOut)
    };
    let entered = patient.and_then(|patient| {
        let person = Person {
            subject: patient.id.to_string(),
            display_name: patient.name,
        };
        let entered = entry.enter(token.to_owned(), person, next.as_deref());
        entered.map_err(|failure| failure.kind)
    });
    let mut mistakes = Mistakes::default();
    let is_down = match entered {
        Ok(reply) => return Ok(reply),
        // Whoever works at the practice has a token as well, and it is refused here because it is nobody's record.
        Err(FailureKind::SignedOut | FailureKind::Forbidden) => {
            let draft = &entry.values;
            mistakes.at(name!(draft.token), say!(entry.t, "portal.auth.rejected"));
            false
        }
        // A token is not to blame for an API that does not answer.
        Err(_) => true,
    };
    let form = entry.form(&mistakes).named(FORM);
    entry.again(page(&entry, &form, None, is_down))
}

fn page(guest: &Guest, form: &Form<WithToken>, reason: Option<&str>, is_down: bool) -> Page {
    let t = guest.t;
    let body = html! {
        main class="portal-sign-in" id=(MAIN) tabindex="-1" {
            section class="portal-sign-in__panel" aria-labelledby=(TITLE) {
                p class="or-overline" { (say!(t, "portal.auth.overline")) }
                h1 class="or-h1" id=(TITLE) { (say!(t, "portal.auth.title")) }
                p class="or-body" { (say!(t, "portal.auth.lede")) }
                // Why somebody is here who was reading a moment ago. A form without a reason looks like a fault.
                @if let Some(reason) = reason {
                    p class="portal-sign-in__notice" { output { (reason) } }
                }
                (with_a_token(guest, form))
                @if is_down {
                    // The page starts with it so that it is read out: a page that is new announces nothing by itself.
                    p class="portal-sign-in__error" role="alert" tabindex="-1" autofocus {
                        (say!(t, "portal.auth.unavailable"))
                    }
                }
                (as_the_demo_patient(guest, form.values.next.as_deref()))
            }
        }
    };
    Page {
        for_patients: true,
        ..Page::new(say!(t, "portal.auth.page.title"), body)
    }
}

fn with_a_token(guest: &Guest, form: &Form<'_, WithToken>) -> Html {
    let t = guest.t;
    let words = TokenForm {
        hint: say!(t, "portal.auth.tokenHint"),
        label: say!(t, "portal.auth.tokenLabel"),
        busy: say!(t, "portal.auth.signingIn"),
        submit: say!(t, "portal.auth.submit"),
        class: "portal-sign-in__form",
    };
    words.draw(t, form)
}

/// The patient of the demo practice, whose token is public. It opens nothing else, and is not even mentioned where
/// there is no such practice.
fn as_the_demo_patient(guest: &Guest, next: Option<&str>) -> Html {
    let t = guest.t;
    let settings = guest.settings();
    let (lede, label) = if settings.demonstration {
        (
            say!(t, "portal.auth.demonstrationLede"),
            say!(
                t,
                "portal.auth.demonstrationAction",
                name = DEMO_PATIENT.name
            ),
        )
    } else if settings.development {
        (
            say!(t, "portal.auth.developmentLede"),
            say!(t, "portal.auth.developmentAction").to_owned(),
        )
    } else {
        return Html::default();
    };
    let draft = WithToken {
        next: next.map(str::to_owned),
        ..WithToken::default()
    };
    let form = Form::new(&draft).named("demo");
    html! {
        div class="portal-sign-in__development" {
            p class="or-small" { (lede) }
            (PostForm {
                plain: true,
                ..PostForm::new(t, &form, SIGN_IN, html! {
                    (field!(form.next).hidden())
                    (Button {
                        label: &label,
                        variant: ButtonVariant::Secondary,
                        press: Press::SubmitAs { name: "token", value: DEMO_PATIENT.token },
                        full_width: true,
                        ..Button::default()
                    })
                })
            })
        }
    }
}
