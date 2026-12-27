//! The papers in a chart.

use openrunic_database::{Filter, tables::registration::Document};
use serde_json::json;

use crate::support::{copy, demo, get, ids};

/// The place of a file is between this server and where it keeps them.
#[tokio::test]
async fn a_paper_says_what_it_is_and_not_where_it_is_kept() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let known: Document = demo.rows(&Filter::default()).await.unwrap().remove(0);
    let changes = json!({ "category": "34133-9", "storageKey": "kept/in-the-third-drawer" });
    let paper = copy(&demo, &known, changes).await;
    let read = get(&clinician, &format!("/fhir/DocumentReference/{}", paper.id)).await;
    let content = &read["content"][0]["attachment"];
    assert_eq!(content["url"], format!("Binary/{}", paper.id));
    assert_eq!(content["title"], known.title);

    let list = format!(
        "/fhir/DocumentReference?patient={}",
        known.patient_id.unwrap()
    );
    let all = get(&clinician, &list).await;
    assert!(ids(&all).contains(&paper.id.to_string()));
    for text in [read.to_string(), all.to_string()] {
        assert!(!text.contains("drawer"), "{text}");
        assert!(!text.contains(&known.storage_key), "{text}");
    }

    let system = read["type"]["coding"][0]["system"].as_str().unwrap();
    for (category, is_found) in [
        ("34133-9", true),
        (&format!("{system}|34133-9"), true),
        ("34133", false),
        ("|34133-9", false),
        ("urn:example:elsewhere|34133-9", false),
    ] {
        let page = get(&clinician, &format!("{list}&category={category}")).await;
        let expected = if is_found {
            vec![paper.id.to_string()]
        } else {
            Vec::new()
        };
        assert_eq!(ids(&page), expected, "{category}");
    }
}
