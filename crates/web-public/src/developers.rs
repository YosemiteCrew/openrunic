//! The page for developers: what another program talks to, the rules of the assistant, and what a change has to pass.

use openrunic_i18n::message;

use crate::page::{Band, Content, Link, Opening, Point, PublicPage};
use crate::{audience, links};

pub(crate) const PAGE: PublicPage = PublicPage {
    path: "/for/developers",
    tab: message!("marketing.developers.metaTitle"),
    description: message!("marketing.developers.metaDescription"),
    opening: Opening {
        overline: message!("marketing.developers.eyebrow"),
        title: message!("marketing.developers.title"),
        lead: message!("marketing.developers.lead"),
        actions: [
            Link {
                label: message!("marketing.cta.readTheSource"),
                address: links::REPOSITORY,
            },
            Link {
                label: message!("marketing.developers.apiDesign"),
                address: links::API_DESIGN,
            },
        ],
        status: Point {
            title: message!("marketing.developers.statusLabel"),
            text: message!("marketing.developers.statusBody"),
        },
    },
    bands: &[
        Band {
            id: "boundary",
            title: message!("marketing.developers.boundary.title"),
            lead: message!("marketing.developers.boundary.lead"),
            content: Content::Points(
                &[
                    Point {
                        title: message!("marketing.developers.boundary.conformance.title"),
                        text: message!("marketing.developers.boundary.conformance.body"),
                    },
                    Point {
                        title: message!("marketing.developers.boundary.relational.title"),
                        text: message!("marketing.developers.boundary.relational.body"),
                    },
                    Point {
                        title: message!("marketing.developers.boundary.middleware.title"),
                        text: message!("marketing.developers.boundary.middleware.body"),
                    },
                    Point {
                        title: message!("marketing.developers.boundary.workspaces.title"),
                        text: message!("marketing.developers.boundary.workspaces.body"),
                    },
                ],
                Some(Link {
                    label: message!("marketing.cta.architecture"),
                    address: links::ARCHITECTURE,
                }),
            ),
        },
        // The assistant is on this page and not on the first one, because it is off until somebody turns it on. A first
        // page that began with it would describe openrunic the wrong way round.
        Band {
            id: "agent",
            title: message!("marketing.developers.agent.title"),
            lead: message!("marketing.developers.agent.lead"),
            content: Content::Points(
                &[
                    Point {
                        title: message!("marketing.developers.agent.separable.title"),
                        text: message!("marketing.developers.agent.separable.body"),
                    },
                    Point {
                        title: message!("marketing.developers.agent.tools.title"),
                        text: message!("marketing.developers.agent.tools.body"),
                    },
                    Point {
                        title: message!("marketing.developers.agent.outbound.title"),
                        text: message!("marketing.developers.agent.outbound.body"),
                    },
                    Point {
                        title: message!("marketing.developers.agent.retrieval.title"),
                        text: message!("marketing.developers.agent.retrieval.body"),
                    },
                ],
                Some(Link {
                    label: message!("marketing.developers.agent.adrLink"),
                    address: links::DECISIONS,
                }),
            ),
        },
        Band {
            id: "bar",
            title: message!("marketing.developers.bar.title"),
            lead: message!("marketing.developers.bar.lead"),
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
        audience::OTHERS,
    ],
};
