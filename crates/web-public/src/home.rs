//! The first page: what openrunic is, how it is built, and what it does not claim to be.

use openrunic_i18n::message;

use crate::links;
use crate::page::{
    Band, Content, Link, Opening, Point, PublicPage, band, leads, public_page, texts,
};

pub(crate) const PAGE: PublicPage = public_page! {
    "",
    tab "marketing.home.metaTitle",
    description "marketing.home.metaDescription",
    overline "marketing.home.eyebrow",
    title "marketing.tagline",
    lead "marketing.home.lead",
    actions [
        "marketing.cta.readTheSource" => links::REPOSITORY,
        "marketing.cta.gettingStarted" => links::GETTING_STARTED,
    ],
    status "marketing.home.statusLabel" => "marketing.home.statusBody",
    bands &[
        band!(
            "audiences",
            "marketing.home.audiences.title",
            "marketing.home.audiences.lead",
            Content::Audiences,
        ),
        // Every sentence here can be looked up in the files that make it true.
        band!(
            "foundations",
            "marketing.home.foundations.title",
            "marketing.home.foundations.lead",
            Content::Points(
                texts![
                    "marketing.home.foundations.storage.title" => "marketing.home.foundations.storage.body",
                    "marketing.home.foundations.audit.title" => "marketing.home.foundations.audit.body",
                    "marketing.home.foundations.privacy.title" => "marketing.home.foundations.privacy.body",
                    "marketing.home.foundations.content.title" => "marketing.home.foundations.content.body",
                ],
                Some(leads!("marketing.cta.decisions" => links::DECISIONS)),
            ),
        ),
        // These are the sentences of `docs/compliance.md`. They may be shorter there or here, and never softer.
        band!(
            "position",
            "marketing.home.position.title",
            "marketing.home.position.lead",
            Content::Points(
                texts![
                    "marketing.home.position.certified.title" => "marketing.home.position.certified.body",
                    "marketing.home.position.support.title" => "marketing.home.position.support.body",
                    "marketing.home.position.advice.title" => "marketing.home.position.advice.body",
                ],
                Some(leads!("marketing.cta.compliance" => links::COMPLIANCE)),
            ),
        ),
        band!(
            "contribute",
            "marketing.home.contribute.title",
            "marketing.home.contribute.lead",
            Content::Actions([
                leads!("marketing.cta.contributing" => links::CONTRIBUTING),
                leads!("marketing.cta.goodFirstIssues" => links::GOOD_FIRST_ISSUES),
            ]),
        ),
    ],
};
