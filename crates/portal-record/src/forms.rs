//! The forms of a patient: those they can go on with, and those that the practice has.

use maud::{Html, html};
use openrunic_api_portal::forms::{FormAnswer, FormProgress};
use openrunic_api_portal::path;
use openrunic_app_core::{Answer, Page, Visit};
use openrunic_i18n::{Language, say};
use openrunic_ui::{Badge, BadgeTone, Button, Card, EmptyState, Icon, Press};
use uuid::Uuid;

pub(crate) const FORMS: &str = "/forms";

/// Where a form is answered.
pub(crate) fn address(form: Uuid) -> String {
    format!("{FORMS}/{form}")
}

pub(crate) async fn show(visit: Visit) -> Answer {
    let t = visit.t;
    let forms: Vec<FormAnswer> = visit.get(path::FORMS).await?;
    let body = html! {
        @if forms.is_empty() {
            (EmptyState {
                title: say!(t, "portal.forms.empty.title"),
                message: say!(t, "portal.forms.empty.message"),
                icon: Some(Icon::ClipboardList),
                action: None,
            })
        } @else {
            div class="portal-stack" {
                @for form in &forms { (one(t, form)) }
            }
        }
    };
    Ok(page(t, body))
}

/// A page of this section. All of them have the same heading, and the form that is open says its name below it.
pub(crate) fn page(t: Language, body: Html) -> Page {
    Page {
        description: say!(t, "portal.forms.lede").into(),
        ..Page::new(say!(t, "portal.forms.title"), body)
    }
}

/// A form as one of several. It leads somewhere only when the API says that the patient can go on with it: a button that
/// has to fail costs somebody who is ill their patience.
fn one(t: Language, form: &FormAnswer) -> Html {
    let due = form.due_on.map(|day| t.long_date(*day));
    let due = due.map(|date| say!(t, "portal.forms.neededBy", date = date));
    let due = due.unwrap_or_else(|| say!(t, "portal.forms.noDueDate").to_owned());
    let (tone, status) = match form.status {
        FormProgress::NotStarted => (
            BadgeTone::Neutral,
            say!(t, "portal.forms.status.notStarted"),
        ),
        FormProgress::InProgress => (
            BadgeTone::Neutral,
            say!(t, "portal.forms.status.inProgress"),
        ),
        FormProgress::Submitted => (BadgeTone::Success, say!(t, "portal.forms.status.submitted")),
    };
    let open = if form.status == FormProgress::NotStarted {
        say!(t, "portal.forms.open")
    } else {
        say!(t, "portal.forms.continue")
    };
    html! {
        (Card {
            overline: &due,
            title: &form.title,
            body: html! {
                @if !form.purpose.is_empty() { p class="or-body" { (form.purpose) } }
                p class="portal-record__meta" {
                    (Badge { label: status, tone, ..Badge::default() })
                }
                @if form.editable {
                    div class="portal-actions" {
                        (Button {
                            label: open,
                            icon: Some(Icon::ClipboardList),
                            press: Press::Open(&address(form.id)),
                            ..Button::default()
                        })
                    }
                }
            },
            ..Card::default()
        })
    }
}
