//! The rail: who this is, and the facts that nobody may overlook.

use axum::routing::get;
use maud::html;
use openrunic_api_payments::path::balance;
use openrunic_app_core::testing::{self, Role, Server, Visitor};
use openrunic_app_core::{Answer, Id, Page, Visit};
use openrunic_database::tables::financial::{ChargeItem, Statement};
use serde_json::json;
use uuid::Uuid;

use crate::support::{Practice, at, practice, region};

fn rail(visitor: &Visitor, name: &str) -> String {
    region(visitor, &format!("Patient context for {name}"))
}

pub async fn owes(practice: &Practice, patient: Uuid, status: &str, cents: i32) {
    let row = json!({
        "patientId": patient,
        "status": status,
        "balanceCents": cents,
        "periodStart": "2026-06-01",
        "periodEnd": "2026-06-30",
        "generatedAt": "2026-07-01T05:00:00.000Z",
    });
    practice.demo.insert::<Statement>(&row).await.unwrap();
}

#[tokio::test]
async fn it_says_who_this_is_and_what_their_legal_name_is() {
    let practice = practice().await;
    let visitor = practice.clinician(&at(practice.tess, "")).await;
    let rail = rail(&visitor, "Tess Patientsson");
    for fact in [
        "Tess Patientsson",
        "Legal name Testina, she/her",
        "39 y, born 14 Mar 1987, female",
        "MRN OR-100482",
        "Portal active",
    ] {
        assert!(rail.contains(fact), "{fact} is not in {rail}");
    }
    assert!(!rail.contains("Interpreter"), "{rail}");
}

#[tokio::test]
async fn the_age_goes_by_the_day_on_which_somebody_looks() {
    let practice = practice().await;
    let patient = practice
        .newcomer(json!({ "birthDate": "2026-08-03", "sexAtBirth": "MALE" }))
        .await;
    let mut visitor = practice.clinician(&at(patient, "")).await;
    visitor.sees("9 d, born 3 Aug 2026, male");
    practice
        .server
        .is_at("2027-10-03T09:00:00Z".parse().unwrap());
    visitor = practice.clinician(&at(patient, "")).await;
    visitor.sees("14 mo, born 3 Aug 2026, male");
}

#[tokio::test]
async fn somebody_who_has_died_does_not_grow_older_and_nobody_writes_in_their_chart() {
    let practice = practice().await;
    let died = json!({ "birthDate": "1950-01-01", "deceasedAt": "2020-06-01T12:00:00.000Z" });
    let patient = practice.newcomer(died).await;
    practice.allergy(patient, "Latex", json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "?tab=allergies")).await;
    let rail = rail(&visitor, "Nova Blankley");
    assert!(rail.contains("70 y, born 1 Jan 1950"), "{rail}");
    assert!(rail.contains("Deceased 1 Jun 2020"), "{rail}");
    visitor.finds_no(Role::Link.named("Record an allergy"));
    visitor.finds_no(Role::Link.named("Change Latex"));
    // An address that somebody has kept does not lead around that.
    visitor.open(&at(patient, "/allergies/new")).await;
    visitor.sees("Deceased 1 Jun 2020");
    visitor.finds_no(Role::Button.named("Record"));
}

#[tokio::test]
async fn it_says_who_needs_an_interpreter_and_whose_chart_is_restricted() {
    let practice = practice().await;
    let patient = practice
        .newcomer(json!({ "languageCode": "es", "sensitivityClass": "RESTRICTED" }))
        .await;
    let visitor = practice.clinician(&at(patient, "")).await;
    let rail = rail(&visitor, "Nova Blankley");
    assert!(rail.contains("Interpreter"), "{rail}");
    assert!(rail.contains("restricted"), "{rail}");
    let british = practice
        .newcomer(json!({ "mrn": "OR-900002", "languageCode": "en-GB" }))
        .await;
    let visitor = practice.clinician(&at(british, "")).await;
    visitor.does_not_see("Interpreter");
}

