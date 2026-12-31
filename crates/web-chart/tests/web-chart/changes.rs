//! What becomes of a change when somebody else was faster, or when there is nothing to change.

use axum::http::Request;
use openrunic_app_core::testing::{Element, Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::clinical::{AllergyIntolerance, Immunization, Observation};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Practice, at, practice};

const CHANGED: &str = "Somebody has changed this entry since you opened it.";

/// A chart with one entry of each kind, and the address of each.
async fn one_of_each(practice: &Practice) -> [String; 5] {
    let patient = practice.newcomer(json!({})).await;
    let allergy = practice
        .allergy(patient, "Latex", json!({ "note": "Told by himself" }))
        .await;
    let problem = practice
        .problem(patient, "Asthma", json!({ "note": "Told by himself" }))
        .await;
    let medicine = practice
        .medicine(patient, "Metformin", json!({ "note": "Told by himself" }))
        .await;
    let vaccine = json!({
        "patientId": patient, "status": "COMPLETED", "cvxCode": "150", "display": "Influenza",
        "administeredAt": "2025-10-14T00:00:00.000Z", "lotNumber": "LOT-7",
    });
    let vaccine = practice
        .demo
        .insert::<Immunization>(&vaccine)
        .await
        .unwrap()
        .id;
    let weight = practice.reading(patient, "29463-7", 62.0, json!({})).await;
    [
        at(patient, &format!("/allergies/{allergy}")),
        at(patient, &format!("/problems/{problem}")),
        at(patient, &format!("/medications/{medicine}")),
        at(patient, &format!("/immunisations/{vaccine}")),
        at(patient, &format!("/vitals/{weight}")),
    ]
}

/// The field of each of these forms that has something in it.
const FIELDS: [(&str, &str, &str); 5] = [
    ("Note", "One", "Two"),
    ("Note", "One", "Two"),
    ("Note", "One", "Two"),
    ("Lot", "LOT-8", "LOT-9"),
    ("Value", "63", "64"),
];

async fn save(visitor: &mut Visitor) {
    visitor.press(Role::Button.named("Save")).await;
}

#[tokio::test]
async fn what_somebody_else_has_changed_since_is_never_written_over() {
    let practice = practice().await;
    for (address, (field, first, second)) in one_of_each(&practice).await.iter().zip(FIELDS) {
        let mut one = practice.clinician(address).await;
        let mut other = practice.clinician(address).await;
        one.fill(Role::TextBox.named(field), first);
        save(&mut one).await;
        assert_eq!(one.status(), 200, "{address}");
        other.fill(Role::TextBox.named(field), second);
        save(&mut other).await;
        assert_eq!(other.status(), 422, "{address}");
        other.find(Role::Alert).says(CHANGED);
        // Both are in front of them: what is on the chart by now, and what they were about to write.
        other
            .find(Role::Table.named("On the chart now"))
            .says(first);
        assert_eq!(
            other.find(Role::TextBox.named(field)).value(),
            second,
            "{address}"
        );
        save(&mut other).await;
        assert_eq!(other.status(), 200, "{address}: {}", other.text());
        other.open(address).await;
        assert_eq!(
            other.find(Role::TextBox.named(field)).value(),
            second,
            "{address}"
        );
    }
}

/// What a field says that somebody types into, or that they choose from.
fn shown(visitor: &Visitor, field: &str) -> String {
    let field = visitor.find(field);
    match field.all(Role::Option).is_empty() {
        true => field.value(),
        false => field.chosen(),
    }
}

fn set(visitor: &mut Visitor, field: &str, to: &str) {
    match visitor.find(field).all(Role::Option).is_empty() {
        true => visitor.fill(field, to),
        false => visitor.choose(field, to),
    }
}

