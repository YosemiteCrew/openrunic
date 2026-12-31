//! What a patient suffers from: the section, and what can be written into it.

use openrunic_api_clinical::path;
use openrunic_app_core::testing::{Element, Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::clinical::{Condition, ConditionClinicalStatus};
use serde_json::json;

use crate::support::{at, practice};

const PROBLEM: &str = "Problem";
const CODE: &str = "ICD-10 code";

async fn kept(practice: &crate::support::Practice, patient: uuid::Uuid) -> Vec<Condition> {
    practice
        .demo
        .rows::<Condition>(&Filter::default().is("patientId", patient))
        .await
        .unwrap()
}

#[tokio::test]
async fn the_section_says_what_is_active_and_everything_else_apart_from_it() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    practice
        .problem(
            patient,
            "Asthma",
            json!({ "code": "J45.909", "onsetDate": "2025-07-13", "note": "Worse in spring" }),
        )
        .await;
    let over = json!({ "clinicalStatus": "RESOLVED", "onsetDate": "2024-01-02", "abatementDate": "2024-03-04" });
    practice.problem(patient, "Bronchitis", over).await;
    practice
        .problem(
            patient,
            "Pneumonia",
            json!({ "verificationStatus": "REFUTED" }),
        )
        .await;
    let visit =
        json!({ "category": "ENCOUNTER_DIAGNOSIS", "codeSystem": "http://example.invalid/codes" });
    practice.problem(patient, "Cough", visit).await;
    let visitor = practice.clinician(&at(patient, "?tab=problems")).await;
    let rows = |name: &str| -> Vec<String> {
        let rows = visitor.find(Role::Table.named(name)).rows();
        rows.iter().map(|row| row.join(" | ")).collect()
    };
    let active = rows("Active problems, with their codes");
    assert_eq!(active.len(), 1, "{active:?}");
    assert!(active[0].starts_with("Asthma"), "{active:?}");
    assert!(active[0].contains("Worse in spring"), "{active:?}");
    assert!(active[0].contains("J45.909ICD-10"), "{active:?}");
    assert!(
        active[0].contains("Problem list | Active | 13 Jul 2025 | Change"),
        "{active:?}"
    );
    let others =
        rows("Problems that are over or ruled out, and the diagnoses of visits").join("\n");
    assert!(
        others.contains("Resolved | 2 Jan 2024 | 4 Mar 2024"),
        "{others}"
    );
    // It is not true, whatever its state says.
    assert!(others.contains("Ruled out"), "{others}");
    assert!(others.contains("Visit diagnosis"), "{others}");
}

#[tokio::test]
async fn a_problem_is_found_in_the_code_list_and_recorded() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/problems/new")).await;
    visitor.fill(Role::TextBox.named(PROBLEM), "asthma");
    visitor.choose(Role::Combobox.named("Certainty"), "Provisional");
    // Enter looks for it. It never records what somebody has half typed.
    visitor.press_enter(Role::TextBox.named(PROBLEM)).await;
    assert_eq!(visitor.status(), 200);
    assert!(kept(&practice, patient).await.is_empty());
    assert!(
        !visitor.address().contains("asthma"),
        "{}",
        visitor.address()
    );
    // It says how many there are. Whoever goes on hears each of them, and nobody has to hear all of them first.
    let said = visitor.find(Role::Status);
    said.says("matches.");
    assert!(said.all(Role::Button).is_empty(), "{}", said.text());
    visitor
        .press(Role::Button.named("Take Unspecified asthma, uncomplicated, J45.909"))
        .await;
    assert_eq!(
        visitor.find(Role::TextBox.named(PROBLEM)).value(),
        "Unspecified asthma, uncomplicated"
    );
    assert_eq!(visitor.find(Role::TextBox.named(CODE)).value(), "J45.909");
    assert_eq!(
        visitor.focus().map(|field| field.name()),
        Some(PROBLEM.to_owned())
    );
    // What was chosen before is still chosen.
    assert_eq!(
        visitor.find(Role::Combobox.named("Certainty")).chosen(),
        "Provisional"
    );
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(visitor.address(), at(patient, "?tab=problems"));
    visitor.sees("Unspecified asthma, uncomplicated, J45.909.");
    let kept = kept(&practice, patient).await;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].code_system, "http://hl7.org/fhir/sid/icd-10-cm");
    assert_eq!(kept[0].clinical_status, ConditionClinicalStatus::Active);
}

