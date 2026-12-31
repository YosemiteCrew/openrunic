//! What the pages of the administration and the reports share. Those of `openrunic-web-admin` call it as well, and the
//! rules for it are in [`STYLES`](crate::STYLES).

use maud::{Html, html};
use openrunic_app_core::{Answer, FailureKind, Link};
use openrunic_i18n::{Language, say};
use openrunic_ui::{Alert, AlertTone};

/// The first page of the administration, which is in another area.
pub const ADMIN: &str = "/admin";

/// Where somebody is in the administration. `page` is the name and the address of a page of it, and `within` what is open
/// there, when that is not all of it.
#[must_use]
pub fn breadcrumb(t: Language, page: (&str, &str), within: Option<&str>) -> Vec<Link> {
    let (label, address) = page;
    let mut way = vec![Link::new(say!(t, "nav.admin"), ADMIN)];
    match within {
        Some(within) => way.extend([Link::new(label, address), Link::new(within, "")]),
        None => way.push(Link::new(label, "")),
    }
    way
}

/// Says that a control which stands on the page does nothing yet, because the API has no such feature.
///
/// The control is disabled, and this says why. Whoever has to close a key that somebody has got hold of must not go home
/// because a page has said "Revoked" without having asked anybody.
#[must_use]
pub fn not_built(t: Language, message: &str) -> Html {
    html! {
        (Alert {
            title: say!(t, "admin.notBuilt.title"),
            message,
            ..Alert::new(AlertTone::Caution, say!(t, "admin.notBuilt.label"))
        })
    }
}

/// The row of filters above a table, for the inside of a form. They count as soon as somebody has changed one, so there is
/// nothing to press.
///
/// `label` says what is filtered, and only a screen reader says it. `summary` is what they have found, and `actions` what can
/// be done with it.
#[must_use]
pub fn filter_bar(label: &str, fields: &Html, summary: &str, actions: Option<&Html>) -> Html {
    html! {
        fieldset class="or-filterbar" aria-label=(label) {
            div class="or-filterbar__fields" { (fields) }
            div class="or-filterbar__end" {
                // It is there when it is empty as well, or nobody would hear that something has come into it.
                output class="or-small or-filterbar__summary" id="found" { (summary) }
                @if let Some(actions) = actions { div class="or-filterbar__actions" { (actions) } }
            }
        }
    }
}

/// What somebody may not see is missing on the page. Every other failure is said.
///
/// # Errors
///
/// Whatever else went wrong.
pub fn known<T>(answer: Answer<T>) -> Answer<Option<T>> {
    match answer {
        Err(failure) if failure.kind == FailureKind::Forbidden => Ok(None),
        answer => answer.map(Some),
    }
}

#[cfg(test)]
mod tests;