#[tokio::test]
async fn every_allergy_is_there_with_its_severity_as_a_word_and_the_most_dangerous_first() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    for (substance, different) in [
        (
            "Pollen",
            json!({ "severity": "MILD", "category": "ENVIRONMENT", "reactionText": "Sneezing" }),
        ),
        ("Latex", json!({})),
        (
            "Ibuprofen",
            json!({ "severity": "MODERATE", "reactionCodes": ["247472004"] }),
        ),
        (
            "Penicillin",
            json!({ "severity": "SEVERE", "reactionText": "Hives" }),
        ),
        (
            "Bee venom",
            json!({ "severity": "MILD", "criticality": "HIGH", "category": "ENVIRONMENT" }),
        ),
        (
            "Sulfa",
            json!({ "severity": "SEVERE", "clinicalStatus": "RESOLVED" }),
        ),
    ] {
        practice.allergy(patient, substance, different).await;
    }
    let visitor = practice.clinician(&at(patient, "")).await;
    let allergies = region(&visitor, "Allergies");
    let order = [
        "Bee venom - Mild",
        "Penicillin - Severe",
        "Latex - severity not recorded",
        "Ibuprofen - Moderate",
        "Pollen - Mild",
    ];
    let places: Vec<_> = order.iter().map(|one| allergies.find(one)).collect();
    assert!(
        places.iter().all(Option::is_some) && places.is_sorted(),
        "{places:?} in {allergies}"
    );
    // A code for the reaction is not a word, and a reaction that nobody wrote down is said to be missing.
    assert!(allergies.contains("Drug, Hives"), "{allergies}");
    assert!(allergies.contains("247472004"), "{allergies}");
    assert!(
        allergies.contains("Drug, reaction not recorded"),
        "{allergies}"
    );
    assert!(
        allergies.contains("the next reaction could be severe"),
        "{allergies}"
    );
    // It is over. The section of the chart has it.
    assert!(!allergies.contains("Sulfa"), "{allergies}");
}

#[tokio::test]
async fn that_nobody_has_asked_is_not_the_same_as_that_there_is_none() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "")).await;
    assert!(region(&visitor, "Allergies").contains("Allergies not recorded"));
    practice
        .allergy(patient, "Latex", json!({ "clinicalStatus": "INACTIVE" }))
        .await;
    visitor.reload().await;
    let allergies = region(&visitor, "Allergies");
    assert!(allergies.contains("No active allergy"), "{allergies}");
    assert!(!allergies.contains("not recorded"), "{allergies}");
}

#[tokio::test]
async fn it_names_three_active_problems_and_three_active_medicines() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "")).await;
    assert!(region(&visitor, "Problems").contains("No problems recorded"));
    for (name, different) in [
        ("Alpha", json!({ "onsetDate": "2026-01-04" })),
        (
            "Bravo",
            json!({ "clinicalStatus": "RELAPSE", "onsetDate": "2026-01-03" }),
        ),
        (
            "Charlie",
            json!({ "verificationStatus": "PROVISIONAL", "onsetDate": "2026-01-02" }),
        ),
        ("Delta", json!({ "onsetDate": "2026-01-01" })),
        (
            "Vitamin D deficiency",
            json!({ "clinicalStatus": "RESOLVED" }),
        ),
        (
            "Sprained ankle",
            json!({ "category": "ENCOUNTER_DIAGNOSIS" }),
        ),
        ("Ruled out", json!({ "verificationStatus": "REFUTED" })),
    ] {
        practice.problem(patient, name, different).await;
        practice
            .medicine(patient, &format!("{name} tablets"), json!({}))
            .await;
    }
    practice
        .medicine(patient, "Stopped tablets", json!({ "status": "STOPPED" }))
        .await;
    visitor.reload().await;
    let problems = region(&visitor, "Problems");
    assert!(problems.contains("1 more on the summary"), "{problems}");
    let named = ["Alpha", "Bravo", "Charlie", "Delta"]
        .iter()
        .filter(|name| problems.contains(**name));
    assert_eq!(named.count(), 3, "{problems}");
    for hidden in ["Vitamin D", "Sprained", "Ruled out"] {
        assert!(!problems.contains(hidden), "{problems}");
    }
    let medicines = region(&visitor, "Medications");
    assert!(medicines.contains("7 active medications"), "{medicines}");
    assert_eq!(medicines.matches("tablets").count(), 3, "{medicines}");
    assert!(!medicines.contains("Stopped"), "{medicines}");
}

#[tokio::test]
async fn it_counts_the_notes_that_wait_for_a_signature_and_leads_to_the_newest() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "")).await;
    visitor.finds_no(Role::Region.named("Documentation"));
    practice
        .visit(patient, "2026-08-04T09:00:00.000Z", Some("UNSIGNED"))
        .await;
    let (_, note) = practice
        .visit(patient, "2026-08-11T09:00:00.000Z", Some("UNSIGNED"))
        .await;
    practice
        .visit(patient, "2026-08-12T09:00:00.000Z", Some("SIGNED"))
        .await;
    visitor.reload().await;
    assert!(region(&visitor, "Documentation").contains("2 unsigned notes"));
    let link = visitor.find(Role::Link.named("Open the 11 Aug note"));
    assert_eq!(
        link.attribute("href"),
        Some(format!("/encounters/{}", note.unwrap()).as_str())
    );
}

