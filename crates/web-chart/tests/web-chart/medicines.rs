//! What a patient takes: the section, what can be written into it, and the check before that.

use openrunic_api_clinical::path as clinical;
use openrunic_api_medications::path;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::clinical::{
    MedicationRequest, MedicationStatement, MedicationStatementStatus,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Practice, at, practice, region};

const NAME: &str = "Medication";

/// Types a medicine into the form and has it recorded.
async fn records(visitor: &mut Visitor, name: &str) {
    visitor.fill(Role::TextBox.named(NAME), name);
    visitor.press(Role::Button.named("Record")).await;
}

async fn kept(practice: &Practice, patient: Uuid) -> Vec<MedicationStatement> {
    practice
        .demo
        .rows::<MedicationStatement>(&Filter::default().is("patientId", patient))
        .await
        .unwrap()
}

#[tokio::test]
async fn a_medicine_that_is_not_active_is_on_the_second_list_whatever_its_state() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let states = [
        ("Metformin", "ACTIVE", "Active"),
        ("Lisinopril", "ON_HOLD", "On hold"),
        ("Amoxicillin", "COMPLETED", "Completed"),
        ("Ibuprofen", "STOPPED", "Stopped"),
        ("Aspirin", "NOT_TAKEN", "Not taken"),
        ("Zinc", "UNKNOWN", "Unknown"),
        ("Sertraline", "INTENDED", "Intended"),
        ("Codeine", "ENTERED_IN_ERROR", "Entered in error"),
    ];
    for (name, status, _) in states {
        practice
            .medicine(patient, name, json!({ "status": status }))
            .await;
    }
    let visitor = practice.clinician(&at(patient, "?tab=medications")).await;
    let active = visitor.find(Role::Table.named("Active medications")).rows();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0][0], "Metformin");
    let others = visitor
        .find(Role::Table.named("Medications that are not active, with the state of each"))
        .rows();
    assert_eq!(others.len(), 7);
    for (name, _, words) in &states[1..] {
        let row = others.iter().find(|row| row[0] == *name).unwrap();
        assert_eq!(row[2], *words, "{name}");
    }
    visitor.find(Role::Tab.named("Medications8"));
}

#[tokio::test]
async fn there_is_no_second_list_without_something_on_it() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let started = json!({ "effectiveStart": "2026-02-03", "source": "IMPORTED" });
    practice.medicine(patient, "Metformin", started).await;
    let mut visitor = practice.clinician(&at(patient, "?tab=medications")).await;
    assert_eq!(visitor.all(Role::Table).len(), 1);
    let row = visitor.find(Role::Table).rows().remove(0);
    // How to take it was never written down, and nothing else is put in its place.
    assert_eq!(
        row[1..5],
        ["Not recorded", "Active", "3 Feb 2026", "Imported"]
    );
    visitor.sees("Nothing has been prescribed here.");
    // The other way round it says that they take nothing now.
    let stopped = practice.newcomer(json!({ "mrn": "OR-900002" })).await;
    practice
        .medicine(stopped, "Metformin", json!({ "status": "STOPPED" }))
        .await;
    visitor.open(&at(stopped, "?tab=medications")).await;
    visitor.sees("No current medications.");
}

#[tokio::test]
async fn the_newest_medicine_is_the_first_and_each_says_who_told_of_it() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let known = [
        ("2026-03-01", "Metformin", "REPORTED", "Patient reported"),
        ("2026-05-01", "Lisinopril", "PRESCRIBED", "Prescribed"),
        ("2026-02-01", "Sertraline", "RECONCILED", "Reconciled"),
        ("2026-04-01", "Albuterol", "IMPORTED", "Imported"),
    ];
    for (day, name, source, _) in known {
        let different = json!({ "source": source, "reportedAt": format!("{day}T09:00:00.000Z") });
        practice.medicine(patient, name, different).await;
    }
    let visitor = practice.clinician(&at(patient, "?tab=medications")).await;
    let rows = visitor.find(Role::Table.named("Active medications")).rows();
    let order: Vec<_> = rows.iter().map(|row| row[0].as_str()).collect();
    assert_eq!(
        order,
        ["Lisinopril", "Albuterol", "Metformin", "Sertraline"]
    );
    for (_, name, _, words) in known {
        let row = rows.iter().find(|row| row[0] == name).unwrap();
        assert_eq!(row[4], words, "{name}");
    }
}

