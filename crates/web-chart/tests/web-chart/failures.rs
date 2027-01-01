//! What a chart says when something cannot be shown or recorded.

use openrunic_api_clinical::path as clinical;
use openrunic_api_medications::path as medications;
use openrunic_app_core::testing::{Element, Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::clinical::{AllergyIntolerance, Condition, MedicationStatement};
use serde_json::json;
use uuid::Uuid;

use crate::support::{at, practice};

fn latex(visitor: &mut Visitor) {
    visitor.fill(Role::TextBox.named("Substance"), "Latex");
    visitor.choose(Role::Combobox.named("Category"), "Environment");
}

#[tokio::test]
async fn a_patient_who_does_not_exist_has_no_empty_chart() {
    let practice = practice().await;
    let mut visitor = practice.clinician(&at(Uuid::new_v4(), "")).await;
    assert_eq!(visitor.status(), 404);
    visitor.finds_no(Role::Tab);
    visitor.finds_no(Role::Complementary.named("Beside the page"));
    visitor.does_not_see("not recorded");
    for page in [
        "/allergies/new",
        "/problems/new",
        "/medications/new",
        "/immunisations/new",
        "/vitals/new",
    ] {
        visitor.open(&at(Uuid::new_v4(), page)).await;
        assert_eq!(visitor.status(), 404, "{page}");
    }
}

#[tokio::test]
async fn without_the_patient_there_is_no_chart_and_a_way_to_try_again() {
    let practice = practice().await;
    practice
        .api
        .is_silent("GET", &openrunic_api_patients::path::patient(practice.tess));
    let visitor = practice.clinician(&at(practice.tess, "")).await;
    assert_eq!(visitor.status(), 503);
    visitor.sees("No connection to the server");
    visitor.find(Role::Link.named("Try again"));
    visitor.finds_no(Role::Tab);
}

#[tokio::test]
async fn a_list_that_did_not_come_is_not_an_empty_one() {
    let practice = practice().await;
    // Somebody without a single entry, so that a list that did not come could look like theirs.
    let patient = practice.newcomer(json!({})).await;
    for (tab, name, path, says) in [
        (
            "visits",
            "Visits",
            clinical::ENCOUNTERS,
            "the visits of this patient",
        ),
        (
            "results",
            "Results",
            openrunic_api_orders::path::RESULTS,
            "the results of this patient",
        ),
        (
            "medications",
            "Medications",
            medications::STATEMENTS,
            "the medications of this patient",
        ),
        (
            "documents",
            "Documents",
            openrunic_api_inbox::path::DOCUMENTS,
            "the documents of this patient",
        ),
        (
            "problems",
            "Problems",
            clinical::PROBLEMS,
            "the problems of this patient",
        ),
        (
            "allergies",
            "Allergies",
            clinical::ALLERGIES,
            "the allergies of this patient",
        ),
        (
            "immunisations",
            "Immunisations",
            clinical::IMMUNISATIONS,
            "the immunisations of this patient",
        ),
        (
            "vitals",
            "Vital signs",
            clinical::OBSERVATIONS,
            "the vital signs of this patient",
        ),
    ] {
        practice.api.is_silent("GET", path);
        let visitor = practice
            .clinician(&at(patient, &format!("?tab={tab}")))
            .await;
        assert_eq!(visitor.status(), 200, "{tab}");
        let panel = visitor.find(Role::TabPanel);
        panel.says(says);
        panel.says("Try again");
        for never in [
            "No visits recorded",
            "No results for",
            "No medications recorded",
            "No documents filed",
            "No problems recorded",
            "Allergies not recorded",
            "No immunisations recorded",
            "No vital signs recorded",
        ] {
            assert!(!panel.text().contains(never), "{tab}: {}", panel.text());
        }
        // No number either: a 0 would say that somebody has counted.
        visitor.find(Role::Tab.named(name));
        // Who this is stands there all the same.
        visitor.find(Role::Heading.named("Nova Blankley"));
    }
}

#[tokio::test]
async fn a_state_that_nobody_here_knows_is_a_failure_and_not_a_medicine_less() {
    let practice = practice().await;
    let row = json!({
        "id": Uuid::from_u128(1), "patientId": practice.tess, "display": "Metformin", "status": "PAUSED_BY_ROBOT",
        "source": "REPORTED", "reportedAt": "2026-01-01T00:00:00.000Z", "createdAt": "2026-01-01T00:00:00.000Z",
        "updatedAt": "2026-01-01T00:00:00.000Z",
    });
    let page = json!({ "data": [row], "page": { "page": 1, "pageSize": 100, "total": 1, "totalPages": 1 } });
    practice.api.answers("GET", medications::STATEMENTS, &page);
    let visitor = practice
        .clinician(&at(practice.tess, "?tab=medications"))
        .await;
    visitor
        .find(Role::TabPanel)
        .says("could not load the medications of this patient");
    visitor.find(Role::Tab.named("Medications"));
}

#[tokio::test]
async fn prescriptions_that_did_not_come_are_missing_beside_the_medicines() {
    let practice = practice().await;
    practice.api.is_silent("GET", medications::PRESCRIPTIONS);
    let visitor = practice
        .clinician(&at(practice.tess, "?tab=medications"))
        .await;
    visitor.find(Role::Table.named("Active medications"));
    visitor.sees("the prescriptions of this patient did not load");
    visitor.does_not_see("Nothing has been prescribed here.");
}

#[tokio::test]
async fn somebody_at_the_front_desk_reads_what_their_role_may_and_writes_nothing() {
    let practice = practice().await;
    let mut visitor = practice
        .signed_in("front-desk", &at(practice.tess, "?tab=results"))
        .await;
    assert_eq!(visitor.status(), 200);
    let panel = visitor.find(Role::TabPanel);
    panel.says("Your role cannot open this");
    panel.says("the results of this patient");
    visitor.find(Role::Tab.named("Results"));
    for tab in [
        "allergies",
        "problems",
        "medications",
        "immunisations",
        "vitals",
    ] {
        visitor
            .open(&at(practice.tess, &format!("?tab={tab}")))
            .await;
        let links: Vec<_> = visitor.all(Role::Link).iter().map(Element::name).collect();
        assert!(
            !links
                .iter()
                .any(|link| link.starts_with("Record ") || link.starts_with("Change ")),
            "{tab}: {links:?}"
        );
    }
}

#[tokio::test]
async fn whoever_may_not_write_in_a_chart_finds_no_form_at_its_address() {
    let practice = practice().await;
    let mut visitor = practice.signed_in("front-desk", "/").await;
    let penicillin = practice
        .hers::<AllergyIntolerance>("substanceDisplay", "Penicillin")
        .await;
    let asthma = practice.hers::<Condition>("code", "J45.909").await;
    let stopped = practice
        .hers::<MedicationStatement>("status", "STOPPED")
        .await;
    for (page, form) in [
        (
            "/allergies/new",
            "substanceDisplay=Latex&category=ENVIRONMENT",
        ),
        ("/problems/new", "display=Asthma&code=J45.909"),
        ("/medications/new", "display=Metformin"),
        (
            "/immunisations/new",
            "display=Influenza&cvxCode=150&administeredAt=2026-08-12",
        ),
        ("/vitals/new", "day=2026-08-12&time=09%3A00&signs.pulse=60"),
        (&format!("/allergies/{penicillin}"), "note=Changed"),
        (&format!("/problems/{asthma}"), "note=Changed"),
        (&format!("/medications/{stopped}"), "note=Changed"),
    ] {
        visitor.open(&at(practice.tess, page)).await;
        assert_eq!(visitor.status(), 403, "{page}");
        visitor.finds_no(Role::Button.named("Record"));
        visitor.finds_no(Role::Button.named("Save"));
        // Neither does a form that somebody sends without having been given one.
        let request = axum::http::Request::post(at(practice.tess, page))
            .header("sec-fetch-site", "same-origin")
            .header("content-type", "application/x-www-form-urlencoded");
        let answer = visitor.send(request.body(form.to_owned()).unwrap()).await;
        assert_eq!(answer.status(), 403, "{page}");
    }
    let asked = practice.api.asked();
    assert!(
        !asked
            .iter()
            .any(|asked| matches!(asked.method.as_str(), "POST" | "PATCH")),
        "{asked:?}"
    );
}

#[tokio::test]
async fn without_an_answer_nobody_knows_whether_it_was_recorded_and_the_page_says_that() {
    let practice = practice().await;
    let mut visitor = practice
        .clinician(&at(practice.tess, "/allergies/new"))
        .await;
    latex(&mut visitor);
    practice.api.is_silent("POST", clinical::ALLERGIES);
    visitor.press(Role::Button.named("Record")).await;
    visitor.does_not_see("Allergy recorded");
    let alert = visitor.find(Role::Alert).text();
    assert!(
        alert.contains("It is not certain whether this was saved."),
        "{alert}"
    );
    assert_eq!(
        visitor.find(Role::TextBox.named("Substance")).value(),
        "Latex"
    );
    assert_eq!(
        visitor.find(Role::Combobox.named("Category")).chosen(),
        "Environment"
    );
}

#[tokio::test]
async fn nothing_typed_is_lost_while_the_chart_cannot_be_read() {
    let practice = practice().await;
    let patient = openrunic_api_patients::path::patient(practice.tess);
    let penicillin = practice
        .hers::<AllergyIntolerance>("substanceDisplay", "Penicillin")
        .await;
    let entry = format!("/allergies/{penicillin}");
    let mut visitor = practice.clinician(&at(practice.tess, "")).await;
    for (page, button) in [
        ("/problems/new", "Record"),
        ("/medications/new", "Record"),
        ("/immunisations/new", "Record"),
        ("/vitals/new", "Record"),
        (&*entry, "Save"),
        ("/allergies/new", "Record"),
    ] {
        visitor.open(&at(practice.tess, page)).await;
        if page == "/allergies/new" {
            latex(&mut visitor);
        }
        practice.api.says_once("GET", &patient, 503, &json!({}));
        visitor.press(Role::Button.named(button)).await;
        assert_eq!(visitor.status(), 500, "{page}");
        visitor.sees("What you typed is still here and is not shown.");
        visitor.find(Role::Button.named("Send it again"));
    }
    visitor.press("Send it again").await;
    visitor.sees("Allergy recorded");
    visitor.sees("Latex");
}

/// It is on the chart and nobody hears of it. The page does not say that it was recorded, and whoever looks finds it there
/// once.
#[tokio::test]
async fn an_entry_whose_answer_got_lost_is_on_the_chart_once() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/problems/new")).await;
    visitor.fill(Role::TextBox.named("Problem"), "Asthma");
    visitor.fill(Role::TextBox.named("ICD-10 code"), "J45.909");
    practice.api.loses_the_answer("POST", clinical::PROBLEMS);
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("It is not certain whether this was saved.");
    visitor.sees("Check the record before you send it again.");
    visitor.does_not_see("Problem recorded");
    assert_eq!(
        visitor.find(Role::TextBox.named("Problem")).value(),
        "Asthma"
    );
    visitor.open(&at(patient, "?tab=problems")).await;
    visitor.sees("J45.909");
    let filter = Filter::default().is("patientId", patient);
    let recorded = practice.demo.rows::<Condition>(&filter).await.unwrap();
    assert_eq!(recorded.len(), 1);
}

