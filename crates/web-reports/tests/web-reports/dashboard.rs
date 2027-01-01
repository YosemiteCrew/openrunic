//! The dashboard.

use std::collections::{BTreeMap, BTreeSet};

use jiff::SignedDuration;
use openrunic_api_claims::path::CLAIMS;
use openrunic_api_core::Principal;
use openrunic_api_orders::path::RESULTS;
use openrunic_api_payments::path::WORKLIST;
use openrunic_app_core::testing::{Element, Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::clinical::{ClinicalNote, NoteState};
use openrunic_database::tables::financial::{
    Claim, ClaimLine, ClaimStatus, Statement, StatementStatus,
};
use openrunic_database::tables::orders::{AbnormalFlag, DiagnosticReport};
use openrunic_database::tables::practice::{Facility, User};
use openrunic_database::tables::scheduling::{Appointment, AppointmentStatus};
use serde_json::json;
use uuid::Uuid;

use crate::support::{Practice, dollars, nothing_yet, practice, problem, rows_of};

const TODAY: &str = "2026-08-12";

/// The texts of what stands in a list.
fn entries(list: &Element<'_>) -> Vec<String> {
    let entries = list.all(Role::ListItem);
    entries.iter().map(Element::text).collect()
}

/// What stands in a readout.
fn readout(visitor: &Visitor, label: &str) -> String {
    let entries = visitor.all(Role::ListItem);
    let mut texts = entries.iter().map(Element::text);
    texts.find(|text| text.starts_with(label)).unwrap()
}

/// The notes that their author has not signed.
async fn unsigned(practice: &Practice) -> Vec<ClinicalNote> {
    let mut notes = practice.rows::<ClinicalNote>().await;
    let open = [
        NoteState::Draft,
        NoteState::AiDraftReview,
        NoteState::Unsigned,
    ];
    notes.retain(|note| open.contains(&note.state));
    notes
}

#[tokio::test]
async fn every_number_is_counted_in_the_practice_and_says_what_it_is_a_number_of() {
    let practice = practice().await;
    let visitor = practice.at("admin", "/reports").await;
    visitor.sees("As of 12 Aug 2026, 10:20.");

    let mut visits = practice.rows::<Appointment>().await;
    visits.retain(|visit| visit.start.day().to_string() == TODAY);
    let with = |status| visits.iter().filter(|visit| visit.status == status).count();
    let called_off = with(AppointmentStatus::Cancelled) + with(AppointmentStatus::EnteredInError);
    let expected = format!(
        "Visits today {} booked {} seen, {} in rooms, {} no-show Last 7 days, ",
        visits.len() - called_off,
        with(AppointmentStatus::CheckedOut) + with(AppointmentStatus::Fulfilled),
        with(AppointmentStatus::Roomed) + with(AppointmentStatus::InProgress),
        with(AppointmentStatus::Noshow),
    );
    let found = readout(&visitor, "Visits today");
    assert!(found.starts_with(&expected), "{found}, not {expected}");

    let notes = unsigned(&practice).await;
    let oldest = notes.iter().map(|note| *note.created_at).min().unwrap();
    let hours = practice.server.now().duration_since(oldest).as_hours();
    assert!(hours < 24, "the demo practice has only notes of this day");
    let expected = format!(
        "Unsigned notes {} notes Within target Oldest is 0 days old Open Unsigned notes",
        notes.len(),
    );
    assert_eq!(readout(&visitor, "Unsigned notes"), expected);

    let mut results = practice.rows::<DiagnosticReport>().await;
    results.retain(|result| result.reviewed_at.is_none());
    let abnormal = [AbnormalFlag::Abnormal, AbnormalFlag::Critical];
    let abnormal = results
        .iter()
        .filter(|result| abnormal.contains(&result.abnormal_flag));
    let expected = format!(
        "Results awaiting review {} results {} flagged abnormal Open Results awaiting review",
        results.len(),
        abnormal.count(),
    );
    assert_eq!(readout(&visitor, "Results awaiting review"), expected);

    let claims = practice.rows::<Claim>().await;
    let denied = claims
        .iter()
        .filter(|claim| claim.status == ClaimStatus::Denied);
    let denied = denied.count();
    let failed = claims
        .iter()
        .filter(|claim| claim.status == ClaimStatus::Draft);
    let failed = failed.filter(|claim| claim.status_reason.is_some()).count();
    assert!(denied > 0 && failed > 0, "the demo practice has both");
    let expected = format!(
        "Claims needing attention {} claims Needs a biller {denied} denied, 0 rejected, {failed} failed to scrub \
         Open Claims needing attention",
        denied + failed,
    );
    assert_eq!(readout(&visitor, "Claims needing attention"), expected);
}

/// The queue puts a report with a critical value first, also when the laboratory says nothing about the report as a whole.
/// So this must not say that nothing in it is abnormal.
#[tokio::test]
async fn a_critical_value_counts_in_a_report_that_is_not_marked_itself() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", "/reports").await;
    let [waiting, abnormal] = counted_results(&visitor);
    let patient = practice.rows::<DiagnosticReport>().await[0].patient_id;
    let doctor = practice.demo.signed_in_as("clinician");
    for (flag, more) in [("NORMAL", 0), ("CRITICAL", 1)] {
        let value = json!({ "sequence": 0, "code": "2823-3", "display": "Potassium", "valueNumber": 4.2,
            "unit": "mmol/L", "abnormalFlag": flag, "effectiveAt": "2026-08-12T07:05:00.000Z" });
        let report = json!({ "patientId": patient, "code": "2823-3", "display": "Potassium", "results": [value] });
        let answer = doctor.post(RESULTS, &report).await;
        assert_eq!(answer.status, 201, "{answer}");
        visitor.open("/reports").await;
        let expected = [waiting + 1 + more, abnormal + more];
        assert_eq!(counted_results(&visitor), expected);
    }
}

