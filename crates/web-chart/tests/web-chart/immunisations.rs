//! The vaccines of a patient: the section, and what can be written into it.

use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::clinical::{Immunization, ImmunizationStatus};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Practice, at, practice, with};

const VACCINE: &str = "Vaccine";
const CODE: &str = "CVX code";

pub async fn given(practice: &Practice, patient: Uuid, different: Value) -> Uuid {
    let row = json!({
        "patientId": patient,
        "status": "COMPLETED",
        "cvxCode": "150",
        "display": "Influenza",
        "administeredAt": "2025-10-14T00:00:00.000Z",
    });
    practice
        .demo
        .insert::<Immunization>(&with(row, different))
        .await
        .unwrap()
        .id
}

async fn kept(practice: &Practice, patient: Uuid) -> Vec<Immunization> {
    practice
        .demo
        .rows::<Immunization>(&Filter::default().is("patientId", patient))
        .await
        .unwrap()
}

/// A vaccine against tetanus that somebody did not want this morning.
fn refused_today() -> Value {
    json!({
        "status": "NOT_DONE", "refusalReasonCode": "PATOBJ", "cvxCode": "115", "display": "Tetanus",
        "administeredAt": "2026-08-12T09:10:00.000Z",
    })
}

fn tetanus(visitor: &mut Visitor) {
    visitor.fill(Role::TextBox.named(VACCINE), "Tetanus");
    visitor.fill(Role::TextBox.named(CODE), "115");
}

#[tokio::test]
async fn the_section_says_what_was_given_and_what_was_not() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let known = json!({
        "doseQuantity": 0.5, "doseUnit": "mL", "siteCode": "LD", "routeCode": "IM",
        "lotNumber": "LOT-7", "expirationDate": "2026-01-31",
    });
    given(&practice, patient, known).await;
    let refused = json!({ "status": "NOT_DONE", "refusalReasonCode": "PATOBJ", "cvxCode": "115", "display": "Tetanus", "administeredAt": "2026-02-01T00:00:00.000Z" });
    given(&practice, patient, refused).await;
    let odd = json!({ "siteCode": "NOSE", "doseQuantity": 0.1, "display": "Oddity", "administeredAt": "2024-02-01T00:00:00.000Z" });
    given(&practice, patient, odd).await;
    let visitor = practice.clinician(&at(patient, "?tab=immunisations")).await;
    let rows = visitor
        .find(Role::Table.named("Immunisations, most recent first"))
        .rows();
    let rows: Vec<_> = rows.iter().map(|row| row.join(" | ")).collect();
    assert!(rows[0].starts_with("Tetanus"), "{rows:?}");
    assert!(
        rows[0].contains("Not given") && rows[0].contains("The patient did not want it"),
        "{rows:?}"
    );
    for fact in [
        "Influenza",
        "Given",
        "14 Oct 2025",
        "0.5 mL",
        "Left deltoid",
        "Into the muscle",
        "LOT-7",
        "31 Jan 2026",
    ] {
        assert!(rows[1].contains(fact), "{fact} is not in {rows:?}");
    }
    // A code that nobody has listed is shown as it is, and a dose without its unit says so.
    assert!(rows[2].contains("NOSE"), "{rows:?}");
    assert!(rows[2].contains("0.1 (unit not recorded)"), "{rows:?}");
}

#[tokio::test]
async fn a_vaccine_is_recorded_with_its_lot() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/immunisations/new")).await;
    // No list of vaccines is loaded in the demo practice. That is said, and the code can be written.
    visitor.fill(Role::TextBox.named(VACCINE), "Tetanus");
    visitor
        .press(Role::Button.named("Find in the code list"))
        .await;
    visitor
        .find(Role::Status)
        .says("write the name and the code yourself");
    tetanus(&mut visitor);
    visitor.fill(Role::TextBox.named("Dose"), "0.5");
    visitor.fill(Role::TextBox.named("Lot"), "LOT-8");
    visitor.fill("Lot expires", "2027-05-31");
    visitor.choose(Role::Combobox.named("Site"), "Right deltoid");
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(visitor.address(), at(patient, "?tab=immunisations"));
    visitor.sees("Immunisation recorded");
    let kept = kept(&practice, patient).await;
    assert_eq!(kept.len(), 1);
    assert_eq!(
        (kept[0].cvx_code.as_str(), kept[0].status),
        ("115", ImmunizationStatus::Completed)
    );
    assert_eq!(
        (kept[0].dose_quantity, kept[0].dose_unit.as_deref()),
        (Some(0.5), Some("mL"))
    );
    assert_eq!(
        (kept[0].lot_number.as_deref(), kept[0].site_code.as_deref()),
        (Some("LOT-8"), Some("RD"))
    );
    // It was today, so it stands at the hour at which it was written down.
    assert_eq!(
        kept[0].administered_at.to_string(),
        "2026-08-12T10:20:00.000Z"
    );
}

