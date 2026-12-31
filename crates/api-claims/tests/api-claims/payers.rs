//! Who can be billed.

use openrunic_api_claims::{path, payers::PayerAnswer};
use openrunic_api_core::Page;
use openrunic_database::{Filter, tables::registration::Payer};
use serde_json::json;

use crate::support::{Office, told};

/// The payers on a list, by name.
async fn names(office: &Office, query: &str) -> Vec<String> {
    let address = format!("{}?{query}", path::PAYERS);
    let page: Page<PayerAnswer> = told(&office.biller().get(&address).await, 200);
    page.data.into_iter().map(|payer| payer.name).collect()
}

#[tokio::test]
async fn payers_are_listed_by_name_with_the_number_a_claim_needs() {
    let office = Office::open().await;
    let page: Page<PayerAnswer> = told(&office.biller().get(path::PAYERS).await, 200);
    let hers = page.iter().find(|payer| payer.id == office.payer);
    let hers = hers.unwrap();
    assert_eq!(hers.name, "Placeholder Mutual Health");
    assert_eq!(hers.x12_payer_id.as_deref(), Some("PMH01"));
    assert!(hers.active);

    let forwards = names(&office, "order=asc").await;
    let mut backwards = names(&office, "order=desc").await;
    assert!(forwards.len() > 1, "{forwards:?}");
    assert!(forwards.is_sorted(), "{forwards:?}");
    backwards.reverse();
    assert_eq!(forwards, backwards);
}

#[tokio::test]
async fn a_list_of_claims_asks_for_the_names_on_it() {
    let office = Office::open().await;
    let query = format!("ids={},{}", office.other_payer, office.payer);
    assert_eq!(
        names(&office, &query).await,
        ["Example State Medicaid", "Placeholder Mutual Health"]
    );
}

#[tokio::test]
async fn a_payer_nobody_bills_any_more_can_be_left_out() {
    let office = Office::open().await;
    let practice = office.demo.open().await.unwrap();
    let left = json!({ "active": false });
    practice
        .update::<Payer>(&Filter::default().is("id", office.payer), &left)
        .await
        .unwrap();
    practice.commit().await.unwrap();
    let hers = |names: Vec<String>| names.contains(&"Placeholder Mutual Health".to_owned());
    assert!(!hers(names(&office, "active=true").await));
    assert!(hers(names(&office, "active=false").await));
    // A claim that was sent to it still says to whom.
    assert!(hers(names(&office, &format!("ids={}", office.payer)).await));
}

#[tokio::test]
async fn a_patient_is_not_told_whom_the_practice_bills() {
    let office = Office::open().await;
    let patient = office.demo.signed_in_as("patient-portal");
    let page: Page<PayerAnswer> = told(&patient.get(path::PAYERS).await, 200);
    assert_eq!(page.data, []);
}