/// A practice in which nobody looks through the results can have thousands of them, and this is the page that everybody opens
/// first.
#[tokio::test]
async fn however_many_results_wait_only_their_number_is_asked_for() {
    let practice = practice().await;
    let patient = practice.rows::<DiagnosticReport>().await[0].patient_id;
    let doctor = practice.demo.signed_in_as("clinician");
    let mut visitor = practice.at("clinician", "/reports").await;
    let before = counted_results(&visitor);
    for number in 0..120 {
        let flag = if number % 3 == 0 {
            "ABNORMAL"
        } else {
            "NORMAL"
        };
        let value = json!({ "sequence": 0, "code": "2823-3", "display": "Potassium", "valueNumber": 4.2,
            "unit": "mmol/L", "abnormalFlag": flag, "effectiveAt": "2026-08-12T07:05:00.000Z" });
        let report = json!({ "patientId": patient, "code": "2823-3", "display": "Potassium", "results": [value] });
        assert_eq!(doctor.post(RESULTS, &report).await.status, 201);
    }
    let asked = practice.api.asked().len();
    visitor.open("/reports").await;
    assert_eq!(counted_results(&visitor), [before[0] + 120, before[1] + 40]);
    let asked = practice.api.asked().split_off(asked);
    let about_results = asked
        .iter()
        .filter(|asked| asked.address.starts_with(RESULTS));
    let about_results: Vec<_> = about_results.map(|asked| asked.address.as_str()).collect();
    assert_eq!(about_results.len(), 2, "{about_results:?}");
    let is_short = |address: &&str| address.contains("pageSize=1&");
    assert!(about_results.iter().all(is_short), "{about_results:?}");
}

/// How many results wait, and how many of them are not normal.
fn counted_results(visitor: &Visitor) -> [usize; 2] {
    let text = readout(visitor, "Results awaiting review");
    let words = text.split(' ').map(str::parse);
    let numbers: Vec<usize> = words.filter_map(Result::ok).collect();
    <[usize; 2]>::try_from(numbers).unwrap()
}

/// The number of a readout, and how much it is without.
fn counted(visitor: &Visitor, label: &str) -> (usize, usize) {
    let text = readout(visitor, label);
    let first = |text: &str| text.trim().split(' ').next().unwrap().parse().unwrap();
    let without = text.split_once("Without ");
    (
        first(text.strip_prefix(label).unwrap()),
        without.map_or(0, |(_, text)| first(text)),
    )
}