/// The day is all that says which visit still waits for a signature.
#[tokio::test]
async fn an_unsigned_note_goes_by_the_day_of_its_visit() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let (visit, _) = practice
        .visit(patient, "2026-08-04T09:00:00.000Z", None)
        .await;
    let begun = "2026-08-06T09:00:00.000Z";
    let note = practice.note(patient, visit, "UNSIGNED", begun).await;
    // They came on the day on which it was begun as well, and the note about that visit is signed.
    practice.visit(patient, begun, Some("SIGNED")).await;
    let mut visitor = practice.clinician(&at(patient, "")).await;
    let link = Role::Link.named("Open the 4 Aug note");
    let link = visitor.find(link.within(Role::Region, "Documentation"));
    let address = format!("/encounters/{note}");
    assert_eq!(link.attribute("href"), Some(address.as_str()));
    // The list of the visits calls it the same.
    visitor.open(&at(patient, "?tab=visits")).await;
    let link = visitor.find(Role::Link.named("Open note from 4 Aug 2026"));
    assert_eq!(link.attribute("href"), Some(address.as_str()));
}

#[tokio::test]
async fn it_names_the_next_appointment_and_the_last_visit() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "")).await;
    let shown = region(&visitor, "Appointments");
    let none = "No appointment scheduled at the sites you work at";
    assert!(shown.contains(none), "{shown}");
    assert!(shown.contains("Last visit Not recorded"), "{shown}");
    // This morning is over, and one that was called off is not the next.
    practice
        .appointment(patient, "2026-08-12T09:00:00.000Z", json!({}))
        .await;
    practice
        .appointment(
            patient,
            "2026-08-20T09:00:00.000Z",
            json!({ "status": "CANCELLED" }),
        )
        .await;
    practice
        .appointment(patient, "2026-09-08T09:30:00.000Z", json!({}))
        .await;
    practice
        .appointment(patient, "2026-10-08T09:30:00.000Z", json!({}))
        .await;
    practice
        .visit(patient, "2026-07-30T09:00:00.000Z", None)
        .await;
    visitor.reload().await;
    let shown = region(&visitor, "Appointments");
    assert!(
        shown.contains("Next 8 Sep 2026, 09:30, follow-up, 15 minutes"),
        "{shown}"
    );
    assert!(shown.contains("Last visit 30 Jul 2026"), "{shown}");
}

#[tokio::test]
async fn the_balance_is_what_was_sent_to_them_and_nobody_has_paid() {
    let practice = practice().await;
    // Only who may see money sees any. In the demo practice that is the biller.
    for (statements, says) in [
        (
            &[
                ("SENT", 8450),
                ("PAID", 3200),
                ("GENERATED", 3800),
                ("VOID", 9900),
            ][..],
            "84.50 US dollars Patient responsibility, due",
        ),
        (
            &[("SENT", 8450), ("PAID", -1200)][..],
            "72.50 US dollars Patient responsibility, due",
        ),
        (
            &[("SENT", 0)][..],
            "0.00 US dollars Patient responsibility, settled",
        ),
        (
            &[("PAID", -1200)][..],
            "12.00 US dollars credit Credit of the patient",
        ),
        (&[("GENERATED", 3800)][..], "No statement sent"),
        (&[][..], "No statement sent"),
    ] {
        let number = format!("OR-9{:05}", statements.len() * 1000 + says.len());
        let patient = practice.newcomer(json!({ "mrn": number })).await;
        for (status, cents) in statements {
            owes(&practice, patient, status, *cents).await;
        }
        let visitor = practice.signed_in("biller", &at(patient, "")).await;
        let balance = region(&visitor, "Balance").replace(' ', "");
        assert!(
            balance.contains(&says.replace(' ', "")),
            "{says} is not in {balance}"
        );
    }
}

/// They pay for it once, whichever of the two they pay.
#[tokio::test]
async fn a_visit_on_two_statements_is_in_the_balance_once() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({ "mrn": "OR-900002" })).await;
    let day = "2026-06-15T09:00:00.000Z";
    let (visit, _) = practice.visit(patient, day, None).await;
    let charge = json!({
        "facilityId": practice.facility,
        "encounterId": visit,
        "patientId": patient,
        "code": "99213",
        "display": "Office visit",
        "unitPriceCents": 3_300,
        "totalPriceCents": 3_300,
        "renderingProviderId": practice.provider,
        "serviceDate": "2026-06-15",
        "createdAt": day,
    });
    practice.demo.insert::<ChargeItem>(&charge).await.unwrap();
    for _ in 0..2 {
        owes(&practice, patient, "SENT", 3_300).await;
    }
    let visitor = practice.signed_in("biller", &at(patient, "")).await;
    let shown = region(&visitor, "Balance");
    assert!(shown.contains("33.00 US dollars"), "{shown}");
}

