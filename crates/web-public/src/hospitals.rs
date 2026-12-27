//! The page for hospitals and clinics: what the app for the staff covers, and what it means to run it.

use openrunic_i18n::message;

use crate::page::{Band, Content, Link, Opening, Point, PublicPage};
use crate::{audience, links};

pub(crate) const PAGE: PublicPage = PublicPage {
    path: "/for/hospitals",
    tab: message!("marketing.hospitals.metaTitle"),
    description: message!("marketing.hospitals.metaDescription"),
    opening: Opening {
        overline: message!("marketing.hospitals.eyebrow"),
        title: message!("marketing.hospitals.title"),
        lead: message!("marketing.hospitals.lead"),
        actions: [
            Link {
                label: message!("marketing.cta.readTheSource"),
                address: links::REPOSITORY,
            },
            Link {
                label: message!("marketing.hospitals.selfHosting"),
                address: links::SELF_HOSTING,
            },
        ],
        status: Point {
            title: message!("marketing.hospitals.statusLabel"),
            text: message!("marketing.hospitals.statusBody"),
        },
    },
    bands: &[
        // Only what is a screen of the app today. Nothing here is planned.
        Band {
            id: "coverage",
            title: message!("marketing.hospitals.coverage.title"),
            lead: message!("marketing.hospitals.coverage.lead"),
            content: Content::Points(
                &[
                    Point {
                        title: message!("marketing.hospitals.coverage.frontDesk.title"),
                        text: message!("marketing.hospitals.coverage.frontDesk.body"),
                    },
                    Point {
                        title: message!("marketing.hospitals.coverage.chart.title"),
                        text: message!("marketing.hospitals.coverage.chart.body"),
                    },
                    Point {
                        title: message!("marketing.hospitals.coverage.orders.title"),
                        text: message!("marketing.hospitals.coverage.orders.body"),
                    },
                    Point {
                        title: message!("marketing.hospitals.coverage.revenue.title"),
                        text: message!("marketing.hospitals.coverage.revenue.body"),
                    },
                    Point {
                        title: message!("marketing.hospitals.coverage.admin.title"),
                        text: message!("marketing.hospitals.coverage.admin.body"),
                    },
                ],
                None,
            ),
        },
        Band {
            id: "ownership",
            title: message!("marketing.hospitals.ownership.title"),
            lead: message!("marketing.hospitals.ownership.lead"),
            content: Content::Points(
                &[
                    Point {
                        title: message!("marketing.hospitals.ownership.database.title"),
                        text: message!("marketing.hospitals.ownership.database.body"),
                    },
                    Point {
                        title: message!("marketing.hospitals.ownership.licence.title"),
                        text: message!("marketing.hospitals.ownership.licence.body"),
                    },
                    Point {
                        title: message!("marketing.hospitals.ownership.compliance.title"),
                        text: message!("marketing.hospitals.ownership.compliance.body"),
                    },
                ],
                Some(Link {
                    label: message!("marketing.cta.compliance"),
                    address: links::COMPLIANCE,
                }),
            ),
        },
        audience::OTHERS,
    ],
};