#[tokio::test]
async fn prescriptions_say_who_wrote_them_and_how_many_refills_go_with_them() {
    let practice = practice().await;
    let visitor = practice
        .clinician(&at(practice.tess, "?tab=medications"))
        .await;
    let prescriptions =
        visitor.find(Role::Table.named("Prescriptions written here, most recent first"));
    let rows = prescriptions.rows();
    let inhaler = rows
        .iter()
        .find(|row| row[0].starts_with("Albuterol"))
        .unwrap();
    assert_eq!(inhaler[1], "Inhale 2 puffs every 6 hours as needed");
    assert!(inhaler[3].contains("Okafor"));
    assert_eq!(inhaler.len(), 6);
    // The names may not come. Then nobody else's stands there.
    practice
        .api
        .is_silent("GET", openrunic_api_platform::path::USERS);
    let visitor = practice
        .clinician(&at(practice.tess, "?tab=medications"))
        .await;
    let rows = visitor
        .find(Role::Table.named("Prescriptions written here, most recent first"))
        .rows();
    assert!(rows.iter().all(|row| row[3] == "Name not known"));
}

/// Whoever is told that there are no current medications does not ask about any.
#[tokio::test]
async fn what_somebody_has_at_the_moment_is_on_their_list_or_was_prescribed_here() {
    let practice = practice().await;
    let (warfarin, metformin) = ("Warfarin 5 mg oral tablet", "Metformin 500 mg oral tablet");
    // It was sent on 3 August, and something about it was changed once more on the 7th.
    let (before, since) = ("2026-08-01T09:00:00.000Z", "2026-08-05T09:00:00.000Z");
    let july = Some("2026-07-01");
    let is = |status, last_day: Option<&str>, changed| {
        let entry = json!({ "status": status, "effectiveEnd": last_day, "updatedAt": changed });
        Some((warfarin, entry))
    };
    for (number, (listed, state, shown)) in [
        (None, "SIGNED", &[warfarin][..]),
        (None, "TRANSMITTED", &[warfarin]),
        (None, "DRAFT", &[]),
        (None, "CANCELLED", &[]),
        (
            Some((metformin, json!({}))),
            "TRANSMITTED",
            &[metformin, warfarin],
        ),
        // One medicine is there once.
        (is("ACTIVE", None, before), "TRANSMITTED", &[warfarin]),
        (is("ACTIVE", july, before), "TRANSMITTED", &[warfarin]),
        // What the list has said since it was sent counts more, unless that is about an earlier time.
        (is("STOPPED", None, before), "TRANSMITTED", &[warfarin]),
        (is("STOPPED", None, since), "TRANSMITTED", &[]),
        (is("ON_HOLD", None, since), "TRANSMITTED", &[]),
        (is("STOPPED", july, since), "TRANSMITTED", &[warfarin]),
        // One that nobody has sent may have been signed when it was changed last.
        (is("STOPPED", None, since), "SIGNED", &[warfarin]),
    ]
    .into_iter()
    .enumerate()
    {
        let case = format!("{listed:?}, {state}");
        let mrn = json!({ "mrn": format!("OR-9000{number:02}") });
        let patient = practice.newcomer(mrn).await;
        let is_on_the_list = listed.is_some();
        let is_over = listed
            .as_ref()
            .is_some_and(|(_, entry)| entry["effectiveEnd"] == json!(july));
        if let Some((name, entry)) = listed {
            practice.medicine(patient, name, entry).await;
        }
        let mut prescribed = json!({ "status": state, "updatedAt": "2026-08-07T09:00:00.000Z" });
        if state != "TRANSMITTED" {
            prescribed["transmittedAt"] = Value::Null;
        }
        practice.prescription(patient, warfarin, prescribed).await;

        let mut visitor = practice.clinician(&at(patient, "")).await;
        let rail = region(&visitor, "Medications");
        let summary = visitor.find(Role::TabPanel).text();
        visitor.open(&at(patient, "?tab=medications")).await;
        let section = visitor.find(Role::TabPanel).text();
        let count = match shown.len() {
            0 => "No current medications",
            1 => "1 active medication ",
            _ => "2 active medications ",
        };
        assert!(rail.contains(count), "{case}: {rail}");
        for said in [&rail, &summary, &section] {
            let says_none = said.contains("No current medications");
            assert_eq!(says_none, shown.is_empty(), "{case}: {said}");
        }
        for (name, said) in [warfarin, metformin]
            .into_iter()
            .flat_map(|name| [(name, &rail), (name, &summary)])
        {
            let times = usize::from(shown.contains(&name));
            assert_eq!(said.matches(name).count(), times, "{case}: {said}");
        }
        // A prescription says how they are to take it, and how far it is. That counts as well when it was given after the
        // last day of what the list says.
        let is_given_anew = is_over && shown == [warfarin];
        if (!is_on_the_list && !shown.is_empty()) || is_given_anew {
            assert!(summary.contains("One tablet daily"), "{case}: {summary}");
            assert!(summary.to_uppercase().contains(state), "{case}: {summary}");
        }
    }
}