#[tokio::test]
async fn what_the_api_has_against_a_field_stands_at_the_field() {
    let practice = practice().await;
    let mut visitor = practice
        .clinician(&at(practice.tess, "/problems/new"))
        .await;
    visitor.fill(Role::TextBox.named("Problem"), "Asthma");
    visitor.fill(Role::TextBox.named("ICD-10 code"), "nonsense");
    let refused = json!({
        "title": "Validation failed", "status": 400,
        "errors": [{ "path": "code", "message": "This is no code of the list." }],
    });
    practice.api.says("POST", clinical::PROBLEMS, 400, &refused);
    visitor.press(Role::Button.named("Record")).await;
    let mistake = visitor.find(Role::TextBox.named("ICD-10 code")).mistake();
    assert_eq!(mistake.as_deref(), Some("This is no code of the list."));
    assert_eq!(
        visitor.find(Role::TextBox.named("Problem")).value(),
        "Asthma"
    );
}

#[tokio::test]
async fn a_session_that_has_ended_leads_to_the_sign_in_and_back_to_the_chart() {
    let practice = practice().await;
    let mut visitor = practice.server.visitor();
    visitor.open(&at(practice.tess, "?tab=vitals")).await;
    assert!(
        visitor.address().starts_with("/sign-in"),
        "{}",
        visitor.address()
    );
    visitor.does_not_see("Patientsson");
}