/// The chart would say one vaccine, and the registry and every other program go by the code of another.
#[tokio::test]
async fn a_vaccine_is_not_recorded_under_the_code_of_another_one() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    // The names of a list are as somebody has written them, here with a blank behind it.
    let found = json!({
        "data": [{
            "id": Uuid::now_v7(), "system": "http://hl7.org/fhir/sid/cvx", "version": "2026-01", "code": "141",
            "display": "Influenza, seasonal, injectable ", "isActive": true, "effectiveFrom": null,
            "effectiveTo": null, "createdAt": "2026-01-01T00:00:00.000Z", "updatedAt": "2026-01-01T00:00:00.000Z",
        }],
        "page": { "page": 1, "pageSize": 20, "total": 1, "totalPages": 1 },
    });
    let codes = openrunic_api_platform::path::TERMINOLOGY;
    practice.api.answers("GET", codes, &found);
    let mut visitor = practice.clinician(&at(patient, "/immunisations/new")).await;
    visitor.fill(Role::TextBox.named(VACCINE), "influenza");
    visitor.press_enter(Role::TextBox.named(VACCINE)).await;
    let take = Role::Button.named("Take Influenza, seasonal, injectable , 141");
    visitor.press(take).await;
    visitor.fill(Role::TextBox.named(VACCINE), "COVID-19, mRNA");
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(visitor.status(), 422);
    let mistake = visitor.find(Role::TextBox.named(CODE)).mistake();
    let mistake = mistake.unwrap();
    assert!(
        mistake.starts_with("This is the code of Influenza, seasonal, injectable"),
        "{mistake}"
    );
    assert!(kept(&practice, patient).await.is_empty());
    visitor.fill(
        Role::TextBox.named(VACCINE),
        "Influenza, seasonal, injectable",
    );
    visitor.press(Role::Button.named("Record")).await;
    visitor.sees("Immunisation recorded");
    assert_eq!(kept(&practice, patient).await[0].cvx_code, "141");
}

#[tokio::test]
async fn a_vaccine_needs_a_name_a_code_a_day_and_a_dose_with_its_unit() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    given(&practice, patient, json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/immunisations/new")).await;
    visitor.fill("Date", "");
    visitor.fill(Role::TextBox.named("Dose"), "1,5");
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(visitor.status(), 422);
    let mistake = |visitor: &Visitor, name: &str| visitor.find(name).mistake().unwrap_or_default();
    assert_eq!(mistake(&visitor, VACCINE), "Write which vaccine it is.");
    assert_eq!(
        mistake(&visitor, CODE),
        "Write its CVX code, or find it in the code list."
    );
    assert_eq!(
        mistake(&visitor, "Date"),
        "Write the day on which it was given or offered."
    );
    // Nobody can tell whether that is one and a half or fifteen.
    assert_eq!(
        mistake(&visitor, "Dose"),
        "Write a number with digits and at most one point, such as 36.6."
    );
    visitor.fill(VACCINE, "Influenza");
    visitor.fill(CODE, "150");
    visitor.fill("Date", "2025-10-14");
    visitor.fill("Dose", "0.5");
    visitor.fill("Unit", "");
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(mistake(&visitor, "Unit"), "Write the unit of the dose.");
    assert_eq!(
        mistake(&visitor, "Date"),
        "This vaccine is on the chart for this day already. Change that entry instead."
    );
    assert_eq!(kept(&practice, patient).await.len(), 1);
}

