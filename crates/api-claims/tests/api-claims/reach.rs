//! Whose records somebody gets at, on every route that leads to any.

use openrunic_api_claims::{
    charges::ChargeAnswer, claims::ClaimAnswer, path, remittances::RemittanceLineAnswer,
};
use openrunic_api_core::{
    Page,
    testing::{Answered, Person},
};
use openrunic_database::tables::{
    financial::{
        ChargeItem, Claim, ClaimStatus, ClaimStatusHistory, Payment, PaymentAllocation, Remittance,
        RemittanceStatus,
    },
    registration::{Coverage, Patient},
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Office, listed, refused, told, with, wrong};

/// Something somebody wants, and what they are told when they cannot have it.
struct Wish {
    refusal: &'static str,
    method: &'static str,
    address: String,
    body: Value,
}

const NO_PATIENT: &str = "No such patient.";
const NO_POLICY: &str = "No such coverage record.";
const NO_CHARGE: &str = "No such charge.";
const NO_CLAIM: &str = "No such claim.";
const NO_REMITTANCE: &str = "No such remittance.";
const NO_GRANT: &str = "This principal has no grant for that facility.";
const NO_ACCOUNT: &str = "This remittance has lines about accounts that you cannot open (1). Somebody who works at the \
                          sites of these patients has to do this, or an administrator.";

/// To see something.
fn see(refusal: &'static str, address: String) -> Wish {
    let (method, body) = ("GET", Value::Null);
    Wish {
        refusal,
        method,
        address,
        body,
    }
}

/// To change something.
fn amend(refusal: &'static str, address: String, body: Value) -> Wish {
    let method = "PATCH";
    Wish {
        refusal,
        method,
        address,
        body,
    }
}

/// To do something, or to record something new.
fn act(refusal: &'static str, address: String, body: Value) -> Wish {
    let method = "POST";
    Wish {
        refusal,
        method,
        address,
        body,
    }
}

impl Wish {
    async fn of(&self, person: &Person<'_>) -> Answered {
        match self.method {
            "GET" => person.get(&self.address).await,
            "PATCH" => person.patch(&self.address, &self.body).await,
            _ => person.post(&self.address, &self.body).await,
        }
    }
}

/// One request to every route that leads to Testina's records. Whoever has to do with her gets all of them.
async fn about_her(office: &Office) -> Vec<Wish> {
    // Somebody who only works at the annex would not see a charge from anywhere else, whoever it is for.
    let charge = with(office.new_charge(), json!({ "facilityId": office.annex }));
    let charge = office.demo.insert::<ChargeItem>(&charge).await.unwrap().id;
    let draft = office.claim_in(ClaimStatus::Draft).await.id;
    let scrubbed = office.claim_in(ClaimStatus::Scrubbed).await.id;
    let submitted = office.claim_in(ClaimStatus::Submitted).await.id;
    let line = vec![line_for(draft, 1)];
    let received = office
        .remittance_in(RemittanceStatus::Received, line)
        .await
        .id;

    let of_hers = |list: &str| format!("{list}?patientId={}", office.patient);
    let policy = office.coverage;
    let acknowledged = json!({ "status": "ACKNOWLEDGED", "source": "user" });
    vec![
        see(NO_PATIENT, of_hers(path::COVERAGE)),
        see(NO_POLICY, path::coverage(policy)),
        amend(
            NO_POLICY,
            path::coverage(policy),
            json!({ "planName": "Mine" }),
        ),
        act(
            NO_POLICY,
            path::eligibility(policy),
            json!({ "serviceDate": "2026-08-01" }),
        ),
        see(NO_PATIENT, of_hers(path::CHARGES)),
        see(NO_CHARGE, path::charge(charge)),
        amend(
            NO_CHARGE,
            path::charge(charge),
            json!({ "display": "Mine" }),
        ),
        act(
            NO_CHARGE,
            path::void_charge(charge),
            json!({ "voidReason": "Mine" }),
        ),
        act(NO_CHARGE, path::restore_charge(charge), json!({})),
        see(NO_PATIENT, of_hers(path::CLAIMS)),
        see(NO_CLAIM, path::claim(draft)),
        see(NO_CLAIM, path::claim_lines(draft)),
        see(NO_CLAIM, path::claim_history(draft)),
        amend(
            NO_CLAIM,
            path::claim(draft),
            json!({ "statusReason": "Mine" }),
        ),
        act(NO_CLAIM, path::scrub_claim(draft), json!({})),
        act(NO_CLAIM, path::submit_claim(scrubbed), json!({})),
        act(NO_CLAIM, path::claim_status(submitted), acknowledged),
        see(NO_PATIENT, path::remittance_lines(received)),
    ]
}