#[tokio::test]
async fn without_knowing_who_asks_a_chart_can_be_read_and_not_written() {
    let practice = practice().await;
    practice
        .api
        .is_silent("GET", openrunic_api_platform::path::ME);
    let mut visitor = practice
        .clinician(&at(practice.tess, "?tab=allergies"))
        .await;
    assert_eq!(visitor.status(), 200);
    visitor.find(Role::TabPanel).says("Penicillin");
    visitor.finds_no(Role::Link.named("Record an allergy"));
    // Nobody can say either whether they may see what is owed.
    visitor
        .find(Role::Region.named("Balance"))
        .says("Not loaded");
    // It is not the role that stands in the way, so the page does not say so.
    visitor.open(&at(practice.tess, "/allergies/new")).await;
    assert_eq!(visitor.status(), 503);
    visitor.does_not_see("Your role");
    visitor.find(Role::Link.named("Try again"));
}

/// Somebody signs in again in another tab of the same browser.
fn signs_in_again(practice: &crate::support::Practice, visitor: &mut Visitor) {
    for (name, value) in practice.server.signed_in("clinician").cookies() {
        visitor.plant(&name, &value);
    }
}

/// Fields by their names, and what to type into them.
type Typed<'a> = &'a [(&'a str, &'a str)];

#[tokio::test]
async fn a_form_that_is_sent_after_the_session_has_ended_is_kept() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let latex = practice.allergy(patient, "Latex", json!({})).await;
    let forms: [(&str, Typed, &str, &str); 6] = [
        (
            "/allergies/new",
            &[("Substance", "Penicillin")],
            "Record",
            "Allergy recorded",
        ),
        (
            "/problems/new",
            &[("Problem", "Asthma"), ("ICD-10 code", "J45.909")],
            "Record",
            "Problem recorded",
        ),
        (
            "/medications/new",
            &[("Medication", "Metformin")],
            "Record",
            "Medication recorded",
        ),
        (
            "/immunisations/new",
            &[("Vaccine", "Tetanus"), ("CVX code", "115")],
            "Record",
            "Immunisation recorded",
        ),
        (
            "/vitals/new",
            &[("Weight", "62.5")],
            "Record",
            "Vital signs recorded",
        ),
        (
            &format!("/allergies/{latex}"),
            &[("Note", "Told by himself")],
            "Save",
            "Latex: Active.",
        ),
    ];
    for (page, fields, button, says) in forms {
        let mut visitor = practice.clinician(&at(patient, page)).await;
        for (name, text) in fields {
            visitor.fill(Role::TextBox.named(name), text);
        }
        if page == "/allergies/new" {
            visitor.choose(Role::Combobox.named("Category"), "Drug");
        }
        practice.server.passes(openrunic_app_core::IDLE);
        visitor.press(Role::Button.named(button)).await;
        assert_eq!(visitor.status(), 401, "{page}");
        signs_in_again(&practice, &mut visitor);
        visitor.press(Role::Button.named("Send it again")).await;
        visitor.sees(says);
    }
}
