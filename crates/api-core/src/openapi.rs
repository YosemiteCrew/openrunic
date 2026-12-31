//! The published description of the API, put together from the routes themselves.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use axum::http::{Extensions, Method};
use openrunic_schema::{Reader, document_as_written};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use crate::{ProblemDocument, Route, route::Published};

/// What the inputs and the answers of a function say about its route.
#[derive(Clone, Debug, Default)]
pub struct Operation {
    pub(crate) has_id: bool,
    /// What the path calls something that has no identifier.
    pub(crate) named: Option<Value>,
    pub(crate) query: Option<Value>,
    pub(crate) body: Option<Value>,
    pub(crate) answers: BTreeMap<u16, Option<Value>>,
    /// The function makes its answer itself, so nothing is known about it.
    pub(crate) speaks_for_itself: bool,
    /// What reads the inputs, made once.
    pub(crate) at_hand: Extensions,
}

impl Operation {
    pub(crate) fn reads<T: DeserializeOwned + 'static>(&mut self, description: &Value) {
        self.at_hand.insert(Arc::new(Reader::<T>::of(description)));
    }
}

/// The sentences for the usual problems.
const USUAL: [(u16, &str); 5] = [
    (401, "No usable bearer token."),
    (
        403,
        "The role lacks the permission, or the facility is not granted.",
    ),
    (404, "No such record in this organisation."),
    (
        409,
        "Somebody else is busy with the same record. It can be tried again.",
    ),
    (422, "The body failed validation."),
];

/// The OpenAPI document of these routes.
///
/// # Errors
///
/// When two routes share a name, when a route says something about an answer that its function never
/// gives, or nothing about one that it does, when the path and the inputs disagree about whether there
/// is an identifier, and when a route needs no permission and has no description that says why.
pub fn document<'a>(routes: impl IntoIterator<Item = &'a Route>) -> Result<Value, String> {
    let mut paths: Map<String, Value> = Map::new();
    let mut names = BTreeSet::new();
    let mut tags = BTreeSet::new();
    for route in routes {
        let Some(about) = &route.about else {
            continue;
        };
        if !names.insert(about.operation.as_str()) {
            return Err(format!("two routes are called {}", about.operation));
        }
        tags.insert(about.tag);
        let described = describe(route, about)
            .map_err(|problem| format!("{} {}: {problem}", route.method, route.path))?;
        let path = paths.entry(route.path.clone()).or_insert_with(|| json!({}));
        path[route.method.as_str().to_ascii_lowercase()] = described;
    }
    let tags: Vec<_> = tags.iter().map(|tag| json!({ "name": tag })).collect();
    Ok(json!({
        "openapi": "3.1.0",
        "info": {
            "title": "openrunic internal API",
            "version": env!("CARGO_PKG_VERSION"),
            "description": "The internal REST surface behind openrunic web and portal. Unstable and \
                first-party only: it changes with the screens it serves. For a program of your own \
                there is FHIR R4, described by the CapabilityStatement at /fhir/metadata.",
        },
        "paths": paths,
        "components": {
            "securitySchemes": {
                "bearerAuth": { "type": "http", "scheme": "bearer", "bearerFormat": "JWT" },
            },
        },
        "security": [{ "bearerAuth": [] }],
        "tags": tags,
    }))
}

fn describe(route: &Route, about: &Published) -> Result<Value, String> {
    let operation = &route.handler.operation;
    let is_named = operation.has_id || operation.named.is_some();
    if route.path.contains("{id}") != is_named {
        return Err("the path and the inputs disagree about the identifier".to_owned());
    }
    // Whoever reads the document has to be able to tell a decision from an oversight.
    if route.permissions().is_none_or(<[_]>::is_empty) && about.description.is_empty() {
        return Err("it needs no permission and its description does not say why".to_owned());
    }
    let mut described = Map::new();
    let mut say = |name: &str, what: Value| {
        described.insert(name.to_owned(), what);
    };
    say("operationId", json!(about.operation));
    say("summary", json!(about.summary));
    say("tags", json!([about.tag]));
    say("responses", responses(route, about)?);
    if !about.description.is_empty() {
        say("description", json!(about.description));
    }
    let mut parameters = Vec::new();
    if is_named {
        let identifier = json!({ "type": "string", "format": "uuid" });
        parameters.push(json!({
            "name": "id",
            "in": "path",
            "required": true,
            "description": about.id,
            "schema": operation.named.as_ref().unwrap_or(&identifier),
        }));
    }
    parameters.extend(operation.query.iter().flat_map(query_parameters));
    if !parameters.is_empty() {
        say("parameters", parameters.into());
    }
    if let Some(body) = &operation.body {
        say(
            "requestBody",
            json!({ "required": true, "content": { "application/json": { "schema": body } } }),
        );
    }
    match route.permissions() {
        None => {}
        Some([]) => say("x-openrunic-authenticated", json!(true)),
        Some([only]) => say("x-openrunic-permission", json!(only)),
        Some(several) => {
            say("x-openrunic-permission", json!(several.first()));
            say("x-openrunic-permissions", json!(several));
        }
    }
    Ok(described.into())
}