/// Another program may write the three letters small. It is the same money.
#[tokio::test]
async fn a_currency_in_small_letters_is_the_same_money() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({ "mrn": "OR-900001" })).await;
    for (currency, cents) in [("USD", 8450), ("usd", -1250), ("EUR", 500)] {
        let row = json!({
            "patientId": patient,
            "status": "SENT",
            "balanceCents": cents,
            "currency": currency,
            "periodStart": "2026-06-01",
            "periodEnd": "2026-06-30",
            "generatedAt": "2026-07-01T05:00:00.000Z",
        });
        practice.demo.insert::<Statement>(&row).await.unwrap();
    }
    let visitor = practice.signed_in("biller", &at(patient, "")).await;
    let balance = region(&visitor, "Balance");
    assert!(balance.contains("72.00 US dollars"), "{balance}");
    assert!(balance.contains("5.00 euros"), "{balance}");
    assert!(!balance.contains("credit"), "{balance}");
}

#[tokio::test]
async fn nobody_is_asked_about_money_for_somebody_who_may_not_see_it() {
    let practice = practice().await;
    let visitor = practice.clinician(&at(practice.tess, "")).await;
    visitor.finds_no(Role::Region.named("Balance"));
    let asked = practice.api.asked();
    assert!(
        !asked
            .iter()
            .any(|asked| asked.address == balance(practice.tess)),
        "{asked:?}"
    );
}

#[tokio::test]
async fn every_heading_leads_to_its_section() {
    let practice = practice().await;
    let visitor = practice.clinician(&at(practice.tess, "")).await;
    for (heading, tab) in [
        ("Allergies", "allergies"),
        ("Problems", "problems"),
        ("Medications", "medications"),
        ("Appointments", "visits"),
    ] {
        let link = visitor.find(Role::Link.named(heading).within(Role::Region, heading));
        assert_eq!(
            link.attribute("href"),
            Some(at(practice.tess, &format!("?tab={tab}")).as_str())
        );
    }
}

/// A page of another area, with the rail of the chart beside it.
async fn elsewhere(visit: Visit, Id(patient): Id) -> Answer {
    Ok(Page {
        rail: Some(openrunic_web_chart::rail(&visit, patient).await?),
        ..Page::new("Elsewhere", html! {})
    })
}

#[tokio::test]
async fn it_stands_beside_the_pages_of_other_areas_as_well() {
    let practice = practice().await;
    let pages = openrunic_web_chart::pages().route("/elsewhere/{id}", get(elsewhere));
    let server = Server::new(testing::app(pages), &practice.api);
    let mut visitor = server.signed_in("clinician");
    visitor.open(&format!("/elsewhere/{}", practice.tess)).await;
    assert!(rail(&visitor, "Tess Patientsson").contains("MRN OR-100482"));
    let allergies = visitor.find(
        Role::Link
            .named("Allergies")
            .within(Role::Region, "Allergies"),
    );
    assert_eq!(
        allergies.attribute("href"),
        Some(at(practice.tess, "?tab=allergies").as_str())
    );
    visitor
        .open(&format!("/elsewhere/{}", Uuid::new_v4()))
        .await;
    assert_eq!(visitor.status(), 404);
}

#[tokio::test]
async fn a_fact_that_did_not_come_is_never_told_as_if_there_were_none() {
    use openrunic_api_clinical::path as clinical;
    for (path, region_name, never) in [
        (clinical::ALLERGIES, "Allergies", "Allergies not recorded"),
        (clinical::PROBLEMS, "Problems", "No problems recorded"),
        (
            openrunic_api_medications::path::STATEMENTS,
            "Medications",
            "No current medications",
        ),
        (
            openrunic_api_medications::path::PRESCRIPTIONS,
            "Medications",
            "No current medications",
        ),
        (
            openrunic_api_patients::path::APPOINTMENTS,
            "Appointments",
            "No appointment scheduled at the sites you work at",
        ),
        (clinical::NOTES, "Appointments", "Last visit"),
        (clinical::ENCOUNTERS, "Appointments", "Last visit"),
    ] {
        let practice = practice().await;
        let patient = practice.newcomer(json!({})).await;
        practice.api.is_silent("GET", path);
        let visitor = practice.clinician(&at(patient, "")).await;
        assert_eq!(visitor.status(), 200, "{path}");
        let section = region(&visitor, region_name);
        assert!(section.contains("Not loaded"), "{path}: {section}");
        assert!(!section.contains(never), "{path}: {section}");
    }
}
