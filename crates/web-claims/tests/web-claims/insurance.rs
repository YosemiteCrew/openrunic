//! The insurance of a patient: the order of the payers, and whether a policy covers today.

use openrunic_api_claims::path;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::registration::{Coverage, CoverageRank, Patient, Payer};
use serde_json::{Value, json};

use crate::support::{Office, office};

const CEDAR: &str = "Cedar Mutual Health";
const NORTHWIND: &str = "Northwind Supplemental";
const PRAIRIE: &str = "Prairie State Assistance";

async fn there(office: &Office, family: &str) -> String {
    let patient = office.patient(family).await.id;
    format!("/patients/{patient}/insurance")
}

/// The insurance of somebody, as the biller sees it.
async fn insurance(office: &Office, family: &str) -> Visitor {
    office.biller(&there(office, family).await).await
}

/// Everything that is on the card of a policy.
fn card(visitor: &Visitor, payer: &str) -> String {
    let headings = visitor.all(Role::Heading);
    assert!(headings.iter().any(|one| one.name() == payer), "{payer}");
    let text = visitor.text();
    let begin = text.find(&format!(" coverage {payer} ")).unwrap();
    let rest = &text[begin + 1..];
    let end = rest.find("Verify now").unwrap();
    rest[..end].to_owned()
}

/// Gives somebody a policy that is asked after the ones they have.
async fn has_a_second(office: &Office, family: &str, more: Value) {
    let payers = office.every::<Payer>().await;
    let payer = payers.iter().find(|payer| payer.name == PRAIRIE);
    let patient = office.patient(family).await.id;
    let mut row = json!({
        "patientId": patient,
        "payerId": payer.unwrap().id,
        "memberId": "ZZ-SECOND",
        "rank": "SECONDARY",
    });
    for (name, value) in more.as_object().unwrap() {
        row[name.as_str()] = value.clone();
    }
    let biller = office.demo.signed_in_as("biller");
    assert_eq!(biller.post(path::COVERAGE, &row).await.status, 201);
}

async fn rank(office: &Office, member: &str) -> CoverageRank {
    let all = office.every::<Coverage>().await;
    all.iter().find(|one| one.member_id == member).unwrap().rank
}

#[tokio::test]
async fn the_policies_stand_in_the_order_in_which_they_pay() {
    let office = office().await;
    let visitor = insurance(&office, "Patientsson").await;
    let text = visitor.text();
    let (first, second) = (
        text.find(&format!("Primary coverage {CEDAR}")).unwrap(),
        text.find(&format!("Secondary coverage {NORTHWIND}"))
            .unwrap(),
    );
    assert!(first < second);
}

#[tokio::test]
async fn the_card_has_everything_that_a_claim_needs() {
    let office = office().await;
    let visitor = insurance(&office, "Patientsson").await;
    let card = card(&visitor, CEDAR);
    for text in [
        "Member id",
        "Group",
        "Subscriber Tess Patientsson (self)",
        "Effective",
        "no end date",
        "Copay $25.00",
        "Assignment of benefits Accepted",
        "Not verified",
    ] {
        assert!(card.contains(text), "{text}: {card}");
    }
    let child = insurance(&office, "Fixtureby").await;
    child.sees("Ingrid Fixtureby (child)");
}

#[tokio::test]
async fn the_answer_says_that_it_covers_today_and_that_no_payer_was_asked() {
    let office = office().await;
    let mut visitor = insurance(&office, "Patientsson").await;
    let before = office.every::<Coverage>().await;
    visitor
        .press(&format!("Verify eligibility with {CEDAR} now"))
        .await;
    let cedar = card(&visitor, CEDAR);
    for text in [
        "Coverage active",
        "The policy covers 12 Aug 2026.",
        "This is what the policy on file says. The payer was not asked.",
        "Copay today $25.00",
    ] {
        assert!(cedar.contains(text), "{text}: {cedar}");
    }
    assert!(card(&visitor, NORTHWIND).contains("Not verified"));
    assert_eq!(office.every::<Coverage>().await, before);

    // What was answered before stays when the next one is asked about.
    visitor
        .press(&format!("Verify eligibility with {NORTHWIND} now"))
        .await;
    assert!(card(&visitor, CEDAR).contains("Coverage active"));
}

#[tokio::test]
async fn a_policy_that_is_over_says_so_and_what_to_do() {
    let office = office().await;
    let mut visitor = insurance(&office, "Patientsson").await;
    visitor
        .press(&format!("Verify eligibility with {NORTHWIND} now"))
        .await;
    let card = card(&visitor, NORTHWIND);
    for text in [
        "Coverage terminated",
        "The service date falls after the policy end date.",
        "Ask the patient for a current insurance card",
    ] {
        assert!(card.contains(text), "{text}: {card}");
    }
    assert!(!card.contains("Copay today"), "{card}");
}