fn responses(route: &Route, about: &Published) -> Result<Value, String> {
    let operation = &route.handler.operation;
    let mut responses = Map::new();
    for (status, content) in &operation.answers {
        let text = about.answers.get(status);
        let text = text.ok_or_else(|| format!("nothing is said about its answer {status}"))?;
        let response = match content {
            None => json!({ "description": text }),
            Some(content) => {
                let content = json!({ "application/json": { "schema": content } });
                json!({ "description": text, "content": content })
            }
        };
        responses.insert(status.to_string(), response);
    }
    let problem = published(closed(document_as_written::<ProblemDocument>()));
    let mut problems: BTreeMap<u16, String> = BTreeMap::new();
    for (status, text) in &about.answers {
        if operation.answers.contains_key(status) {
            continue;
        }
        if *status >= 400 {
            problems.insert(*status, (*text).to_owned());
        } else if operation.speaks_for_itself {
            responses.insert(status.to_string(), json!({ "description": text }));
        } else {
            return Err(format!("it never answers {status}"));
        }
    }
    if let Some(text) = malformed(operation) {
        problems.entry(400).or_insert(text);
    }
    for (status, text) in USUAL {
        let is_known = route.permissions().is_some();
        let happens = match status {
            401 => is_known,
            403 => route.permissions().is_some_and(|needed| !needed.is_empty()),
            404 => operation.has_id,
            // Whoever only reads waits for nobody.
            409 => is_known && route.method != Method::GET,
            422 => operation.body.is_some(),
            _ => false,
        };
        if happens {
            problems.entry(status).or_insert_with(|| text.to_owned());
        }
    }
    for (status, text) in problems {
        let content = json!({ "application/json": { "schema": problem } });
        let response = json!({ "description": text, "content": content });
        responses.insert(status.to_string(), response);
    }
    Ok(responses.into())
}

/// What about a request to this route may not be readable at all.
fn malformed(operation: &Operation) -> Option<String> {
    let is_named = operation.has_id || operation.named.is_some();
    let parts = [
        (is_named, "the identifier is not valid"),
        (operation.query.is_some(), "the query string is not valid"),
        (operation.body.is_some(), "the body is not JSON"),
    ];
    let parts = parts.into_iter().filter(|(is_there, _)| *is_there);
    let parts: Vec<_> = parts.map(|(_, part)| part).collect();
    let text = parts.join(", or ");
    text.strip_prefix('t').map(|text| format!("T{text}."))
}

/// One parameter for each field of what is read from the query string.
fn query_parameters(query: &Value) -> Vec<Value> {
    let required = query["required"].as_array();
    let is_required = |name: &str| required.is_some_and(|names| names.iter().any(|n| n == name));
    let fields = query["properties"].as_object();
    let parameter = |(name, schema): (&String, &Value)| json!({ "name": name, "in": "query", "required": is_required(name), "schema": schema });
    fields.into_iter().flatten().map(parameter).collect()
}

/// The same description, for objects that have no field besides those that are named. One that says
/// itself what else it may have keeps that.
pub(crate) fn closed(mut description: Value) -> Value {
    each_schema(&mut description, &|schema| {
        let is_object = schema.get("type") == Some(&json!("object"));
        if is_object && !schema.contains_key("additionalProperties") {
            schema.entry("properties").or_insert_with(|| json!({}));
            schema.insert("additionalProperties".to_owned(), json!(false));
        }
    });
    description
}

/// The same description without what is of use only here: what a field is called in the program, how
/// its number is stored, and the comments, which speak to whoever works on this code.
pub(crate) fn published(mut description: Value) -> Value {
    each_schema(&mut description, &|schema| {
        // A choice between one thing is that thing. This comes first, because it has remarks too.
        if let Some([only]) = schema
            .get("anyOf")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            && let Value::Object(only) = only.clone()
        {
            schema.shift_remove("anyOf");
            schema.extend(only);
        }
        schema.shift_remove("title");
        schema.shift_remove("description");
        let is_text = schema.get("format").is_some_and(|format| {
            ["date", "date-time", "email", "uri", "uuid"]
                .iter()
                .any(|known| format == known)
        });
        if !is_text {
            schema.shift_remove("format");
        }
    });
    description
}

/// Does something with a schema and with every schema in it. Where it says only `true`, which is that
/// anything will do, it says the same with an empty one afterwards, so that every schema is an object.
fn each_schema(schema: &mut Value, change: &impl Fn(&mut Map<String, Value>)) {
    if *schema == Value::Bool(true) {
        *schema = json!({});
    }
    let Value::Object(words) = schema else {
        return;
    };
    change(words);
    for (word, value) in words {
        match (word.as_str(), value) {
            ("properties" | "patternProperties" | "$defs", Value::Object(named)) => {
                named
                    .values_mut()
                    .for_each(|schema| each_schema(schema, change));
            }
            ("anyOf" | "oneOf" | "allOf" | "prefixItems", Value::Array(several)) => {
                several
                    .iter_mut()
                    .for_each(|schema| each_schema(schema, change));
            }
            ("items" | "additionalProperties" | "not", schema) => each_schema(schema, change),
            _ => {}
        }
    }
}