/// The chart would say pneumonia, and every bill, report and other program asthma.
#[tokio::test]
async fn a_name_that_is_typed_over_that_of_a_code_is_not_recorded_with_the_code() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/problems/new")).await;
    visitor.fill(Role::TextBox.named(PROBLEM), "asthma");
    visitor.press_enter(Role::TextBox.named(PROBLEM)).await;
    visitor
        .press(Role::Button.named("Take Unspecified asthma, uncomplicated, J45.909"))
        .await;
    visitor.fill(Role::TextBox.named(PROBLEM), "Pneumonia");
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(visitor.status(), 422);
    let mistake = visitor.find(Role::TextBox.named(CODE)).mistake();
    let said = "This is the code of Unspecified asthma, uncomplicated. Look the problem up again, or put your own words \
                into the note.";
    assert_eq!(mistake.as_deref(), Some(said));
    assert!(kept(&practice, patient).await.is_empty());
    // With a code that somebody typed themselves it is their own word.
    visitor.fill(Role::TextBox.named(CODE), "J18.9");
    visitor.press(Role::Button.named("Record")).await;
    visitor.sees("Pneumonia, J18.9.");
}

#[tokio::test]
async fn the_code_list_says_when_it_has_nothing_and_when_it_did_not_answer() {
    let practice = practice().await;
    let mut visitor = practice
        .clinician(&at(practice.tess, "/problems/new"))
        .await;
    visitor.fill(Role::TextBox.named(PROBLEM), "zzzz");
    visitor
        .press(Role::Button.named("Find in the code list"))
        .await;
    visitor
        .find(Role::Status)
        .says("The code list that is loaded here has nothing like it.");
    practice
        .api
        .is_silent("GET", openrunic_api_platform::path::TERMINOLOGY);
    visitor
        .press(Role::Button.named("Find in the code list"))
        .await;
    assert_eq!(visitor.status(), 200);
    visitor.sees("the code list did not load");
    visitor.does_not_see("has nothing like it");
    assert_eq!(visitor.find(Role::TextBox.named(PROBLEM)).value(), "zzzz");
}

#[tokio::test]
async fn a_problem_needs_a_name_a_code_and_days_in_their_order() {
    let practice = practice().await;
    let mut visitor = practice
        .clinician(&at(practice.tess, "/problems/new"))
        .await;
    visitor.fill("Since", "2026-05-02");
    visitor.fill("Until", "2026-05-01");
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(visitor.status(), 422);
    let mistake = |visitor: &Visitor, name: &str| visitor.find(name).mistake().unwrap_or_default();
    assert_eq!(
        mistake(&visitor, PROBLEM),
        "Write what the problem is called."
    );
    assert_eq!(
        mistake(&visitor, CODE),
        "Write its ICD-10 code, or find it in the code list."
    );
    assert_eq!(
        mistake(&visitor, "Until"),
        "This is before the day on which it began."
    );
    visitor.fill(
        Role::TextBox.named(PROBLEM),
        "unspecified ASTHMA, uncomplicated ",
    );
    visitor.fill(Role::TextBox.named(CODE), "j45.909");
    visitor.fill("Until", "");
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(
        mistake(&visitor, PROBLEM),
        "This is on the list of active problems already. Change that entry instead."
    );
}

/// The charges of a visit say by number which of its diagnoses they are for.
#[tokio::test]
async fn a_diagnosis_of_a_visit_is_not_offered_another_kind() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let (visit, _) = practice
        .visit(patient, "2026-07-30T09:00:00.000Z", None)
        .await;
    let diagnosis = json!({ "encounterId": visit, "category": "ENCOUNTER_DIAGNOSIS" });
    let diagnosis = practice.problem(patient, "Cough", diagnosis).await;
    let surgery = json!({ "encounterId": visit, "category": "SURGERY" });
    let surgery = practice.problem(patient, "Appendectomy", surgery).await;
    let long_ago = practice
        .problem(
            patient,
            "Asthma",
            json!({ "category": "ENCOUNTER_DIAGNOSIS" }),
        )
        .await;
    let all = ["Problem list", "Visit diagnosis", "Surgery", "Dental"];
    let others = ["Problem list", "Surgery", "Dental"];
    let mut visitor = practice.clinician(&at(patient, "/problems/new")).await;
    for (address, kinds) in [
        ("/problems/new".to_owned(), &all[..]),
        (format!("/problems/{diagnosis}"), &all[1..2]),
        (format!("/problems/{surgery}"), &others[..]),
        (format!("/problems/{long_ago}"), &all[..]),
    ] {
        visitor.open(&at(patient, &address)).await;
        let list = visitor.find(Role::Combobox.named("Kind"));
        let offered: Vec<_> = list.all(Role::Option).iter().map(Element::name).collect();
        assert_eq!(offered, kinds, "{address}");
    }
}

