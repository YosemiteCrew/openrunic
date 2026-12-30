//! What is written down about whoever billed something.

use openrunic_api_claims::{claims::ClaimAnswer, path, remittances::PostedRemittance};
use openrunic_database::tables::{
    financial::{ClaimStatus, ClaimStatusHistory, RemittanceStatus},
    records::AuditEvent,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Office, just, told, with};

/// Everything that is written down about changes from when this was made.
struct Reader<'a> {
    office: &'a Office,
    read: usize,
}

impl<'a> Reader<'a> {
    async fn new(office: &'a Office) -> Self {
        let read = office.demo.trail().await.unwrap().len();
        Self { office, read }
    }

    /// What the entries say that are new since the last time. Those about reading are left out.
    async fn news(&mut self) -> Vec<Value> {
        let trail = self.office.demo.trail().await.unwrap();
        let new = trail[self.read..].iter();
        self.read = trail.len();
        let reads = ["chart.access", "phi.read"];
        new.filter(|entry| !reads.contains(&entry.action.as_str()))
            .map(said)
            .collect()
    }
}

/// What an entry says, apart from when it was written and during which request. One about something new
/// names every column of its table, and that is left out as well.
fn said(entry: &AuditEvent) -> Value {
    let mut metadata = entry.metadata.clone().unwrap();
    let new = if entry.action.ends_with(".created") {
        "fields"
    } else {
        ""
    };
    let left_out = ["method", "path", "requestId", new];
    metadata
        .as_object_mut()
        .unwrap()
        .retain(|name, _| !left_out.contains(&name.as_str()));
    json!({
        "action": entry.action,
        "about": [entry.target_type, entry.target_id],
        "by": entry.actor_id,
        "outcome": entry.outcome,
        "patient": entry.patient_id,
        "visit": entry.encounter_id,
        "site": entry.facility_id,
        "metadata": metadata,
    })
}

/// What an entry should say about something that this person did and that is in nobody's chart.
fn entry(action: &str, about: (&str, Uuid), by: Uuid, metadata: Value) -> Value {
    json!({
        "action": action,
        "about": about,
        "by": by,
        "outcome": "success",
        "patient": null,
        "visit": null,
        "site": null,
        "metadata": metadata,
    })
}

#[tokio::test]
async fn whoever_changes_a_record_leaves_an_entry_that_says_what_it_was_about() {
    let office = Office::open().await;
    let biller = office.biller();
    let mut reader = Reader::new(&office).await;
    let hers = json!({ "patient": office.patient });
    let of_a_visit = with(hers.clone(), json!({ "visit": office.visit }));

    let copay = json!({ "copayCents": 4_000 });
    let answer = biller.patch(&path::coverage(office.coverage), &copay).await;
    assert_eq!(answer.status, 200, "{answer}");
    let about = ("Coverage", office.coverage);
    let metadata = json!({ "fields": ["copayCents"] });
    let expected = entry("coverage.updated", about, biller.user, metadata);
    assert_eq!(reader.news().await, [with(expected, hers)]);

    let reason = json!({ "voidReason": "Coded against the wrong visit." });
    let answer = biller
        .post(&path::void_charge(office.charge), &reason)
        .await;
    assert_eq!(answer.status, 200, "{answer}");
    let about = ("ChargeItem", office.charge);
    let metadata = json!({
        "fields": ["status", "voidReason", "voidedById"],
        "statusFrom": "BILLED",
        "statusTo": "VOIDED",
    });
    let expected = entry("charge.updated", about, biller.user, metadata);
    let there = with(of_a_visit.clone(), json!({ "site": office.site }));
    assert_eq!(reader.news().await, [with(expected, there.clone())]);

    let answer = just(&biller, &path::restore_charge(office.charge)).await;
    assert_eq!(answer.status, 200, "{answer}");
    let metadata = json!({
        "fields": ["status", "voidReason", "voidedById"],
        "statusFrom": "VOIDED",
        "statusTo": "OPEN",
    });
    let expected = entry("charge.updated", about, biller.user, metadata);
    assert_eq!(reader.news().await, [with(expected, there)]);

    let answer = biller.post(path::CLAIMS, &office.new_claim()).await;
    let about = ("Claim", told::<ClaimAnswer>(&answer, 201).id);
    let metadata =
        json!({ "status": "DRAFT", "payerId": office.payer, "totalChargedCents": 15_700 });
    let expected = entry("claim.created", about, biller.user, metadata);
    assert_eq!(reader.news().await, [with(expected, of_a_visit)]);
}

