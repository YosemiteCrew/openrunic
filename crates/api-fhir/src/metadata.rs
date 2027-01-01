//! What this server can do, for a program that asks before it begins: the capability statement.
//!
//! It is made of the same list as the routes, so it can neither promise what is not there nor keep quiet
//! about what is.

use std::sync::Arc;

use openrunic_api_core::{Method, Problem, Response, Route, Shared, Visitor, anyone};
use openrunic_fhir::FHIR_VERSION;
use openrunic_schema::Instant;
use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    RESOURCES,
    export::OPERATIONS,
    path,
    resource::Served,
    search::{COUNT, OFFSET},
    serve::fhir,
};

/// Where the profiles of US Core are.
const US_CORE: &str = "http://hl7.org/fhir/us/core/StructureDefinition";

const ABOUT: &str = "US Core-shaped R4 endpoint. Search implements the must-support parameters per \
                     resource against relational columns; chaining, `_include` and `_revinclude` are \
                     rejected with an OperationOutcome rather than silently ignored. A search for a \
                     code or an identifier, and for the `target` or `agent` of a Provenance, can name \
                     several, separated by commas, and finds what has one of them; `\\,` is a comma inside a \
                     value. Any other reference, `_id`, a date and a value from a fixed list, such as a \
                     status, can only be one, and the name of a person, an organisation or a site is looked \
                     for as it is written, commas included. Authorisation is SMART on FHIR: a patient-scoped \
                     token is confined to its launch context by the data layer, not by a filter a handler \
                     applies.";

/// The statement without the moment it is asked for.
struct Statement(Value);

pub(crate) fn route() -> Route {
    let statement = Arc::new(Statement(statement()));
    Route::unlisted(Method::GET, path::METADATA, anyone(read)).with(statement)
}

async fn read(_: &mut Visitor, Shared(statement): Shared<Statement>) -> Result<Response, Problem> {
    let mut statement = statement.0.clone();
    if let Some(date) = statement.get_mut("date") {
        *date = json!(Instant::now());
    }
    fhir(&statement)
}

fn statement() -> Value {
    json!({
        "resourceType": "CapabilityStatement",
        "status": "active",
        "date": null,
        "kind": "instance",
        "software": { "name": "openrunic", "version": env!("CARGO_PKG_VERSION") },
        "implementation": { "description": "openrunic EMR FHIR R4 endpoint" },
        "fhirVersion": FHIR_VERSION,
        "format": ["application/fhir+json"],
        "rest": [Endpoint {
            mode: "server",
            documentation: ABOUT,
            security: json!({ "service": [{ "text": "SMART on FHIR (bearer)" }] }),
            resource: RESOURCES.iter().map(described).collect(),
            operation: operations(None),
        }],
    })
}

/// What stands under `rest`. FHIR has no empty lists, so one without anything in it is left out.
#[derive(Serialize)]
struct Endpoint {
    mode: &'static str,
    documentation: &'static str,
    security: Value,
    resource: Vec<Described>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    operation: Vec<Value>,
}

/// What it says about a kind of resource.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Described {
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    supported_profile: Option<[String; 1]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    documentation: Option<&'static str>,
    interaction: Vec<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    operation: Vec<Value>,
    search_param: Vec<Value>,
}

fn described(served: &Served) -> Described {
    let others = (served.others)();
    let interactions = ["read", "search-type"].into_iter();
    let interactions = interactions.chain(others.iter().map(|(code, _)| *code));
    let parameter = |name: &str, kind: Value, says: &str| json!({ "name": name, "type": kind, "documentation": says });
    let own = served.parameters.iter();
    let own = own.map(|own| parameter(own.name, json!(own.kind), own.says));
    let paging = [
        parameter(COUNT, json!("number"), "Page size, 1 to 100."),
        parameter(
            OFFSET,
            json!("number"),
            "Zero-based offset into the result set. Must be a multiple of `_count`.",
        ),
    ];
    Described {
        kind: served.kind,
        supported_profile: served
            .profile
            .map(|profile| [format!("{US_CORE}/{profile}")]),
        documentation: served.documentation,
        interaction: interactions.map(|code| json!({ "code": code })).collect(),
        operation: operations(Some(served.kind)),
        search_param: own.chain(paging).collect(),
    }
}

/// The operations of a kind of resource, or those of the server as a whole.
fn operations(kind: Option<&str>) -> Vec<Value> {
    let operations = OPERATIONS.iter().filter(|(on, ..)| *on == kind);
    operations
        .map(|(_, name, definition)| json!({ "name": name, "definition": definition }))
        .collect()
}