#[tokio::test]
async fn a_problem_can_be_ended() {
    let practice = practice().await;
    let asthma = practice.hers::<Condition>("code", "J45.909").await;
    let mut visitor = practice
        .clinician(&at(practice.tess, "?tab=problems"))
        .await;
    visitor
        .press(Role::Link.named("Change Unspecified asthma, uncomplicated"))
        .await;
    assert_eq!(
        visitor.address(),
        at(practice.tess, &format!("/problems/{asthma}"))
    );
    visitor.choose(Role::Combobox.named("Status"), "Resolved");
    // It began in July 2025.
    visitor.fill("Until", "2025-01-01");
    visitor.press(Role::Button.named("Save")).await;
    let until = visitor.find("Until").mistake();
    assert_eq!(
        until.as_deref(),
        Some("This is before the day on which it began.")
    );
    visitor.fill("Until", "2026-08-01");
    visitor.press(Role::Button.named("Save")).await;
    assert_eq!(visitor.address(), at(practice.tess, "?tab=problems"));
    visitor.sees("Unspecified asthma, uncomplicated: Resolved.");
    let kept = kept(&practice, practice.tess).await;
    let asthma = kept.iter().find(|one| one.id == asthma).unwrap();
    assert_eq!(asthma.clinical_status, ConditionClinicalStatus::Resolved);
    assert_eq!(asthma.abatement_date.unwrap().to_string(), "2026-08-01");
}

/// Otherwise the list of what they have now has something on it that ended last month.
#[tokio::test]
async fn a_problem_that_has_come_back_is_not_over_any_more() {
    let practice = practice().await;
    let asthma = practice.hers::<Condition>("code", "J45.909").await;
    let page = at(practice.tess, &format!("/problems/{asthma}"));
    let over = json!({ "clinicalStatus": "RESOLVED", "abatementDate": "2026-08-01" });
    let clinician = practice.demo.signed_in_as("clinician");
    let kept_now = async || {
        let kept = kept(&practice, practice.tess).await;
        kept.into_iter().find(|one| one.id == asthma).unwrap()
    };
    // Whoever only says that it is back, and whoever also takes the day away.
    for empties_the_day in [false, true] {
        clinician.patch(&path::problem(asthma), &over).await;
        let mut visitor = practice.clinician(&page).await;
        visitor.choose(Role::Combobox.named("Status"), "Recurrence");
        if empties_the_day {
            visitor.fill("Until", "");
        }
        visitor.press(Role::Button.named("Save")).await;
        assert_eq!(visitor.address(), at(practice.tess, "?tab=problems"));
        visitor.sees("Unspecified asthma, uncomplicated: Recurrence.");
        let active = visitor.find(Role::Table.named("Active problems, with their codes"));
        let rows = active.rows();
        let row = rows.iter().find(|row| row[0].contains("asthma")).unwrap();
        assert!(!row.iter().any(|cell| cell == "1 Aug 2026"), "{row:?}");
        assert_eq!(kept_now().await.abatement_date, None);
    }

    // One that has been there with a last day since before can lose it, and nothing else about it changes.
    let row = json!({ "clinicalStatus": "ACTIVE", "abatementDate": "2026-08-01" });
    clinician.patch(&path::problem(asthma), &row).await;
    assert!(kept_now().await.abatement_date.is_some());
    let mut visitor = practice.clinician(&page).await;
    visitor.fill("Until", "");
    visitor.press(Role::Button.named("Save")).await;
    let asthma = kept_now().await;
    assert_eq!(asthma.abatement_date, None);
    assert_eq!(asthma.clinical_status, ConditionClinicalStatus::Active);

    // Of one that is over, the day stays until somebody writes down another.
    clinician.patch(&path::problem(asthma.id), &over).await;
    let mut visitor = practice.clinician(&page).await;
    visitor.fill("Until", "");
    visitor.press(Role::Button.named("Save")).await;
    let mistake = visitor.find("Until").mistake();
    assert!(
        mistake
            .unwrap()
            .contains("can be replaced, and not left empty")
    );
}

#[tokio::test]
async fn the_same_entry_is_not_there_twice_whatever_its_state() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/problems/new")).await;
    let mut again = practice.clinician(&at(patient, "/problems/new")).await;
    for visitor in [&mut visitor, &mut again] {
        visitor.fill(Role::TextBox.named(PROBLEM), "Pneumonia");
        visitor.fill(Role::TextBox.named(CODE), "J18.9");
        visitor.choose(Role::Combobox.named("Status"), "Resolved");
        visitor.fill("Since", "2024-01-02");
        visitor.press(Role::Button.named("Record")).await;
    }
    assert_eq!((visitor.status(), again.status()), (200, 422));
    assert_eq!(
        again
            .find(Role::TextBox.named(PROBLEM))
            .mistake()
            .as_deref(),
        Some(
            "The same entry is on the chart already. Change that one, or write down the days of this one."
        )
    );
    // They had it once more, which is another entry.
    again.fill("Since", "2025-11-03");
    again.press(Role::Button.named("Record")).await;
    again.sees("Problem recorded");
    assert_eq!(kept(&practice, patient).await.len(), 2);
}