#[tokio::test]
async fn a_claim_that_moves_leaves_an_entry_and_so_does_its_history() {
    let office = Office::open().await;
    let biller = office.biller();
    let claim = office.claim_in(ClaimStatus::Draft).await.id;
    let mut reader = Reader::new(&office).await;
    let answer = just(&biller, &path::scrub_claim(claim)).await;
    assert_eq!(answer.status, 200, "{answer}");

    let of_her_visit = json!({ "patient": office.patient, "visit": office.visit });
    let metadata = json!({ "fields": ["status"], "statusFrom": "DRAFT", "statusTo": "SCRUBBED" });
    let moved = entry("claim.updated", ("Claim", claim), biller.user, metadata);
    let history = office
        .rows::<ClaimStatusHistory>("claimId", claim)
        .await
        .remove(0)
        .id;
    let about = ("ClaimStatusHistory", history);
    let added = entry(
        "claimStatus.created",
        about,
        biller.user,
        json!({ "claimId": claim }),
    );
    let expected = [with(moved, of_her_visit.clone()), with(added, of_her_visit)];
    assert_eq!(reader.news().await, expected);
}

#[tokio::test]
async fn a_posted_remittance_leaves_an_entry_and_so_does_its_payment() {
    let office = Office::open().await;
    let biller = office.biller();
    let claim = office.claim_in(ClaimStatus::Submitted).await.id;
    let line = json!({ "claimId": claim, "sequence": 1, "paidCents": 12_000, "matched": true });
    let remittance = office
        .remittance_in(RemittanceStatus::Received, vec![line])
        .await
        .id;
    let about = ("Remittance", remittance);
    let mut reader = Reader::new(&office).await;

    let answer = just(&biller, &path::parse_remittance(remittance)).await;
    assert_eq!(answer.status, 200, "{answer}");
    let metadata = json!({
        "fields": ["status", "exceptionCount"],
        "statusFrom": "RECEIVED",
        "statusTo": "PARSED",
    });
    let expected = entry("remittance.updated", about, biller.user, metadata);
    assert_eq!(reader.news().await, [expected]);

    let answer = just(&biller, &path::post_remittance(remittance)).await;
    let payment = ("Payment", told::<PostedRemittance>(&answer, 200).payment.id);
    let metadata = json!({ "status": "POSTED", "source": "PAYER_ERA", "amountCents": 12_000 });
    let paid = entry("payment.created", payment, biller.user, metadata);
    let metadata = json!({
        "fields": ["status", "postedAt", "postedById"],
        "statusFrom": "PARSED",
        "statusTo": "POSTED",
    });
    let posted = entry("remittance.updated", about, biller.user, metadata);
    assert_eq!(reader.news().await, [paid, posted]);
}

#[tokio::test]
async fn the_trail_says_whose_records_were_shown() {
    let office = Office::open().await;
    let biller = office.biller();
    let claim = office.claim_in(ClaimStatus::Submitted).await.id;
    let line = json!({ "claimId": claim, "sequence": 1, "paidCents": 100, "matched": true });
    let remittance = office
        .remittance_in(RemittanceStatus::Received, vec![line])
        .await
        .id;
    for address in [
        path::coverage(office.coverage),
        path::charge(office.charge),
        path::claim(claim),
        path::claim_lines(claim),
        path::claim_history(claim),
        path::remittance_lines(remittance),
    ] {
        let before = office.demo.trail().await.unwrap().len();
        let answer = biller.get(&address).await;
        assert_eq!(answer.status, 200, "{address}: {answer}");
        let entries = office.demo.trail().await.unwrap().split_off(before);
        let entries = entries
            .iter()
            .map(|entry| (entry.action.as_str(), entry.patient_id));
        let her = Some(office.patient);
        let expected = [("chart.access", her), ("phi.read", her)];
        assert_eq!(entries.collect::<Vec<_>>(), expected, "{address}");
    }
}
