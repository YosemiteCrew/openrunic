//! The page for developers: what another program talks to, the rules of the assistant, and what a change has to pass.

use openrunic_i18n::message;

use crate::page::{
    Band, Content, Link, Opening, Point, PublicPage, band, leads, public_page, texts,
};
use crate::{audience, links};

pub(crate) const PAGE: PublicPage = public_page! {
    "/for/developers",
    tab "marketing.developers.metaTitle",
    description "marketing.developers.metaDescription",
    overline "marketing.developers.eyebrow",
    title "marketing.developers.title",
    lead "marketing.developers.lead",
    actions [
        "marketing.cta.readTheSource" => links::REPOSITORY,
        "marketing.developers.apiDesign" => links::API_DESIGN,
    ],
    status "marketing.developers.statusLabel" => "marketing.developers.statusBody",
    bands &[
        band!(
            "boundary",
            "marketing.developers.boundary.title",
            "marketing.developers.boundary.lead",
            Content::Points(
                texts![
                    "marketing.developers.boundary.conformance.title" =>
                        "marketing.developers.boundary.conformance.body",
                    "marketing.developers.boundary.relational.title" =>
                        "marketing.developers.boundary.relational.body",
                    "marketing.developers.boundary.middleware.title" =>
                        "marketing.developers.boundary.middleware.body",
                    "marketing.developers.boundary.workspaces.title" =>
                        "marketing.developers.boundary.workspaces.body",
                ],
                Some(leads!("marketing.cta.architecture" => links::ARCHITECTURE)),
            ),
        ),
        // The assistant is on this page and not on the first one, because it is off until somebody turns it on. A first
        // page that began with it would describe openrunic the wrong way round.
        band!(
            "agent",
            "marketing.developers.agent.title",
            "marketing.developers.agent.lead",
            Content::Points(
                texts![
                    "marketing.developers.agent.separable.title" => "marketing.developers.agent.separable.body",
                    "marketing.developers.agent.tools.title" => "marketing.developers.agent.tools.body",
                    "marketing.developers.agent.outbound.title" => "marketing.developers.agent.outbound.body",
                    "marketing.developers.agent.retrieval.title" => "marketing.developers.agent.retrieval.body",
                ],
                Some(leads!("marketing.developers.agent.adrLink" => links::DECISIONS)),
            ),
        ),
        band!(
            "bar",
            "marketing.developers.bar.title",
            "marketing.developers.bar.lead",
            Content::Actions([
                leads!("marketing.cta.contributing" => links::CONTRIBUTING),
                leads!("marketing.cta.goodFirstIssues" => links::GOOD_FIRST_ISSUES),
            ]),
        ),
        audience::OTHERS,
    ],
};
