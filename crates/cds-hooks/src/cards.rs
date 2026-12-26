//! Building a card, and the two rules that keep them read.
//!
//! A card competes for a prescriber's attention against everything else on the screen, and the
//! failure mode of decision support is not a missing card - it is a stream of them that trains the
//! reader to dismiss without looking. So:
//!
//! The indicator is the promise. `critical` means stop, and a system that says critical about
//! something routine has spent the word. `info` is for things worth knowing and not worth
//! interrupting for, and most cards are `info`.
//!
//! The specification asks for a summary of fewer than 140 characters, and a longer one is cut here
//! rather than left to a receiving system to truncate wherever it likes - a summary cut mid-clause by
//! somebody else's renderer can invert its meaning.

use serde::Serialize;
use serde_json::{Map, Value};

/// A summary has fewer characters than this.
const SUMMARY_LIMIT: usize = 140;

/// How loudly a card is shown. `Critical` interrupts; `Info` does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Indicator {
    /// Worth knowing.
    Info,
    /// Worth pausing for.
    Warning,
    /// Stop.
    Critical,
}

/// A code from a published system.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Coding {
    /// The code.
    pub code: String,
    /// The system it belongs to.
    pub system: String,
    /// What it means.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<String>,
}

/// Where a card came from.
///
/// Required on every card, and the reason is the whole point of the protocol: a clinician is being
/// shown advice inside their own chart by something that is not their EMR, and they have to be able
/// to see what. A card with a vague source is one nobody can decide how much to trust.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Source {
    /// The name shown on the card.
    pub label: String,
    /// Where to read more about it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// A small image to show beside it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// What the advice is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topic: Option<Coding>,
}

/// What an [`OrderAction`] does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ActionType {
    /// Adds a resource.
    Create,
    /// Replaces a resource.
    Update,
    /// Removes a resource.
    Delete,
}

/// One change to the chart that accepting a [`Suggestion`] makes.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderAction {
    /// What it does.
    #[serde(rename = "type")]
    pub action: ActionType,
    /// What it does, for the clinician.
    pub description: String,
    /// The FHIR resource to create or update. Absent for a delete.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource: Option<Map<String, Value>>,
    /// The id to delete. Absent for a create.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource_id: Option<String>,
}

/// Something a clinician can accept with one click.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    /// The words on the button.
    pub label: String,
    /// Identifies the suggestion when the EMR reports which one was taken.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uuid: Option<String>,
    /// The one this service would pick.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_recommended: Option<bool>,
    /// What accepting it changes.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<OrderAction>,
}

/// How many of a card's suggestions a clinician may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SelectionBehavior {
    /// One, or none.
    AtMostOne,
    /// As many as they like.
    Any,
}

/// How a [`Link`] opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LinkType {
    /// An ordinary link.
    Absolute,
    /// Launches an app with context.
    Smart,
}

/// Somewhere to read more, or an app to open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    /// The words on the link.
    pub label: String,
    /// Where it goes.
    pub url: String,
    /// How it opens.
    #[serde(rename = "type")]
    pub kind: LinkType,
    /// What to hand the app it launches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_context: Option<String>,
}

/// The suggestions on a card, with the behaviour the specification requires beside them.
///
/// One value rather than two optional fields, so a card cannot offer a choice without saying how it
/// is made. A receiving EMR that finds the behaviour missing has no defined way to render it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Choice {
    suggestions: Vec<Suggestion>,
    selection_behavior: SelectionBehavior,
}

/// One piece of advice.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    indicator: Indicator,
    source: Source,
    #[serde(flatten)]
    choice: Option<Choice>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    links: Vec<Link>,
    #[serde(skip_serializing_if = "Option::is_none")]
    uuid: Option<String>,
}

impl Card {
    /// A card with the three things every card has.
    ///
    /// The summary is one line, shown always, and is cut to the length the specification allows.
    #[must_use]
    pub fn new(indicator: Indicator, source: Source, summary: &str) -> Self {
        Self {
            summary: truncate(summary),
            detail: None,
            indicator,
            source,
            choice: None,
            links: Vec::new(),
            uuid: None,
        }
    }

    /// Adds Markdown, shown when the clinician opens the card.
    #[must_use]
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Offers a choice, and says how many of it a clinician may take.
    #[must_use]
    pub fn suggest(
        mut self,
        selection_behavior: SelectionBehavior,
        suggestions: Vec<Suggestion>,
    ) -> Self {
        self.choice = Some(Choice {
            suggestions,
            selection_behavior,
        });
        self
    }

    /// Adds a link.
    #[must_use]
    pub fn link(mut self, link: Link) -> Self {
        self.links.push(link);
        self
    }

    /// Names the card, so the EMR can say later what became of it.
    #[must_use]
    pub fn uuid(mut self, uuid: impl Into<String>) -> Self {
        self.uuid = Some(uuid.into());
        self
    }
}

/// What a service answers with.
///
/// The specification also lets a service name actions for the EMR to apply without asking. This
/// server never does that, so there is nowhere here to put one.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CdsResponse {
    /// The advice. Empty means the service looked and had nothing to say.
    pub cards: Vec<Card>,
}

/// Trims at a word boundary and marks the cut.
///
/// A summary sliced mid-word reads as a rendering fault; one that ends in an ellipsis reads as
/// "there is more in the detail", which is true.
fn truncate(summary: &str) -> String {
    if summary.chars().count() < SUMMARY_LIMIT {
        return summary.to_owned();
    }
    // The longest that fits, less one for the mark.
    let mut cut: String = summary.chars().take(SUMMARY_LIMIT - 2).collect();
    // A cut that would throw away half the sentence is worse than one in the middle of a word.
    if let Some((kept, _)) = cut.rsplit_once(' ')
        && kept.chars().count() > SUMMARY_LIMIT / 2
    {
        cut.truncate(kept.len());
    }
    format!("{}…", cut.trim_end())
}
