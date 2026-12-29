//! What a patient cannot tolerate: the section, and what can be written into it.

use axum::http::Request;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::clinical::{
    AllergyCategory, AllergyCriticality, AllergyIntolerance, AllergyType,
};
use serde_json::json;

use crate::support::{at, practice, region};

const SUBSTANCE: &str = "Substance";

/// Fills in the least that an allergy needs.
fn latex(visitor: &mut Visitor) {
    visitor.fill(Role::TextBox.named(SUBSTANCE), "Latex");
    visitor.choose(Role::Combobox.named("Category"), "Environment");
}

#[tokio::test]
async fn the_section_has_what_holds_and_what_is_over() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let severe = json!({ "severity": "SEVERE", "criticality": "HIGH", "reactionText": "Swollen lips", "note": "Told by her mother", "onsetDate": "2019-03-04" });
    practice.allergy(patient, "Penicillin", severe).await;
    practice
        .allergy(
            patient,
            "Latex",
            json!({ "type": "INTOLERANCE", "reactionCodes": ["247472004"] }),
        )
        .await;
    practice
        .allergy(
            patient,
            "Strawberries",
            json!({ "category": "FOOD", "clinicalStatus": "RESOLVED" }),
        )
        .await;
    let visitor = practice.clinician(&at(patient, "?tab=allergies")).await;
    let holds = visitor.find(Role::Table.named("Active allergies, the most dangerous first"));
    let headings: Vec<_> = holds
        .all(Role::ColumnHeader)
        .iter()
        .map(|heading| heading.name())
        .collect();
    assert_eq!(
        headings,
        [
            "Substance",
            "Category",
            "Reaction",
            "Severity",
            "Next reaction",
            "Status",
            "Since",
            "Recorded",
            "Change"
        ]
    );
    let holds = holds.rows();
    let row = |row: &[String]| row.join(" | ");
    assert_eq!(
        row(&holds[0]),
        "PenicillinTold by her mother | Drug | Swollen lips | Severe | High risk | Active | 4 Mar 2019 | 5 Jan 2026 | Change"
    );
    assert_eq!(
        row(&holds[1]),
        "Latex | DrugIntolerance | Not recorded247472004 | Not recorded | Not assessed | Active | Not recorded | 5 Jan 2026 | Change"
    );
    let over = visitor
        .find(Role::Table.named("Allergies that are not active, with the state of each"))
        .rows();
    assert_eq!(over.len(), 1);
    assert!(row(&over[0]).starts_with("Strawberries | Food"), "{over:?}");
    assert!(row(&over[0]).contains("Resolved"), "{over:?}");
}

#[tokio::test]
async fn an_allergy_is_recorded_and_stands_on_the_rail_at_once() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "?tab=allergies")).await;
    visitor.press(Role::Link.named("Record an allergy")).await;
    assert_eq!(visitor.address(), at(patient, "/allergies/new"));
    assert_eq!(
        visitor.focus().map(|field| field.name()),
        Some(SUBSTANCE.to_owned())
    );
    // What nobody has assessed is not taken for harmless.
    assert_eq!(
        visitor
            .find(Role::Combobox.named("Risk of the next reaction"))
            .chosen(),
        "Not assessed"
    );
    assert_eq!(
        visitor
            .find(Role::Combobox.named("Severity of the last reaction"))
            .chosen(),
        "Not recorded"
    );
    visitor.fill(Role::TextBox.named(SUBSTANCE), "  Latex ");
    visitor.choose(Role::Combobox.named("Category"), "Environment");
    visitor.fill(Role::TextBox.named("Reaction"), "Wheals");
    visitor.choose(
        Role::Combobox.named("Severity of the last reaction"),
        "Severe",
    );
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(visitor.address(), at(patient, "?tab=allergies"));
    visitor.sees("Allergy recorded");
    assert!(region(&visitor, "Allergies").contains("Latex - Severe"));
    let kept = practice
        .demo
        .rows::<AllergyIntolerance>(&Filter::default().is("patientId", patient))
        .await
        .unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(
        (kept[0].substance_display.as_str(), kept[0].category),
        ("Latex", AllergyCategory::Environment)
    );
    assert_eq!(kept[0].reaction_text.as_deref(), Some("Wheals"));
    assert_eq!(
        (kept[0].r#type, kept[0].criticality),
        (AllergyType::Allergy, AllergyCriticality::UnableToAssess)
    );
}

/// On the rail there is one word for each, and it is about the last reaction. The colour is about the next one too.
#[tokio::test]
async fn an_allergy_is_red_when_the_last_reaction_was_severe_or_the_next_one_could_be() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    for (substance, severity, criticality) in [
        ("Penicillin", "SEVERE", "LOW"),
        ("Peanut", "MILD", "HIGH"),
        ("Pollen", "MILD", "LOW"),
        ("Latex", "MODERATE", "UNABLE_TO_ASSESS"),
    ] {
        let known = json!({ "severity": severity, "criticality": criticality });
        practice.allergy(patient, substance, known).await;
    }
    let mut visitor = practice.clinician(&at(patient, "")).await;
    let page = Request::get(at(patient, "")).body(String::new()).unwrap();
    let page = String::from_utf8(visitor.send(page).await.into_body()).unwrap();
    for (badge, tone) in [
        ("Penicillin - Severe", "danger"),
        ("Peanut - Mild", "danger"),
        ("Pollen - Mild", "neutral"),
        ("Latex - Moderate", "neutral"),
    ] {
        let (before, _) = page.split_once(badge).unwrap();
        let (_, class) = before.rsplit_once("or-badge--").unwrap();
        assert!(class.starts_with(tone), "{badge}: {class}");
    }
}