/// Nobody but an administrator works at every site. What is closed to them must neither take the rest away nor be missing
/// without a word.
#[tokio::test]
async fn what_is_closed_to_somebody_is_in_no_number_and_is_said_beside_it() {
    let practice = practice().await;
    let site = practice.demo.id_of::<Facility>("code", "RIV").await;
    let site = site.unwrap();
    // Nobody has given this nurse a task about anybody yet, and the site is the only reason to open a chart.
    let nurse = practice
        .demo
        .id_of::<User>("email", "p.nurseman@demo.invalid");
    let nurse = nurse.await.unwrap().to_string();
    let there = async |role: &str| {
        let who = Principal {
            subject: nurse.clone(),
            facilities: vec![site],
            ..practice.demo.principal(role)
        };
        let mut visitor = practice.server.signed_in_with(&practice.demo, who);
        visitor.open("/reports").await;
        visitor
    };
    let clinician = there("clinician").await;
    let results = practice.rows::<DiagnosticReport>().await;
    let results = results.iter().filter(|result| result.reviewed_at.is_none());
    for (label, all) in [
        ("Unsigned notes", unsigned(&practice).await.len()),
        ("Results awaiting review", results.count()),
    ] {
        let (shown, closed) = counted(&clinician, label);
        assert!(closed > 0, "{label}");
        assert_eq!(shown + closed, all, "{label}");
    }
    clinician.sees("Whoever has seen the patient or is in their care team can open such a chart");
    clinician.does_not_see("can open such an account");

    let biller = there("biller").await;
    let claims = practice.rows::<Claim>().await;
    let settled = [
        ClaimStatus::Scrubbed,
        ClaimStatus::Paid,
        ClaimStatus::Rebilled,
        ClaimStatus::Void,
    ];
    let unsettled = claims
        .iter()
        .filter(|claim| !settled.contains(&claim.status));
    let everywhere = practice.at("biller", "/reports").await;
    let label = "Claims needing attention";
    let (shown, closed) = counted(&biller, label);
    let (all, none) = counted(&everywhere, label);
    assert_eq!(none, 0);
    assert!(
        shown < all && all <= shown + closed,
        "{shown} and {closed} of {all}"
    );
    assert!(closed <= unsettled.count(), "{closed}");
    assert!(counted(&everywhere, "Visits today").0 >= counted(&biller, "Visits today").0);
    assert!(readout(&biller, "Accounts receivable").contains("Without "));
    biller.sees("Whoever can open the chart of the patient can open such an account");
    everywhere.does_not_see("Without ");
    everywhere.does_not_see("can open such an account");
}

/// Somebody who can open none of it reads nothing that sounds as if there were none.
#[tokio::test]
async fn whoever_can_open_nothing_is_not_told_that_nothing_is_left_to_do() {
    let practice = practice().await;
    let nurse = practice
        .demo
        .id_of::<User>("email", "p.nurseman@demo.invalid");
    let nurse = nurse.await.unwrap().to_string();
    let nowhere = async |role: &str| {
        let who = Principal {
            subject: nurse.clone(),
            facilities: Vec::new(),
            ..practice.demo.principal(role)
        };
        let mut visitor = practice.server.signed_in_with(&practice.demo, who);
        visitor.open("/reports").await;
        visitor
    };
    let clinician = nowhere("clinician").await;
    let notes = unsigned(&practice).await.len();
    assert_eq!(counted(&clinician, "Unsigned notes"), (0, notes));
    clinician.does_not_see("Every note is signed");
    clinician.does_not_see("Nothing to report yet");

    let biller = nowhere("biller").await;
    let claims = practice.rows::<Claim>().await;
    let owes = |claim: &&Claim| {
        use ClaimStatus::{Acknowledged, Denied, Partial, Rejected, Submitted};
        let open = [Submitted, Acknowledged, Rejected, Denied, Partial];
        open.contains(&claim.status)
    };
    let statements = practice.rows::<Statement>().await;
    let is_open = |statement: &&Statement| {
        let open = [StatementStatus::Generated, StatementStatus::Sent];
        open.contains(&statement.status) && statement.balance_cents > 0
    };
    let owed = claims.iter().filter(owes).count() + statements.iter().filter(is_open).count();
    let without = format!("Without {owed} that are closed to you.");
    let receivable = readout(&biller, "Accounts receivable");
    assert!(receivable.contains(&without), "{receivable}, not {owed}");
}

