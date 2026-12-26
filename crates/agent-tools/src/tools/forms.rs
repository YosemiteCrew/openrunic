//! `forms.draftDefinition`: a form for an administrator to look over before anybody fills it in.
//!
//! It is about a form and about no patient, which makes it the safest useful thing on the list.
//! Publishing the form stays something a person does.

use std::collections::HashSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    Commit, Context, Definition, Draft, Effect, Error, Method, Proposal, Surface, Tier, Tool,
};

const ID: &str = "forms.draftDefinition";

/// Drafts the definition of a form.
#[must_use]
pub fn forms_draft_definition() -> Tool {
    let definition = Definition {
        id: ID,
        tier: Tier::Draft,
        surface: Surface::Staff,
        scopes: &["form.write"],
        summary: "Drafts a form definition for an administrator to review before it is published.",
        activity: "Drafting a form definition",
        most_rows: 1,
        open_chart_only: false,
    };
    Tool::new(definition, draft)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Form {
    #[schemars(length(min = 1, max = 120))]
    title: String,
    #[schemars(length(min = 1, max = 400))]
    purpose: String,
    #[schemars(length(min = 1, max = 60))]
    fields: Vec<Field>,
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
struct Field {
    #[schemars(length(min = 1, max = 48), regex(pattern = "^[a-z][a-zA-Z0-9]*$"))]
    key: String,
    #[schemars(length(min = 1, max = 120))]
    label: String,
    #[serde(rename = "type")]
    #[schemars(extend("enum" = ["text", "longText", "number", "date", "boolean", "choice"]))]
    kind: String,
    required: bool,
    // What there is to choose from, in a `choice` only.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 24), inner(length(min = 1, max = 80)))]
    options: Option<Vec<String>>,
}

async fn draft(form: Form, _: Context) -> Result<Draft, Error> {
    let too_few = |field: &Field| {
        field.kind == "choice"
            && field
                .options
                .as_ref()
                .is_none_or(|options| options.len() < 2)
    };
    let keys: HashSet<_> = form.fields.iter().map(|field| &field.key).collect();
    if keys.len() < form.fields.len() || form.fields.iter().any(too_few) {
        return Err(Error::Arguments(ID));
    }
    let required = form.fields.iter().filter(|field| field.required).count();
    Ok(Draft::from(Proposal {
        kind: "form.definition".to_owned(),
        effect: vec![
            Effect::new("Title", &form.title),
            Effect::new("Fields", form.fields.len()),
            Effect::new("Required fields", required),
        ],
        affects: Vec::new(),
        commit: Commit {
            method: Method::Post,
            path: "/bff/v0/forms".to_owned(),
            body: json!({
                "kind": "definition",
                "status": "draft",
                "title": form.title,
                "purpose": form.purpose,
                "fields": form.fields,
            }),
        },
        derived_from_untrusted: false,
    }))
}
