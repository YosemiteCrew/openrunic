//! The page for patients: what the portal shows them, and why the format of their record matters.

use openrunic_i18n::message;

use crate::page::{
    Band, Content, Link, Opening, Point, PublicPage, band, leads, public_page, texts,
};
use crate::{audience, links};

pub(crate) const PAGE: PublicPage = public_page! {
    "/for/patients",
    tab "marketing.patients.metaTitle",
    description "marketing.patients.metaDescription",
    overline "marketing.patients.eyebrow",
    title "marketing.patients.title",
    lead "marketing.patients.lead",
    actions [
        "marketing.patients.howThePortalWorks" => links::PATIENT_PORTAL,
        "marketing.cta.readTheSource" => links::REPOSITORY,
    ],
    status "marketing.patients.statusLabel" => "marketing.patients.statusBody",
    bands &[
        // Only what is a screen of the portal today.
        band!(
            "portal",
            "marketing.patients.portal.title",
            "marketing.patients.portal.lead",
            Content::Points(
                texts![
                    "marketing.patients.portal.upcoming.title" => "marketing.patients.portal.upcoming.body",
                    "marketing.patients.portal.record.title" => "marketing.patients.portal.record.body",
                    "marketing.patients.portal.messages.title" => "marketing.patients.portal.messages.body",
                ],
                None,
            ),
        ),
        band!(
            "ownership",
            "marketing.patients.ownership.title",
            "marketing.patients.ownership.lead",
            Content::Points(
                texts![
                    "marketing.patients.ownership.standard.title" => "marketing.patients.ownership.standard.body",
                    "marketing.patients.ownership.interpretation.title" =>
                        "marketing.patients.ownership.interpretation.body",
                    "marketing.patients.ownership.product.title" => "marketing.patients.ownership.product.body",
                    "marketing.patients.ownership.advice.title" => "marketing.patients.ownership.advice.body",
                ],
                Some(leads!("marketing.cta.compliance" => links::COMPLIANCE)),
            ),
        ),
        audience::OTHERS,
    ],
};