#[tokio::test]
async fn a_policy_that_has_not_begun_is_not_called_terminated() {
    let office = office().await;
    let later = json!({ "effectiveFrom": "2026-09-01" });
    has_a_second(&office, "Testperson", later).await;
    let mut visitor = insurance(&office, "Testperson").await;
    visitor.press("Verify all coverages").await;
    visitor.sees("Not covered today");
    visitor.sees("The service date precedes the policy effective date.");
}

#[tokio::test]
async fn every_policy_is_asked_about_at_once() {
    let office = office().await;
    let mut visitor = insurance(&office, "Patientsson").await;
    visitor.does_not_see("coverages checked");
    visitor.press("Verify all coverages").await;
    visitor.sees("2 coverages checked. 1 active, 1 needing attention.");
    assert!(card(&visitor, CEDAR).contains("Coverage active"));
    assert!(card(&visitor, NORTHWIND).contains("Coverage terminated"));
    // The rail says the same in a line for each.
    let rail = visitor.find(Role::Complementary);
    rail.says(&format!("Coverage active {CEDAR}"));
    rail.says(&format!("Coverage terminated {NORTHWIND}"));
}

#[tokio::test]
async fn a_policy_covers_its_last_day_and_is_over_on_the_next_one() {
    for (last_day, word) in [
        ("2026-08-12", "Coverage active"),
        ("2026-08-11", "Coverage terminated"),
    ] {
        let office = office().await;
        let ends = json!({ "effectiveTo": last_day });
        has_a_second(&office, "Patientsson", ends).await;
        let mut visitor = insurance(&office, "Patientsson").await;
        let verify = format!("Verify eligibility with {PRAIRIE} now");
        visitor.press(&verify).await;
        assert!(card(&visitor, PRAIRIE).contains(word), "{last_day}");
    }
}

#[tokio::test]
async fn a_policy_changes_places_with_its_neighbour() {
    let office = office().await;
    has_a_second(&office, "Patientsson", json!({ "planName": "Second" })).await;
    let mut visitor = insurance(&office, "Patientsson").await;
    let up = format!("Move {PRAIRIE} up the priority order");
    visitor.press(&up).await;
    visitor.sees("Coverage priority changed");
    visitor.sees("is now the primary coverage. Claims bill in this order.");
    assert_eq!(rank(&office, "ZZ-SECOND").await, CoverageRank::Primary);
    let patient = office.patient("Patientsson").await.id;
    let coverages: Vec<Coverage> = office.rows("patientId", patient).await;
    let primary = coverages
        .iter()
        .filter(|one| one.rank == CoverageRank::Primary);
    assert_eq!(primary.count(), 1);
}

#[tokio::test]
async fn two_policies_with_the_same_rank_can_be_put_in_order() {
    let office = office().await;
    has_a_second(&office, "Patientsson", json!({ "rank": "PRIMARY" })).await;
    let mut visitor = insurance(&office, "Patientsson").await;
    visitor
        .press(&format!("Move {PRAIRIE} up the priority order"))
        .await;
    visitor.sees(&format!("{PRAIRIE} is now the primary coverage."));
    assert_eq!(rank(&office, "ZZ-SECOND").await, CoverageRank::Primary);
    assert_eq!(rank(&office, "ZZ-4471-08").await, CoverageRank::Secondary);
}

/// There are three ranks, so the third policy and every one after it have the same. Changing places with the neighbour
/// would change nothing about them.
#[tokio::test]
async fn the_fourth_policy_moves_to_the_last_place_with_a_better_rank() {
    use CoverageRank::{Primary, Secondary, Tertiary};
    let office = office().await;
    has_a_second(&office, "Patientsson", json!({})).await;
    let payers = office.every::<Payer>().await;
    for (payer, member) in [
        ("Birchwood State Plan", "ZZ-THIRD"),
        ("Northfield Benefit", "ZZ-FOURTH"),
    ] {
        let payer = payers.iter().find(|one| one.name == payer).unwrap().id;
        let third = json!({ "payerId": payer, "memberId": member, "rank": "TERTIARY" });
        has_a_second(&office, "Patientsson", third).await;
    }
    let ranks = async || {
        let mut ranks = Vec::new();
        for member in ["ZZ-4471-08", "ZZ-SECOND", "ZZ-THIRD", "ZZ-FOURTH"] {
            ranks.push(rank(&office, member).await);
        }
        ranks
    };
    assert_eq!(ranks().await, [Primary, Secondary, Tertiary, Tertiary]);

    let mut visitor = insurance(&office, "Patientsson").await;
    let (up, down) = (
        "Move Northfield Benefit up the priority order",
        "Move Birchwood State Plan down the priority order",
    );
    assert!(visitor.find(down).is_disabled());
    visitor.press(up).await;
    visitor.sees("Northfield Benefit is now the secondary coverage. Claims bill in this order.");
    assert_eq!(ranks().await, [Primary, Tertiary, Tertiary, Secondary]);
    visitor.press(up).await;
    visitor.sees("Northfield Benefit is now the primary coverage. Claims bill in this order.");
    assert_eq!(ranks().await, [Secondary, Tertiary, Tertiary, Primary]);
    assert!(visitor.find(up).is_disabled());
}

