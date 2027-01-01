//! What stands around every page: whose record it is, the sections, the heading, and what to do in an emergency.

use maud::{Html, html};
use openrunic_api_assistant::{path::TOOLS, tools::ToolsAnswer};
use openrunic_api_portal::{path::PATIENT, patient::PatientAnswer};
use openrunic_app_core::{Failure, FailureKind, Form, Page, PostForm, SIGN_OUT, Visit};
use openrunic_i18n::{Language, say};
use openrunic_ui::{Button, ButtonVariant, EmptyState, Icon, Press, Symbol};

use crate::sections::{self, Section, Shown};

/// The id of the element with the page in it.
pub(crate) const MAIN: &str = "portal-main";

pub(crate) async fn around(visit: &Visit, page: Page) -> Page {
    let t = visit.t;
    let failure = page.failure.as_ref();
    let is_missing = failure.is_some_and(|failure| failure.kind == FailureKind::NotFound);
    // A practice without an assistant has no section for one, and its address is like any other that leads nowhere.
    let here = sections::at(&visit.path)
        .filter(|section| !(is_missing && section.shown == Shown::WithAssistant));
    let page = match &page.failure {
        Some(failure) => failed(t, here, failure, page.again.as_deref()),
        None => page,
    };
    let mut connects = Vec::new();
    let body = if here.is_some_and(|section| section.shown == Shown::Apart) {
        html! {
            main class="expert-portal" id=(MAIN) tabindex="-1" {
                (heading(t, here, &page))
                (page.body)
            }
        }
    } else {
        // The portal is of use without either of them, so a name or an assistant that does not come takes nothing else
        // with it. That the API did not answer is in the log.
        let (patient, tools) = tokio::join!(
            visit.get::<PatientAnswer>(PATIENT),
            visit.get::<ToolsAnswer>(TOOLS),
        );
        let tools = tools.ok();
        if let Some(tools) = &tools {
            // Only the page of the assistant speaks to them. Every page names them, because the browser keeps the rules
            // of the first one it has loaded for all that the program shows after it.
            let reads = visit.settings().voice.as_ref();
            let writes = tools.dictation.as_ref();
            connects.extend(reads.map(|service| service.endpoint.clone()));
            connects.extend(writes.map(|service| service.endpoint.clone()));
        }
        html! {
            div class="portal" {
                (masthead(t, patient.ok().as_ref()))
                (navigation(t, here, tools.is_some()))
                main class="portal__main" id=(MAIN) tabindex="-1" {
                    (heading(t, here, &page))
                    @if let (Some(here), Some(tools)) = (here, &tools) { (help(t, here, tools)) }
                    (page.body)
                }
                footer class="portal__footer" {
                    p class="or-small portal__footer-text" { (say!(t, "portal.footer.whatThisIs")) }
                    p class="or-small portal__footer-text" { (say!(t, "portal.footer.emergency")) }
                }
            }
        }
    };
    Page {
        body,
        connects,
        for_patients: true,
        ..page
    }
}

/// The name is that of the patient, and not of whoever has signed in: somebody may be here for a child or a parent, and
/// has to see whose record this is.
fn masthead(t: Language, patient: Option<&PatientAnswer>) -> Html {
    html! {
        header class="portal__masthead" {
            p class="or-overline portal__eyebrow" { (say!(t, "portal.eyebrow")) }
            @if let Some(patient) = patient {
                p class="portal__identity" {
                    span class="portal__identity-name" { (patient.name) }
                    " "
                    span class="portal__identity-mrn" {
                        (say!(t, "portal.recordNumber", mrn = patient.mrn))
                    }
                }
            }
            (PostForm {
                plain: true,
                ..PostForm::new(t, &Form::new(&()).named("sign-out"), SIGN_OUT, html! {
                    (Button {
                        label: say!(t, "portal.auth.signOut"),
                        variant: ButtonVariant::Ghost,
                        ..Button::default()
                    })
                })
            })
        }
    }
}

fn navigation(t: Language, here: Option<&Section>, has_assistant: bool) -> Html {
    html! {
        nav class="portal__nav" aria-label=(say!(t, "portal.navLabel")) {
            ul class="portal__nav-list" {
                @for section in sections::listed(has_assistant) {
                    @let is_here = here.is_some_and(|here| here.address == section.address);
                    li class="portal__nav-item" {
                        a class={ "portal__nav-link" @if is_here { " portal__nav-link--current" } }
                            href=(section.address) aria-label=(section.name(t))
                            aria-current=[is_here.then_some("page")] {
                            (Symbol {
                                size: 22,
                                class: "portal__nav-icon",
                                ..Symbol::new(section.icon)
                            })
                            span class="portal__nav-label" { (t.text(section.label)) }
                        }
                    }
                }
            }
        }
    }
}

fn heading(t: Language, here: Option<&Section>, page: &Page) -> Html {
    let overline = here.map_or(say!(t, "portal.eyebrow"), |section| {
        t.text(section.overline)
    });
    html! {
        div class="portal-page-header" {
            p class="or-overline portal-page-header__overline" { (overline) }
            h1 class="or-h1 portal-page-header__title" { (page.title) }
            @if !page.description.is_empty() {
                p class="or-body-lg portal-page-header__lede" { (page.description) }
            }
            @if let Some(actions) = &page.actions {
                div class="portal-actions" { (actions) }
            }
        }
    }
}

/// The offer to ask the assistant about what is on the page, where it can find the answer.
fn help(t: Language, here: &Section, tools: &ToolsAnswer) -> Html {
    let help = here
        .help
        .as_ref()
        .filter(|help| tools.tools.iter().any(|tool| tool.id == help.tool));
    html! {
        @if let Some(help) = help {
            p class="portal-assistant-help" {
                (t.text(help.lead)) " " a href=(help.address) { (t.text(help.link)) }
            }
        }
    }
}

/// The page when there is nothing else to show.
///
/// What the app itself says then is for the staff. A patient has no role that an admin could change, and what helps
/// them is that somebody else can be asked.
fn failed(t: Language, here: Option<&Section>, failure: &Failure, again: Option<&str>) -> Page {
    let may_pass = !matches!(
        failure.kind,
        FailureKind::NotFound | FailureKind::NotBuilt | FailureKind::Forbidden
    );
    let (title, message) = match failure.kind {
        FailureKind::NotFound | FailureKind::NotBuilt => (
            say!(t, "portal.notFound.title"),
            say!(t, "portal.notFound.message"),
        ),
        FailureKind::Forbidden => (
            say!(t, "portal.forbidden.title"),
            say!(t, "portal.forbidden.message"),
        ),
        _ => (
            here.map_or(say!(t, "portal.async.error.title"), |section| {
                t.text(section.failed)
            }),
            say!(t, "portal.async.error.message"),
        ),
    };
    let Some(here) = here else {
        // An address that leads nowhere has no section, and so no other heading than what is wrong with it.
        return Page {
            description: message.into(),
            ..Page::new(title, Html::default())
        };
    };
    let again = again.map(|address| {
        html! {
            (Button {
                label: say!(t, "portal.async.retry"),
                icon: Some(Icon::RotateCw),
                variant: ButtonVariant::Secondary,
                press: Press::Open(address),
                ..Button::default()
            })
        }
    });
    let body = html! {
        div class="portal-async__error" role="alert" {
            (EmptyState {
                title,
                message,
                icon: may_pass.then_some(Icon::WifiOff),
                action: again,
            })
        }
    };
    let lede = if may_pass { t.text(here.lede) } else { "" };
    Page {
        description: lede.into(),
        ..Page::new(here.name(t), body)
    }
}