/// The steps of a remittance that names her, which move the balance of everybody in it.
async fn steps_about_her(office: &Office) -> [Wish; 2] {
    let line = vec![line_for(
        office.claim_in(ClaimStatus::Submitted).await.id,
        1,
    )];
    let received = office.remittance_in(RemittanceStatus::Received, line.clone());
    let received = received.await.id;
    let parsed = office
        .remittance_in(RemittanceStatus::Parsed, line)
        .await
        .id;
    [
        act(NO_ACCOUNT, path::parse_remittance(received), json!({})),
        act(NO_ACCOUNT, path::post_remittance(parsed), json!({})),
    ]
}

/// A line that pays 1.00 for a claim.
fn line_for(claim: Uuid, sequence: i32) -> Value {
    json!({ "claimId": claim, "sequence": sequence, "paidCents": 100, "matched": true })
}

/// A patient who has been to the annex, so whoever works there has to do with her.
async fn guest(office: &Office) -> Uuid {
    office
        .demo
        .id_of::<Patient>("mrn", "OR-100483")
        .await
        .unwrap()
}

/// A claim for this patient, written down behind the back of the API.
async fn claim_for(office: &Office, patient: Uuid) -> Uuid {
    let claim = json!({
        "patientId": patient,
        "encounterId": office.visit,
        "coverageId": office.coverage,
        "payerId": office.payer,
        "diagnosisCodes": ["J06.9"],
    });
    office.demo.insert::<Claim>(&claim).await.unwrap().id
}

/// Everything that a route of this group can change.
type Books = (
    Vec<Coverage>,
    Vec<ChargeItem>,
    Vec<Claim>,
    Vec<ClaimStatusHistory>,
    Vec<Remittance>,
    Vec<Payment>,
    Vec<PaymentAllocation>,
);

async fn books(office: &Office) -> Books {
    (
        office.every().await,
        office.every().await,
        office.every().await,
        office.every().await,
        office.every().await,
        office.every().await,
        office.every().await,
    )
}

#[tokio::test]
async fn nobody_gets_at_the_records_of_a_patient_they_have_nothing_to_do_with() {
    let office = Office::open().await;
    let wishes = about_her(&office).await;
    let before = books(&office).await;
    let stranger = office.stranger_to_her();
    for wish in &wishes {
        let at = format!("{} {}", wish.method, wish.address);
        let read = office.demo.trail().await.unwrap().len();
        let answer = wish.of(&stranger).await;
        assert_eq!(refused(&answer, 404).detail, wish.refusal, "{at}");
        let mut entries = office.demo.trail().await.unwrap().split_off(read);
        entries.retain(|entry| entry.action == "chart.access.denied");
        let [entry] = &entries[..] else {
            panic!("{at}: {entries:?}")
        };
        assert_eq!(entry.patient_id, Some(office.patient), "{at}");
        assert_eq!(entry.actor_id, stranger.user.to_string(), "{at}");
    }
    assert!(
        books(&office).await == before,
        "somebody changed what they do not even see"
    );

    let biller = office.biller();
    for wish in &wishes {
        let answer = wish.of(&biller).await;
        assert_eq!(
            answer.status, 200,
            "{} {}: {answer}",
            wish.method, wish.address
        );
    }
}