/// Whoever goes by the directions of an earlier prescription gives another dose than the one that was meant.
#[tokio::test]
async fn a_medicine_that_was_prescribed_again_has_the_directions_of_the_latest() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    for (day, directions) in [
        ("2026-06-03", "One tablet daily"),
        ("2026-08-03", "Two tablets daily"),
        ("2026-04-03", "Half a tablet daily"),
    ] {
        let at = format!("{day}T09:00:00.000Z");
        let given = json!({ "sigText": directions, "writtenAt": at, "transmittedAt": at });
        let warfarin = "Warfarin 5 mg oral tablet";
        practice.prescription(patient, warfarin, given).await;
    }
    let mut visitor = practice.clinician(&at(patient, "")).await;
    let rail = region(&visitor, "Medications");
    assert!(rail.contains("1 active medication "), "{rail}");
    let summary = visitor.find(Role::TabPanel);
    summary.says("Two tablets daily");
    for earlier in ["One tablet daily", "Half a tablet daily"] {
        assert!(!summary.text().contains(earlier), "{}", summary.text());
    }
    // The section has all three, and does not say that there is nothing.
    visitor.open(&at(patient, "?tab=medications")).await;
    visitor.find(Role::Tab.named("Medications3"));
    visitor.sees("Nothing apart from the prescriptions below.");
    let rows = visitor.find(Role::Table).rows();
    let directions: Vec<_> = rows.iter().map(|row| row[1].as_str()).collect();
    assert_eq!(
        directions,
        [
            "Two tablets daily",
            "One tablet daily",
            "Half a tablet daily"
        ]
    );
}

/// What the list says is known all the same.
#[tokio::test]
async fn the_medicines_of_the_list_are_there_when_the_prescriptions_did_not_come() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    practice.api.is_silent("GET", path::PRESCRIPTIONS);
    let metformin = "Metformin 500 mg oral tablet";
    for medicines in [0, 1] {
        let mut visitor = practice.clinician(&at(patient, "")).await;
        let rail = region(&visitor, "Medications");
        let summary = visitor.find(Role::TabPanel).text();
        visitor.open(&at(patient, "?tab=medications")).await;
        // With a number on the tab, the list would look like all there is.
        visitor.find(Role::Tab.named("Medications"));
        let section = visitor.find(Role::TabPanel).text();
        for said in [rail, summary, section] {
            assert!(said.contains("Not loaded"), "{said}");
            assert!(!said.contains("No current medications"), "{said}");
            assert_eq!(said.matches(metformin).count(), medicines, "{said}");
        }
        practice.medicine(patient, metformin, json!({})).await;
    }
}