#[tokio::test]
async fn what_is_missing_is_said_at_its_field_and_nothing_that_was_typed_is_lost() {
    let practice = practice().await;
    let mut visitor = practice
        .clinician(&at(practice.tess, "/allergies/new"))
        .await;
    visitor.fill(Role::TextBox.named("Reaction"), "Wheals");
    visitor.fill("Since", "1980-01-01");
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(visitor.status(), 422);
    let mistake = |visitor: &Visitor, name: &str| visitor.find(name).mistake().unwrap_or_default();
    assert_eq!(
        mistake(&visitor, SUBSTANCE),
        "Write what the patient cannot tolerate."
    );
    assert_eq!(
        mistake(&visitor, "Category"),
        "Choose what kind of substance this is."
    );
    // She was born in 1987.
    assert_eq!(
        mistake(&visitor, "Since"),
        "The patient was not born yet on this day."
    );
    assert_eq!(
        visitor.find(Role::TextBox.named("Reaction")).value(),
        "Wheals"
    );
    assert_eq!(
        visitor.find(Role::Alert).attribute("id"),
        Some("allergy-mistakes")
    );
    visitor.fill("Since", "2026-08-13");
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(mistake(&visitor, "Since"), "This has not come yet.");
}

#[tokio::test]
async fn a_form_that_is_sent_twice_records_one_allergy() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/allergies/new")).await;
    let mut again = practice.clinician(&at(patient, "/allergies/new")).await;
    for visitor in [&mut visitor, &mut again] {
        latex(visitor);
        visitor.press(Role::Button.named("Record")).await;
    }
    assert_eq!((visitor.status(), again.status()), (200, 422));
    again.sees("This is on the list of active allergies already.");
    let kept = practice
        .demo
        .rows::<AllergyIntolerance>(&Filter::default().is("patientId", patient))
        .await
        .unwrap();
    assert_eq!(kept.len(), 1);
    // One that is over does not stand in the way: it has come back.
    practice
        .allergy(patient, "Pollen", json!({ "clinicalStatus": "RESOLVED" }))
        .await;
    again.fill(Role::TextBox.named(SUBSTANCE), "pollen");
    again.press(Role::Button.named("Record")).await;
    again.sees("Allergy recorded");
}

#[tokio::test]
async fn without_the_list_nobody_knows_whether_it_is_there_so_it_is_not_recorded() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/allergies/new")).await;
    latex(&mut visitor);
    practice
        .api
        .is_silent("GET", openrunic_api_clinical::path::ALLERGIES);
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(visitor.status(), 422);
    visitor
        .find(Role::Alert)
        .says("the allergies of this patient did not load");
    assert_eq!(
        visitor.find(Role::TextBox.named(SUBSTANCE)).value(),
        "Latex"
    );
    let kept = practice
        .demo
        .rows::<AllergyIntolerance>(&Filter::default().is("patientId", patient))
        .await
        .unwrap();
    assert!(kept.is_empty(), "{kept:?}");
}

/// None of it stands first in its list, so none of it is there by itself.
#[tokio::test]
async fn the_form_of_a_known_allergy_says_what_is_recorded() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let known = json!({
        "category": "FOOD",
        "clinicalStatus": "INACTIVE",
        "severity": "SEVERE",
        "criticality": "HIGH",
        "reactionText": "Wheals",
        "note": "Told by the school",
    });
    let peanut = practice.allergy(patient, "Peanut", known).await;
    let form = at(patient, &format!("/allergies/{peanut}"));
    let visitor = practice.clinician(&form).await;
    for (list, chosen) in [
        ("Category", "Food"),
        ("Status", "Inactive"),
        ("Severity of the last reaction", "Severe"),
        ("Risk of the next reaction", "High risk"),
    ] {
        assert_eq!(visitor.find(Role::Combobox.named(list)).chosen(), chosen);
    }
    let typed = ["Reaction", "Note"].map(|field| visitor.find(Role::TextBox.named(field)).value());
    assert_eq!(typed, ["Wheals", "Told by the school"]);
}

#[tokio::test]
async fn an_allergy_can_be_ended_and_only_what_is_new_is_sent() {
    let practice = practice().await;
    let penicillin = practice
        .hers::<AllergyIntolerance>("substanceDisplay", "Penicillin")
        .await;
    let mut visitor = practice
        .clinician(&at(practice.tess, "?tab=allergies"))
        .await;
    visitor.press(Role::Link.named("Change Penicillin")).await;
    assert_eq!(
        visitor.address(),
        at(practice.tess, &format!("/allergies/{penicillin}"))
    );
    // The row as it is stands above the form, with the substance that nobody can change.
    visitor
        .find(Role::Table.named("On the chart now"))
        .says("Penicillin");
    visitor.finds_no(Role::TextBox.named(SUBSTANCE));
    visitor.choose(Role::Combobox.named("Status"), "Resolved");
    visitor.press(Role::Button.named("Save")).await;
    assert_eq!(visitor.address(), at(practice.tess, "?tab=allergies"));
    visitor.sees("Penicillin: Resolved.");
    assert!(!region(&visitor, "Allergies").contains("Penicillin"));
    let sent = practice
        .api
        .took("PATCH", &openrunic_api_clinical::path::allergy(penicillin))
        .json();
    let sent: Vec<_> = sent
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, value)| !value.is_null())
        .collect();
    assert_eq!(sent, [(&"clinicalStatus".to_owned(), &json!("RESOLVED"))]);
}
