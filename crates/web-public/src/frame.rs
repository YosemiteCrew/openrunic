//! What stands around every public page: the masthead, the closing band, and what the head says to a search engine.

use maud::{Html, html};
use openrunic_app_core::{Page, Public};
use openrunic_i18n::{Language, Message, message, say};
use openrunic_ui::{Logo, LogoTheme, LogoVariant};

use crate::audience::{AUDIENCES, address};
use crate::page::{Link, PublicPage};
use crate::{home, links};

/// The id of the element with the page in it. The link past the masthead leads there, as it does on every other page of
/// the app.
const MAIN: &str = "main-content";

/// The mark at the smallest size that it may have: 120 by 33 pixels.
const MARK: Logo = Logo {
    variant: LogoVariant::Horizontal,
    theme: LogoTheme::Ink,
    height: 33,
};

/// The masthead, the page, and the closing band.
///
/// The addresses in the head have no host in front, because the project has none that it calls the real one. Each page
/// names itself, and the same page in every language: a search engine would otherwise have to guess that they are
/// one page, and which of them to show to whom.
pub(crate) fn around(t: Language, page: &PublicPage, bands: Html) -> Page {
    let title = t.text(page.tab);
    let body = html! {
        (masthead(t, page.path))
        main id=(MAIN) class="or-mk-main" tabindex="-1" { (bands) }
        (closing(t))
    };
    let head = html! {
        link rel="canonical" href=(address(t, page.path));
        @for language in Language::ALL {
            link rel="alternate" hreflang=(language.tag()) href=(address(language, page.path));
        }
    };
    // The name of the first page begins with that of the project already.
    let tab = if page.path == home::PAGE.path {
        title.to_owned()
    } else {
        format!("{title} - openrunic")
    };
    Page {
        public: Some(Public {
            language: t,
            title: tab,
            description: t.text(page.description).to_owned(),
            head: Some(head),
        }),
        ..Page::new(title, body)
    }
}

/// There is no button for a menu: four short words fit on a phone in two rows.
fn masthead(t: Language, here: &str) -> Html {
    html! {
        header class="or-mk-header" {
            div class="or-mk-header__inner" {
                a class="or-mk-header__home" href=(address(t, home::PAGE.path)) data-plain
                    aria-label=(say!(t, "marketing.header.home")) { (MARK) }
                nav class="or-mk-header__nav" aria-label=(say!(t, "marketing.header.siteNav")) {
                    ul class="or-mk-header__list" {
                        @for audience in &AUDIENCES {
                            @let is_here = audience.path == here;
                            li {
                                a class={
                                        "or-mk-header__link"
                                        @if is_here { " or-mk-header__link--current" }
                                    }
                                    href=(address(t, audience.path)) data-plain
                                    aria-current=[is_here.then_some("page")] {
                                    (t.text(audience.name))
                                }
                            }
                        }
                        li {
                            a class="or-mk-header__link" href=(links::REPOSITORY) {
                                (say!(t, "marketing.source"))
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Some links of the closing band.
struct Column {
    title: Message,
    links: [Link; 4],
}

/// How to read the project, how to work on it, and by which rules it goes. All of it is at the address of the
/// repository, as is every other place outside of this server that these pages lead to.
const COLUMNS: [Column; 3] = [
    Column {
        title: message!("marketing.footer.project"),
        links: [
            Link {
                label: message!("marketing.source"),
                address: links::REPOSITORY,
            },
            Link {
                label: message!("marketing.footer.documentation"),
                address: links::WIKI,
            },
            Link {
                label: message!("marketing.footer.architecture"),
                address: links::ARCHITECTURE,
            },
            Link {
                label: message!("marketing.footer.roadmap"),
                address: links::ROADMAP,
            },
        ],
    },
    Column {
        title: message!("marketing.footer.contribute"),
        links: [
            Link {
                label: message!("marketing.cta.contributing"),
                address: links::CONTRIBUTING,
            },
            Link {
                label: message!("marketing.cta.goodFirstIssues"),
                address: links::GOOD_FIRST_ISSUES,
            },
            Link {
                label: message!("marketing.footer.discussions"),
                address: links::DISCUSSIONS,
            },
            Link {
                label: message!("marketing.footer.conduct"),
                address: links::CONDUCT,
            },
        ],
    },
    Column {
        title: message!("marketing.footer.governance"),
        links: [
            Link {
                label: message!("marketing.footer.licence"),
                address: links::LICENCE,
            },
            Link {
                label: message!("marketing.footer.compliance"),
                address: links::COMPLIANCE,
            },
            Link {
                label: message!("marketing.footer.security"),
                address: links::SECURITY,
            },
            Link {
                label: message!("marketing.footer.decisions"),
                address: links::DECISIONS,
            },
        ],
    },
];

/// Its last lines say on every page that this is not a certified device. Nobody has to look for that.
fn closing(t: Language) -> Html {
    html! {
        footer class="or-mk-footer" {
            div class="or-mk-footer__inner" {
                div class="or-mk-footer__brand" {
                    (MARK)
                    p class="or-small or-mk-footer__note" { (say!(t, "marketing.footer.note")) }
                }
                div class="or-mk-footer__columns" {
                    @for column in &COLUMNS {
                        nav class="or-mk-footer__column" aria-label=(t.text(column.title)) {
                            p class="or-overline or-mk-footer__column-title" { (t.text(column.title)) }
                            ul class="or-mk-footer__links" {
                                @for link in &column.links {
                                    li {
                                        a class="or-mk-footer__link" href=(link.address) {
                                            (t.text(link.label))
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            div class="or-mk-footer__bottom" {
                p { (say!(t, "marketing.footer.notDevice")) }
                p { (say!(t, "marketing.footer.copyright")) }
            }
        }
    }
}