#[tokio::test]
async fn an_allergy_stands_between_a_medicine_and_the_chart() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    practice
        .allergy(
            patient,
            "Penicillin",
            json!({ "criticality": "HIGH", "severity": "SEVERE" }),
        )
        .await;
    let mut visitor = practice.clinician(&at(patient, "/medications/new")).await;
    visitor.fill(
        Role::TextBox.named("Directions"),
        "One tablet, three times a day",
    );
    records(&mut visitor, "Penicillin V 500 mg oral tablet").await;
    assert_eq!(visitor.status(), 200);
    let dialog = visitor.find(Role::AlertDialog.named("Record it all the same?"));
    dialog.says("Penicillin");
    dialog.says("High risk");
    // What was looked at and what was not stands there too, or "no other finding" would say too much.
    dialog.says("Checked: ");
    assert!(kept(&practice, patient).await.is_empty());
    visitor.press(Role::Button.named("Back to the form")).await;
    visitor.finds_no(Role::AlertDialog);
    assert_eq!(
        visitor.find(Role::TextBox.named("Directions")).value(),
        "One tablet, three times a day"
    );
    visitor.press(Role::Button.named("Record")).await;
    visitor
        .press(Role::Button.named("Record it all the same"))
        .await;
    assert_eq!(visitor.address(), at(patient, "?tab=medications"));
    visitor.sees("It was recorded although the check had something against it.");
    let kept = kept(&practice, patient).await;
    assert_eq!(kept.len(), 1);
    assert_eq!(
        kept[0].sig_text.as_deref(),
        Some("One tablet, three times a day")
    );
}

#[tokio::test]
async fn a_check_that_could_not_be_made_is_a_question_and_not_a_yes() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/medications/new")).await;
    practice.api.is_silent("POST", path::SCREEN);
    records(&mut visitor, "Metformin 500 mg oral tablet").await;
    let dialog = visitor.find(Role::AlertDialog.named("Record it without the check?"));
    dialog.says("the check of this medication did not load");
    dialog.says("The medication was held against no allergy and no other medication.");
    assert!(kept(&practice, patient).await.is_empty());
    visitor
        .press(Role::Button.named("Record it all the same"))
        .await;
    visitor.sees("It was not checked against allergies and other medications.");
    assert_eq!(kept(&practice, patient).await.len(), 1);
}

#[tokio::test]
async fn what_the_check_did_not_look_at_is_said_when_it_found_nothing() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/medications/new")).await;
    let nothing = answer(vec![], ["drug-drug", "renal"]);
    practice.api.answers("POST", path::SCREEN, &nothing);
    records(&mut visitor, "Metformin 500 mg oral tablet").await;
    assert_eq!(visitor.address(), at(patient, "?tab=medications"));
    visitor.sees("The check found nothing against it.");
    visitor.sees("Checked: allergies. An allergy to a class, such as NSAIDs, may not be found for every medicine in it.");
    visitor.sees("Not checked: interactions with other medications and renal.");
    let asked = practice.api.took("POST", path::SCREEN).json();
    assert_eq!(
        (&asked["patientId"], &asked["display"]),
        (&json!(patient), &json!("Metformin 500 mg oral tablet"))
    );

    // Nobody looked at the allergies this time, so nothing is said about how well that works.
    let mut others = answer(vec![], ["allergy", "renal"]);
    others["checked"] = json!(["drug-drug"]);
    practice.api.answers("POST", path::SCREEN, &others);
    visitor.open(&at(patient, "/medications/new")).await;
    records(&mut visitor, "Atorvastatin 20 mg oral tablet").await;
    visitor.sees("Checked: interactions with other medications. Not checked: allergies and renal.");
}

/// What the API says about a medicine that it has held against the allergies.
fn answer(findings: Vec<Value>, not_checked: [&str; 2]) -> Value {
    json!({
        "findings": findings, "requiresAcknowledgement": false, "checked": ["allergy"], "notChecked": not_checked,
    })
}

fn finding(message: &str) -> Value {
    json!({ "allergyId": "", "kind": "name", "criticality": "LOW", "action": "inform", "message": message })
}