#[tokio::test]
async fn what_is_owed_is_the_open_part_of_the_claims_and_the_open_statements() {
    let practice = practice().await;
    let visitor = practice.at("biller", "/reports").await;

    let sent = [
        ClaimStatus::Submitted,
        ClaimStatus::Acknowledged,
        ClaimStatus::Rejected,
        ClaimStatus::Denied,
        ClaimStatus::Partial,
    ];
    let claims = practice.rows::<Claim>().await;
    let claims = claims.iter().filter(|claim| sent.contains(&claim.status));
    let payers = claims.map(|claim| {
        // What a payer has denied is still to be paid, although it has taken all of it off.
        let is_settled = claim.status != ClaimStatus::Denied;
        let adjusted = is_settled.then_some(claim.total_adjusted_cents);
        i64::from(claim.total_charged_cents)
            - i64::from(claim.total_paid_cents)
            - i64::from(adjusted.unwrap_or_default())
            - i64::from(claim.patient_responsibility_cents)
    });
    let payers: i64 = payers.sum();
    let statements = practice.rows::<Statement>().await;
    let open = [StatementStatus::Generated, StatementStatus::Sent];
    let statements = statements
        .iter()
        .filter(|statement| open.contains(&statement.status));
    let patients: i64 = statements
        .map(|statement| i64::from(statement.balance_cents))
        .sum();
    assert!(payers > 0 && patients > 0, "the demo practice has both");

    let expected = format!(
        "Accounts receivable {} {} is patient responsibility Open Accounts receivable",
        dollars(payers + patients),
        dollars(patients),
    );
    assert_eq!(readout(&visitor, "Accounts receivable"), expected);

    let ages = visitor.find(Role::List.named("Accounts receivable by age"));
    let ages = entries(&ages);
    // Counted by hand in the rows of the demo practice. How old a statement is, the API says by its own clock.
    let payers = [
        ("0 to 30 days", "Payer $1,057.00,"),
        ("31 to 60 days", "Payer $277.00,"),
        ("61 to 90 days", "Payer $0.00,"),
        ("Over 90 days", "Payer $145.00,"),
    ];
    assert_eq!(ages.len(), payers.len());
    for (age, (label, payer)) in ages.iter().zip(payers) {
        assert!(age.starts_with(label) && age.contains(payer), "{age}");
    }
}

/// The cents of the amount behind this word.
fn cents_after(text: &str, word: &str) -> i64 {
    let (_, amount) = text.split_once(&format!("{word} $")).unwrap();
    let amount = amount.split_whitespace().next().unwrap();
    let digits: String = amount.chars().filter(char::is_ascii_digit).collect();
    digits.parse().unwrap()
}

/// What patients and payers owe together, and what payers do of every age.
async fn owed(practice: &Practice) -> [i64; 2] {
    let visitor = practice.at("biller", "/reports").await;
    let ages = visitor.find(Role::List.named("Accounts receivable by age"));
    let ages = entries(&ages);
    let by_age = ages.iter().map(|age| cents_after(age, "Payer")).sum();
    let all = readout(&visitor, "Accounts receivable");
    [cents_after(&all, "receivable"), by_age]
}

