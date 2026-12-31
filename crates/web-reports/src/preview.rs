//! A form as it will look to whoever fills it in. Nothing can be typed into it.

use maud::{Html, html};
use openrunic_app_core::{Form, field};
use openrunic_i18n::{Language, say};
use openrunic_ui::{Card, Input};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::builder::shown_when;
use crate::fields::{self, Field};
use crate::forms::{FORMS, Open, kept, show_button};

/// Where a form is filled in, which decides how close together its fields are.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Surface {
    #[default]
    Portal,
    Staff,
}

/// What the form with this choice sends.
#[derive(Default)]
struct Choice {
    preview: Surface,
}

impl Surface {
    /// The choice as a field that nobody sees, so that another form on the page does not lose it.
    pub(crate) fn kept(self) -> Html {
        let choice = Choice { preview: self };
        let form = Form::new(&choice);
        field!(form.preview).hidden()
    }
}

pub(crate) fn card(t: Language, open: &Open, surface: Surface) -> Html {
    let all = fields::of(&open.version.definition);
    let choice = Choice { preview: surface };
    let form = Form::new(&choice).named("surface");
    let surfaces = [
        (Surface::Portal, say!(t, "admin.forms.surface.portal")),
        (Surface::Staff, say!(t, "admin.forms.surface.staff")),
    ];
    let look = match surface {
        Surface::Portal => "or-preview or-preview--portal",
        Surface::Staff => "or-preview or-preview--staff",
    };
    html! {
        (Card {
            title: &say!(t, "admin.forms.previewTitle", name = open.version.title),
            body: html! {
                form method="get" action=(FORMS) data-live class="or-builder__preview-switch" {
                    (kept(&open.address()))
                    (field!(form.preview).select(say!(t, "admin.forms.renderedAs"), surfaces))
                    (show_button(say!(t, "admin.forms.renderedAs.show")))
                }
                div class=(look) {
                    @for section in fields::sections(all).iter().filter(|section| !section.fields.is_empty()) {
                        section class="or-preview__section" {
                            @if let Some(heading) = section.heading { h3 class="or-h3" { (heading.label()) } }
                            @for field in &section.fields { (asked(t, *field, all)) }
                        }
                    }
                }
            },
            ..Card::default()
        })
    }
}

/// One question. Of a group, what is asked in each repetition.
fn asked(t: Language, field: Field<'_>, all: &[Value]) -> Html {
    let label = if field.is_required() {
        say!(t, "admin.forms.fieldLabelRequired", label = field.label())
    } else {
        field.label().to_owned()
    };
    let choices: Vec<_> = field
        .choices()
        .into_iter()
        .map(|choice| choice.label)
        .collect();
    html! {
        div class="or-preview__field" {
            @if field.takes_answer() {
                (Input {
                    label: &label,
                    id: &format!("preview-{}", field.key()),
                    hint: field.help(),
                    placeholder: &choices.join(" / "),
                    read_only: true,
                    ..Input::default()
                })
            } @else {
                p class="or-body" { strong { (label) } " " (field.words()) }
                @for child in field.children() { (asked(t, Field(child), all)) }
            }
            (shown_when(t, field, all))
        }
    }
}
