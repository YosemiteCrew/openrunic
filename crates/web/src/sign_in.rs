//! The page for signing in: over the sign-in server of the practice, and in development and in a demonstration as
//! one of the people of the demo practice.

use axum::Router;
use axum::routing::get;
use maud::{Html, html};
use openrunic_api_core::{DEMO_STAFF, DemoPerson};
use openrunic_app_core::{
    Answer, Asked, Coming, Entry, FailureKind, Form, Guest, IDLE, Mistakes, Page, Person, PostForm,
    Reason, Reply, SIGN_IN, Settings, TokenForm, WithToken, field, is_same_token, name,
    sign_in_server_address,
};
use openrunic_i18n::say;
use openrunic_ui::{Alert, AlertTone, Button, ButtonVariant, Press, Size};
use serde::Deserialize;

use crate::frame::MAIN;

/// The id of the form with the token, and the beginning of the ids in it.
const FORM: &str = "sign-in";

/// Where the API says who somebody is.
const ME: &str = "/bff/v0/me";

/// What the API says about whoever has a token.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Me {
    /// The API has none for a patient. Without one nobody comes in here, because two people would be the same to us.
    user_id: String,
}

pub(crate) fn pages() -> Router {
    Router::new().route(SIGN_IN, get(show).post(enter))
}

/// The people whose tokens are public. They open nothing but the demo practice, and are not even mentioned where
/// there is none.
fn people(settings: &Settings) -> &'static [DemoPerson] {
    if settings.development || settings.demonstration {
        &DEMO_STAFF
    } else {
        &[]
    }
}

async fn show(guest: Guest, Asked(coming): Asked<Coming>) -> Answer {
    let draft = WithToken {
        next: coming.next,
        ..WithToken::default()
    };
    let form = Form::new(&draft).named(FORM);
    Ok(page(&guest, &form, notice(&guest, coming.reason)))
}

async fn enter(entry: Entry<WithToken>) -> Answer<Reply> {
    let WithToken { token, next } = &entry.values;
    // It looks at all of them and not only up to the right one, so the time it takes says nothing.
    let person = people(entry.settings()).iter().fold(None, |found, person| {
        let is_it = is_same_token(token, person.token);
        is_it.then_some(person).or(found)
    });
    let mut entered = Err(FailureKind::SignedOut);
    if let Some(person) = person {
        let me = entry.get::<Me>(person.token, ME).await;
        let session = me.and_then(|me| {
            let person_there = Person {
                subject: me.user_id,
                display_name: person.name.to_owned(),
            };
            entry.enter(person.token.to_owned(), person_there, next.as_deref())
        });
        entered = session.map_err(|failure| failure.kind);
    }
    let t = entry.t;
    let (mut mistakes, mut notice) = (Mistakes::default(), Html::default());
    match entered {
        Ok(reply) => return Ok(reply),
        Err(FailureKind::SignedOut) => {
            let draft = &entry.values;
            mistakes.at(name!(draft.token), say!(t, "auth.signIn.tokenRejected"));
        }
        // A token is not to blame for an API that does not answer.
        Err(_) => {
            notice = html! {
                (Alert {
                    title: say!(t, "auth.signIn.unavailable.title"),
                    message: say!(t, "auth.signIn.unavailable.body"),
                    ..Alert::new(AlertTone::Danger, say!(t, "common.tone.danger"))
                })
            };
        }
    }
    let form = entry.form(&mistakes).named(FORM);
    entry.again(page(&entry, &form, notice))
}