/// The second payer is asked for what the first one has left, for what nobody else is asked for, and for all of it once the
/// first claim is void.
#[tokio::test]
async fn a_charge_that_two_payers_are_asked_for_is_owed_once() {
    let practice = practice().await;
    let owed = async || owed(&practice).await;
    let before = owed().await;
    let confirmed = "The second payer has not confirmed it.";
    let report = async || practice.at("biller", "/reports").await;
    report().await.does_not_see(confirmed);
    let claims = practice.rows::<Claim>().await;
    let one = |status| claims.iter().find(|claim| claim.status == status).unwrap();
    let (first, second) = (one(ClaimStatus::Paid), one(ClaimStatus::Submitted));
    let charged = second.total_charged_cents;
    let lines = practice.rows::<ClaimLine>().await;
    let of_first = lines.iter().find(|line| line.claim_id == first.id).unwrap();
    let leaves_15 = json!({
        "totalChargedCents": charged,
        "totalPaidCents": charged - 1_500,
        "totalAdjustedCents": 0,
        "patientResponsibilityCents": 1_500,
    });
    let goes_on = json!({
        "patientId": first.patient_id,
        "encounterId": first.encounter_id,
        "secondaryOfId": first.id,
    });
    let same = json!({ "chargeItemId": of_first.charge_item_id });
    let is = |column, id| Filter::default().is(column, id);
    let demo = practice.demo.open().await.unwrap();
    demo.update::<Claim>(&is("id", first.id), &leaves_15)
        .await
        .unwrap();
    demo.update::<Claim>(&is("id", second.id), &goes_on)
        .await
        .unwrap();
    demo.update::<ClaimLine>(&is("claimId", second.id), &same)
        .await
        .unwrap();
    demo.commit().await.unwrap();
    let less = i64::from(charged) - 1_500;
    assert_eq!(owed().await, before.map(|cents| cents - less));
    report().await.sees(confirmed);

    // Another charge over 50 dollars that the first one was not asked for.
    let mut another = lines
        .iter()
        .find(|line| line.claim_id == second.id)
        .unwrap()
        .clone();
    another.id = Uuid::now_v7();
    another.sequence += 1;
    another.charged_cents = 5_000;
    let more = json!({ "totalChargedCents": charged + 5_000 });
    let demo = practice.demo.open().await.unwrap();
    demo.insert::<ClaimLine>(&another).await.unwrap();
    demo.update::<Claim>(&is("id", second.id), &more)
        .await
        .unwrap();
    demo.commit().await.unwrap();
    assert_eq!(owed().await, before.map(|cents| cents - less + 5_000));

    let void = json!({ "status": ClaimStatus::Void });
    let demo = practice.demo.open().await.unwrap();
    demo.update::<Claim>(&is("id", first.id), &void)
        .await
        .unwrap();
    demo.commit().await.unwrap();
    assert_eq!(owed().await, before.map(|cents| cents + 5_000));
}

/// The fee sheet writes a corrected claim like that: it says which one it replaces, and only that one names the first payer's.
#[tokio::test]
async fn a_corrected_claim_to_a_second_payer_is_said_to_be_worked_out_as_well() {
    let practice = practice().await;
    let claims = practice.rows::<Claim>().await;
    let one = |status| claims.iter().find(|claim| claim.status == status).unwrap();
    let first = one(ClaimStatus::Paid);
    let (denied, submitted) = (one(ClaimStatus::Denied), one(ClaimStatus::Submitted));
    let lines = practice.rows::<ClaimLine>().await;
    let charge = lines.iter().find(|line| line.claim_id == first.id);
    let charge = charge.unwrap().charge_item_id;
    // The one that replaces another was recorded after it.
    let [second, corrected] = [denied.id.min(submitted.id), denied.id.max(submitted.id)];
    let is = |column, id| Filter::default().is(column, id);
    let demo = practice.demo.open().await.unwrap();
    for (id, status, paid, names) in [
        (first.id, ClaimStatus::Paid, 8_500, [None, None]),
        (second, ClaimStatus::Rebilled, 0, [Some(first.id), None]),
        (corrected, ClaimStatus::Submitted, 0, [None, Some(second)]),
    ] {
        let [after, instead_of] = names;
        let says = json!({
            "patientId": first.patient_id,
            "encounterId": first.encounter_id,
            "secondaryOfId": after,
            "priorClaimId": instead_of,
            "status": status,
            "totalChargedCents": 10_000,
            "totalPaidCents": paid,
            "totalAdjustedCents": 0,
            "patientResponsibilityCents": 0,
        });
        demo.update::<Claim>(&is("id", id), &says).await.unwrap();
        let line = json!({ "chargeItemId": charge, "chargedCents": 10_000 });
        demo.update::<ClaimLine>(&is("claimId", id), &line)
            .await
            .unwrap();
    }
    demo.commit().await.unwrap();
    let report = practice.at("biller", "/reports").await;
    report.sees("The second payer has not confirmed it.");
}

