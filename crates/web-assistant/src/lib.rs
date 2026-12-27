//! The assistant of the staff app: somebody asks about the record in front of them, and every answer shows what it was
//! drawn from.
//!
//! It stands beside every page, and the frame of the app takes it in with [`beside`]. A browser without our program has
//! it as a page of its own. A practice that has set up no assistant sees nothing of it anywhere. ADR-0005 says what it
//! may do, and the README what somebody would otherwise undo.

mod panel;
mod turn;

use axum::Router;
use axum::routing::{get, post};
use maud::{Html, html};
use openrunic_api_assistant::path;
use openrunic_api_assistant::tools::ToolsAnswer;
use openrunic_app_core::{Answer, Asked, Change, Command, Page, Reply, Visit};
use openrunic_assistant_panel::{Question, configured, pass};
use openrunic_i18n::say;
use openrunic_ui::{Icon, Press};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::panel::{OPENER, OPENING, PLACE};
use crate::turn::CONVERSATION;

/// The rules that it adds to the stylesheet of the app.
pub const STYLES: &str = include_str!("styles.css");

/// The assistant as a page of its own, and where a question goes.
const ASSISTANT: &str = "/assistant";

/// What the program in the browser asks for when somebody opens the panel, and when they close it.
const OPEN: &str = "/assistant/open";
const CLOSE: &str = "/assistant/close";

/// Where the program gets the way to the service that writes down what somebody says.
const PASS: &str = "/assistant/dictation";

/// Its addresses.
pub fn pages() -> Router {
    Router::new()
        .route(ASSISTANT, get(show).post(ask))
        .route(OPEN, post(open))
        .route(CLOSE, post(close))
        .route(PASS, post(pass))
}

/// What the frame of the app shows of the assistant. Everything in it is empty when the practice has none.
#[derive(Clone, Debug, Default)]
pub struct Beside {
    /// What opens it, for the top bar.
    pub opener: Html,
    /// Where it opens, beside the page.
    pub place: Html,
    /// The line for the command palette.
    pub command: Option<Html>,
    /// The server that the program in the browser talks to when somebody speaks.
    pub connects: Option<String>,
}

/// The assistant beside a page.
///
/// `screen` names what somebody has open. The panel and the conversation stay as long as it is the same, whatever else
/// changes on the page, and are gone on the next one: what was asked about one record must not stand beside another.
pub async fn beside(visit: &Visit, screen: &str) -> Beside {
    let Some(tools) = configured(visit).await else {
        return Beside::default();
    };
    let connects = tools.dictation.map(|service| service.endpoint);
    let is_here = visit.path.strip_prefix(ASSISTANT);
    if is_here.is_some_and(|rest| rest.is_empty() || rest.starts_with('/')) {
        // It is the page.
        return Beside {
            connects,
            ..Beside::default()
        };
    }
    let t = visit.t;
    let command = Command {
        words: say!(t, "assistant.command.open.keywords"),
        form: OPENING,
        ..Command::new(
            "assistant-open",
            Icon::MessageCircle,
            say!(t, "assistant.command.open"),
            Press::Submit,
        )
    };
    let about = About {
        chart: chart(&visit.path),
        screen: screen.to_owned(),
    };
    let opener = panel::opener(t, &about, false);
    Beside {
        opener: panel::kept(OPENER, screen, &opener),
        place: panel::kept(PLACE, screen, &Html::default()),
        command: Some(html! { (command) }),
        connects,
    }
}

/// The chart that an address is about, which is what an answer has to stay in.
///
/// Only an address that names a patient says so. A visit has a patient as well, but its address names the visit, and
/// guessing whose it is would be guessing where an answer may look.
fn chart(path: &str) -> Option<Uuid> {
    let rest = path.strip_prefix("/patients/")?;
    rest.split('/').next()?.parse().ok()
}

/// What the assistant is asked about.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct About {
    chart: Option<Uuid>,
    /// The screen that the panel stands beside, see [`beside`].
    screen: String,
}

/// What the API says about the assistant, for a page that is about it: without one there is no page.
async fn tools(visit: &Visit) -> Answer<ToolsAnswer> {
    visit.get(path::TOOLS).await
}

async fn show(visit: Visit, Asked(about): Asked<About>) -> Answer {
    let tools = tools(&visit).await?;
    Ok(panel::page(&visit, &tools, about.chart, None, 0))
}

async fn ask(change: Change<Question>) -> Answer<Reply> {
    let tools = tools(&change).await?;
    let (chart, next) = (change.values.chart, change.values.turn.saturating_add(1));
    let page = |turn: Option<&_>| -> Page { panel::page(&change, &tools, chart, turn, next) };
    CONVERSATION.answer(&change, page).await
}

async fn open(change: Change<About>) -> Answer<Reply> {
    let tools = tools(&change).await?;
    let chart = change.values.chart;
    if !change.takes_pieces() {
        return change.ask(panel::page(&change, &tools, chart, None, 0));
    }
    let opener = panel::opener(change.t, &change.values, true);
    let opened = panel::open(&change, &tools, chart);
    turned(&change, opener, opened)
}

async fn close(change: Change<About>) -> Answer<Reply> {
    let chart = change.values.chart;
    if !change.takes_pieces() {
        let tools = tools(&change).await?;
        return change.ask(panel::page(&change, &tools, chart, None, 0));
    }
    let opener = panel::opener(change.t, &change.values, false);
    turned(&change, opener, panel::closed(change.t, chart))
}

/// The panel was opened or closed: what belongs into the top bar now, and what beside the page.
fn turned(change: &Change<About>, opener: Html, place: Html) -> Answer<Reply> {
    change.pieces(&format!("#{PLACE}"), "", async move |pieces| {
        pieces.replace(&format!("#{OPENER}"), opener);
        pieces.replace(&format!("#{PLACE}"), place);
        Ok(())
    })
}