#[tokio::test]
async fn something_that_came_up_since_is_asked_about_again() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/medications/new")).await;
    let not_checked = ["drug-drug", "pregnancy"];
    let first = vec![finding("Raises the level of lithium.")];
    practice
        .api
        .answers("POST", path::SCREEN, &answer(first, not_checked));
    records(&mut visitor, "Ibuprofen 400 mg oral tablet").await;
    let both = vec![
        finding("Raises the level of lithium."),
        finding("Raises the risk of bleeding."),
    ];
    practice
        .api
        .answers("POST", path::SCREEN, &answer(both, not_checked));
    visitor
        .press(Role::Button.named("Record it all the same"))
        .await;
    // Nobody has said yes to the second one.
    visitor
        .find(Role::AlertDialog)
        .says("Raises the risk of bleeding.");
    assert!(kept(&practice, patient).await.is_empty());
    visitor
        .press(Role::Button.named("Record it all the same"))
        .await;
    assert_eq!(kept(&practice, patient).await.len(), 1);
}

#[tokio::test]
async fn a_medicine_that_they_do_not_take_is_not_checked() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    practice.allergy(patient, "Penicillin", json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/medications/new")).await;
    visitor.choose(Role::Combobox.named("Status"), "Stopped");
    records(&mut visitor, "Penicillin V 500 mg oral tablet").await;
    visitor.sees("Penicillin V 500 mg oral tablet: Stopped.");
    let asked = practice.api.asked();
    assert!(
        !asked.iter().any(|asked| asked.address == path::SCREEN),
        "{asked:?}"
    );
}

#[tokio::test]
async fn a_medicine_is_checked_when_they_begin_to_take_it_again() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let medicine = practice
        .medicine(
            patient,
            "Penicillin V 500 mg oral tablet",
            json!({ "status": "STOPPED" }),
        )
        .await;
    practice
        .allergy(patient, "Penicillin", json!({ "criticality": "HIGH" }))
        .await;
    let address = at(patient, &format!("/medications/{medicine}"));
    let mut visitor = practice.clinician(&address).await;
    visitor.fill(Role::TextBox.named("Directions"), "Never again");
    visitor.press(Role::Button.named("Save")).await;
    // Only the directions have changed, and they still do not take it.
    visitor.sees("Penicillin V 500 mg oral tablet: Stopped.");
    visitor.open(&address).await;
    visitor.choose(Role::Combobox.named("Status"), "Active");
    visitor.press(Role::Button.named("Save")).await;
    visitor
        .find(Role::AlertDialog.named("Record it all the same?"))
        .says("Penicillin");
    assert_eq!(
        kept(&practice, patient).await[0].status,
        MedicationStatementStatus::Stopped
    );
    visitor
        .press(Role::Button.named("Record it all the same"))
        .await;
    assert_eq!(
        kept(&practice, patient).await[0].status,
        MedicationStatementStatus::Active
    );
}

/// It was checked when it was planned, and nobody knew of the allergy then.
#[tokio::test]
async fn a_planned_medicine_is_checked_once_more_when_they_begin_to_take_it() {
    let practice = practice().await;
    for (mrn, name, found) in [
        ("OR-900001", "Penicillin V 500 mg oral tablet", "Penicillin"),
        (
            "OR-900002",
            "Sertraline 50 mg oral tablet",
            "already taking",
        ),
    ] {
        let patient = practice.newcomer(json!({ "mrn": mrn })).await;
        let planned = json!({ "status": "INTENDED" });
        let planned = practice.medicine(patient, name, planned).await;
        let high = json!({ "criticality": "HIGH" });
        practice.allergy(patient, "Penicillin", high).await;
        practice
            .medicine(patient, "Sertraline 50 mg oral tablet", json!({}))
            .await;
        let address = at(patient, &format!("/medications/{planned}"));
        let mut visitor = practice.clinician(&address).await;
        visitor.choose(Role::Combobox.named("Status"), "Active");
        visitor.press(Role::Button.named("Save")).await;
        visitor
            .find(Role::AlertDialog.named("Record it all the same?"))
            .says(found);
        let still = kept(&practice, patient).await;
        let still = still.iter().find(|one| one.id == planned).unwrap();
        assert_eq!(still.status, MedicationStatementStatus::Intended, "{name}");
    }
}