/// Why somebody is here who was at work a moment ago, or has just tried to sign in. A form without a reason looks like a
/// fault.
fn notice(guest: &Guest, reason: Option<Reason>) -> Html {
    let t = guest.t;
    html! {
        @match reason {
            Some(Reason::Idle) => (Alert {
                title: &say!(t, "auth.signedOut.idle.title", minutes = t.number(IDLE.as_mins())),
                message: say!(t, "auth.signedOut.idle.body"),
                ..Alert::new(AlertTone::Caution, say!(t, "common.tone.caution"))
            }),
            Some(Reason::Expired) => (Alert {
                title: say!(t, "auth.signedOut.expired.title"),
                message: say!(t, "auth.signedOut.expired.body"),
                ..Alert::new(AlertTone::Info, say!(t, "common.tone.info"))
            }),
            Some(Reason::Failed) => (Alert {
                title: say!(t, "auth.signIn.failed.title"),
                message: say!(t, "auth.signIn.failed.body"),
                ..Alert::new(AlertTone::Caution, say!(t, "common.tone.caution"))
            }),
            Some(Reason::Unreachable) => (Alert {
                title: say!(t, "auth.signIn.unreachable.title"),
                message: say!(t, "auth.signIn.unreachable.body"),
                ..Alert::new(AlertTone::Danger, say!(t, "common.tone.danger"))
            }),
            None => {}
        }
    }
}

fn page(guest: &Guest, form: &Form<WithToken>, notice: Html) -> Page {
    let t = guest.t;
    let settings = guest.settings();
    let next = form.values.next.as_deref();
    let minutes = t.number(IDLE.as_mins());
    // It takes the tokens of the demo people alone. Beside the way in of a practice it would refuse everybody who tries.
    let takes_tokens = !people(settings).is_empty() || !settings.has_sign_in_server();
    // Where the server of the practice is the only way in, it is the button of the page.
    let way_in = if takes_tokens {
        "or-auth__sso-link"
    } else {
        "or-btn or-btn--primary or-btn--md"
    };
    let body = html! {
        main class="or-auth" id=(MAIN) tabindex="-1" {
            div class="or-auth__panel" {
                div class="or-auth__intro" {
                    h1 class="or-auth__title" { (say!(t, "auth.signIn.title")) }
                    p class="or-auth__lede" { (say!(t, "auth.signIn.lede", minutes = minutes)) }
                }
                (notice)
                @if takes_tokens { (with_a_token(guest, form)) }
                @if settings.has_sign_in_server() {
                    div class="or-auth__sso" {
                        a class=(way_in) href=(sign_in_server_address(next)) data-plain {
                            (say!(t, "auth.signIn.provider"))
                        }
                        p class="or-auth__lede" { (say!(t, "auth.signIn.providerLede")) }
                    }
                }
                (as_one_of_the_people(guest, next))
            }
        }
    };
    Page::new(say!(t, "auth.page.title"), body)
}

fn with_a_token(guest: &Guest, form: &Form<'_, WithToken>) -> Html {
    let t = guest.t;
    let words = TokenForm {
        class: "or-auth__form",
        label: say!(t, "auth.signIn.tokenLabel"),
        hint: say!(t, "auth.signIn.tokenHint"),
        submit: say!(t, "auth.signIn.submit"),
        busy: say!(t, "auth.signIn.submitting"),
    };
    words.draw(t, form)
}

fn as_one_of_the_people(guest: &Guest, next: Option<&str>) -> Html {
    let t = guest.t;
    let people = people(guest.settings());
    let (heading, lede) = if guest.settings().demonstration {
        (
            say!(t, "auth.signIn.demoHeading"),
            say!(t, "auth.signIn.demoLede"),
        )
    } else {
        (
            say!(t, "auth.signIn.developmentHeading"),
            say!(t, "auth.signIn.developmentLede"),
        )
    };
    let draft = WithToken {
        next: next.map(str::to_owned),
        ..WithToken::default()
    };
    let form = Form::new(&draft).named("demo");
    html! {
        @if !people.is_empty() {
            (PostForm {
                plain: true,
                ..PostForm::new(t, &form, SIGN_IN, html! {
                    fieldset class="or-auth__demo" {
                        legend class="or-auth__demo-legend" { (heading) }
                        p class="or-auth__lede" { (lede) }
                        (field!(form.next).hidden())
                        div class="or-auth__demo-list" {
                            @for person in people {
                                (Button {
                                    label: &format!("{} ({})", person.name, person.role),
                                    variant: ButtonVariant::Secondary,
                                    size: Size::Small,
                                    press: Press::SubmitAs { name: "token", value: person.token },
                                    ..Button::default()
                                })
                            }
                        }
                    }
                })
            })
        }
    }
}
