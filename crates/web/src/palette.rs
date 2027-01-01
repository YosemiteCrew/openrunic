//! The command palette: one field for every patient, every screen, and everything the page can do.
//!
//! It is in every page, closed, so that it opens at once. Screens and commands are narrowed down in the browser.
//! Patients are looked for by this server, which also has the palette as a page: without the program in the browser,
//! Enter leads there, and the same list is on it. What somebody looks for is sent like a form and never stands in an
//! address, because it is most often a name.

use axum::Router;
use axum::routing::get;
use maud::{Html, html};
use openrunic_api_core::{Flag, Page as Rows, Paging};
use openrunic_api_patients::path;
use openrunic_api_patients::patients::{PatientAnswer, PatientQuery};
use openrunic_app_core::{
    Answer, Change, Command, FailureKind, Form, Page, PostForm, Reply, Visit, field, option,
};
use openrunic_client::options::{Letters, answering};
use openrunic_i18n::{Language, say};
use openrunic_ui::{Icon, Input, Press};
use serde::Deserialize;

use crate::navigation::{Place, places};

const PALETTE: &str = "/palette";

/// Enough to choose from. Whoever does not see the right one types more.
const PATIENTS: u32 = 6;

/// The id of the form with the field, and the beginning of the id of the field.
const SEARCH: &str = "palette-search";

#[derive(Default, Deserialize)]
#[serde(default)]
struct Search {
    q: String,
}

pub(crate) fn pages() -> Router {
    Router::new().route(PALETTE, get(show).post(find))
}

/// What the top bar opens it with.
pub(crate) fn button(visit: &Visit) -> Html {
    let label = html! {
        span class="or-topbar__command-label" { (say!(visit.t, "shell.commandPalette")) }
        kbd class="or-topbar__kbd" aria-hidden="true" { "Cmd K" }
    };
    html! {
        @if visit.path == PALETTE {
            a class="or-topbar__command" href={ "#" (SEARCH) "-q" } data-key="mod+k" { (label) }
        } @else {
            button class="or-topbar__command" type="button" command="show-modal" commandfor="palette"
                data-key="mod+k" { (label) }
        }
    }
}

/// The palette in a page that can do `commands`.
pub(crate) fn dialog(visit: &Visit, commands: Option<&Html>) -> Html {
    let t = visit.t;
    html! {
        // On the page with the results it is there already.
        @if visit.path != PALETTE {
            dialog class="or-palette__panel" id="palette" data-modal closedby="any" aria-labelledby="palette-title" {
                h2 class="or-visually-hidden" id="palette-title" { (say!(t, "shell.palette.title")) }
                (list(t, "", &[], &places(), commands))
            }
        }
    }
}

async fn show(visit: Visit) -> Answer {
    results(&visit, "").await
}

async fn find(change: Change<Search>) -> Answer<Reply> {
    change.ask(results(&change, change.values.q.trim()).await?)
}

async fn results(visit: &Visit, q: &str) -> Answer {
    let t = visit.t;
    let patients = patients(visit, q).await?;
    let all = places();
    // Each of them only opens a page, as in the list that the program in the browser looks through.
    let texts = all
        .iter()
        .map(|place| (t.text(place.label), t.text(place.words), Letters::Apart));
    let found: Vec<_> = answering(texts, q)
        .into_iter()
        .filter_map(|at| all.get(at).copied())
        .collect();
    let body = html! { div class="or-palette-page" { (list(t, q, &patients, &found, None)) } };
    Ok(Page::new(say!(t, "shell.palette.title"), body))
}

async fn patients(visit: &Visit, q: &str) -> Answer<Vec<Html>> {
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let t = visit.t;
    let query = PatientQuery {
        q: Some(q.to_owned()),
        active: Some(Flag::True),
        paging: Paging {
            page_size: PATIENTS,
            ..Paging::default()
        },
        ..PatientQuery::default()
    };
    match visit
        .find::<Rows<PatientAnswer>>(path::PATIENTS, &query)
        .await
    {
        Ok(found) => Ok(found.iter().map(|patient| person(t, patient)).collect()),
        Err(failure) if failure.kind == FailureKind::SignedOut => Err(failure),
        // Somebody who may not look for patients still has the screens.
        Err(failure) if failure.kind == FailureKind::Forbidden => Ok(Vec::new()),
        // "Nothing matches" would say that the patient does not exist. The list of patients says what went wrong, and
        // has a button to try again.
        Err(failure) => {
            let (title, _) = failure.explained(t, say!(t, "patients.roster.subject"));
            let press = Press::Open("/patients");
            Ok(vec![
                html! { (Command::new("patients-failed", Icon::TriangleAlert, title, press)) },
            ])
        }
    }
}