/// What somebody does not want before they have asked their questions, they may want afterwards.
#[tokio::test]
async fn a_vaccine_that_was_refused_can_be_given_later_on_the_same_day() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    given(&practice, patient, refused_today()).await;
    let today = json!({ "administeredAt": "2026-08-12T09:10:00.000Z" });
    given(&practice, patient, today).await;
    let new = at(patient, "/immunisations/new");
    let is_there = "This vaccine is on the chart for this day already. Change that entry instead.";
    for (vaccine, code, status, answer) in [
        ("Tetanus", "115", "Not given", Some(is_there)),
        ("Tetanus", "115", "Given", None),
        ("Tetanus", "115", "Given", Some(is_there)),
        // Nobody refuses what they have had.
        ("Influenza", "150", "Not given", Some(is_there)),
    ] {
        let mut visitor = practice.clinician(&new).await;
        visitor.fill(Role::TextBox.named(VACCINE), vaccine);
        visitor.fill(Role::TextBox.named(CODE), code);
        visitor.choose(Role::Combobox.named("Status"), status);
        visitor.press(Role::Button.named("Record")).await;
        match answer {
            None => visitor.sees("Tetanus: Given."),
            Some(_) => assert_eq!(
                visitor.find("Date").mistake().as_deref(),
                answer,
                "{vaccine}"
            ),
        }
    }
    let kept = kept(&practice, patient).await;
    let tetanus = kept.iter().filter(|one| one.cvx_code == "115");
    let tetanus = tetanus.map(|one| (one.status, one.refusal_reason_code.as_deref()));
    let mut tetanus: Vec<_> = tetanus.collect();
    tetanus.sort_by_key(|(_, reason)| reason.is_none());
    assert_eq!(
        tetanus,
        [
            (ImmunizationStatus::NotDone, Some("PATOBJ")),
            (ImmunizationStatus::Completed, None),
        ]
    );
}

#[tokio::test]
async fn a_refusal_that_becomes_a_dose_leaves_its_reason_behind() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let refused = given(&practice, patient, refused_today()).await;
    let address = at(patient, &format!("/immunisations/{refused}"));
    let mut visitor = practice.clinician(&address).await;
    let reason = Role::Combobox.named("Why it was not given");
    // As long as it is a refusal, its reason can be put right.
    visitor.choose(reason, "Medical reason");
    visitor.press(Role::Button.named("Save")).await;
    visitor.sees("Tetanus: Not given.");
    visitor.open(&address).await;
    visitor.choose(Role::Combobox.named("Status"), "Given");
    visitor.choose(reason, "Immune already");
    visitor.press(Role::Button.named("Save")).await;
    assert_eq!(
        visitor.find(reason).mistake().as_deref(),
        Some("A reason belongs to a vaccine that was not given.")
    );
    visitor.choose(reason, "Medical reason");
    visitor.press(Role::Button.named("Save")).await;
    visitor.sees("Tetanus: Given.");
    visitor.does_not_see("Medical reason");
    let kept = kept(&practice, patient).await;
    assert_eq!(
        (kept[0].status, kept[0].refusal_reason_code.as_deref()),
        (ImmunizationStatus::Completed, None)
    );
}

#[tokio::test]
async fn a_vaccine_that_was_written_down_by_mistake_can_be_taken_back() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let odd = given(&practice, patient, json!({ "siteCode": "NOSE" })).await;
    let mut visitor = practice.clinician(&at(patient, "?tab=immunisations")).await;
    visitor.press(Role::Link.named("Change Influenza")).await;
    assert_eq!(
        visitor.address(),
        at(patient, &format!("/immunisations/{odd}"))
    );
    // A site that this form does not know stays chosen, or saving the form would change it without a word.
    assert_eq!(visitor.find(Role::Combobox.named("Site")).chosen(), "NOSE");
    visitor.choose(Role::Combobox.named("Status"), "Entered in error");
    visitor.press(Role::Button.named("Save")).await;
    visitor.sees("Influenza: Entered in error.");
    let kept = kept(&practice, patient).await;
    assert_eq!(
        (kept[0].status, kept[0].site_code.as_deref()),
        (ImmunizationStatus::EnteredInError, Some("NOSE"))
    );
    // Now the right one can be recorded for the same day.
    visitor.open(&at(patient, "/immunisations/new")).await;
    visitor.fill(VACCINE, "Influenza");
    visitor.fill(CODE, "150");
    visitor.fill("Date", "2025-10-14");
    visitor.press(Role::Button.named("Record")).await;
    visitor.sees("Immunisation recorded");
}

#[tokio::test]
async fn a_vaccine_that_was_given_has_no_reason_why_it_was_not() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/immunisations/new")).await;
    tetanus(&mut visitor);
    let reason = Role::Combobox.named("Why it was not given");
    let first = visitor.find(reason).all(Role::Option)[1].name();
    visitor.choose(reason, &first);
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(
        visitor.find(reason).mistake().as_deref(),
        Some("A reason belongs to a vaccine that was not given.")
    );
    visitor.choose(Role::Combobox.named("Status"), "Not given");
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(visitor.address(), at(patient, "?tab=immunisations"));
    assert_eq!(kept(&practice, patient).await.len(), 1);
}