/// Whoever writes down what was prescribed here does what they should. One answer is enough for it.
#[tokio::test]
async fn what_was_prescribed_here_is_recorded_after_one_question() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let name = "Sertraline 50 mg oral tablet";
    let prescription = json!({
        "patientId": patient, "prescriberId": practice.provider, "display": name, "sig": {},
        "sigText": "One tablet daily", "quantity": 30, "quantityUnit": "tablet", "refills": 0,
        "status": "TRANSMITTED",
    });
    let prescription = practice.demo.insert::<MedicationRequest>(&prescription);
    prescription.await.unwrap();
    let mut visitor = practice.clinician(&at(patient, "/medications/new")).await;
    records(&mut visitor, name).await;
    visitor
        .find(Role::AlertDialog.named("Record it all the same?"))
        .says("has been prescribed");
    assert_eq!(kept(&practice, patient).await.len(), 0);
    visitor
        .press(Role::Button.named("Record it all the same"))
        .await;
    let recorded = kept(&practice, patient).await;
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].status, MedicationStatementStatus::Active);

    // The prescription is of the medicine that this entry is about, so changing the entry is no question at all.
    let entry = at(patient, &format!("/medications/{}", recorded[0].id));
    for (status, words) in [("On hold", "On hold"), ("Active", "Active")] {
        visitor.open(&entry).await;
        visitor.choose(Role::Combobox.named("Status"), status);
        visitor.press(Role::Button.named("Save")).await;
        visitor.sees(&format!("{name}: {words}."));
    }
}

/// Whoever puts a name right is not to learn that the warning can be pressed away unread.
#[tokio::test]
async fn an_active_medicine_is_not_held_against_itself() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let entry = practice.medicine(patient, "Lisinopril", json!({})).await;
    let address = at(patient, &format!("/medications/{entry}"));
    let mut visitor = practice.clinician(&address).await;
    visitor.fill(Role::TextBox.named(NAME), "Lisinopril 10 mg");
    visitor.press(Role::Button.named("Save")).await;
    visitor.sees("Lisinopril 10 mg: Active.");
    visitor.sees("The check found nothing against it.");
}

#[tokio::test]
async fn a_medicine_with_a_code_keeps_its_name() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    practice
        .allergy(patient, "Penicillin", json!({ "criticality": "HIGH" }))
        .await;
    let metformin = json!({ "rxnormCode": "861007" });
    let coded = practice
        .medicine(patient, "Metformin 500 mg oral tablet", metformin)
        .await;
    let mut visitor = practice
        .clinician(&at(patient, &format!("/medications/{coded}")))
        .await;
    // Under another name the code would still say metformin, and the check goes by the code.
    visitor.finds_no(Role::TextBox.named(NAME));
    visitor.fill(Role::TextBox.named("Directions"), "Twice a day");
    visitor.press(Role::Button.named("Save")).await;
    visitor.sees("Metformin 500 mg oral tablet: Active.");
    visitor.does_not_see("Medication recorded");
    // One without a code is another medicine under another name, so it is checked again.
    let typed = practice
        .medicine(patient, "Tablets from abroad", json!({}))
        .await;
    visitor
        .open(&at(patient, &format!("/medications/{typed}")))
        .await;
    visitor.fill(Role::TextBox.named(NAME), "Penicillin V 500 mg oral tablet");
    visitor.press(Role::Button.named("Save")).await;
    visitor
        .find(Role::AlertDialog.named("Record it all the same?"))
        .says("Penicillin");
}

#[tokio::test]
async fn a_medicine_can_be_ended_with_its_last_day() {
    let practice = practice().await;
    let mut visitor = practice
        .clinician(&at(practice.tess, "?tab=medications"))
        .await;
    visitor
        .press(Role::Link.named("Change Albuterol 90 mcg/actuation inhaler"))
        .await;
    visitor.choose(Role::Combobox.named("Status"), "Stopped");
    visitor.fill("Until", "2026-08-10");
    visitor.press(Role::Button.named("Save")).await;
    assert_eq!(visitor.address(), at(practice.tess, "?tab=medications"));
    visitor.sees("Albuterol 90 mcg/actuation inhaler: Stopped.");
    assert!(!region(&visitor, "Medications").contains("Albuterol"));
    let kept = kept(&practice, practice.tess).await;
    let inhaler = kept
        .iter()
        .find(|one| one.display.starts_with("Albuterol"))
        .unwrap();
    assert_eq!(inhaler.effective_end.unwrap().to_string(), "2026-08-10");
}

