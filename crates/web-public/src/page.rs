//! What a public page consists of, and how it is drawn.

use maud::{Html, html};
use openrunic_app_core::Page;
use openrunic_i18n::{Language, Message};
use openrunic_ui::{Button, ButtonVariant, Press, Size};

use crate::{audience, frame};

/// A page from the names of its texts. Whoever compiles it is told when there is no such text.
macro_rules! public_page {
    (
        $path:literal,
        tab $tab:tt,
        description $description:tt,
        overline $overline:tt,
        title $title:tt,
        lead $lead:tt,
        actions [$first:tt => $to_first:expr, $second:tt => $to_second:expr $(,)?],
        status $status:tt => $explained:tt,
        bands $bands:expr $(,)?
    ) => {
        PublicPage {
            path: $path,
            tab: message!($tab),
            description: message!($description),
            opening: Opening {
                overline: message!($overline),
                title: message!($title),
                lead: message!($lead),
                actions: [leads!($first => $to_first), leads!($second => $to_second)],
                status: Point { title: message!($status), text: message!($explained) },
            },
            bands: $bands,
        }
    };
}

/// A band from its id, its heading and what stands below that.
macro_rules! band {
    ($id:literal, $title:tt, $lead:tt, $content:expr $(,)?) => {
        Band {
            id: $id,
            title: message!($title),
            lead: message!($lead),
            content: $content,
        }
    };
}

/// Paragraphs, each with its heading first.
macro_rules! texts {
    ($($title:tt => $text:tt),* $(,)?) => {
        &[$(Point { title: message!($title), text: message!($text) }),*]
    };
}

/// A label and where it leads.
macro_rules! leads {
    ($label:tt => $address:expr) => {
        Link {
            label: message!($label),
            address: $address,
        }
    };
}

pub(crate) use {band, leads, public_page, texts};

/// A public page. Its words are the only thing that changes with the language.
pub(crate) struct PublicPage {
    /// Where it is, behind the language. Empty for the first page.
    pub path: &'static str,
    /// What the tab of the browser and a list of results call it.
    pub tab: Message,
    /// The page in a sentence, for whoever finds it in a list of results.
    pub description: Message,
    pub opening: Opening,
    pub bands: &'static [Band],
}

/// The band with which a page begins.
pub(crate) struct Opening {
    /// The line above the heading, which says whom the page is for.
    pub overline: Message,
    /// The heading of the page.
    pub title: Message,
    /// The paragraph that has to be enough for somebody who reads nothing else.
    pub lead: Message,
    /// What somebody can do now. The first one is what most should do.
    pub actions: [Link; 2],
    /// Where the project is today. It stands beside what the page claims and not at its end, because that is what makes
    /// the rest worth believing.
    pub status: Point,
}

/// One of the bands below that.
pub(crate) struct Band {
    /// The id of its heading, for a link that leads here.
    pub id: &'static str,
    pub title: Message,
    pub lead: Message,
    pub content: Content,
}

/// What a band has below its heading.
pub(crate) enum Content {
    /// Paragraphs with a heading each, and where more about them is.
    Points(&'static [Point], Option<Link>),
    /// A card for each audience, but for the one whose page this is. The one for pharma is on the first page only.
    Audiences,
    /// What somebody can do now.
    Actions([Link; 2]),
}

/// A heading and what it means, in a few sentences.
pub(crate) struct Point {
    pub title: Message,
    pub text: Message,
}

/// A label and where it leads outside of this server.
pub(crate) struct Link {
    pub label: Message,
    pub address: &'static str,
}

impl PublicPage {
    pub fn draw(&self, t: Language) -> Page {
        let bands = html! {
            (self.opening.draw(t))
            @for (place, band) in self.bands.iter().enumerate() { (self.band(t, place, band)) }
        };
        frame::around(t, self, bands)
    }

    /// The paper changes from one band to the next, and the first one after the opening is cream.
    fn band(&self, t: Language, place: usize, band: &Band) -> Html {
        let tone = if place.is_multiple_of(2) {
            "cream"
        } else {
            "bone"
        };
        html! {
            section class={ "or-mk-section or-mk-section--" (tone) } aria-labelledby=(band.id) {
                div class="or-mk-section__inner" {
                    div class="or-mk-section__head" {
                        h2 class="or-h2" id=(band.id) { (t.text(band.title)) }
                        p class="or-body-lg or-mk-section__lead" { (t.text(band.lead)) }
                    }
                    @match &band.content {
                        Content::Points(all, more) => {
                            (points(t, all))
                            @if let Some(more) = more {
                                p class="or-small or-mk-section__aside" {
                                    a href=(more.address) { (t.text(more.label)) }
                                }
                            }
                        }
                        Content::Audiences => (audience::cards(t, self.path)),
                        Content::Actions(links) => (actions(t, links)),
                    }
                }
            }
        }
    }
}

impl Opening {
    fn draw(&self, t: Language) -> Html {
        html! {
            div class="or-mk-hero" {
                div class="or-mk-hero__inner" {
                    p class="or-overline or-mk-hero__eyebrow" { (t.text(self.overline)) }
                    h1 class="or-hero" { (t.text(self.title)) }
                    p class="or-body-lg or-mk-hero__lead" { (t.text(self.lead)) }
                    (actions(t, &self.actions))
                    aside class="or-card or-mk-status" {
                        p class="or-overline or-mk-status__label" { (t.text(self.status.title)) }
                        p class="or-small" { (t.text(self.status.text)) }
                    }
                }
            }
        }
    }
}

/// The headings are real ones and not words in bold, because that is how somebody who cannot see the page moves
/// through it.
fn points(t: Language, points: &[Point]) -> Html {
    html! {
        div class="or-mk-points" {
            @for point in points {
                div class="or-mk-point" {
                    h3 class="or-h3" { (t.text(point.title)) }
                    p class="or-body" { (t.text(point.text)) }
                }
            }
        }
    }
}

fn actions(t: Language, [first, second]: &[Link; 2]) -> Html {
    let button = |link: &Link, variant| Button {
        label: t.text(link.label),
        variant,
        size: Size::Large,
        press: Press::Open(link.address),
        ..Button::default()
    };
    html! {
        div class="or-mk-hero__actions" {
            (button(first, ButtonVariant::Primary))
            (button(second, ButtonVariant::Secondary))
        }
    }
}
