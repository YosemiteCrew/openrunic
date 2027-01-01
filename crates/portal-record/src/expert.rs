//! The workspace for an expert from outside of the practice: their details, their engagements, and what was paid to them.
//!
//! Nothing stands behind it yet. The API has no table and no route for it, so every part keeps its place and says that there
//! is nothing in it. The field for a deliverable is a real form all the same, and what it answers is true: nothing was sent.

use maud::{Html, html};
use openrunic_app_core::{
    Answer, Change, Form, Mistakes, Page, PostForm, Reply, Visit, field, name,
};
use openrunic_i18n::{Language, say};
use openrunic_ui::{Alert, AlertTone, Button, Card, Input};
use serde::Deserialize;

pub(crate) const EXPERT: &str = "/expert";

/// The id of the form, and the beginning of the ids in it.
const FORM: &str = "deliverable";

/// What somebody has delivered, or how long they have worked.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Draft {
    entry: String,
}

pub(crate) async fn show(visit: Visit) -> Answer {
    Ok(page(visit.t, &Form::new(&Draft::default()).named(FORM)))
}

pub(crate) async fn submit(change: Change<Draft>) -> Answer<Reply> {
    let t = change.t;
    let draft = &change.values;
    let mut mistakes = Mistakes::default();
    let why = if draft.entry.trim().is_empty() {
        say!(t, "portal.expert.deliverables.missing")
    } else {
        say!(t, "portal.expert.deliverables.notSent")
    };
    mistakes.at(name!(draft.entry), why);
    let form = change.form(&mistakes).named(FORM);
    change.again(&mistakes, page(t, &form))
}

fn page(t: Language, form: &Form<Draft>) -> Page {
    let entry = field!(form.entry);
    let deliverables = html! {
        h3 { (say!(t, "portal.expert.deliverables.title")) }
        (PostForm {
            class: "expert-form",
            ..PostForm::new(t, form, EXPERT, html! {
                (Input {
                    required: true,
                    ..entry.input(say!(t, "portal.expert.deliverables.label"))
                })
                (Button {
                    label: say!(t, "portal.expert.deliverables.submit"),
                    ..Button::default()
                })
            })
        })
    };
    let body = html! {
        div class="portal-stack" {
            (Alert {
                title: say!(t, "common.error.notBuilt.title"),
                message: say!(t, "portal.expert.notBuilt"),
                ..Alert::new(AlertTone::Caution, say!(t, "common.tone.caution"))
            })
            section aria-labelledby="expert-profile-title" {
                h2 id="expert-profile-title" { (say!(t, "portal.expert.profile.title")) }
                p { (say!(t, "portal.expert.profile.help")) }
                (nothing(say!(t, "portal.expert.profile.none"), Html::default()))
            }
            section aria-labelledby="expert-engagements-title" {
                h2 id="expert-engagements-title" { (say!(t, "portal.expert.engagements.title")) }
                (nothing(say!(t, "portal.expert.engagements.none"), deliverables))
            }
            section aria-labelledby="expert-transfers-title" {
                h2 id="expert-transfers-title" { (say!(t, "portal.expert.transfers.title")) }
                p { (say!(t, "portal.expert.transfers.help")) }
                (nothing(say!(t, "portal.expert.transfers.none"), Html::default()))
            }
        }
    };
    Page {
        description: say!(t, "portal.expert.lede").into(),
        ..Page::new(say!(t, "portal.expert.title"), body)
    }
}

/// The place of a part that has nothing in it.
fn nothing(none: &str, more: Html) -> Html {
    html! {
        (Card {
            body: html! {
                p class="or-body" { (none) }
                (more)
            },
            ..Card::default()
        })
    }
}