/// Whoever reads the chart elsewhere takes a medicine with a last day that is over for one that nobody takes.
#[tokio::test]
async fn a_medicine_that_they_take_again_has_no_last_day_that_is_over() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let (over, to_come) = ("2026-03-01", "2027-03-01");
    let (active, stopped) = ("Active", "Stopped");
    for (name, status, last_day, chosen, typed, left) in [
        // Whoever leaves the day in its field, and whoever takes it out.
        ("Warfarin 5 mg", "STOPPED", over, active, over, None),
        ("Metformin 500 mg", "ON_HOLD", over, active, "", None),
        // It went on after its last day.
        ("Lisinopril 10 mg", "ACTIVE", over, active, "", None),
        (
            "Amoxicillin 500 mg",
            "ACTIVE",
            to_come,
            active,
            "",
            Some(to_come),
        ),
        ("Ibuprofen 400 mg", "STOPPED", over, stopped, "", Some(over)),
    ] {
        let known = json!({ "status": status, "effectiveEnd": last_day });
        let known = practice.medicine(patient, name, known).await;
        let address = at(patient, &format!("/medications/{known}"));
        let mut visitor = practice.clinician(&address).await;
        visitor.choose(Role::Combobox.named("Status"), chosen);
        visitor.fill("Until", typed);
        visitor.press(Role::Button.named("Save")).await;
        let mistake = left.map(|_| "What is recorded here can be replaced, and not left empty.");
        match mistake {
            None => visitor.sees(&format!("{name}: Active.")),
            Some(_) => assert_eq!(visitor.find("Until").mistake().as_deref(), mistake),
        }
        let kept = kept(&practice, patient).await;
        let kept = kept.iter().find(|one| one.id == known).unwrap();
        let last_day = kept.effective_end.map(|day| day.to_string());
        assert_eq!(last_day.as_deref(), left, "{name}");
    }
}

#[tokio::test]
async fn what_they_take_already_is_not_recorded_again() {
    let practice = practice().await;
    let mut visitor = practice
        .clinician(&at(practice.tess, "/medications/new"))
        .await;
    records(&mut visitor, "albuterol 90 mcg/actuation inhaler").await;
    let mistake = visitor.find(Role::TextBox.named(NAME)).mistake();
    assert_eq!(
        mistake.as_deref(),
        Some("This is on the list of active medications already. Change that entry instead.")
    );
    records(&mut visitor, " ").await;
    let mistake = visitor.find(Role::TextBox.named(NAME)).mistake();
    assert_eq!(
        mistake.as_deref(),
        Some("Write what the medication is called.")
    );
}

#[tokio::test]
async fn the_allergies_that_did_not_come_stand_beside_the_form() {
    let practice = practice().await;
    practice.api.is_silent("GET", clinical::ALLERGIES);
    let visitor = practice
        .clinician(&at(practice.tess, "/medications/new"))
        .await;
    assert_eq!(visitor.status(), 200);
    assert!(region(&visitor, "Allergies").contains("Not loaded"));
}

#[tokio::test]
async fn the_same_entry_is_not_there_twice_whatever_its_state() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/medications/new")).await;
    let mut again = practice.clinician(&at(patient, "/medications/new")).await;
    for visitor in [&mut visitor, &mut again] {
        visitor.choose(Role::Combobox.named("Status"), "Stopped");
        visitor.fill("Until", "2024-03-01");
        records(visitor, "Ibuprofen 600 mg oral tablet").await;
    }
    assert_eq!((visitor.status(), again.status()), (200, 422));
    let mistake = again.find(Role::TextBox.named(NAME)).mistake();
    assert_eq!(
        mistake.as_deref(),
        Some(
            "The same entry is on the chart already. Change that one, or write down the days of this one."
        )
    );
    // They took it once more later on, which is another entry.
    again.fill("Until", "2025-05-01");
    again.press(Role::Button.named("Record")).await;
    again.sees("Ibuprofen 600 mg oral tablet: Stopped.");
    assert_eq!(kept(&practice, patient).await.len(), 2);
}