#[tokio::test]
async fn what_another_practice_has_is_not_there() {
    let (office, other) = (Office::open().await, Office::open().await);
    let mut wishes = about_her(&other).await;
    wishes.extend(steps_about_her(&other).await);
    let before = books(&other).await;
    let biller = office.biller();
    let remittance = path::remittance(other.every::<Remittance>().await.remove(0).id);
    wishes.push(see(NO_REMITTANCE, remittance.clone()));
    wishes.push(amend(
        NO_REMITTANCE,
        remittance,
        json!({ "totalPaidCents": 1 }),
    ));
    for wish in &wishes {
        let at = format!("{} {}", wish.method, wish.address);
        let answer = wish.of(&biller).await;
        // There, a claim that a line names is out of reach. Here, there is not even the remittance.
        let lines = wish.address.starts_with(path::REMITTANCES);
        let refusal = if lines { NO_REMITTANCE } else { wish.refusal };
        assert_eq!(refused(&answer, 404).detail, refusal, "{at}");
    }
    let theirs = json!({ "patientId": other.patient });
    let new = with(office.new_claim(), theirs);
    assert_eq!(
        refused(&biller.post(path::CLAIMS, &new).await, 404).detail,
        NO_PATIENT
    );
    for (address, new, field, theirs) in [
        (
            path::COVERAGE,
            office.new_coverage(),
            "payerId",
            other.payer,
        ),
        (
            path::CHARGES,
            office.new_charge(),
            "encounterId",
            other.visit,
        ),
        (
            path::CLAIMS,
            office.new_claim(),
            "coverageId",
            other.coverage,
        ),
        (path::REMITTANCES, json!({}), "payerId", other.payer),
    ] {
        let answer = biller
            .post(address, &with(new, json!({ field: theirs })))
            .await;
        assert_eq!(
            wrong(&answer),
            [format!("{field}: there is no such record")]
        );
    }
    assert!(
        books(&other).await == before,
        "somebody changed what belongs to another practice"
    );
}

#[tokio::test]
async fn a_list_that_would_show_a_stranger_shows_nothing_or_goes_on_without_them() {
    let office = Office::open().await;
    let stranger = office.stranger_to_her();
    let guest = guest(&office).await;
    for patient in [office.patient, guest] {
        let policy = with(office.new_coverage(), json!({ "patientId": patient }));
        told::<Value>(&office.biller().post(path::COVERAGE, &policy).await, 201);
        claim_for(&office, patient).await;
    }
    for list in [path::COVERAGE, path::CLAIMS] {
        assert_eq!(refused(&stranger.get(list).await, 404).detail, NO_PATIENT);
        // Those they have to do with are there as soon as they ask for them.
        let of_theirs = format!("{list}?patientId={guest}");
        let of_theirs = listed(&stranger.get(&of_theirs).await);
        assert!(!of_theirs.is_empty(), "{list}");

        let open: Value = told(
            &stranger.get(&format!("{list}?leaveOutClosed=true")).await,
            200,
        );
        let everything: Value = told(&office.biller().get(list).await, 200);
        let count = |page: &Value| page["page"]["total"].as_u64().unwrap();
        let closed = count(&everything) - count(&open);
        assert!(closed > 0, "{list}");
        assert_eq!(open["leftOut"], closed, "{list}");
        assert_eq!(everything.get("leftOut"), None, "{list}");
        let rows = open["data"].as_array().unwrap();
        assert!(
            rows.iter().any(|row| row["patientId"] == json!(guest)),
            "{list}"
        );
        assert!(
            rows.iter()
                .all(|row| row["patientId"] != json!(office.patient)),
            "{list}"
        );
        // Who asks for her is told that there is nobody, whatever else they say.
        let of_hers = format!("{list}?leaveOutClosed=true&patientId={}", office.patient);
        assert_eq!(
            refused(&stranger.get(&of_hers).await, 404).detail,
            NO_PATIENT
        );
    }
}

