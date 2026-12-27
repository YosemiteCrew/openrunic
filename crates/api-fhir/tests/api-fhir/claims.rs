//! What was billed.

use openrunic_api_core::testing::Demo;
use openrunic_database::{
    Filter,
    tables::{
        clinical::Encounter,
        financial::{Claim, ClaimLine},
        registration::Patient,
    },
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    practice::practice,
    support::{complaints, copy, demo, found, get, ids, newcomer, sites, somebody_with_every_role},
};

/// A claim of the demo practice with its first line, to make others from.
async fn known(demo: &Demo) -> (Claim, ClaimLine) {
    let claim: Claim = demo.rows(&Filter::default()).await.unwrap().remove(0);
    let theirs = Filter::default().is("claimId", claim.id);
    let line = demo.rows(&theirs).await.unwrap().remove(0);
    (claim, line)
}

async fn read(demo: &Demo, id: Uuid) -> Value {
    get(&demo.signed_in_as("biller"), &format!("/fhir/Claim/{id}")).await
}

#[tokio::test]
async fn a_claim_names_the_clinician_who_saw_the_patient() {
    let demo = demo().await;
    let (claim, _) = known(&demo).await;
    let visit = Filter::default().is("id", claim.encounter_id);
    let visit: Encounter = demo.rows(&visit).await.unwrap().remove(0);
    let provider = &read(&demo, claim.id).await["provider"];
    let expected = format!("Practitioner/{}", visit.provider_id);
    assert_eq!(provider["reference"], expected);
    assert_eq!(provider["type"], "Practitioner");
}

/// A claim without anybody who bills is refused by whoever it is sent to, and a clinician who is not named
/// must not be made up from the practice.
#[tokio::test]
async fn the_practice_bills_when_the_visit_is_out_of_reach() {
    let demo = demo().await;
    let [_, elsewhere] = sites(&demo).await;
    let (claim, _) = known(&demo).await;
    let visit = Filter::default().is("id", claim.encounter_id);
    let visit: Encounter = demo.rows(&visit).await.unwrap().remove(0);
    let changes = json!({ "facilityId": elsewhere, "appointmentId": null });
    let visit = copy(&demo, &visit, changes).await;
    let claim = copy(&demo, &claim, json!({ "encounterId": visit.id })).await;
    let [here, _] = sites(&demo).await;
    let biller = demo.signed_in(openrunic_api_core::Principal {
        facilities: vec![here],
        ..demo.principal("biller")
    });
    let claim = get(&biller, &format!("/fhir/Claim/{}", claim.id)).await;
    let expected = format!("Organization/{}", demo.practice);
    assert_eq!(claim["provider"]["reference"], expected);
    assert_eq!(claim["provider"]["type"], "Organization");
}

/// Nothing keeps a claim from naming the visit of another patient. It must not say who saw them, and neither may it
/// keep the other claims on the page from being found.
#[tokio::test]
async fn a_claim_for_the_visit_of_another_patient_is_billed_by_the_practice() {
    let demo = practice().await;
    let [here, _] = sites(&demo).await;
    let (claim, _) = known(&demo).await;
    let visit = Filter::default().is("id", claim.encounter_id);
    let visit: Encounter = demo.rows(&visit).await.unwrap().remove(0);
    let others = Filter::default().is_none_of("id", [claim.patient_id]);
    let another: Patient = demo.rows(&others).await.unwrap().remove(0);
    let provider = demo.signed_in_as("front-desk").user;
    let seen = async |patient: Uuid| {
        let changes = json!({
            "patientId": patient,
            "providerId": provider,
            "startedAt": "2019-03-04T09:00:00.000Z",
            "appointmentId": null,
        });
        copy(&demo, &visit, changes).await.id
    };
    let of_another = seen(another.id).await;
    let of_nobodys = seen(newcomer(&demo, here).await.id).await;
    let bill = async |patient: Uuid, visit: Uuid| {
        let changes = json!({ "patientId": patient, "encounterId": visit });
        copy(&demo, &claim, changes).await.id
    };
    let practice = format!("Organization/{}", demo.practice);
    let person = demo.signed_in(somebody_with_every_role(&demo));
    let billed = [
        (
            bill(another.id, of_another).await,
            format!("Practitioner/{provider}"),
        ),
        (bill(claim.patient_id, of_another).await, practice.clone()),
        (bill(claim.patient_id, of_nobodys).await, practice),
    ];
    let page = found(&get(&person, "/fhir/Claim?_count=100").await);
    for (id, expected) in billed {
        let read = get(&person, &format!("/fhir/Claim/{id}")).await;
        assert_eq!(read["provider"]["reference"], expected);
        assert!(page.contains(&read), "{id} is another one in the search");
    }
}

