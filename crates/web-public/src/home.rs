//! The first page: what openrunic is, how it is built, and what it does not claim to be.

use openrunic_i18n::message;

use crate::links;
use crate::page::{Band, Content, Link, Opening, Point, PublicPage};

pub(crate) const PAGE: PublicPage = PublicPage {
    path: "",
    tab: message!("marketing.home.metaTitle"),
    description: message!("marketing.home.metaDescription"),
    opening: Opening {
        overline: message!("marketing.home.eyebrow"),
        title: message!("marketing.tagline"),
        lead: message!("marketing.home.lead"),
        actions: [
            Link {
                label: message!("marketing.cta.readTheSource"),
                address: links::REPOSITORY,
            },
            Link {
                label: message!("marketing.cta.gettingStarted"),
                address: links::GETTING_STARTED,
            },
        ],
        status: Point {
            title: message!("marketing.home.statusLabel"),
            text: message!("marketing.home.statusBody"),
        },
    },
    bands: &[
        Band {
            id: "audiences",
            title: message!("marketing.home.audiences.title"),
            lead: message!("marketing.home.audiences.lead"),
            content: Content::Audiences,
        },
        // Every sentence here can be looked up in the files that make it true.
        Band {
            id: "foundations",
            title: message!("marketing.home.foundations.title"),
            lead: message!("marketing.home.foundations.lead"),
            content: Content::Points(
                &[
                    Point {
                        title: message!("marketing.home.foundations.storage.title"),
                        text: message!("marketing.home.foundations.storage.body"),
                    },
                    Point {
                        title: message!("marketing.home.foundations.audit.title"),
                        text: message!("marketing.home.foundations.audit.body"),
                    },
                    Point {
                        title: message!("marketing.home.foundations.privacy.title"),
                        text: message!("marketing.home.foundations.privacy.body"),
                    },
                    Point {
                        title: message!("marketing.home.foundations.content.title"),
                        text: message!("marketing.home.foundations.content.body"),
                    },
                ],
                Some(Link {
                    label: message!("marketing.cta.decisions"),
                    address: links::DECISIONS,
                }),
            ),
        },
        // These are the sentences of `docs/compliance.md`. They may be shorter there or here, and never softer.
        Band {
            id: "position",
            title: message!("marketing.home.position.title"),
            lead: message!("marketing.home.position.lead"),
            content: Content::Points(
                &[
                    Point {
                        title: message!("marketing.home.position.certified.title"),
                        text: message!("marketing.home.position.certified.body"),
                    },
                    Point {
                        title: message!("marketing.home.position.support.title"),
                        text: message!("marketing.home.position.support.body"),
                    },
                    Point {
                        title: message!("marketing.home.position.advice.title"),
                        text: message!("marketing.home.position.advice.body"),
                    },
                ],
                Some(Link {
                    label: message!("marketing.cta.compliance"),
                    address: links::COMPLIANCE,
                }),
            ),
        },
        Band {
            id: "contribute",
            title: message!("marketing.home.contribute.title"),
            lead: message!("marketing.home.contribute.lead"),
            content: Content::Actions([
                Link {
                    label: message!("marketing.cta.contributing"),
                    address: links::CONTRIBUTING,
                },
                Link {
                    label: message!("marketing.cta.goodFirstIssues"),
                    address: links::GOOD_FIRST_ISSUES,
                },
            ]),
        },
    ],
};