#[tokio::test]
async fn a_charge_is_there_for_those_who_work_where_it_was_made() {
    let office = Office::open().await;
    let here = json!({ "facilityId": office.annex, "patientId": guest(&office).await });
    let here = with(office.new_charge(), here);
    let here = office.demo.insert::<ChargeItem>(&here).await.unwrap().id;
    let person = office.stranger_to_her();
    // What is not theirs is left out of a list without a word.
    assert_eq!(listed(&person.get(path::CHARGES).await), [here]);
    assert_eq!(person.get(&path::charge(here)).await.status, 200);

    let before = books(&office).await;
    for wish in [
        see(
            NO_GRANT,
            format!("{}?facilityId={}", path::CHARGES, office.site),
        ),
        see(NO_GRANT, path::charge(office.charge)),
        amend(
            NO_GRANT,
            path::charge(office.charge),
            json!({ "display": "Mine" }),
        ),
        act(
            NO_GRANT,
            path::void_charge(office.charge),
            json!({ "voidReason": "Mine" }),
        ),
        act(NO_GRANT, path::restore_charge(office.charge), json!({})),
        act(NO_GRANT, path::CHARGES.to_owned(), office.new_charge()),
    ] {
        let at = format!("{} {}", wish.method, wish.address);
        let answer = wish.of(&person).await;
        assert_eq!(refused(&answer, 403).detail, wish.refusal, "{at}");
        let entry = office.demo.trail().await.unwrap().pop().unwrap();
        assert_eq!(entry.action, "authorisation.denied", "{at}");
    }
    assert!(
        books(&office).await == before,
        "somebody changed what belongs to another site"
    );
}

/// What nobody has billed is what a whole practice works on. Whoever has to do with the others can go on with those.
#[tokio::test]
async fn one_closed_chart_does_not_keep_back_what_nobody_has_billed() {
    let office = Office::open().await;
    let charge = async |fields: Value| {
        let charge = with(office.new_charge(), json!({ "facilityId": office.annex }));
        let charge = with(charge, fields);
        office.demo.insert::<ChargeItem>(&charge).await.unwrap().id
    };
    charge(json!({})).await;
    let theirs = charge(json!({ "patientId": guest(&office).await })).await;
    let person = office.stranger_to_her();
    let every = person.get(path::CHARGES).await;
    assert_eq!(refused(&every, 404).detail, NO_PATIENT);
    let unbilled = format!("{}?unbilledOnly=true", path::CHARGES);
    let answer = person.get(&unbilled).await;
    assert_eq!(listed(&answer), [theirs]);
    let page: Page<ChargeAnswer> = told(&answer, 200);
    assert_eq!(page.left_out, Some(1));
    // How many charges one patient has is something about that patient.
    for one in [("patientId", office.patient), ("encounterId", office.visit)] {
        let answer = person.get(&format!("{unbilled}&{}={}", one.0, one.1)).await;
        assert_eq!(refused(&answer, 404).detail, NO_PATIENT, "{}", one.0);
    }
}

#[tokio::test]
async fn somebody_new_can_be_billed_before_anybody_has_seen_them() {
    // Whoever bills enters policies, charges and claims for patients they have nothing to do with yet.
    // It has to be a patient of the practice, and that is all.
    let office = Office::open().await;
    let stranger = office.stranger_to_her();
    let charge = with(office.new_charge(), json!({ "facilityId": office.annex }));
    for (address, new) in [
        (path::COVERAGE, office.new_coverage()),
        (path::CHARGES, charge),
        (path::CLAIMS, office.new_claim()),
    ] {
        let answer = stranger.post(address, &new).await;
        assert_eq!(answer.status, 201, "{address}: {answer}");
    }
}

/// What is open on a claim to a second payer says what the first one has left, and that is in an account.
#[tokio::test]
async fn whoever_may_not_open_the_account_is_not_told_what_is_open_on_a_new_claim() {
    let office = Office::open().await;
    let first = office.claim_in(ClaimStatus::Paid).await.id;
    for names in [json!({}), json!({ "secondaryOfId": first })] {
        let new = with(office.new_claim(), names);
        let answer = office.stranger_to_her().post(path::CLAIMS, &new).await;
        let recorded: ClaimAnswer = told(&answer, 201);
        assert_eq!(recorded.totals.charged_cents, 15_700);
        assert_eq!(recorded.totals.open_cents, None);
        let answer = office.biller().get(&path::claim(recorded.id)).await;
        let read: ClaimAnswer = told(&answer, 200);
        assert!(read.totals.open_cents.is_some());
    }
}

