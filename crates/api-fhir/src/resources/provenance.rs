//! Who did what, from the audit trail.

use openrunic_api_core::{Page, Paging, Permission, Problem, limits::Chart};
use openrunic_database::{Filter, Order, tables::records::AuditEvent};
use openrunic_fhir::{provenance, tables_of};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    parameter::{Kind, Parameter},
    resource::{Records, Resource, Source},
};

/// An entry of the audit trail. No route reaches that table as it does every other, so it has a type of
/// its own here.
pub struct Entry(AuditEvent);

impl Source for Entry {
    /// It is about the practice, and no part of what is in a chart.
    const CHART: Chart = Chart::Staff;

    async fn page(
        records: &mut Records<'_>,
        filter: &Filter,
        order: &[Order],
        paging: Paging,
    ) -> Result<Page<Self>, Problem> {
        let Page { data, page } = records.audit_log()?.list(filter, order, paging).await?;
        let data = data.into_iter().map(Self).collect();
        Ok(Page { data, page })
    }

    async fn one(records: &mut Records<'_>, id: Uuid, _: Filter) -> Result<Self, Problem> {
        records.audit_log()?.read(id).await.map(Self)
    }
}

impl Resource for Entry {
    const KIND: &'static str = "Provenance";
    const PROFILE: Option<&'static str> = Some("us-core-provenance");
    /// A program that may read a chart does not learn from it who else has.
    const NEEDS: Permission = Permission::AuditRead;
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::by(
            "target",
            Kind::Reference,
            "The record the provenance is about.",
            target,
        ),
        Parameter::date("recorded", "When the action was recorded.", "occurredAt"),
        Parameter::by("agent", Kind::Reference, "Who acted.", agent),
    ];
    const ORDER: &'static [Order] = &[Order::Falling("occurredAt")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(provenance(&self.0))
    }
}

/// An entry can be about anything, and whoever knows only the identifier finds it as well. It need not be
/// one that was given out here, because the trail has what was asked for.
fn target(filter: Filter, sought: &str) -> Result<Filter, String> {
    let Some((kind, id)) = sought.split_once('/') else {
        return Ok(filter.is("targetId", sought));
    };
    let mut tables: Vec<&str> = tables_of(kind).collect();
    if tables.is_empty() {
        // What FHIR has no kind for goes by our own name, in the resource too.
        tables.push(kind);
    }
    let filter = filter.is_one_of("targetType", tables);
    Ok(filter.is("targetId", id))
}

/// Whoever signs people in decides what they are known by, so it can be any text.
fn agent(filter: Filter, sought: &str) -> Result<Filter, String> {
    let id = match sought.split_once('/') {
        Some(("Practitioner", id)) => id,
        Some(_) => return Err("expected Practitioner/{id} or a bare id".to_owned()),
        None => sought,
    };
    Ok(filter.is("actorId", id))
}