/// The first payer leaves 20 dollars. The second one has paid 5 and goes by the whole charge, so it says that the patient has to
/// pay the rest of all of it. The third one is asked for 15, which is all that is left to ask for.
#[tokio::test]
async fn what_a_second_payer_says_about_the_whole_charge_is_not_owed_by_the_third() {
    let practice = practice().await;
    let before = owed(&practice).await;
    let claims = practice.rows::<Claim>().await;
    let one = |status| claims.iter().find(|claim| claim.status == status).unwrap();
    let first = one(ClaimStatus::Paid);
    let (denied, submitted) = (one(ClaimStatus::Denied), one(ClaimStatus::Submitted));
    let lines = practice.rows::<ClaimLine>().await;
    let charge = lines.iter().find(|line| line.claim_id == first.id);
    let charge = charge.unwrap().charge_item_id;
    // They come one after the other as they were recorded.
    let [second, third] = [denied.id.min(submitted.id), denied.id.max(submitted.id)];
    let is = |column, id| Filter::default().is(column, id);
    let demo = practice.demo.open().await.unwrap();
    for (id, status, [paid, adjusted, for_patient], after) in [
        (first.id, ClaimStatus::Paid, [6_000, 2_000, 2_000], None),
        (second, ClaimStatus::Denied, [500, 0, 9_500], Some(first.id)),
        (third, ClaimStatus::Submitted, [0, 0, 0], Some(second)),
    ] {
        let says = json!({
            "patientId": first.patient_id,
            "encounterId": first.encounter_id,
            "secondaryOfId": after,
            "status": status,
            "totalChargedCents": 10_000,
            "totalPaidCents": paid,
            "totalAdjustedCents": adjusted,
            "patientResponsibilityCents": for_patient,
        });
        demo.update::<Claim>(&is("id", id), &says).await.unwrap();
        let line = json!({ "chargeItemId": charge, "chargedCents": 10_000 });
        demo.update::<ClaimLine>(&is("claimId", id), &line)
            .await
            .unwrap();
    }
    demo.commit().await.unwrap();
    // Before, each of the two was asked for a charge of its own. What a payer has denied is open until somebody pays it.
    let denied =
        denied.total_charged_cents - denied.total_paid_cents - denied.patient_responsibility_cents;
    let submitted = submitted.total_charged_cents
        - submitted.total_paid_cents
        - submitted.total_adjusted_cents
        - submitted.patient_responsibility_cents;
    let less = i64::from(denied) + i64::from(submitted) - 1_500;
    assert_eq!(owed(&practice).await, before.map(|cents| cents - less));
}

/// A statement of $1,000.00 and one of 500.00 euros are not $1,500.00.
#[tokio::test]
async fn debts_in_two_currencies_stand_beside_each_other() {
    let practice = practice().await;
    practice.api.answers("GET", CLAIMS, &rows_of(&[]));
    let owes = |cents: i32, currency: &str| {
        json!({
            "statementId": Uuid::from_u128(1), "patientId": Uuid::from_u128(2), "status": "SENT",
            "balanceCents": cents, "currency": currency, "daysOverdue": 0, "bucket": "current",
            "noticesSent": 0, "lastNoticeAt": null, "action": "wait", "actionableAt": null,
            "lastPaymentAt": null, "lastPaymentCents": null,
        })
    };
    let both = vec![owes(100_000, "USD"), owes(50_000, "EUR")];
    let euros = vec![owes(50_000, "EUR")];
    for (statements, owed) in [(both, "€500.00 + $1,000.00"), (euros, "€500.00")] {
        let worklist = json!({ "total": statements.len(), "items": statements });
        practice.api.answers("GET", WORKLIST, &worklist);
        let visitor = practice.at("biller", "/reports").await;
        assert_eq!(
            readout(&visitor, "Accounts receivable"),
            format!(
                "Accounts receivable {owed} {owed} is patient responsibility Open Accounts receivable"
            )
        );
        let ages = visitor.find(Role::List.named("Accounts receivable by age"));
        assert_eq!(
            entries(&ages),
            [
                format!("0 to 30 days {owed} Payer $0.00, patient {owed}"),
                "31 to 60 days $0.00 Payer $0.00, patient $0.00".to_owned(),
                "61 to 90 days $0.00 Payer $0.00, patient $0.00".to_owned(),
                "Over 90 days $0.00 Payer $0.00, patient $0.00".to_owned(),
            ]
        );
    }
}