/// Looks something up in the code list and takes the match that is called this.
async fn takes(visitor: &mut Visitor, name: &str, take: &str) {
    visitor.fill(Role::TextBox.named(NAME), name);
    visitor.press_enter(Role::TextBox.named(NAME)).await;
    visitor.press(Role::Button.named(take)).await;
}

const METFORMIN: &str = "Take Metformin 500 mg oral tablet, 860975";

#[tokio::test]
async fn a_medicine_is_known_by_its_code_as_well() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let metformin = json!({ "rxnormCode": "860975" });
    practice
        .medicine(patient, "Her tablets for sugar", metformin)
        .await;
    let mut visitor = practice.clinician(&at(patient, "/medications/new")).await;
    takes(&mut visitor, "metformin", METFORMIN).await;
    visitor.press(Role::Button.named("Record")).await;
    let mistake = visitor.find(Role::TextBox.named(NAME)).mistake();
    assert_eq!(
        mistake.as_deref(),
        Some("This is on the list of active medications already. Change that entry instead.")
    );
}

#[tokio::test]
async fn a_name_that_is_typed_over_that_of_a_code_does_not_keep_the_code() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/medications/new")).await;
    takes(&mut visitor, "metformin", METFORMIN).await;
    records(&mut visitor, "Ibuprofen 600 mg oral tablet").await;
    assert_eq!(visitor.status(), 422);
    let mistake = visitor.find(Role::TextBox.named("RxNorm code")).mistake();
    assert_eq!(
        mistake.as_deref(),
        Some(
            "This is the code of Metformin 500 mg oral tablet. Look the medication up again, or take the code away."
        )
    );
    visitor.fill(Role::TextBox.named("RxNorm code"), "");
    visitor.press(Role::Button.named("Record")).await;
    visitor.sees("Ibuprofen 600 mg oral tablet: Active.");
    assert_eq!(kept(&practice, patient).await[0].rxnorm_code, None);
}

#[tokio::test]
async fn only_what_is_planned_begins_on_a_day_to_come() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/medications/new")).await;
    visitor.fill("Started", "2026-09-01");
    visitor.fill("Until", "2026-10-01");
    records(&mut visitor, "Metformin 500 mg oral tablet").await;
    let mistake = visitor.find("Started").mistake();
    assert_eq!(mistake.as_deref(), Some("This has not come yet."));
    visitor.choose(Role::Combobox.named("Status"), "Intended");
    visitor.press(Role::Button.named("Record")).await;
    visitor.sees("Metformin 500 mg oral tablet: Intended.");
}

#[tokio::test]
async fn what_was_recorded_about_a_medicine_is_on_its_list() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "?tab=medications")).await;
    visitor.press(Role::Link.named("Record a medication")).await;
    takes(&mut visitor, "metformin", METFORMIN).await;
    visitor.fill(Role::TextBox.named("Directions"), "Twice a day");
    visitor.fill("Started", "2026-08-01");
    visitor.fill("Until", "2026-12-31");
    visitor.fill(Role::TextBox.named("Note"), "Told by her daughter");
    visitor.press(Role::Button.named("Record")).await;
    let list = visitor.find(Role::Table.named("Active medications"));
    let headings = list.all(Role::ColumnHeader);
    // They still take it, so nothing has stopped.
    assert!(headings.iter().any(|heading| heading.name() == "Until"));
    let row = list.rows().remove(0).join(" | ");
    for typed in [
        "RxNorm 860975",
        "Twice a day",
        "1 Aug 2026",
        "31 Dec 2026",
        "Told by her daughter",
    ] {
        assert!(row.contains(typed), "{typed} is missing: {row}");
    }
}
