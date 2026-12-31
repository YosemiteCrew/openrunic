//! The first page of the administration: one link for each thing that can be looked after here.

use maud::html;
use openrunic_app_core::{Answer, Page, Visit};
use openrunic_i18n::{Message, message, say};
use openrunic_ui::{Card, Icon, Symbol};

use crate::audit::AUDIT;
use crate::facilities::FACILITIES;
use crate::users::USERS;

/// A part of the administration.
struct Area {
    address: &'static str,
    icon: Icon,
    label: Message,
    description: Message,
}

/// All of them. The last three are pages of `openrunic-web-reports`.
const AREAS: [Area; 6] = [
    Area {
        address: USERS,
        icon: Icon::Users,
        label: message!("admin.areas.users.label"),
        description: message!("admin.areas.users.description"),
    },
    Area {
        address: FACILITIES,
        icon: Icon::Building2,
        label: message!("admin.areas.facilities.label"),
        description: message!("admin.areas.facilities.description"),
    },
    Area {
        address: "/admin/forms",
        icon: Icon::LayoutTemplate,
        label: message!("admin.areas.forms.label"),
        description: message!("admin.areas.forms.description"),
    },
    Area {
        address: AUDIT,
        icon: Icon::ScrollText,
        label: message!("admin.areas.audit.label"),
        description: message!("admin.areas.audit.description"),
    },
    Area {
        address: "/admin/integrations",
        icon: Icon::Plug,
        label: message!("admin.areas.integrations.label"),
        description: message!("admin.areas.integrations.description"),
    },
    Area {
        address: "/admin/developer",
        icon: Icon::Code,
        label: message!("admin.areas.developer.label"),
        description: message!("admin.areas.developer.description"),
    },
];

pub(crate) async fn show(visit: Visit) -> Answer {
    let t = visit.t;
    let body = html! {
        ul class="or-hub" {
            @for area in &AREAS {
                li {
                    (Card {
                        label: t.text(area.label),
                        class: "or-hub__card",
                        body: html! {
                            span class="or-hub__icon" { (Symbol::new(area.icon)) }
                            h2 class="or-h3 or-hub__title" {
                                a class="or-hub__link" href=(area.address) { (t.text(area.label)) }
                            }
                            p class="or-small or-hub__description" { (t.text(area.description)) }
                        },
                        ..Card::default()
                    })
                }
            }
        }
    };
    Ok(Page {
        description: say!(t, "admin.hub.description").to_owned(),
        ..Page::new(say!(t, "nav.admin"), body)
    })
}
