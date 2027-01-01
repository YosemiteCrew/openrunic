//! What was measured. How it is searched is in `searching.rs`, which has observations to search in.

use openrunic_database::{Filter, tables::clinical::Observation};
use serde_json::json;

use crate::support::{copy, demo, get};

#[tokio::test]
async fn a_measurement_is_read_with_its_value_and_its_unit() {
    let demo = demo().await;
    let known: Observation = demo.rows(&Filter::default()).await.unwrap().remove(0);
    let changes = json!({
        "status": "FINAL",
        "code": "8867-4",
        "codeSystem": "http://loinc.org",
        "display": "Heart rate",
        "valueNumber": 72,
        "unit": "/min",
        "effectiveAt": "2026-08-10T10:00:00.000Z",
    });
    let row = copy(&demo, &known, changes).await;
    let address = format!("/fhir/Observation/{}", row.id);
    let read = get(&demo.signed_in_as("clinician"), &address).await;
    assert_eq!(read["status"], "final");
    let coding = json!([{ "system": "http://loinc.org", "code": "8867-4" }]);
    assert_eq!(
        read["code"],
        json!({ "coding": coding, "text": "Heart rate" })
    );
    let subject = format!("Patient/{}", row.patient_id);
    assert_eq!(read["subject"]["reference"], subject);
    assert_eq!(read["effectiveDateTime"], "2026-08-10T10:00:00.000Z");
    assert_eq!(read["valueQuantity"]["value"], 72);
    assert_eq!(read["valueQuantity"]["unit"], "/min");
}