#[tokio::test]
async fn the_claims_of_this_month_are_counted_stage_by_stage() {
    let practice = practice().await;
    let visitor = practice.at("biller", "/reports").await;
    let mut claims = practice.rows::<Claim>().await;
    let month = "2026-08-01".parse().unwrap();
    claims.retain(|claim| claim.created_at.day() >= month && claim.status != ClaimStatus::Void);
    let with = |has: &dyn Fn(&Claim) -> bool| {
        let count = claims.iter().filter(|claim| has(claim)).count();
        let word = if count == 1 { "claim" } else { "claims" };
        format!("{count} {word}")
    };
    let denied = with(&|claim| claim.status == ClaimStatus::Denied);
    let expected = [
        format!("Captured {}", with(&|_| true)),
        format!(
            "Scrubbed {}",
            with(&|claim| claim.status != ClaimStatus::Draft)
        ),
        format!("Submitted {}", with(&|claim| claim.submitted_at.is_some())),
        format!(
            "Acknowledged {}",
            with(&|claim| claim.acknowledged_at.is_some())
        ),
        format!("Paid {}", with(&|claim| claim.status == ClaimStatus::Paid)),
        if denied.starts_with("0 ") {
            format!("Denied {denied}")
        } else {
            format!("Denied {denied} Needs a biller")
        },
    ];
    let funnel = visitor.find(Role::List.named("Claim funnel by stage"));
    assert_eq!(entries(&funnel), expected);
}

#[tokio::test]
async fn every_number_leads_to_where_it_is_worked_on() {
    let practice = practice().await;
    let visitor = practice.at("admin", "/reports").await;
    for (link, address) in [
        ("Open Visits today", "/schedule"),
        ("Open Unsigned notes", "/inbox"),
        ("Open Results awaiting review", "/results"),
        ("Open Claims needing attention", "/billing"),
        ("Open Accounts receivable", "/billing"),
        ("Open the claim workbench", "/billing"),
        ("Open collections", "/billing"),
    ] {
        let link = visitor.find(Role::Link.named(link));
        assert_eq!(link.attribute("href"), Some(address));
    }
}

#[tokio::test]
async fn whoever_signs_too_late_is_named_in_words() {
    let practice = practice().await;
    let staff = practice.rows::<User>().await;
    let mut authors: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for note in unsigned(&practice).await {
        authors
            .entry(note.author_id)
            .or_default()
            .push(*note.created_at);
    }
    // A minute after its two days are over, whoever wrote the oldest one is late, and nobody else yet.
    let oldest = authors.values().flatten().min().copied().unwrap();
    let two_days = SignedDuration::from_hours(48);
    let server = &practice.server;
    server.is_at(oldest + two_days + SignedDuration::from_mins(1));
    let visitor = practice.at("admin", "/reports").await;
    let found = readout(&visitor, "Unsigned notes");
    assert!(found.contains("Past the 48 hour target"), "{found}");
    assert!(found.contains("Oldest is 2 days old"), "{found}");

    let table = visitor.find(Role::Table.named("Unsigned notes by provider"));
    let rows = table.rows();
    assert_eq!(rows.len(), authors.len());
    for (author, mut notes) in authors {
        notes.sort();
        let author = staff.iter().find(|user| user.id == author).unwrap();
        let name = format!("{} {}", author.given_name, author.family_name);
        let row = rows.iter().find(|row| row[0] == name).unwrap();
        assert_eq!(row[1], notes.len().to_string(), "{name}");
        let waited = server.now().duration_since(notes[0]);
        let days = waited.as_hours() / 24;
        let expected = if days == 1 {
            "1 day".to_owned()
        } else {
            format!("{days} days")
        };
        assert_eq!(row[2], expected, "{name}");
        let expected = if waited > two_days {
            "Past the 48 hour target"
        } else {
            "Within target"
        };
        assert_eq!(row[3], expected, "{name}");
    }
    let words: Vec<_> = rows.iter().map(|row| row[3].as_str()).collect();
    let expected = ["Past the 48 hour target", "Within target"];
    assert_eq!(words, expected, "whoever waits longest is first");
}

