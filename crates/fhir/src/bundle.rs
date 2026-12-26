//! What a search found.

use serde_json::{Value, json};

use crate::{
    element::content,
    outcome::{Issue, operation_outcome},
};

/// One page of what a search found.
///
/// `total` counts everything that was found, on this page or not. `links` are this page and the ones
/// beside it, by what they are to it: `self`, `next`, `previous`.
///
/// What was found and cannot be shown is said in `withheld`. A page that is one short and does not say
/// so looks exactly like one where there was one less to find.
#[must_use]
pub fn searchset(
    base_url: &str,
    total: u64,
    links: &[(&str, String)],
    found: Vec<Value>,
    withheld: &[Issue],
) -> Value {
    let base_url = base_url.trim_end_matches('/');
    let matched = found.into_iter().map(|resource| {
        let part = |name| {
            resource
                .get(name)
                .and_then(Value::as_str)
                .unwrap_or_default()
        };
        let url = format!("{base_url}/{}/{}", part("resourceType"), part("id"));
        json!({ "fullUrl": url, "resource": resource, "search": { "mode": "match" } })
    });
    // Nobody can fetch this one, so it has no address.
    let left_out = (!withheld.is_empty()).then(
        || json!({ "resource": operation_outcome(withheld), "search": { "mode": "outcome" } }),
    );

    content(json!({
        "resourceType": "Bundle",
        "type": "searchset",
        "total": total,
        "link": links
            .iter()
            .map(|(relation, url)| json!({ "relation": relation, "url": url }))
            .collect::<Vec<_>>(),
        "entry": matched.chain(left_out).collect::<Vec<_>>(),
    }))
    .into()
}