#[tokio::test]
async fn a_claim_has_its_own_lines_in_their_order() {
    let demo = demo().await;
    let (claim, line) = known(&demo).await;
    let others = copy(&demo, &claim, json!({})).await;
    // More of them than one page of anything holds, and not in their order.
    for sequence in (1..=60).rev() {
        let changes = json!({ "claimId": others.id, "sequence": sequence, "units": sequence });
        copy(&demo, &line, changes).await;
    }
    let sequences = |claim: &Value| -> Vec<u64> {
        let items = claim["item"].as_array().unwrap().iter();
        items
            .map(|item| item["sequence"].as_u64().unwrap())
            .collect()
    };
    let expected: Vec<u64> = (1..=60).collect();
    assert_eq!(sequences(&read(&demo, others.id).await), expected);
    let address = format!("/fhir/Claim?_count=100&patient={}", claim.patient_id);
    let page = found(&get(&demo.signed_in_as("biller"), &address).await);
    let on_page = |id: Uuid| {
        let mut page = page.iter();
        page.find(|claim| claim["id"] == id.to_string()).unwrap()
    };
    assert_eq!(sequences(on_page(others.id)), expected);
    let theirs = Filter::default().is("claimId", claim.id);
    let theirs = demo.rows::<ClaimLine>(&theirs).await.unwrap().len();
    assert_eq!(sequences(on_page(claim.id)).len(), theirs);
}

/// What came back from the insurer is none of what was sent to them.
#[tokio::test]
async fn a_claim_says_what_was_sent_and_not_what_came_of_it() {
    let demo = demo().await;
    let (claim, _) = known(&demo).await;
    let changes = json!({
        "totalPaidCents": 98765,
        "totalAdjustedCents": 87654,
        "patientResponsibilityCents": 76543,
        "snapshot": { "message": "as it was built" },
        "controlNumbers": { "interchange": "000000905" },
    });
    let claim = copy(&demo, &claim, changes).await;
    let text = read(&demo, claim.id).await.to_string();
    for kept_back in [
        "987",
        "876",
        "765",
        "as it was built",
        "000000905",
        "tenant",
    ] {
        assert!(!text.contains(kept_back), "{kept_back} is in {text}");
    }
}

const STATES: [&str; 10] = [
    "DRAFT",
    "SCRUBBED",
    "SUBMITTED",
    "ACKNOWLEDGED",
    "REJECTED",
    "DENIED",
    "PAID",
    "PARTIAL",
    "REBILLED",
    "VOID",
];

/// Ten states of ours share three codes. Whoever asks for one code means all that have it.
#[tokio::test]
async fn a_code_finds_every_claim_that_has_it() {
    let demo = demo().await;
    let (claim, _) = known(&demo).await;
    for state in STATES {
        copy(&demo, &claim, json!({ "status": state })).await;
    }
    let biller = demo.signed_in_as("biller");
    let list = format!("/fhir/Claim?_count=100&patient={}", claim.patient_id);
    let all = found(&get(&biller, &list).await);
    let mut in_all = 0;
    for (code, states) in [("draft", 2), ("active", 7), ("cancelled", 1)] {
        let have_it = all.iter().filter(|claim| claim["status"] == code);
        let expected: Vec<_> = have_it.map(|claim| claim["id"].as_str().unwrap()).collect();
        assert!(expected.len() >= states, "{code}: {expected:?}");
        let page = get(&biller, &format!("{list}&status={code}")).await;
        assert_eq!(ids(&page), expected, "{code}");
        in_all += expected.len();
    }
    assert_eq!(in_all, all.len());
}

/// An empty page would read as if there were no such claims, and not as if there were no such state.
#[tokio::test]
async fn a_state_that_no_claim_can_have_is_refused() {
    let demo = demo().await;
    let biller = demo.signed_in_as("biller");
    for state in [
        "SUBMITTED",
        "submitted",
        "entered-in-error",
        "nope",
        "active|",
    ] {
        let answer = biller.get(&format!("/fhir/Claim?status={state}")).await;
        assert_eq!(answer.status, 400, "{state}");
        let expected = "invalid at status: not a value from the resource status value set";
        assert_eq!(complaints(&answer), [expected]);
    }
}