#[tokio::test]
async fn nothing_moves_past_the_end_or_past_a_policy_that_is_over() {
    let office = office().await;
    let visitor = insurance(&office, "Patientsson").await;
    for payer in [CEDAR, NORTHWIND] {
        for way in ["up", "down"] {
            let move_it = visitor.find(&format!("Move {payer} {way} the priority order"));
            assert!(move_it.is_disabled(), "{payer} {way}");
        }
    }
}

#[tokio::test]
async fn the_patient_stands_beside_it_and_leads_to_the_chart() {
    let office = office().await;
    let visitor = insurance(&office, "Patientsson").await;
    let rail = visitor.find(Role::Complementary);
    rail.says("Tess Patientsson");
    rail.says("OR-100482");
    let link = visitor.find(Role::Link.named("Open chart"));
    let patient = office.patient("Patientsson").await.id;
    assert_eq!(
        link.attribute("href"),
        Some(format!("/patients/{patient}").as_str())
    );
}

#[tokio::test]
async fn somebody_without_insurance_pays_themselves() {
    let office = office().await;
    let patient = office.patient("Testperson").await.id;
    let coverages: Vec<Coverage> = office.rows("patientId", patient).await;
    let biller = office.demo.signed_in_as("biller");
    for coverage in coverages {
        let mistake = json!({ "status": "ENTERED_IN_ERROR" });
        let answer = biller.patch(&path::coverage(coverage.id), &mistake).await;
        assert_eq!(answer.status, 200);
    }
    let visitor = insurance(&office, "Testperson").await;
    visitor.find(Role::Heading.named("No coverage on file"));
    visitor.sees("so visits bill as self-pay");
    visitor.does_not_see(PRAIRIE);
    assert!(visitor.find("Verify all coverages").is_disabled());
    visitor.finds_no("Verify every coverage now");
}

#[tokio::test]
async fn a_patient_that_nobody_knows_has_no_insurance_page() {
    let office = office().await;
    let unknown = "00000000-0000-4000-8000-000000000001";
    let visitor = office
        .biller(&format!("/patients/{unknown}/insurance"))
        .await;
    assert_eq!(visitor.status(), 404);
    // The list of patients leads to this page also when the chart is closed, and both have the same answer.
    visitor.sees("openrunic could not find this patient, or the chart is closed to you.");
    visitor.sees("Whoever has seen the patient or is in their care team can open such a chart");
}

#[tokio::test]
async fn a_question_without_an_answer_is_not_a_no() {
    let office = office().await;
    let patient = office.patient("Patientsson").await.id;
    let coverages: Vec<Coverage> = office.rows("patientId", patient).await;
    let mut visitor = insurance(&office, "Patientsson").await;
    for coverage in &coverages {
        office
            .api
            .is_silent("POST", &path::eligibility(coverage.id));
    }
    visitor.press("Verify all coverages").await;
    visitor.does_not_see("Coverage terminated");
    visitor.does_not_see("Coverage active");
    visitor.find(Role::Heading.named(CEDAR));
    assert!(!visitor.all(Role::Alert).is_empty());
}

#[tokio::test]
async fn whoever_may_not_change_insurance_is_told_that_nothing_moved() {
    let office = office().await;
    has_a_second(&office, "Patientsson", json!({})).await;
    let there = there(&office, "Patientsson").await;
    let mut visitor = office.at("clinician", &there).await;
    let up = format!("Move {PRAIRIE} up the priority order");
    visitor.press(&up).await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("Your role cannot open this");
    assert_eq!(rank(&office, "ZZ-SECOND").await, CoverageRank::Secondary);
}

#[tokio::test]
async fn somebody_who_has_died_has_the_age_that_they_reached() {
    let office = office().await;
    let died = json!({ "birthDate": "1940-03-01", "deceasedAt": "2023-05-10T00:00:00.000Z" });
    let patient = office.patient("Patientsson").await;
    let database = office.demo.open().await.unwrap();
    let this = Filter::default().is("id", patient.id);
    database.update::<Patient>(&this, &died).await.unwrap();
    database.commit().await.unwrap();
    let visitor = insurance(&office, "Patientsson").await;
    visitor.sees(&format!("{} · 83 y · born 1 Mar 1940", patient.mrn));
}