/// Two people have the same entry open. The first one changes some of it, and the second one something else.
#[tokio::test]
async fn whoever_comes_second_keeps_and_sends_only_what_they_have_typed() {
    let practice = practice().await;
    let [allergy, problem, medicine, vaccine, _] = one_of_each(&practice).await;
    type Fields<'a> = &'a [(&'a str, &'a str)];
    let cases: [(&str, Fields, (&str, &str), Value); 4] = [
        (
            &allergy,
            &[
                ("Reaction", "Anaphylaxis"),
                ("Risk of the next reaction", "High risk"),
            ],
            ("Note", "Confirmed by his mother"),
            json!({ "note": "Confirmed by his mother" }),
        ),
        (
            &problem,
            &[("Status", "Resolved"), ("Until", "2026-08-01")],
            ("Note", "Told by his mother"),
            json!({ "note": "Told by his mother" }),
        ),
        (
            &medicine,
            &[("Status", "Stopped"), ("Note", "It made him unwell")],
            ("Directions", "Twice a day"),
            json!({ "sigText": "Twice a day" }),
        ),
        (
            &vaccine,
            &[("Lot", "LOT-8"), ("Status", "Entered in error")],
            ("Site", "Left deltoid"),
            json!({ "siteCode": "LD" }),
        ),
    ];
    for (address, theirs, (field, typed), sent) in cases {
        let mut first = practice.clinician(address).await;
        let mut second = practice.clinician(address).await;
        for (field, to) in theirs {
            set(&mut first, field, to);
        }
        save(&mut first).await;
        assert_eq!(first.status(), 200, "{address}: {}", first.text());
        set(&mut second, field, typed);
        save(&mut second).await;
        assert_eq!(second.status(), 422, "{address}");
        second.find(Role::Alert).says(CHANGED);
        // The form says what is on the chart by now wherever they have typed nothing.
        for (field, to) in theirs {
            assert_eq!(shown(&second, field), *to, "{address}: {field}");
        }
        assert_eq!(shown(&second, field), typed, "{address}");
        save(&mut second).await;
        assert_eq!(second.status(), 200, "{address}: {}", second.text());
        let asked = practice.api.asked();
        let changed = asked.iter().rfind(|asked| asked.method == "PATCH");
        assert_eq!(changed.unwrap().json(), sent, "{address}");
        second.open(address).await;
        for (field, to) in theirs.iter().chain([&(field, typed)]) {
            assert_eq!(shown(&second, field), *to, "{address}: {field}");
        }
    }
}

/// A space that somebody hits in passing is nothing that they have said.
#[tokio::test]
async fn a_space_beside_a_text_does_not_bring_it_back() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let rash = json!({ "reactionText": "Rash" });
    let latex = practice.allergy(patient, "Latex", rash).await;
    let address = at(patient, &format!("/allergies/{latex}"));
    let mut first = practice.clinician(&address).await;
    let mut second = practice.clinician(&address).await;
    set(&mut first, "Reaction", "Anaphylaxis");
    save(&mut first).await;
    assert_eq!(first.status(), 200);
    set(&mut second, "Reaction", "Rash ");
    set(&mut second, "Note", "Confirmed by his mother");
    save(&mut second).await;
    second.find(Role::Alert).says(CHANGED);
    assert_eq!(shown(&second, "Reaction"), "Anaphylaxis");
    save(&mut second).await;
    let path = openrunic_api_clinical::path::allergy(latex);
    let sent = practice.api.took("PATCH", &path).json();
    assert_eq!(sent, json!({ "note": "Confirmed by his mother" }));
}

#[tokio::test]
async fn a_reading_that_somebody_has_called_a_mistake_is_not_brought_back_by_another_change() {
    let practice = practice().await;
    let [.., weight] = one_of_each(&practice).await;
    let is_wrong = Role::Checkbox.named("Entered in error");
    let mut first = practice.clinician(&weight).await;
    let mut second = practice.clinician(&weight).await;
    first.tick(is_wrong);
    save(&mut first).await;
    assert_eq!(first.status(), 200);
    second.fill(Role::TextBox.named("Value"), "63");
    save(&mut second).await;
    second.find(Role::Alert).says(CHANGED);
    assert!(second.find(is_wrong).is_on());
    save(&mut second).await;
    second.open(&weight).await;
    assert!(second.find(is_wrong).is_on());
    assert_eq!(second.find(Role::TextBox.named("Value")).value(), "62");
}

/// Whoever goes back from the question of the check has the form before them again, and may never have seen the change.
#[tokio::test]
async fn a_change_that_came_in_between_is_said_on_the_way_back_from_a_question() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let penicillin = "Penicillin V 500 mg oral tablet";
    let medicine = practice
        .medicine(patient, penicillin, json!({ "status": "INTENDED" }))
        .await;
    practice
        .allergy(patient, "Penicillin", json!({ "criticality": "HIGH" }))
        .await;
    let address = at(patient, &format!("/medications/{medicine}"));
    let mut first = practice.clinician(&address).await;
    let mut second = practice.clinician(&address).await;
    second.choose("Status", "Active");
    save(&mut second).await;
    second.find(Role::AlertDialog);
    first.fill("Directions", "Only in the hospital");
    save(&mut first).await;
    assert_eq!(first.status(), 200);
    second.press(Role::Button.named("Back to the form")).await;
    assert_eq!(second.status(), 422);
    second.find(Role::Alert).says(CHANGED);
    assert_eq!(shown(&second, "Directions"), "Only in the hospital");
    assert_eq!(shown(&second, "Status"), "Active");
}

