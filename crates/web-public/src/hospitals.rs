//! The page for hospitals and clinics: what the app for the staff covers, and what it means to run it.

use openrunic_i18n::message;

use crate::page::{
    Band, Content, Link, Opening, Point, PublicPage, band, leads, public_page, texts,
};
use crate::{audience, links};

pub(crate) const PAGE: PublicPage = public_page! {
    "/for/hospitals",
    tab "marketing.hospitals.metaTitle",
    description "marketing.hospitals.metaDescription",
    overline "marketing.hospitals.eyebrow",
    title "marketing.hospitals.title",
    lead "marketing.hospitals.lead",
    actions [
        "marketing.cta.readTheSource" => links::REPOSITORY,
        "marketing.hospitals.selfHosting" => links::SELF_HOSTING,
    ],
    status "marketing.hospitals.statusLabel" => "marketing.hospitals.statusBody",
    bands &[
        // Only what is a screen of the app today. Nothing here is planned.
        band!(
            "coverage",
            "marketing.hospitals.coverage.title",
            "marketing.hospitals.coverage.lead",
            Content::Points(
                texts![
                    "marketing.hospitals.coverage.frontDesk.title" => "marketing.hospitals.coverage.frontDesk.body",
                    "marketing.hospitals.coverage.chart.title" => "marketing.hospitals.coverage.chart.body",
                    "marketing.hospitals.coverage.orders.title" => "marketing.hospitals.coverage.orders.body",
                    "marketing.hospitals.coverage.revenue.title" => "marketing.hospitals.coverage.revenue.body",
                    "marketing.hospitals.coverage.admin.title" => "marketing.hospitals.coverage.admin.body",
                ],
                None,
            ),
        ),
        band!(
            "ownership",
            "marketing.hospitals.ownership.title",
            "marketing.hospitals.ownership.lead",
            Content::Points(
                texts![
                    "marketing.hospitals.ownership.database.title" => "marketing.hospitals.ownership.database.body",
                    "marketing.hospitals.ownership.licence.title" => "marketing.hospitals.ownership.licence.body",
                    "marketing.hospitals.ownership.compliance.title" =>
                        "marketing.hospitals.ownership.compliance.body",
                ],
                Some(leads!("marketing.cta.compliance" => links::COMPLIANCE)),
            ),
        ),
        audience::OTHERS,
    ],
};