/// A patient, with what tells them apart from another one of the same name.
fn person(t: Language, patient: &PatientAnswer) -> Html {
    let name = patient.name.listing();
    let born = say!(
        t,
        "shell.palette.born",
        date = t.short_date(*patient.birth_date)
    );
    let more = html! {
        span class="or-palette__hint" {
            span class="or-mono" { (patient.mrn) } " "
            span aria-hidden="true" { "|" } " "
            (born)
        }
    };
    html! {
        a class="or-palette__option" id={ "palette-patient-" (patient.id) } role="option" tabindex="-1"
            href={ "/patients/" (patient.id) } data-label=(name) {
            (option(Icon::UserRound, &name, Some(more)))
        }
    }
}

/// The field, and below it what answers what is in it.
fn list(
    t: Language,
    q: &str,
    patients: &[Html],
    places: &[&Place],
    commands: Option<&Html>,
) -> Html {
    // Quotation marks in a text are escaped, so this only finds the lines themselves.
    let is_line = |commands: &Html| {
        commands
            .clone()
            .into_string()
            .matches(" role=\"option\"")
            .count()
    };
    let actions = commands.map_or(0, is_line);
    let nothing = patients.len() + places.len() + actions == 0;
    let (before, after) = nothing_matches(t);
    let search = Search { q: q.to_owned() };
    let form = Form::new(&search).named(SEARCH);
    html! {
        (PostForm {
            live: PALETTE,
            into: "#palette-patients",
            ..PostForm::new(t, &form, PALETTE, html! {
                // Not a field to look for something (`InputKind::Search`), because a browser empties one of these with the
                // first Escape and closes nothing.
                (Input {
                    placeholder: say!(t, "shell.palette.searchPlaceholder"),
                    icon: Some(Icon::Search),
                    autocomplete: "off",
                    options: "palette-options",
                    filters: true,
                    letters_apart: true,
                    autofocus: true,
                    ..field!(form.q).input(say!(t, "shell.palette.searchLabel"))
                })
            })
        })
        div class="or-palette__list" id="palette-options" role="listbox"
            aria-label=(say!(t, "shell.palette.results")) {
            (group(say!(t, "shell.palette.group.patients"), "palette-patients", true, patients.len(), html! {
                @for patient in patients { (patient) }
            }))
            (group(say!(t, "shell.palette.group.navigate"), "palette-places", false, places.len(), html! {
                @for place in places {
                    (Command {
                        words: t.text(place.words),
                        ..Command::new(place.id, place.icon, t.text(place.label), Press::Open(place.address))
                    })
                }
            }))
            (group(say!(t, "shell.palette.group.actions"), "palette-actions", false, actions, html! {
                @if let Some(commands) = commands { (commands) }
            }))
        }
        // It is no line of the list, so it stands behind it.
        p class="or-palette__empty or-body" data-none hidden[!nothing] {
            (before) span data-typed { (q) } (after)
        }
        p class="or-palette__footer or-caption" { (say!(t, "shell.palette.footer")) }
    }
}

/// Lines that belong together. Those that this server has `found` are not narrowed down again in the browser,
/// which only knows the names that are on the page.
fn group(title: &str, id: &str, found: bool, count: usize, lines: Html) -> Html {
    let heading = format!("{id}-title");
    html! {
        div class="or-palette__group" id=(id) role="group" aria-labelledby=(heading) data-found[found]
            hidden[count == 0] {
            p class="or-overline or-palette__group-label" id=(heading) {
                (title) span class="or-palette__count" { " (" span data-count { (count) } ")" }
            }
            (lines)
        }
    }
}

/// The text around what somebody has typed. The program in the browser writes that between the two.
fn nothing_matches(t: Language) -> (String, String) {
    const TYPED: &str = "\u{0}";
    let text = say!(t, "shell.palette.empty", query = TYPED);
    let (before, after) = text.split_once(TYPED).unwrap_or((&text, ""));
    (before.to_owned(), after.to_owned())
}
