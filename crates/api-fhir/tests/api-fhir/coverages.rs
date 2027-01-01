//! Who pays for a patient.

use openrunic_database::{Filter, tables::registration::Coverage};
use serde_json::json;

use crate::support::{copy, demo, found, get, ids};

/// Whoever bills a second insurer first gets the claim back.
#[tokio::test]
async fn who_pays_first_comes_first() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let primary = Filter::default().is("rank", "PRIMARY");
    let primary: Coverage = demo.rows(&primary).await.unwrap().remove(0);
    let patient = primary.patient_id;
    let more = async |rank: &str| {
        let changes = json!({ "rank": rank, "memberId": format!("DEMO-{rank}") });
        copy(&demo, &primary, changes).await.id.to_string()
    };
    let third = more("TERTIARY").await;
    let second = more("SECONDARY").await;

    let page = get(&clinician, &format!("/fhir/Coverage?patient={patient}")).await;
    assert_eq!(ids(&page), [primary.id.to_string(), second, third]);
    let all = found(&page);
    let order: Vec<_> = all.iter().map(|coverage| &coverage["order"]).collect();
    assert_eq!(order, [1, 2, 3]);
    let beneficiary = format!("Patient/{patient}");
    let insurer = format!("Organization/{}", primary.payer_id);
    for coverage in &all {
        assert_eq!(coverage["beneficiary"]["reference"], beneficiary);
        assert_eq!(coverage["payor"][0]["reference"], insurer);
    }
    assert_eq!(all[1]["subscriberId"], "DEMO-SECONDARY");
}