#[tokio::test]
async fn one_line_out_of_reach_keeps_a_whole_remittance_from_being_worked_on() {
    let office = Office::open().await;
    let hers = office.claim_in(ClaimStatus::Submitted).await.id;
    let theirs = claim_for(&office, guest(&office).await).await;
    let person = office.stranger_to_her();
    // A line without a claim is nobody's.
    let own = vec![line_for(theirs, 1), json!({ "sequence": 2 })];
    let mixed = [own.clone(), vec![line_for(hers, 3)]].concat();
    for before in [RemittanceStatus::Received, RemittanceStatus::Parsed] {
        let step = match before {
            RemittanceStatus::Received => path::parse_remittance,
            _ => path::post_remittance,
        };
        let mixed = office.remittance_in(before, mixed.clone()).await;
        let lines = person.get(&path::remittance_lines(mixed.id)).await;
        assert_eq!(refused(&lines, 404).detail, NO_PATIENT);
        // Whoever only looks at it gets the others, and hears how many there are besides.
        let open = format!("{}?leaveOutClosed=true", path::remittance_lines(mixed.id));
        let open: Page<RemittanceLineAnswer> = told(&person.get(&open).await, 200);
        let numbers: Vec<_> = open.iter().map(|line| line.sequence).collect();
        assert_eq!((numbers, open.left_out), (vec![1, 2], Some(1)));

        let entries = office.demo.trail().await.unwrap().len();
        let taken = person.post(&step(mixed.id), &json!({})).await;
        let refusal = refused(&taken, 403);
        assert_eq!(refusal.detail, NO_ACCOUNT);
        assert_eq!(refusal.reason.as_deref(), Some("closed-accounts"));
        let trail = office.demo.trail().await.unwrap();
        let mut since = trail[entries..].iter();
        assert!(since.any(|entry| entry.action == "authorisation.denied"));
        assert_eq!(office.row::<Remittance>(mixed.id).await, mixed);
        assert!(
            office
                .rows::<Payment>("remittanceId", mixed.id)
                .await
                .is_empty()
        );

        let own = office.remittance_in(before, own.clone()).await.id;
        let lines = person.get(&path::remittance_lines(own)).await;
        assert_eq!(
            told::<Page<RemittanceLineAnswer>>(&lines, 200).data.len(),
            2
        );
        let taken = person.post(&step(own), &json!({})).await;
        assert_eq!(taken.status, 200, "{taken}");
    }
}

#[tokio::test]
async fn a_patient_sees_their_own_policies_and_no_remittance() {
    let office = Office::open().await;
    let testina = office.demo.signed_in_as("patient-portal");
    assert_eq!(testina.user, office.patient);
    assert_eq!(
        listed(&testina.get(path::COVERAGE).await),
        [office.coverage]
    );
    assert_eq!(
        testina.get(&path::coverage(office.coverage)).await.status,
        200
    );
    let question = json!({ "serviceDate": "2026-08-01" });
    let answer = testina
        .post(&path::eligibility(office.coverage), &question)
        .await;
    assert_eq!(answer.status, 200, "{answer}");

    let other = office
        .rows::<Coverage>("patientId", guest(&office).await)
        .await
        .remove(0)
        .id;
    let remittance = office
        .remittance_in(RemittanceStatus::Received, Vec::new())
        .await
        .id;
    for wish in [
        see(NO_POLICY, path::coverage(other)),
        act(NO_POLICY, path::eligibility(other), question),
        see(NO_REMITTANCE, path::remittance(remittance)),
        see(NO_REMITTANCE, path::remittance_lines(remittance)),
    ] {
        let answer = wish.of(&testina).await;
        assert_eq!(
            refused(&answer, 404).detail,
            wish.refusal,
            "{} {}",
            wish.method,
            wish.address
        );
    }
    assert!(listed(&testina.get(path::REMITTANCES).await).is_empty());
}
