//! Whom the project is for: four groups of people, and a page for each of those who can use something today.

use maud::{Html, html};
use openrunic_i18n::{Language, Message, message, say};
use openrunic_ui::{Badge, Icon};

use crate::page::{Band, Content};
use crate::{developers, home, hospitals, links, patients};

/// Some of the people the project is for, who can use something of it today.
pub(crate) struct Audience {
    /// Where their page is, behind the language.
    pub path: &'static str,
    /// What the masthead calls them.
    pub name: Message,
    card: Card,
}

/// What the card for some of them says.
struct Card {
    title: Message,
    summary: Message,
    /// A card is not a list, so there are no more than three.
    points: [Message; 3],
    /// What its link says. "Read more" would be on every card, and a screen reader lists the links of a page without
    /// what stands around them.
    link: Message,
}

/// In the order in which the README of the repository names them.
pub(crate) const AUDIENCES: [Audience; 3] = [
    Audience {
        path: hospitals::PAGE.path,
        name: message!("marketing.nav.hospitals"),
        card: Card {
            title: message!("marketing.pillar.hospitals.title"),
            summary: message!("marketing.pillar.hospitals.summary"),
            points: [
                message!("marketing.pillar.hospitals.point1"),
                message!("marketing.pillar.hospitals.point2"),
                message!("marketing.pillar.hospitals.point3"),
            ],
            link: message!("marketing.pillar.hospitals.link"),
        },
    },
    Audience {
        path: patients::PAGE.path,
        name: message!("marketing.nav.patients"),
        card: Card {
            title: message!("marketing.pillar.patients.title"),
            summary: message!("marketing.pillar.patients.summary"),
            points: [
                message!("marketing.pillar.patients.point1"),
                message!("marketing.pillar.patients.point2"),
                message!("marketing.pillar.patients.point3"),
            ],
            link: message!("marketing.pillar.patients.link"),
        },
    },
    Audience {
        path: developers::PAGE.path,
        name: message!("marketing.nav.developers"),
        card: Card {
            title: message!("marketing.pillar.developers.title"),
            summary: message!("marketing.pillar.developers.summary"),
            points: [
                message!("marketing.pillar.developers.point1"),
                message!("marketing.pillar.developers.point2"),
                message!("marketing.pillar.developers.point3"),
            ],
            link: message!("marketing.pillar.developers.link"),
        },
    },
];

/// The fourth one. Nobody can use anything of it yet, so it has no page and no place in the masthead. It has this card
/// on the first page, which says that it is planned, and leads to what is planned.
const PHARMA: Card = Card {
    title: message!("marketing.pillar.pharma.title"),
    summary: message!("marketing.pillar.pharma.summary"),
    points: [
        message!("marketing.pillar.pharma.point1"),
        message!("marketing.pillar.pharma.point2"),
        message!("marketing.pillar.pharma.point3"),
    ],
    link: message!("marketing.pillar.pharma.link"),
};

/// The last band of the page for one of them. Whoever comes from a search engine to the page for hospitals has no
/// reason to think that there is one for patients.
pub(crate) const OTHERS: Band = Band {
    id: "other-audiences",
    title: message!("marketing.otherAudiences.title"),
    lead: message!("marketing.otherAudiences.lead"),
    content: Content::Audiences,
};

/// The address of a page in a language: `/es/for/patients`, or `/es` for the first one.
///
/// Every link between these pages comes from here. One without the language leads to the language that the browser asks
/// for, and not to the one that somebody is reading.
///
/// Every one of them has `data-plain`, so the browser loads the next page itself. The program in the browser would change
/// the page and its title and nothing else of its head, and a phone shares the address that stands there.
pub(crate) fn address(t: Language, path: &str) -> String {
    format!("/{}{path}", t.tag())
}

/// The cards of everybody whose page is not the one at `here`. The first page is about all four, so it has the card
/// for pharma too.
pub(crate) fn cards(t: Language, here: &str) -> Html {
    let others = AUDIENCES.iter().filter(|audience| audience.path != here);
    html! {
        div class="or-mk-grid" {
            @for audience in others { (audience.card.draw(t, &address(t, audience.path), false)) }
            @if here == home::PAGE.path { (PHARMA.draw(t, links::PHARMA, true)) }
        }
    }
}

impl Card {
    /// What is planned has its page in the repository, and not on this server.
    fn draw(&self, t: Language, page: &str, planned: bool) -> Html {
        html! {
            article class="or-card or-mk-pillar" {
                div class="or-mk-pillar__head" {
                    h3 class="or-h3" { (t.text(self.title)) }
                    @if planned {
                        (Badge {
                            label: say!(t, "marketing.pillar.planned"),
                            icon: Some(Icon::CalendarClock),
                            ..Badge::default()
                        })
                    }
                }
                p class="or-body" { (t.text(self.summary)) }
                ul class="or-mk-pillar__points" {
                    @for point in self.points { li class="or-small" { (t.text(point)) } }
                }
                a class="or-mk-pillar__link" href=(page) data-plain[!planned] {
                    (t.text(self.link))
                    span aria-hidden="true" { " →" }
                }
            }
        }
    }
}