#[tokio::test]
async fn somebody_gets_only_the_numbers_that_their_role_may_see() {
    let practice = practice().await;
    let desk = practice.at("front-desk", "/reports").await;
    assert_eq!(desk.status(), 200);
    desk.sees("Visits today");
    for closed in [
        "Results awaiting review",
        "Claims needing attention",
        "Accounts receivable",
        "Claims, captured to paid",
        "$",
    ] {
        desk.does_not_see(closed);
    }

    let biller = practice.at("biller", "/reports").await;
    biller.sees("Claims needing attention");
    biller.does_not_see("Results awaiting review");

    let clinician = practice.at("clinician", "/reports").await;
    clinician.sees("Results awaiting review");
    clinician.does_not_see("Claims needing attention");
    clinician.does_not_see("Accounts receivable");
}

#[tokio::test]
async fn whoever_may_see_nothing_of_it_is_told_so_and_not_that_there_is_nothing() {
    let practice = practice().await;
    let visitor = practice.at("stock-keeper", "/reports").await;
    visitor.sees("Your role does not include access to the practice dashboard.");
    visitor.sees("Your role does not include access to the visits report.");
    visitor.does_not_see("Nothing to report yet");
    visitor.does_not_see("No visits match these filters");
}

#[tokio::test]
async fn a_practice_that_has_not_begun_is_led_to_the_schedule() {
    let (api, _server, mut visitor) = nothing_yet("admin").await;
    visitor.open("/reports").await;
    visitor.sees("Nothing to report yet");
    let way = visitor.find(Role::Link.named("Go to the schedule"));
    assert_eq!(way.attribute("href"), Some("/schedule"));
    visitor.does_not_see("Visits today");

    // One result that waits is something to do, also when nobody has come yet.
    let page = json!({ "page": 1, "pageSize": 1, "total": 1, "totalPages": 1 });
    api.answers("GET", RESULTS, &json!({ "data": [], "page": page }));
    visitor.open("/reports").await;
    visitor.does_not_see("Nothing to report yet");
    assert_eq!(counted_results(&visitor), [1, 1]);
}

#[tokio::test]
async fn a_dashboard_without_an_answer_says_so_and_the_report_still_stands() {
    let practice = practice().await;
    practice.api.is_silent("GET", WORKLIST);
    let mut visitor = practice.at("admin", "/reports").await;
    assert_eq!(visitor.status(), 200);
    let alert = visitor.find(Role::Alert);
    alert.says("openrunic could not reach the server, so the practice dashboard did not load.");
    visitor.does_not_see("Visits today");
    visitor.find(Role::Table.named("Visits from 10 Aug 2026 to 12 Aug 2026"));

    let worklist = json!({ "items": [], "total": 0 });
    practice.api.answers("GET", WORKLIST, &worklist);
    visitor.press("Try again").await;
    visitor.sees("Visits today");
    readout(&visitor, "Accounts receivable");
}

#[tokio::test]
async fn a_failure_is_never_a_nought() {
    let practice = practice().await;
    practice
        .api
        .says("GET", CLAIMS, 500, &problem(500, "Broken."));
    let visitor = practice.at("biller", "/reports").await;
    let alerts = visitor.all(Role::Alert);
    assert_eq!(
        alerts.len(),
        2,
        "the dashboard and the report both need the claims"
    );
    for alert in alerts {
        alert.says("The server could not answer");
    }
    visitor.does_not_see("$");
}

#[tokio::test]
async fn no_two_regions_of_the_page_have_the_same_name() {
    // Whoever goes from region to region hears only the name. A card around a table with the same words would be a second one.
    let visitor = practice().await.at("admin", "/reports").await;
    let regions = visitor.all(Role::Region);
    let names: Vec<String> = regions.iter().map(Element::name).collect();
    let different: BTreeSet<&String> = names.iter().collect();
    assert!(
        names
            .iter()
            .any(|name| name == "Unsigned notes by provider")
    );
    assert_eq!(names.len(), different.len(), "{names:?}");
}

#[tokio::test]
async fn all_of_it_can_be_read_in_spanish() {
    let practice = practice().await;
    let mut visitor = practice.server.signed_in("admin");
    visitor.reads("es");
    visitor.open("/reports").await;
    readout(&visitor, "Consultas de hoy");
    visitor.does_not_see("Visits");
    visitor.does_not_see("Unsigned");
}
