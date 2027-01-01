//! Whom the project is for: three groups of people, and a page for each of them.

use maud::{Html, html};
use openrunic_i18n::{Language, Message, message};

use crate::page::{Band, Content};
use crate::{developers, hospitals, patients};

/// Some of the people the project is for.
pub(crate) struct Audience {
    /// Where their page is, behind the language.
    pub path: &'static str,
    /// What the masthead calls them.
    pub name: Message,
    /// What their card calls them.
    pub title: Message,
    pub summary: Message,
    /// What they have from it today. A card is not a list, so there are no more than three.
    pub points: [Message; 3],
    /// What the link on the card says. "Read more" would be there three times, and a screen reader lists the links
    /// of a page without what stands around them.
    pub link: Message,
}

/// In the order in which the README of the repository names them.
///
/// A fourth one is planned, for research with data that people share, and it is not built. So it is not here: nothing
/// on these pages is about something that does not exist yet.
pub(crate) const AUDIENCES: [Audience; 3] = [
    Audience {
        path: hospitals::PAGE.path,
        name: message!("marketing.nav.hospitals"),
        title: message!("marketing.pillar.hospitals.title"),
        summary: message!("marketing.pillar.hospitals.summary"),
        points: [
            message!("marketing.pillar.hospitals.point1"),
            message!("marketing.pillar.hospitals.point2"),
            message!("marketing.pillar.hospitals.point3"),
        ],
        link: message!("marketing.pillar.hospitals.link"),
    },
    Audience {
        path: patients::PAGE.path,
        name: message!("marketing.nav.patients"),
        title: message!("marketing.pillar.patients.title"),
        summary: message!("marketing.pillar.patients.summary"),
        points: [
            message!("marketing.pillar.patients.point1"),
            message!("marketing.pillar.patients.point2"),
            message!("marketing.pillar.patients.point3"),
        ],
        link: message!("marketing.pillar.patients.link"),
    },
    Audience {
        path: developers::PAGE.path,
        name: message!("marketing.nav.developers"),
        title: message!("marketing.pillar.developers.title"),
        summary: message!("marketing.pillar.developers.summary"),
        points: [
            message!("marketing.pillar.developers.point1"),
            message!("marketing.pillar.developers.point2"),
            message!("marketing.pillar.developers.point3"),
        ],
        link: message!("marketing.pillar.developers.link"),
    },
];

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

/// The cards of everybody whose page is not the one at `here`.
pub(crate) fn cards(t: Language, here: &str) -> Html {
    let others = AUDIENCES.iter().filter(|audience| audience.path != here);
    html! {
        div class="or-mk-grid" {
            @for audience in others {
                article class="or-card or-mk-pillar" {
                    h3 class="or-h3" { (t.text(audience.title)) }
                    p class="or-body" { (t.text(audience.summary)) }
                    ul class="or-mk-pillar__points" {
                        @for point in audience.points { li class="or-small" { (t.text(point)) } }
                    }
                    a class="or-mk-pillar__link" href=(address(t, audience.path)) data-plain {
                        (t.text(audience.link))
                        span aria-hidden="true" { " →" }
                    }
                }
            }
        }
    }
}
