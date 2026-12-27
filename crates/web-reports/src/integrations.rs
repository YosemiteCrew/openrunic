//! The connections to partners: prescribing, claims, laboratories, payments.
//!
//! They are set up where the installation is configured, and no route of the API says what is there. So the page says that,
//! and shows no connection that it only believes in.

use maud::html;
use openrunic_app_core::{Answer, Page, Visit};
use openrunic_i18n::say;
use openrunic_ui::{EmptyState, Icon};

use crate::shared::{breadcrumb, not_built};

/// The address of the page.
pub(crate) const INTEGRATIONS: &str = "/admin/integrations";

pub(crate) async fn show(visit: Visit) -> Answer {
    let t = visit.t;
    let title = say!(t, "admin.areas.integrations.label");
    let body = html! {
        (not_built(t, say!(t, "admin.integrations.connectionNotBuilt")))
        (EmptyState {
            title: say!(t, "admin.integrations.empty.title"),
            message: say!(t, "admin.integrations.empty.message"),
            icon: Some(Icon::Plug),
            ..EmptyState::default()
        })
    };
    Ok(Page {
        tab: say!(t, "admin.integrations.page.title").to_owned(),
        description: say!(t, "admin.integrations.description").to_owned(),
        breadcrumb: breadcrumb(t, (title, INTEGRATIONS), None),
        ..Page::new(title, body)
    })
}
