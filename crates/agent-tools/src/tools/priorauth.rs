//! `priorauth.assemblePacket` and `priorauth.prepareFromCase`: what a payer is sent to ask for its
//! permission.
//!
//! The packet is put together by code, from coded values and in the shape the payer expects. The
//! model writes the justification and nothing else. Letters a model writes whole argue well and get
//! the paperwork wrong, so the two are kept apart here and not only asked for apart.

use openrunic_schema::Day;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::{
    cases::{Case, Form, Stored},
    shared::{Coded, NOTHING},
};
use crate::{
    Affected, Commit, Context, Definition, Draft, Effect, Error, Method, Proposal, Surface, Tier,
    Tool,
};

const PREPARE: &str = "priorauth.prepareFromCase";

/// Assembles a packet from values the caller gives.
#[must_use]
pub fn priorauth_assemble_packet() -> Tool {
    let definition = Definition {
        id: "priorauth.assemblePacket",
        tier: Tier::Draft,
        surface: Surface::Staff,
        scopes: &["form.write"],
        summary: "Assembles a prior-authorisation packet from the record and drafts the justification section.",
        activity: "Assembling a prior-authorisation packet",
        most_rows: 1,
        open_chart_only: false,
    };
    Tool::new(definition, assemble)
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Packet {
    payer: Coded,
    #[schemars(length(min = 1, max = 64))]
    member_id: String,
    service_code: Coded,
    #[schemars(length(min = 1, max = 12))]
    diagnosis_codes: Vec<Coded>,
    #[schemars(range(min = 1, max = 999))]
    requested_units: u16,
    start_date: Day,
    rendering_provider_id: Uuid,
    // The one field the model writes. Everything above is a value from the record.
    #[schemars(length(min = 1, max = 3000))]
    justification: String,
}

async fn assemble(packet: Packet, _: Context) -> Result<Draft, Error> {
    let payer = packet.payer.display.as_ref().unwrap_or(&packet.payer.code);
    Ok(Draft::from(Proposal {
        kind: "form.priorAuthorisation".to_owned(),
        effect: vec![
            Effect::new("Payer", payer),
            Effect::new("Service", &packet.service_code.code),
            Effect::new("Units requested", packet.requested_units),
            Effect::new("Start date", packet.start_date),
        ],
        affects: Vec::new(),
        commit: Commit {
            method: Method::Post,
            path: "/bff/v0/forms".to_owned(),
            body: json!({
                "kind": "prior-authorisation",
                "status": "draft",
                "payer": packet.payer,
                "memberId": packet.member_id,
                "serviceCode": packet.service_code,
                "diagnosisCodes": packet.diagnosis_codes,
                "requestedUnits": packet.requested_units,
                "startDate": packet.start_date,
                "renderingProviderId": packet.rendering_provider_id,
                "justification": packet.justification,
            }),
        },
        derived_from_untrusted: false,
    }))
}

/// Prepares a packet from a form that is already there, with what it still lacks.
///
/// It only reads. What it gives back is a preview, and a person decides whether to save it or to
/// send it.
#[must_use]
pub fn priorauth_prepare_from_case() -> Tool {
    let definition = Definition {
        id: PREPARE,
        tier: Tier::Draft,
        surface: Surface::Staff,
        scopes: &["form.read", "form.write"],
        summary: "Prepares a prior-authorisation packet from an existing form, with evidence review and preview.",
        activity: "Preparing prior-authorisation packet from case",
        most_rows: 1,
        open_chart_only: false,
    };
    Tool::new(definition, prepare)
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FormReference {
    form_id: Uuid,
    payer_profile: Coded,
}

async fn prepare(asked: FormReference, context: Context) -> Result<Draft, Error> {
    let case = Case::<Form>::read(PREPARE, asked.form_id, &asked.payer_profile, &context).await?;
    let requirements = case.requirements();
    let form = case.known;

    let service = form.service_code.as_ref().map(|service| &service.code);
    let payer = form.payer.as_ref().map(|payer| {
        let display = payer.display.as_ref().filter(|display| !display.is_empty());
        display.unwrap_or(&payer.code)
    });
    let units = form.requested_units.unwrap_or(0.into());
    let start = form.start_date.unwrap_or_default();
    let mut effect = vec![
        Effect::new("Payer", payer.map_or(NOTHING, String::as_str)),
        Effect::new("Service", service.map_or(NOTHING, String::as_str)),
        Effect::new("Units requested", &units),
        Effect::new("Start date", &start),
    ];
    effect.extend(requirements.effect);
    Ok(Draft::from(Proposal {
        kind: "form.priorAuthorisation".to_owned(),
        effect,
        affects: vec![Affected::new(Form::KIND, asked.form_id)],
        commit: Commit {
            method: Method::Post,
            path: "/bff/v0/forms".to_owned(),
            body: json!({
                "kind": "prior-authorisation",
                "status": "draft",
                "payer": form.payer.map_or_else(
                    || json!({ "system": "", "code": "", "display": "" }),
                    |payer| json!(payer),
                ),
                "memberId": form.member_id.unwrap_or_default(),
                "serviceCode": form.service_code.map_or_else(
                    || json!({ "system": "", "code": "" }),
                    |service| json!(service),
                ),
                "diagnosisCodes": form.diagnosis_codes,
                "requestedUnits": units,
                "startDate": start,
                "renderingProviderId": form.rendering_provider_id.unwrap_or_default(),
                "justification": form.justification.unwrap_or_default(),
                "citations": requirements.citations,
            }),
        },
        derived_from_untrusted: false,
    }))
}
