//! The page for patients: what the portal shows them, and why the format of their record matters.

use openrunic_i18n::message;

use crate::page::{Band, Content, Link, Opening, Point, PublicPage};
use crate::{audience, links};

pub(crate) const PAGE: PublicPage = PublicPage {
    path: "/for/patients",
    tab: message!("marketing.patients.metaTitle"),
    description: message!("marketing.patients.metaDescription"),
    opening: Opening {
        overline: message!("marketing.patients.eyebrow"),
        title: message!("marketing.patients.title"),
        lead: message!("marketing.patients.lead"),
        actions: [
            Link {
                label: message!("marketing.patients.howThePortalWorks"),
                address: links::PATIENT_PORTAL,
            },
            Link {
                label: message!("marketing.cta.readTheSource"),
                address: links::REPOSITORY,
            },
        ],
        status: Point {
            title: message!("marketing.patients.statusLabel"),
            text: message!("marketing.patients.statusBody"),
        },
    },
    bands: &[
        // Only what is a screen of the portal today.
        Band {
            id: "portal",
            title: message!("marketing.patients.portal.title"),
            lead: message!("marketing.patients.portal.lead"),
            content: Content::Points(
                &[
                    Point {
                        title: message!("marketing.patients.portal.upcoming.title"),
                        text: message!("marketing.patients.portal.upcoming.body"),
                    },
                    Point {
                        title: message!("marketing.patients.portal.record.title"),
                        text: message!("marketing.patients.portal.record.body"),
                    },
                    Point {
                        title: message!("marketing.patients.portal.messages.title"),
                        text: message!("marketing.patients.portal.messages.body"),
                    },
                ],
                None,
            ),
        },
        Band {
            id: "ownership",
            title: message!("marketing.patients.ownership.title"),
            lead: message!("marketing.patients.ownership.lead"),
            content: Content::Points(
                &[
                    Point {
                        title: message!("marketing.patients.ownership.standard.title"),
                        text: message!("marketing.patients.ownership.standard.body"),
                    },
                    Point {
                        title: message!("marketing.patients.ownership.interpretation.title"),
                        text: message!("marketing.patients.ownership.interpretation.body"),
                    },
                    Point {
                        title: message!("marketing.patients.ownership.product.title"),
                        text: message!("marketing.patients.ownership.product.body"),
                    },
                    Point {
                        title: message!("marketing.patients.ownership.advice.title"),
                        text: message!("marketing.patients.ownership.advice.body"),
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