/// Whatever says less than that about its row is not one of our pages, and all that it sends was meant.
#[tokio::test]
async fn a_form_that_does_not_say_what_was_in_it_is_taken_at_its_word() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let weight = practice.reading(patient, "29463-7", 62.0, json!({})).await;
    let address = at(patient, &format!("/vitals/{weight}"));
    let this = Filter::default().is("id", weight);
    let mut visitor = practice.clinician(&address).await;
    // An empty object says nothing about the value either.
    for (value, was) in [(63.0, ""), (64.0, "&seen.was=%7B%7D")] {
        let now = practice.demo.rows::<Observation>(&this).await.unwrap();
        let at = now[0].updated_at;
        let sent = Request::post(&address)
            .header("sec-fetch-site", "same-origin")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(format!("valueNumber={value}&seen.at={at}{was}"));
        let answer = visitor.send(sent.unwrap()).await;
        assert_eq!(answer.status(), 303, "{was}");
        let now = practice.demo.rows::<Observation>(&this).await.unwrap();
        assert_eq!(now[0].value_number, Some(value), "{was}");
    }
}

/// A browser takes the line breaks out of a text that stands in a field of one line.
#[tokio::test]
async fn what_a_browser_makes_of_a_text_is_no_change_to_it() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let directions = json!({ "sigText": "Take 1\n2 times a day", "note": "One\r\ntwo" });
    let medicine = practice.medicine(patient, "Metformin", directions).await;
    let address = at(patient, &format!("/medications/{medicine}"));
    let mut visitor = practice.clinician(&address).await;
    save(&mut visitor).await;
    visitor
        .find(Role::Alert)
        .says("Nothing has been changed yet.");
    visitor.choose("Source", "Prescribed");
    save(&mut visitor).await;
    let path = openrunic_api_medications::path::statement(medicine);
    let sent = practice.api.took("PATCH", &path).json();
    assert_eq!(sent, json!({ "source": "PRESCRIBED" }));
}

#[tokio::test]
async fn a_form_without_a_change_says_so() {
    let practice = practice().await;
    for address in one_of_each(&practice).await {
        let mut visitor = practice.clinician(&address).await;
        save(&mut visitor).await;
        assert_eq!(visitor.status(), 422, "{address}");
        visitor
            .find(Role::Alert)
            .says("Nothing has been changed yet.");
    }
    let asked = practice.api.asked();
    assert!(
        !asked.iter().any(|asked| asked.method == "PATCH"),
        "{asked:?}"
    );
}

#[tokio::test]
async fn what_is_recorded_can_be_replaced_and_not_emptied() {
    let practice = practice().await;
    for (address, (field, _, _)) in one_of_each(&practice).await.iter().zip(FIELDS) {
        let mut visitor = practice.clinician(address).await;
        visitor.fill(Role::TextBox.named(field), "  ");
        save(&mut visitor).await;
        let mistake = visitor.find(Role::TextBox.named(field)).mistake();
        assert_eq!(
            mistake.as_deref(),
            Some("What is recorded here can be replaced, and not left empty."),
            "{address}"
        );
    }
}

#[tokio::test]
async fn an_entry_of_another_chart_is_not_found_in_this_one() {
    let practice = practice().await;
    let penicillin = practice
        .hers::<AllergyIntolerance>("substanceDisplay", "Penicillin")
        .await;
    let nova = practice.newcomer(json!({})).await;
    let mut visitor = practice
        .clinician(&at(nova, &format!("/allergies/{penicillin}")))
        .await;
    assert_eq!(visitor.status(), 404);
    visitor.does_not_see("Penicillin");
    for address in one_of_each_for(&practice, nova).await {
        visitor
            .open(&address.replace(&nova.to_string(), &practice.tess.to_string()))
            .await;
        assert_eq!(visitor.status(), 404, "{address}");
    }
}

/// The addresses of a chart whose patient is known.
async fn one_of_each_for(practice: &Practice, patient: Uuid) -> [String; 3] {
    let allergy = practice.allergy(patient, "Latex", json!({})).await;
    let problem = practice.problem(patient, "Asthma", json!({})).await;
    let medicine = practice.medicine(patient, "Metformin", json!({})).await;
    [
        at(patient, &format!("/allergies/{allergy}")),
        at(patient, &format!("/problems/{problem}")),
        at(patient, &format!("/medications/{medicine}")),
    ]
}

#[tokio::test]
async fn only_what_is_there_can_have_been_a_mistake() {
    let practice = practice().await;
    for (address, list) in
        one_of_each(&practice).await[1..4]
            .iter()
            .zip(["Certainty", "Status", "Status"])
    {
        let states = |visitor: &Visitor| {
            let states = visitor.find(Role::Combobox.named(list)).all(Role::Option);
            states.iter().map(Element::name).collect::<Vec<_>>()
        };
        let mistake = "Entered in error".to_owned();
        let mut visitor = practice.clinician(address).await;
        assert!(states(&visitor).contains(&mistake), "{address}");
        let (section, _) = address.rsplit_once('/').unwrap();
        visitor.open(&format!("{section}/new")).await;
        assert!(!states(&visitor).contains(&mistake), "{address}");
    }
}
