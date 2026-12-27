//! The people who work at the practice, and how a directory looks for them.

use openrunic_api_core::testing::Demo;
use openrunic_database::tables::practice::User;
use serde_json::{Value, json};

use crate::support::{demo, get, ids};

const NPI: &str = "http://hl7.org/fhir/sid/us-npi";
const DEA: &str = "urn:oid:2.16.840.1.113883.4.814";

/// Somebody who works here, with the numbers they have.
async fn colleague(demo: &Demo, name: &str, numbers: Value) -> String {
    let mut row = json!({
        "email": format!("{}@example.org", name.to_lowercase()),
        "givenName": "Exampla",
        "familyName": name,
        "isProvider": true,
        "status": "ACTIVE",
    });
    let columns = row.as_object_mut().unwrap();
    columns.extend(numbers.as_object().unwrap().clone());
    demo.insert::<User>(&row).await.unwrap().id.to_string()
}

/// Two of them have the same number, one as the number of a clinician and one as that of a prescriber.
#[tokio::test]
async fn a_number_is_looked_for_in_the_system_it_is_from() {
    let demo = demo().await;
    let clinician = colleague(&demo, "Adeyemi", json!({ "npi": "DEMO-1", "dea": null })).await;
    let prescriber = colleague(&demo, "Mbeki", json!({ "npi": "DEMO-2", "dea": "DEMO-1" })).await;
    let neither = colleague(&demo, "Zuma", json!({ "npi": null, "dea": null })).await;
    let person = demo.signed_in_as("clinician");
    let found =
        async |query: &str| ids(&get(&person, &format!("/fhir/Practitioner?{query}")).await);
    let (one, other) = ([clinician.clone()], [prescriber.clone()]);
    let both = [clinician.clone(), prescriber.clone()];
    let nobody: [String; 0] = [];
    assert_eq!(found("identifier=DEMO-1").await, both);
    assert_eq!(found(&format!("identifier={NPI}|DEMO-1")).await, one);
    assert_eq!(found(&format!("identifier={DEA}|DEMO-1")).await, other);
    assert_eq!(found(&format!("identifier={DEA}|DEMO-2")).await, nobody);
    assert_eq!(found("identifier=DEMO-3").await, nobody);
    // Any number of the system, which whoever has none does not have either.
    assert_eq!(found(&format!("identifier={DEA}|")).await, other);
    let with_one = found(&format!("identifier={NPI}|")).await;
    assert!(both.iter().all(|id| with_one.contains(id)));
    assert!(!with_one.contains(&neither));
    // Matching the number alone would answer a question about somebody's staff number with somebody else.
    for elsewhere in ["urn:example:staff-number|DEMO-1", "|DEMO-1", "|"] {
        assert_eq!(
            found(&format!("identifier={elsewhere}")).await,
            nobody,
            "{elsewhere}"
        );
    }
    // Two questions at once are both meant.
    assert_eq!(found("identifier=DEMO-1&name=mbeki").await, other);
    assert_eq!(found("identifier=DEMO-1&name=zuma").await, nobody);
}

#[tokio::test]
async fn a_colleague_is_found_by_any_part_of_the_name() {
    let demo = demo().await;
    let id = colleague(&demo, "Mbeki", json!({})).await;
    let person = demo.signed_in_as("front-desk");
    for (name, is_found) in [
        ("Mbeki", true),
        ("bek", true),
        ("MBEKI", true),
        ("exampla", true),
        ("mbeki@example.org", true),
        ("Exampla%20Mbeki", false),
        ("%25", false),
        ("_", false),
        // It is not empty, and nobody here has a space in their name.
        ("%20", false),
        ("Nobodyson", false),
    ] {
        let page = get(
            &person,
            &format!("/fhir/Practitioner?_count=100&name={name}"),
        )
        .await;
        assert_eq!(ids(&page).contains(&id), is_found, "{name}");
    }
}

#[tokio::test]
async fn a_colleague_is_read_by_the_names_that_fhir_has() {
    let demo = demo().await;
    let numbers = json!({ "npi": "DEMO-1", "dea": "DEMO-2", "credential": "MD" });
    let id = colleague(&demo, "Mbeki", numbers).await;
    let address = format!("/fhir/Practitioner/{id}");
    let mut read = get(&demo.signed_in_as("clinician"), &address).await;
    read.as_object_mut().unwrap().remove("meta");
    let number = |code: &str, system: &str, value: &str| {
        let kind = "http://terminology.hl7.org/CodeSystem/v2-0203";
        json!({
            "type": { "coding": [{ "system": kind, "code": code }] },
            "system": system,
            "value": value,
        })
    };
    let expected = json!({
        "resourceType": "Practitioner",
        "id": id,
        "identifier": [number("NPI", NPI, "DEMO-1"), number("DEA", DEA, "DEMO-2")],
        "active": true,
        "name": [{ "family": "Mbeki", "given": ["Exampla"], "suffix": ["MD"] }],
        "telecom": [{ "system": "email", "value": "mbeki@example.org", "use": "work" }],
    });
    assert_eq!(read, expected);
}
