//! Finding a code by what it means, in the lists that the practice has loaded.
//!
//! Whoever looks for something types it into the field for the name, and takes one of the matches. That fills in the name
//! and the code. Both are fields all the same, because a practice may not have loaded a list, and then its people know
//! the codes or have them on paper. What was typed is posted and stands in no address: it is what a patient has.

use maud::{Html, html};
use openrunic_api_core::{Flag, Page as Rows, Paging};
use openrunic_api_platform::path;
use openrunic_api_platform::terminology::{TerminologyCodeAnswer, TerminologyCodeQuery};
use openrunic_app_core::{Answer, Form, Visit};
use openrunic_i18n::{Language, say};
use openrunic_ui::{Button, ButtonVariant, Icon, Input, Press, Size};
use serde::{Deserialize, Serialize};

use crate::sheet::typed;

/// How many matches stand on the page. Whoever does not find it among them types more of the name.
const MATCHES: u32 = 20;

/// Which button was pressed.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Step {
    /// The one that looks something up. It is the first in the form, so it is also what Enter does, and nothing is
    /// recorded by a key that somebody hits in passing.
    #[default]
    Find,
    /// The one that records it.
    Record,
    /// The one that records it although something speaks against it.
    Anyway,
    /// Back to the form.
    Change,
}

/// What a page has to do with the code list.
pub(crate) enum Lookup {
    /// Nothing yet.
    Closed,
    /// Somebody looked for something.
    Found(Answer<Rows<TerminologyCodeAnswer>>),
    /// Somebody took one of the matches. The cursor goes to the name then, so that they hear which.
    Taken,
}

pub(crate) async fn find(visit: &Visit, system: &str, name: &str) -> Lookup {
    let query = TerminologyCodeQuery {
        paging: Paging {
            page_size: MATCHES,
            ..Paging::default()
        },
        system: Some(system.to_owned()),
        is_active: Some(Flag::True),
        q: typed(name),
        ..TerminologyCodeQuery::default()
    };
    Lookup::Found(visit.find(path::TERMINOLOGY, &query).await)
}

/// The code and the name that a button of the list stands for. No code has a space in it.
pub(crate) fn taken(pick: &str) -> Option<(String, String)> {
    let (code, name) = pick.split_once(' ')?;
    Some((code.to_owned(), name.to_owned()))
}

/// What this code means, when somebody took it from the list and then typed the name of something else. The chart would show
/// the one, while everybody who gets the entry goes by the other.
pub(crate) fn meaning(pick: &str, code: &str, name: &str) -> Option<String> {
    let (taken, means) = taken(pick)?;
    // A list has the names as somebody wrote them, and a form has them without the blanks around them.
    let is_other = means.trim().to_lowercase() != name.to_lowercase();
    (taken == code && is_other).then_some(means)
}

/// The field for the name with the button that looks it up, and what was found. The form remembers what somebody has `taken`
/// from the list, for [`meaning`].
pub(crate) fn field<V>(
    visit: &Visit,
    form: &Form<'_, V>,
    name: Input<'_>,
    taken: &str,
    lookup: Lookup,
) -> Answer<Html> {
    let t = visit.t;
    let name = Input {
        autofocus: matches!(lookup, Lookup::Taken),
        required: true,
        ..name
    };
    let (said, found) = match lookup {
        Lookup::Found(found) => {
            let matches = found
                .as_ref()
                .map_or_else(|_| Html::default(), |found| matches(t, found));
            let how_many = |found| html! { p class="or-caption" { (how_many(t, &found)) } };
            let said = form.part(visit, say!(t, "chart.subject.codes"), found, how_many)?;
            (said, matches)
        }
        Lookup::Closed | Lookup::Taken => Default::default(),
    };
    Ok(html! {
        input type="hidden" name="taken" value=(taken);
        div class="or-chart-lookup" {
            (name)
            (Button {
                label: say!(t, "chart.codes.find"),
                icon: Some(Icon::Search),
                variant: ButtonVariant::Secondary,
                press: Press::SubmitAs { name: "step", value: "find" },
                ..Button::default()
            })
        }
        div class="or-chart-codes" {
            // It is on the page before there is something in it, or a screen reader would not say what comes. How many
            // there are is enough: whoever goes on from here comes to each of them.
            div id="codes" role="status" { (said) }
            (found)
        }
    })
}

fn how_many(t: Language, found: &Rows<TerminologyCodeAnswer>) -> String {
    match found.len() as u64 {
        0 => say!(t, "chart.codes.none").to_owned(),
        shown => say!(
            t,
            "chart.codes.found",
            shown = t.number(shown),
            all = t.number(found.page.total)
        ),
    }
}

fn matches(t: Language, found: &Rows<TerminologyCodeAnswer>) -> Html {
    html! {
        @if !found.is_empty() {
            ul class="or-chart-list" {
                @for one in found.iter() {
                    li class="or-chart-item" {
                        div class="or-chart-item__row" {
                            (Button {
                                label: &one.display,
                                name: &say!(t, "chart.codes.take", name = one.display.as_str(), code = one.code.as_str()),
                                variant: ButtonVariant::Ghost,
                                size: Size::Small,
                                press: Press::SubmitAs { name: "pick", value: &format!("{} {}", one.code, one.display) },
                                ..Button::default()
                            })
                            span class="or-mono or-chart-item__meta" { (one.code) }
                        }
                    }
                }
            }
        }
    }
}

/// The button that records what is in the form.
pub(crate) const RECORD: Press<'static> = Press::SubmitAs {
    name: "step",
    value: "record",
};
