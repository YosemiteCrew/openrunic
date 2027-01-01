//! Writing orders. Nothing is recorded before somebody pends or signs, nothing is recorded twice, and nothing is
//! ordered for anybody but the patient whose name is on the page.

use openrunic_api_orders::path;
use openrunic_app_core::testing::{self, Element, Named, Role, Server, StandIn, Visitor};
use openrunic_client::options::{Letters, answering};
use openrunic_database::Filter;
use openrunic_database::tables::clinical::Condition;
use openrunic_database::tables::orders::{
    OrderPriority, ServiceRequest, ServiceRequestStatus as Status,
};
use openrunic_database::tables::registration::Patient;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Practice, button, practice, types};

impl Practice {
    /// The composer for Tess, with these favourites on the list.
    async fn composer(&self, favourites: &[&str]) -> Visitor {
        let mut visitor = self
            .clinician(&format!("/orders/new?patient={}", self.tess))
            .await;
        for favourite in favourites {
            visitor.press(button(favourite)).await;
        }
        visitor
    }

    /// What the API answers when it has so many patients and gives these few. Tess is not among them.
    async fn others(&self, count: usize, total: u32) -> Value {
        let clinician = self.demo.signed_in_as("clinician");
        let path = "/bff/v0/patients?active=true&pageSize=100";
        let mut all: Value = clinician.get(path).await.json().unwrap();
        let few = all["data"].as_array_mut().unwrap();
        few.retain(|patient| patient["id"] != json!(self.tess));
        few.truncate(count);
        all["page"]["total"] = total.into();
        all
    }
}

/// Finds something in the catalogue and puts it on the list.
pub async fn add(visitor: &mut Visitor, name: &str) {
    visitor.fill("Search the order catalogue", name);
    visitor.press(button("Search")).await;
    let list = visitor.find(Role::Listbox.named("Matching orders"));
    let option = list
        .all(Role::Option)
        .iter()
        .map(Element::name)
        .find(|option| option.starts_with(name));
    visitor.press(Role::Option.named(&option.unwrap())).await;
}

/// The field that says where an order on the list goes: that of "Order 1: Ferritin".
fn destination(order: &str) -> Named<'_> {
    Role::TextBox
        .named("Destination")
        .within(Role::Region, order)
}

/// Where the first order goes, as it stands there before it is signed.
fn reviewed(visitor: &Visitor) -> String {
    let table = Role::Table.named("Orders drafted for Tess Patientsson");
    visitor.find(table).rows()[0][5].clone()
}

/// The names of what is on the list.
fn drafted(visitor: &Visitor) -> Vec<String> {
    let lists = visitor.all(Role::List);
    let list = lists.iter().find(|list| list.name() == "Drafted orders");
    let orders = list.map(|list| list.all(Role::Heading)).unwrap_or_default();
    orders.iter().map(Element::text).collect()
}

const ECG: &str = "ECG, 12-lead";

/// The same buttons stand above the page and below the list, so a test takes the command, which is there once.
const PEND: &str = "Pend the draft orders";
const SIGN: &str = "Sign the draft orders";

/// The command. The field it leads to has the same name.
fn search_command() -> Named<'static> {
    Role::Option.named("Search the order catalogue")
}

#[tokio::test]
async fn nobody_is_chosen_before_somebody_does_it() {
    let practice = practice().await;
    let mut visitor = practice.clinician("/orders/new").await;
    assert_eq!(visitor.tab(), "New order");
    assert_eq!(
        visitor.find(Role::Combobox.named("Ordering for")).chosen(),
        "Choose a patient"
    );
    // Without a patient there is nothing that could be ordered.
    visitor.finds_no(button(ECG));
    visitor.finds_no(button("Sign orders"));
    visitor.finds_no(Role::Complementary);
    visitor.choose("Ordering for", "Patientsson, Tess (OR-100482)");
    visitor.press(button("Continue")).await;
    assert_eq!(
        visitor.address(),
        format!("/orders/new?patient={}", practice.tess)
    );
    let rail = visitor.find(Role::Complementary);
    rail.says("Tess Patientsson");
    rail.says("OR-100482");
    // It is her age on the day of the practice.
    rail.says("39 y, born 14 Mar 1987");
    rail.says("Iron deficiency anaemia D50.9");
    rail.says("Signing marks the orders as sent, and openrunic does not send them itself.");
    visitor.sees("Nothing drafted yet");
}

/// The chart beside a note says the same.
#[tokio::test]
async fn somebody_who_has_died_has_the_age_that_they_reached() {
    let practice = practice().await;
    let died = json!({ "birthDate": "1940-03-01", "deceasedAt": "2023-05-10T00:00:00.000Z" });
    let database = practice.demo.open().await.unwrap();
    let tess = Filter::default().is("id", practice.tess);
    database.update::<Patient>(&tess, &died).await.unwrap();
    database.commit().await.unwrap();
    let visitor = practice.composer(&[]).await;
    let rail = visitor.find(Role::Complementary);
    rail.says("83 y, born 1 Mar 1940");
}

#[tokio::test]
async fn the_favourites_follow_the_problems_of_the_patient() {
    let practice = practice().await;
    let visitor = practice.composer(&[]).await;
    let group = visitor.find(Role::Group.named("Favourite orders"));
    let favourites: Vec<_> = group.all(Role::Button).iter().map(Element::name).collect();
    // Three of them fit what she has. The others come after those.
    assert_eq!(
        favourites,
        [
            "Basic metabolic panel",
            "Lipid panel",
            "Full blood count with differential",
            ECG,
            "HbA1c",
            "Chest X-ray, two views",
        ]
    );
}

#[tokio::test]
async fn a_favourite_is_on_the_list_with_one_press_and_has_its_diagnosis() {
    let practice = practice().await;
    let visitor = practice.composer(&[ECG]).await;
    assert_eq!(drafted(&visitor), ["ECG, 12-lead PRC-ECG"]);
    visitor.sees("No specimen is collected for procedure.");
    // Who does it is not for the catalogue to say. The field is for whoever knows.
    let field = visitor.find(Role::TextBox.named("Destination"));
    assert_eq!(field.value(), "");
    assert_eq!(
        field.description(),
        "Optional. Who carries it out, such as a laboratory."
    );
    assert_eq!(
        visitor.find(Role::Combobox.named("Priority")).chosen(),
        "Routine"
    );
    let diagnosis = visitor.find(Role::Combobox.named("Diagnosis this order justifies"));
    assert_eq!(diagnosis.chosen(), "Essential hypertension (I10)");
    visitor.does_not_see("Needs a diagnosis");
    visitor.does_not_see("Nothing drafted yet");
    // It is on the page and nowhere else.
    assert!(practice.ordered(practice.tess, "PRC-ECG").await.is_empty());
    visitor.find(button("Sign 1 order"));
}

#[tokio::test]
async fn the_catalogue_is_searched_by_the_words_that_people_use() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[]).await;
    let found = |visitor: &Visitor| -> Vec<String> {
        let list = visitor.find(Role::Listbox.named("Matching orders"));
        list.all(Role::Option).iter().map(Element::name).collect()
    };
    assert_eq!(found(&visitor).len(), 16);
    visitor.fill("Search the order catalogue", "iron");
    visitor.press(button("Search")).await;
    assert_eq!(
        found(&visitor),
        ["Ferritin LAB-FERRITIN On the problem list"]
    );
    visitor.press(Role::Option.named(&found(&visitor)[0])).await;
    assert_eq!(drafted(&visitor), ["Ferritin LAB-FERRITIN"]);
    // The field is empty for the next one.
    assert_eq!(
        visitor
            .find(Role::Combobox.named("Search the order catalogue"))
            .value(),
        ""
    );
    visitor.fill("Search the order catalogue", "zzz");
    // Enter in the field looks, and records nothing.
    visitor.press_enter("Search the order catalogue").await;
    visitor.sees(r#"Nothing in the catalogue matches "zzz". Try the test name or its short code."#);
    assert!(found(&visitor).is_empty());
    assert_eq!(drafted(&visitor), ["Ferritin LAB-FERRITIN"]);
    visitor.finds_no(Role::Dialog);
}

#[tokio::test]
async fn what_fits_best_stands_at_the_top_of_the_catalogue() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[]).await;
    let found = |visitor: &Visitor| -> Vec<String> {
        let list = visitor.find(Role::Listbox.named("Matching orders"));
        let options = list.all(Role::Option).into_iter();
        let code = |option: Element| {
            let name = option.name();
            let is_code = |word: &&str| {
                ["LAB-", "IMG-", "PRC-"]
                    .iter()
                    .any(|kind| word.starts_with(kind))
            };
            name.split(' ').find(is_code).map(str::to_owned)
        };
        options.filter_map(code).collect()
    };
    // What she is likely to need comes before what is asked for most often, and both together before either.
    let first = [
        "LAB-BMP",
        "LAB-LIPID",
        "LAB-CBC",
        "PRC-ECG",
        "LAB-TSH",
        "LAB-FERRITIN",
        "IMG-THYROID-US",
        "LAB-HBA1C",
        "IMG-CXR",
    ];
    assert_eq!(found(&visitor)[..first.len()], first);
    // Nothing of that counts as much as a name that begins with the word.
    visitor.fill("Search the order catalogue", "ch");
    visitor.press(button("Search")).await;
    assert_eq!(found(&visitor), ["IMG-CXR", "LAB-LIPID"]);
}

/// The program in the browser looks through the page that was there before anybody typed, and this server answers
/// whoever has no such program.
#[tokio::test]
async fn the_catalogue_answers_the_same_with_the_program_in_the_browser_and_without_it() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[]).await;
    let options = |visitor: &Visitor| -> Vec<(String, String)> {
        let list = visitor.find(Role::Listbox.named("Matching orders"));
        let options = list.all(Role::Option).into_iter();
        let says = |option: &Element, name| option.attribute(name).unwrap().to_owned();
        options
            .map(|option| (says(&option, "data-label"), says(&option, "data-words")))
            .collect()
    };
    let whole = options(&visitor);
    let field = visitor.find(Role::Combobox.named("Search the order catalogue"));
    assert_eq!(field.attribute("data-filter"), Some(""));
    for (typed, count) in [
        ("bmp", 1),
        ("Lipid ", 1),
        ("panel", 4),
        ("radiograph", 2),
        ("th", 3),
        ("lab-c", 3),
        ("abdo", 1),
        // Short names of tests that are not in the catalogue, the first of which is in "contrast".
        ("AST", 0),
        ("ALT", 0),
        ("ANA", 0),
        ("PSA", 0),
        ("CRP", 0),
        ("MRI", 0),
    ] {
        let entries = whole
            .iter()
            .map(|(label, words)| (&**label, &**words, Letters::Together));
        let places = answering(entries, typed).into_iter();
        let by_the_program: Vec<_> = places.map(|place| whole[place].clone()).collect();
        visitor.fill("Search the order catalogue", typed);
        visitor.press(button("Search")).await;
        assert_eq!(options(&visitor), by_the_program, "{typed}");
        assert_eq!(by_the_program.len(), count, "{typed}");
    }
}

#[tokio::test]
async fn a_kind_of_order_finds_all_orders_of_that_kind() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[]).await;
    for (kind, codes, count) in [
        ("lab", "LAB-", 10),
        ("imaging", "IMG-", 4),
        ("Procedure", "PRC-", 2),
    ] {
        visitor.fill("Search the order catalogue", kind);
        visitor.press(button("Search")).await;
        let list = visitor.find(Role::Listbox.named("Matching orders"));
        let found = list.all(Role::Option);
        assert_eq!(found.len(), count, "{kind}");
        for option in found {
            assert!(option.name().contains(codes), "{kind}: {}", option.name());
            // The program in the browser looks for it here while somebody types.
            let words = option.attribute("data-words").unwrap();
            assert!(words.contains(&kind.to_lowercase()), "{words}");
        }
    }
}

#[tokio::test]
async fn what_is_on_the_list_already_says_so_and_can_be_wanted_twice() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[ECG]).await;
    visitor.fill("Search the order catalogue", "ecg");
    visitor.press(button("Search")).await;
    visitor.sees("Already drafted");
    visitor.press(button(ECG)).await;
    assert_eq!(drafted(&visitor).len(), 2);
    // Each of the two has a name of its own for whoever goes through the page by its parts.
    for number in 1..=2 {
        visitor.find(Role::Region.named(&format!("Order {number}: {ECG}")));
    }
    visitor.press(PEND).await;
    visitor.sees("2 orders pended");
    let orders = practice.ordered(practice.tess, "PRC-ECG").await;
    assert_eq!(orders.len(), 2);
    assert_ne!(orders[0].requisition_number, orders[1].requisition_number);
}

/// Orders that another program has recorded do not have everything that the catalogue knows.
#[tokio::test]
async fn an_order_without_a_specimen_and_a_destination_says_so() {
    let practice = practice().await;
    practice.order(json!({ "reasonCodes": ["D50.9"] })).await;
    let mut visitor = practice.clinician("/orders?status=PENDED").await;
    visitor.press("Sign Ferritin").await;
    visitor.press(button("Back to building")).await;
    let specimen = visitor.find(Role::Combobox.named("Specimen"));
    assert_eq!(specimen.chosen(), "Not applicable");
    visitor.press(SIGN).await;
    visitor
        .find(Role::Dialog.named("Sign these orders"))
        .says("Ferritin, routine, no destination recorded");
    visitor.press(button("Sign and mark as sent")).await;
    visitor.sees(
        "Marked as sent, with no destination recorded. openrunic does not send orders itself",
    );
    let orders = practice.ordered(practice.tess, "LAB-FERRITIN").await;
    assert_eq!(orders[0].status, Status::Transmitted);
}

#[tokio::test]
async fn what_is_decided_about_an_order_is_recorded_like_that() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[]).await;
    add(&mut visitor, "Ferritin").await;
    assert_eq!(
        visitor.find(Role::Combobox.named("Specimen")).chosen(),
        "Blood, serum"
    );
    visitor.choose("Priority", "Stat");
    visitor.choose("Specimen", "Blood, EDTA");
    visitor.choose("Diagnosis this order justifies", "Hypothyroidism (E03.9)");
    visitor.fill("Destination", " Testville Reference Lab ");
    // Whatever is pressed next, the choices stay. Enter in the field records nothing.
    visitor.press_enter("Destination").await;
    let recorded = practice.ordered(practice.tess, "LAB-FERRITIN").await;
    assert!(recorded.is_empty());
    visitor.press(button("Review and sign")).await;
    let rows = visitor
        .find(Role::Table.named("Orders drafted for Tess Patientsson"))
        .rows();
    assert_eq!(
        rows[0],
        [
            "Ferritin",
            "LAB-FERRITIN",
            "Stat",
            "Blood, EDTA",
            "E03.9",
            "Testville Reference Lab"
        ]
    );
    visitor.press(PEND).await;
    let order = practice
        .ordered(practice.tess, "LAB-FERRITIN")
        .await
        .remove(0);
    assert_eq!(
        (order.priority, order.status),
        (OrderPriority::Stat, Status::Pended)
    );
    assert_eq!(order.specimen_type_code.as_deref(), Some("Blood, EDTA"));
    assert_eq!(order.reason_codes, ["E03.9"]);
    assert_eq!(
        order.performing_lab_name.as_deref(),
        Some("Testville Reference Lab")
    );
}

#[tokio::test]
async fn nobody_is_said_to_do_an_order_before_somebody_has_typed_who() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[ECG]).await;
    // Spaces are no name.
    visitor.fill("Destination", "  ");
    visitor.press(button("Review and sign")).await;
    assert_eq!(reviewed(&visitor), "Not recorded");
    visitor.press(PEND).await;
    let order = practice.ordered(practice.tess, "PRC-ECG").await.remove(0);
    assert_eq!(order.performing_lab_name, None);
    // Another program is told nothing about it either. It is told whose code it is.
    let outside = openrunic_fhir::service_request(&order);
    assert_eq!(outside.get("performer"), None);
    let coding = json!([{
        "system": "https://openrunic.org/fhir/CodeSystem/order-catalogue", "code": "PRC-ECG",
    }]);
    assert_eq!(outside["code"]["coding"], coding);
}

#[tokio::test]
async fn a_destination_is_taken_over_for_the_next_order_of_the_same_kind() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[]).await;
    let goes_to = |visitor: &Visitor, order: &str| visitor.find(destination(order)).value();
    add(&mut visitor, "Ferritin").await;
    add(&mut visitor, "Thyroid panel").await;
    visitor.fill(destination("Order 1: Ferritin"), "Testville Reference Lab");
    // Nobody has said yet who does the procedures.
    visitor.press(button(ECG)).await;
    assert_eq!(goes_to(&visitor, "Order 3: ECG, 12-lead"), "");
    // An empty field is no answer, so the thyroid panel does not count.
    visitor.press(button("HbA1c")).await;
    assert_eq!(goes_to(&visitor, "Order 2: Thyroid panel"), "");
    assert_eq!(
        goes_to(&visitor, "Order 4: HbA1c"),
        "Testville Reference Lab"
    );
    // What was said last counts, and only for what comes after it.
    visitor.fill(destination("Order 4: HbA1c"), "Exampleton Hospital");
    visitor.press(button("Lipid panel")).await;
    assert_eq!(
        goes_to(&visitor, "Order 5: Lipid panel"),
        "Exampleton Hospital"
    );
    assert_eq!(
        goes_to(&visitor, "Order 1: Ferritin"),
        "Testville Reference Lab"
    );
}

#[tokio::test]
async fn a_destination_on_record_can_be_changed_and_not_emptied() {
    let practice = practice().await;
    let kept = "The destination of Ferritin is on record. It can be changed, but not emptied.";
    // It is from the time when the catalogue named a laboratory by itself, and called itself something else.
    let (pended, mut visitor) = practice
        .opened(json!({
            "performingLabName": "Cedar Reference Lab", "codeSystem": "http://example.invalid/fs/demo-orders",
        }))
        .await;
    visitor.press(button("Back to building")).await;
    let field = visitor.find(Role::TextBox.named("Destination"));
    assert_eq!(field.value(), "Cedar Reference Lab");
    // The API leaves alone what nobody mentions. So the page may not say that there is none.
    visitor.fill("Destination", "");
    visitor.press(PEND).await;
    assert_eq!(visitor.status(), 422);
    let field = visitor.find(Role::TextBox.named("Destination"));
    assert_eq!(field.mistake().as_deref(), Some(kept));
    visitor.press(SIGN).await;
    visitor.press(button("Sign and mark as sent")).await;
    assert_eq!(visitor.status(), 422);
    visitor.find(Role::Alert).says(kept);
    let there = practice.ferritin().await;
    assert_eq!(
        (there.status, there.performing_lab_name.as_deref()),
        (Status::Pended, Some("Cedar Reference Lab"))
    );
    visitor.press(button("Back to building")).await;
    visitor.fill("Destination", "Testville Reference Lab");
    visitor.press(SIGN).await;
    visitor.press(button("Sign and mark as sent")).await;
    visitor.sees("Marked as sent to Testville Reference Lab.");
    let there = practice.ferritin().await;
    assert_eq!(
        (there.status, there.performing_lab_name.as_deref()),
        (Status::Transmitted, Some("Testville Reference Lab"))
    );
    let changed = practice.api.took("PATCH", &path::order(pended)).json();
    assert_eq!(
        changed,
        json!({ "performingLabName": "Testville Reference Lab" })
    );
}

#[tokio::test]
async fn a_blank_destination_on_record_is_none() {
    let practice = practice().await;
    // The API takes it like that from another program.
    let (_, mut visitor) = practice.opened(json!({ "performingLabName": " " })).await;
    assert_eq!(reviewed(&visitor), "Not recorded");
    visitor.press(SIGN).await;
    visitor.press(button("Sign and mark as sent")).await;
    visitor.sees("Marked as sent, with no destination recorded.");
}

#[tokio::test]
async fn a_destination_that_nobody_could_record_is_said_at_the_field() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[ECG]).await;
    add(&mut visitor, "Ferritin").await;
    visitor.fill(destination("Order 2: Ferritin"), &"é".repeat(257));
    visitor.press(PEND).await;
    assert_eq!(visitor.status(), 422);
    // The one before it is recorded and has left the list.
    visitor.sees("Done: ECG, 12-lead. The rest is still in the draft.");
    let field = visitor.find(destination("Order 1: Ferritin"));
    assert_eq!(
        field.mistake().as_deref(),
        Some("The destination of Ferritin is too long. There is room for 256 characters.")
    );
    let ferritin = practice.ordered(practice.tess, "LAB-FERRITIN").await;
    assert!(ferritin.is_empty());
    let longest = "é".repeat(256);
    visitor.fill("Destination", &longest);
    visitor.press(PEND).await;
    visitor.sees("1 order pended");
    let there = practice.ferritin().await;
    assert_eq!(there.performing_lab_name, Some(longest));
}

/// What can be chosen as the reason of the only order on the list.
fn reasons(visitor: &Visitor) -> Vec<String> {
    let list = visitor.find(Role::Combobox.named("Diagnosis this order justifies"));
    list.all(Role::Option).iter().map(Element::name).collect()
}

#[tokio::test]
async fn every_problem_that_is_active_can_be_the_reason_and_stands_there_once() {
    let practice = practice().await;
    let again = json!({
        "patientId": practice.tess, "category": "PROBLEM_LIST_ITEM", "clinicalStatus": "ACTIVE",
        "verificationStatus": "CONFIRMED", "code": "I10", "codeSystem": "ICD10CM", "display": "Essential hypertension",
    });
    practice.demo.insert::<Condition>(&again).await.unwrap();
    // What came back is there, and what was ruled out is not, whatever its state says.
    for (display, code, state, certainty) in [
        ("Gout", "M10.9", "RECURRENCE", "CONFIRMED"),
        ("Pneumonia", "J18.9", "ACTIVE", "REFUTED"),
        ("Bronchitis", "J40", "RESOLVED", "CONFIRMED"),
    ] {
        let more = json!({
            "patientId": practice.tess, "category": "PROBLEM_LIST_ITEM", "clinicalStatus": state,
            "verificationStatus": certainty, "code": code, "codeSystem": "ICD10CM", "display": display,
            "recordedAt": "2020-01-05T09:00:00.000Z",
        });
        practice.demo.insert::<Condition>(&more).await.unwrap();
    }
    let visitor = practice.composer(&[ECG]).await;
    let expected = [
        "Not linked yet",
        "Migraine without aura (G43.009)",
        "Gout (M10.9)",
        "Essential hypertension (I10)",
        "Hypothyroidism (E03.9)",
        "Iron deficiency anaemia (D50.9)",
        "Unspecified asthma, uncomplicated (J45.909)",
        "Hyperlipidaemia, unspecified (E78.5)",
        "General adult medical examination (Z00.00)",
    ];
    assert_eq!(reasons(&visitor), expected);
}

/// Somebody has ordered it for a problem that is resolved by now, or that was never on the list.
#[tokio::test]
async fn a_reason_that_is_no_problem_of_the_patient_stays_with_its_order() {
    let practice = practice().await;
    let (_, mut visitor) = practice
        .opened(json!({ "reasonCodes": ["Z01.818", "D50.9"] }))
        .await;
    visitor.press(button("Back to building")).await;
    let list = visitor.find(Role::Combobox.named("Diagnosis this order justifies"));
    assert_eq!(list.chosen(), "Z01.818");
    assert!(reasons(&visitor).iter().all(|reason| !reason.is_empty()));
    visitor.press(SIGN).await;
    visitor.press(button("Sign and mark as sent")).await;
    visitor.sees("1 order signed");
    assert_eq!(practice.ferritin().await.reason_codes, ["Z01.818", "D50.9"]);
}

/// The page has room for one, and somebody has chosen the others as well.
#[tokio::test]
async fn another_first_reason_leaves_the_others_as_they_are() {
    for (chosen, expected) in [
        ("Hypothyroidism (E03.9)", vec!["E03.9", "I10"]),
        ("Not linked yet", vec!["I10"]),
    ] {
        let practice = practice().await;
        let reasons = json!({ "reasonCodes": ["D50.9", "I10"] });
        let (pended, mut visitor) = practice.opened(reasons).await;
        visitor.press(button("Back to building")).await;
        visitor.choose("Diagnosis this order justifies", chosen);
        visitor.press(PEND).await;
        let changed = practice.api.took("PATCH", &path::order(pended)).json();
        assert_eq!(changed, json!({ "reasonCodes": expected }));
        assert_eq!(practice.ferritin().await.reason_codes, expected);
    }
}

#[tokio::test]
async fn an_order_can_be_taken_off_the_list() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[ECG]).await;
    add(&mut visitor, "Ferritin").await;
    visitor.press(button("Remove ECG, 12-lead")).await;
    assert_eq!(drafted(&visitor), ["Ferritin LAB-FERRITIN"]);
    visitor.press(button("Remove Ferritin")).await;
    visitor.sees("Nothing drafted yet");
}

/// Whatever somebody chooses for an order while an answer is on its way belongs to the order, and not to the place where
/// its row stood.
#[tokio::test]
async fn an_order_keeps_its_row_when_one_above_it_is_taken_off_the_list() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[ECG, "Lipid panel"]).await;
    add(&mut visitor, "Ferritin").await;
    // The row, and everything that can be chosen in it.
    let rows = |visitor: &Visitor| -> Vec<Vec<String>> {
        let list = visitor.find(Role::List.named("Drafted orders"));
        let rows = list.all(Role::ListItem).into_iter();
        rows.map(|row| {
            let fields = row.all(Role::Combobox);
            assert!(!fields.is_empty());
            let all = [row].into_iter().chain(fields);
            all.map(|one| one.attribute("id").unwrap().to_owned())
                .collect()
        })
        .collect()
    };
    let before = rows(&visitor);
    assert_eq!(before.len(), 3);
    visitor.press(button("Remove ECG, 12-lead")).await;
    assert_eq!(rows(&visitor), before[1..]);
}

#[tokio::test]
async fn signing_is_asked_about_and_sends_the_orders() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[ECG]).await;
    add(&mut visitor, "Ferritin").await;
    visitor.fill(destination("Order 2: Ferritin"), "Testville Reference Lab");
    visitor.press(button("Sign 2 orders")).await;
    let question = visitor.find(Role::Dialog.named("Sign these orders"));
    question.says("Signing marks 2 orders for Tess Patientsson as sent.");
    // "2 orders" is nothing that somebody could check.
    question.says("ECG, 12-lead, routine, no destination recorded");
    question.says("Ferritin, routine, to Testville Reference Lab");
    assert!(practice.ordered(practice.tess, "PRC-ECG").await.is_empty());
    visitor.press(button("Sign and mark as sent")).await;
    assert_eq!(
        visitor.address(),
        format!("/orders/new?patient={}", practice.tess)
    );
    visitor.sees("2 orders signed");
    // The laboratory did not get both of them.
    visitor.sees(
        "Marked as sent to Testville Reference Lab. No destination is recorded for ECG, 12-lead. openrunic does not \
         send orders itself",
    );
    visitor.sees("Nothing drafted yet");
    let mut numbers = Vec::new();
    for code in ["PRC-ECG", "LAB-FERRITIN"] {
        let orders = practice.ordered(practice.tess, code).await;
        assert_eq!((orders.len(), orders[0].status), (1, Status::Transmitted));
        assert_eq!(orders[0].ordered_by_id, practice.adaeze);
        numbers.extend(orders[0].requisition_number.clone());
    }
    assert!(
        numbers
            .iter()
            .all(|number| number.starts_with("REQ-") && number.len() == 16),
        "{numbers:?}"
    );
    assert_ne!(numbers[0], numbers[1]);
}

#[tokio::test]
async fn after_signing_every_destination_is_named_once() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[ECG]).await;
    visitor.fill("Destination", "Our own nurse");
    add(&mut visitor, "Ferritin").await;
    visitor.fill(destination("Order 2: Ferritin"), "Testville Reference Lab");
    add(&mut visitor, "Thyroid ultrasound").await;
    visitor.fill(
        destination("Order 3: Thyroid ultrasound"),
        "Testville Reference Lab",
    );
    visitor.press(SIGN).await;
    visitor.press(button("Sign and mark as sent")).await;
    visitor.sees("3 orders signed");
    visitor.sees(
        "Marked as sent to Our own nurse and Testville Reference Lab. openrunic does not send orders itself",
    );
}

#[tokio::test]
async fn the_page_says_which_of_the_two_steps_somebody_is_at() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[ECG]).await;
    let current = |visitor: &Visitor| {
        let items = visitor.all(Role::ListItem).into_iter();
        let is_current = |item: &Element| item.attribute("aria-current") == Some("step");
        let current = items.filter(is_current).map(|item| item.text());
        current.collect::<Vec<_>>()
    };
    assert_eq!(current(&visitor), ["1. Build the order"]);
    visitor.press(button("Review and sign")).await;
    assert_eq!(current(&visitor), ["2. Review and sign"]);
}

#[tokio::test]
async fn whoever_goes_back_from_the_question_still_has_the_list() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[ECG]).await;
    visitor.press(button("Sign 1 order")).await;
    visitor.press(button("Keep editing")).await;
    visitor.finds_no(Role::Dialog);
    visitor.find(Role::Heading.named("Review 1 order"));
    visitor.press(button("Back to building")).await;
    assert_eq!(drafted(&visitor), ["ECG, 12-lead PRC-ECG"]);
    assert!(practice.ordered(practice.tess, "PRC-ECG").await.is_empty());
}

#[tokio::test]
async fn pending_asks_nothing_because_it_can_be_taken_back() {
    let practice = practice().await;
    // It works from both steps, and also for an order that nobody could sign yet.
    for (steps, name) in [(vec![], "INR"), (vec!["Review and sign"], "Ferritin")] {
        let mut visitor = practice.composer(&[]).await;
        add(&mut visitor, name).await;
        for step in steps {
            visitor.press(button(step)).await;
        }
        visitor.press(PEND).await;
        visitor.sees("1 order pended");
        visitor
            .sees("They stay unsigned on the orders page, under Pended, until someone signs them.");
        let code = format!("LAB-{}", name.to_uppercase());
        let orders = practice.ordered(practice.tess, &code).await;
        assert_eq!((orders.len(), orders[0].status), (1, Status::Pended));
    }
}

#[tokio::test]
async fn an_order_without_a_diagnosis_is_named_and_not_signed() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[]).await;
    add(&mut visitor, "INR").await;
    visitor.sees("Needs a diagnosis");
    visitor.press(button("Review and sign")).await;
    let rows = visitor
        .find(Role::Table.named("Orders drafted for Tess Patientsson"))
        .rows();
    assert_eq!(rows[0][4], "Needs a diagnosis");
    // The button is never dead without a word. It says what is missing, and that is where somebody lands.
    visitor.press(SIGN).await;
    assert_eq!(visitor.status(), 422);
    let missing = visitor.find(Role::Alert);
    missing.says("Before signing");
    missing.says("INR has no diagnosis linked.");
    visitor.finds_no(Role::Dialog);
    assert!(practice.ordered(practice.tess, "LAB-INR").await.is_empty());
}

/// The list with one order, as a browser sends it when somebody signs.
fn signed(number: Uuid) -> Value {
    json!({
        "stage": "review", "step": "confirm",
        "lines.0.number": number, "lines.0.code": "PRC-ECG", "lines.0.system": "http://openrunic.dev/codes",
        "lines.0.name": ECG, "lines.0.category": "PROCEDURE", "lines.0.destination": "Cedar Clinic, in-house",
        "lines.0.priority": "ROUTINE", "lines.0.specimen": "", "lines.0.diagnosis": "I10",
        "lines.0.cleared": "false",
    })
}

#[tokio::test]
async fn a_list_from_before_the_destination_was_typed_still_opens() {
    let practice = practice().await;
    let there = format!("/orders/new?patient={}", practice.tess);
    let mut visitor = practice.clinician(&there).await;
    // It was on a screen, or kept for whoever had to sign in again, and says how soon the result comes.
    let mut form = signed(Uuid::now_v7());
    form["lines.0.system"] = json!("http://example.invalid/fs/demo-orders");
    form["lines.0.turnaround"] = json!("Same visit");
    form["step"] = json!("build");
    let page = types(&mut visitor, &there, &form).await;
    assert_eq!(page.status(), 200);
    let page = String::from_utf8(page.into_body()).unwrap();
    // Nobody has typed that name, and now somebody can take it away.
    assert!(page.contains(r#"value="Cedar Clinic, in-house""#));
    assert!(!page.contains("Same visit"));
    form["step"] = json!("pend");
    assert_eq!(types(&mut visitor, &there, &form).await.status(), 303);
    let order = practice.ordered(practice.tess, "PRC-ECG").await.remove(0);
    assert_eq!(order.status, Status::Pended);
}

#[tokio::test]
async fn a_list_that_is_sent_twice_is_ordered_once() {
    let practice = practice().await;
    let there = format!("/orders/new?patient={}", practice.tess);
    let mut visitor = practice.clinician(&there).await;
    let form = signed(Uuid::now_v7());
    for _ in 0..2 {
        // Nobody has heard the answer to the first one, so it is pressed again.
        assert_eq!(types(&mut visitor, &there, &form).await.status(), 303);
    }
    let orders = practice.ordered(practice.tess, "PRC-ECG").await;
    assert_eq!((orders.len(), orders[0].status), (1, Status::Transmitted));
}

#[tokio::test]
async fn the_same_order_twice_on_a_list_is_there_twice_however_often_the_list_is_sent() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[ECG, ECG]).await;
    visitor.press(SIGN).await;
    visitor.press_twice(button("Sign and mark as sent")).await;
    // Neither of the two is a reason to warn about the other.
    visitor.sees("2 orders signed");
    let orders = practice.ordered(practice.tess, "PRC-ECG").await;
    assert_eq!(orders.len(), 2);
}

#[tokio::test]
async fn nothing_is_signed_for_somebody_whose_name_did_not_come() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[ECG]).await;
    practice
        .api
        .is_silent("GET", &format!("/bff/v0/patients/{}", practice.tess));
    visitor.press(SIGN).await;
    assert_eq!(visitor.status(), 422);
    visitor.finds_no(Role::Dialog);
    visitor.sees("so nobody can see who these orders are for");
    // Nothing was sent anywhere, so nobody has to look whether it was.
    visitor.does_not_see("not certain");
    let others = practice.others(2, 250).await;
    practice.api.answers("GET", "/bff/v0/patients", &others);
    visitor.press(button("Back to building")).await;
    // A list without the patient would show the first one in it, and that is somebody else.
    let ordering_for = visitor.find(Role::Combobox.named("Ordering for"));
    assert_eq!(ordering_for.chosen(), "Name not available");
}

#[tokio::test]
async fn an_order_that_only_got_recorded_goes_on_from_there_the_second_time() {
    for status in ["PENDED", "SIGNED"] {
        let practice = practice().await;
        let there = format!("/orders/new?patient={}", practice.tess);
        let mut visitor = practice.clinician(&there).await;
        let number = Uuid::now_v7();
        let requisition = format!("REQ-{}", number.simple().to_string()[20..].to_uppercase());
        // The API went away after this much of the first attempt.
        let first = json!({
            "code": "PRC-ECG", "display": ECG, "status": status, "requisitionNumber": requisition,
            "category": "PROCEDURE", "performingLabName": "Cedar Clinic, in-house", "reasonCodes": ["I10"],
        });
        let first = practice.order(first).await;
        assert_eq!(
            types(&mut visitor, &there, &signed(number)).await.status(),
            303,
            "{status}"
        );
        let orders = practice.ordered(practice.tess, "PRC-ECG").await;
        assert_eq!((orders.len(), orders[0].id), (1, first));
        assert_eq!(orders[0].status, Status::Transmitted);
    }
}

#[tokio::test]
async fn what_went_through_leaves_the_list_and_the_rest_stays() {
    let practice = practice().await;
    let pended = practice
        .order(json!({ "code": "LAB-CREAT", "display": "Creatinine", "reasonCodes": ["I10"] }))
        .await;
    let there = format!("/orders/new?patient={}&order={pended}", practice.tess);
    let mut visitor = practice.clinician(&there).await;
    visitor.press(button("Back to building")).await;
    visitor.press(button(ECG)).await;
    visitor.press(button("Sign 2 orders")).await;
    let refusal = json!({ "type": "about:blank", "title": "Unavailable", "status": 503 });
    practice.api.says("POST", "/bff/v0/orders", 503, &refusal);
    visitor.press(button("Sign and mark as sent")).await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("Not every order went through");
    visitor.sees("Done: Creatinine. The rest is still in the draft.");
    let rows = visitor
        .find(Role::Table.named("Orders drafted for Tess Patientsson"))
        .rows();
    assert_eq!((rows.len(), rows[0][0].as_str()), (1, ECG));
    assert_eq!(
        practice.ordered(practice.tess, "LAB-CREAT").await[0].status,
        Status::Transmitted
    );
}

#[tokio::test]
async fn a_pended_order_is_signed_and_not_ordered_again() {
    let practice = practice().await;
    let pended = practice
        .order(json!({ "reasonCodes": ["D50.9", "E03.9"], "specimenTypeCode": "Blood, serum" }))
        .await;
    let mut visitor = practice.clinician("/orders?status=PENDED").await;
    visitor.press("Sign Ferritin").await;
    visitor.find(Role::Heading.named("Review 1 order"));
    // An order that is on the list is no reason to warn about itself.
    visitor.does_not_see("is still open");
    visitor.press(button("Back to building")).await;
    visitor.choose("Priority", "Urgent");
    visitor.press(button("Sign 1 order")).await;
    visitor.press(button("Sign and mark as sent")).await;
    assert_eq!(visitor.address(), "/orders");
    visitor.sees("1 order signed");
    let orders = practice.ordered(practice.tess, "LAB-FERRITIN").await;
    assert_eq!((orders.len(), orders[0].id), (1, pended));
    assert_eq!(
        (orders[0].status, orders[0].priority),
        (Status::Transmitted, OrderPriority::Urgent)
    );
    // The second diagnosis was chosen by somebody as well, and the page only shows the first.
    assert_eq!(orders[0].reason_codes, ["D50.9", "E03.9"]);
    let changed = practice
        .api
        .took("PATCH", &format!("/bff/v0/orders/{pended}"))
        .json();
    assert_eq!(changed, json!({ "priority": "URGENT" }));
}

impl Practice {
    /// An order that waits for its signature, and the page where somebody has just opened it to sign it.
    async fn opened(&self, different: Value) -> (Uuid, Visitor) {
        let mut row = json!({ "reasonCodes": ["D50.9"], "specimenTypeCode": "Blood, serum" });
        let different = different.as_object().unwrap().clone();
        row.as_object_mut().unwrap().extend(different);
        let pended = self.order(row).await;
        let mut visitor = self.clinician("/orders?status=PENDED").await;
        visitor.press("Sign Ferritin").await;
        (pended, visitor)
    }

    /// What a colleague does with an order meanwhile.
    async fn colleague(&self, step: &str) {
        let colleague = self.demo.signed_in_as("clinician");
        assert_eq!(colleague.post(step, &json!({})).await.status, 200);
    }

    /// The only ferritin there is, as it is in the ledger.
    async fn ferritin(&self) -> ServiceRequest {
        let mut orders = self.ordered(self.tess, "LAB-FERRITIN").await;
        assert_eq!(orders.len(), 1);
        orders.remove(0)
    }
}

#[tokio::test]
async fn an_order_that_somebody_else_has_decided_about_is_not_said_to_be_as_it_is_here() {
    // What a colleague does, what is pressed then, and what the ledger says.
    type Step = fn(Uuid) -> String;
    for (step, changes, press, word, status) in [
        (
            path::sign_order as Step,
            true,
            "Sign and mark as sent",
            "signed",
            Status::Signed,
        ),
        (path::sign_order, false, PEND, "signed", Status::Signed),
        (
            path::cancel_order,
            false,
            "Sign and mark as sent",
            "cancelled",
            Status::Cancelled,
        ),
        (
            path::cancel_order,
            true,
            PEND,
            "cancelled",
            Status::Cancelled,
        ),
    ] {
        let practice = practice().await;
        let (pended, mut visitor) = practice.opened(json!({})).await;
        if changes {
            visitor.press(button("Back to building")).await;
            visitor.choose("Priority", "Urgent");
        }
        if press == "Sign and mark as sent" {
            visitor.press(SIGN).await;
        }
        practice.colleague(&step(pended)).await;
        match press {
            PEND => visitor.press(PEND).await,
            press => visitor.press(button(press)).await,
        };
        assert_eq!(visitor.status(), 422);
        let refusal = visitor.find(Role::Alert);
        refusal.says(&format!(
            "Ferritin is {word} by now, so it was taken off this list."
        ));
        refusal.says("Nothing was recorded for it just now.");
        visitor.does_not_see("order pended");
        visitor.does_not_see("order signed");
        assert!(drafted(&visitor).is_empty());
        let there = practice.ferritin().await;
        assert_eq!(
            (there.status, there.priority),
            (status, OrderPriority::Routine)
        );
    }
}

#[tokio::test]
async fn an_order_that_got_signed_but_not_sent_is_sent_the_second_time() {
    // Nobody knows whether it was a colleague or the first attempt, and it says the same.
    let practice = practice().await;
    let (pended, mut visitor) = practice.opened(json!({})).await;
    visitor.press(SIGN).await;
    practice.colleague(&path::sign_order(pended)).await;
    visitor.press(button("Sign and mark as sent")).await;
    visitor.sees("1 order signed");
    assert_eq!(practice.ferritin().await.status, Status::Transmitted);
}

#[tokio::test]
async fn an_order_that_somebody_has_changed_is_looked_at_again_before_it_is_signed() {
    let changed = "Somebody has changed Ferritin since you opened it.";
    for (change, priority) in [
        (json!({ "priority": "STAT" }), "Stat"),
        (json!({ "note": "Fasting since midnight" }), "Routine"),
        (
            json!({ "performingLabName": "Testville Reference Lab" }),
            "Routine",
        ),
        (json!({ "reasonCodes": ["E03.9"] }), "Routine"),
        (json!({ "specimenTypeCode": "Blood, EDTA" }), "Routine"),
    ] {
        let practice = practice().await;
        let (pended, mut visitor) = practice.opened(json!({})).await;
        visitor.press(SIGN).await;
        let colleague = practice.demo.signed_in_as("clinician");
        let address = path::order(pended);
        assert_eq!(colleague.patch(&address, &change).await.status, 200);
        visitor.press(button("Sign and mark as sent")).await;
        assert_eq!(visitor.status(), 422, "{change}");
        visitor.find(Role::Alert).says(changed);
        assert_eq!(practice.ferritin().await.status, Status::Pended);
        // It says what it says now, and that is what is signed.
        let table = visitor.find(Role::Table.named("Orders drafted for Tess Patientsson"));
        let row = table.rows().remove(0);
        assert_eq!(row[2], priority, "{row:?}");
        let (_, value) = change.as_object().unwrap().iter().next().unwrap();
        let value = value.get(0).unwrap_or(value).as_str().unwrap();
        assert!(value == "STAT" || row.concat().contains(value), "{row:?}");
        visitor.press(SIGN).await;
        visitor.press(button("Sign and mark as sent")).await;
        visitor.sees("1 order signed");
        assert_eq!(practice.ferritin().await.status, Status::Transmitted);
    }
    // A change of something that is not on the page is nothing to look at again.
    let practice = practice().await;
    let (pended, mut visitor) = practice.opened(json!({})).await;
    visitor.press(SIGN).await;
    let colleague = practice.demo.signed_in_as("clinician");
    let elsewhere = json!({ "scheduledFor": "2026-08-14T08:00:00.000Z" });
    let answer = colleague.patch(&path::order(pended), &elsewhere).await;
    assert_eq!(answer.status, 200);
    visitor.press(button("Sign and mark as sent")).await;
    visitor.sees("1 order signed");
}

#[tokio::test]
async fn whoever_changed_an_order_here_is_not_told_that_somebody_else_did() {
    let practice = practice().await;
    let (pended, mut visitor) = practice.opened(json!({})).await;
    visitor.press(button("Back to building")).await;
    visitor.choose("Priority", "Urgent");
    visitor.press(SIGN).await;
    // The change arrives, and the signature does not.
    let nothing = json!({});
    practice
        .api
        .answers_once("POST", &path::sign_order(pended), &nothing);
    visitor.press(button("Sign and mark as sent")).await;
    assert_eq!(visitor.status(), 422);
    let there = practice.ferritin().await;
    assert_eq!(
        (there.status, there.priority),
        (Status::Pended, OrderPriority::Urgent)
    );
    visitor.press(button("Back to building")).await;
    visitor.choose("Priority", "Routine");
    visitor.press(SIGN).await;
    visitor.press(button("Sign and mark as sent")).await;
    visitor.does_not_see("Somebody has changed");
    visitor.sees("1 order signed");
    let there = practice.ferritin().await;
    assert_eq!(
        (there.status, there.priority),
        (Status::Transmitted, OrderPriority::Routine)
    );
}

#[tokio::test]
async fn an_order_that_somebody_else_has_signed_is_not_offered_again() {
    let practice = practice().await;
    let signed = practice.order(json!({ "status": "SIGNED" })).await;
    let visitor = practice
        .clinician(&format!("/orders/new?order={signed}"))
        .await;
    visitor.sees("This order is not waiting for a signature");
    visitor.sees("It is signed by now. The ledger has it.");
    assert!(drafted(&visitor).is_empty());
    let mut visitor = visitor;
    visitor
        .open(&format!("/orders/new?order={}", Uuid::now_v7()))
        .await;
    assert_eq!(visitor.status(), 404);
}

#[tokio::test]
async fn another_patient_means_another_list() {
    let practice = practice().await;
    let quinta = practice.demo.id_of::<Patient>("mrn", "OR-101088").await;
    let quinta = quinta.unwrap();
    let before = practice.ordered(quinta, "PRC-ECG").await;
    let mut visitor = practice.composer(&[ECG]).await;
    visitor.choose("Ordering for", "Examplebury, Quinta (OR-101088)");
    visitor.press(button("Continue")).await;
    visitor.sees("Draft cleared");
    visitor.sees("Orders belong to one chart, so switching patients starts a new draft.");
    visitor.sees("Nothing drafted yet");
    visitor.press(button(ECG)).await;
    // It is news once, and does not come back when the page is loaded again.
    visitor.does_not_see("Draft cleared");
    assert_eq!(visitor.address(), format!("/orders/new?patient={quinta}"));
    visitor.press(PEND).await;
    assert!(practice.ordered(practice.tess, "PRC-ECG").await.is_empty());
    let after = practice.ordered(quinta, "PRC-ECG").await;
    assert_eq!(after.len(), before.len() + 1);
}

#[tokio::test]
async fn whoever_may_not_order_is_told_before_they_write_anything() {
    let practice = practice().await;
    let there = format!("/orders/new?patient={}", practice.tess);
    for role in ["front-desk", "read-only"] {
        let mut visitor = practice.signed_in(role, &there).await;
        assert_eq!(visitor.status(), 403, "{role}");
        visitor.sees("new orders");
        visitor.finds_no(button("Sign orders"));
        // Whatever the page offers, nothing is recorded in their name.
        for step in ["pend", "confirm"] {
            let mut form = signed(Uuid::now_v7());
            form["step"] = step.into();
            let answer = types(&mut visitor, &there, &form).await;
            assert!(
                [403, 422].contains(&answer.status().as_u16()),
                "{role} {step} {}",
                answer.status()
            );
        }
    }
    assert!(practice.ordered(practice.tess, "PRC-ECG").await.is_empty());
}

#[tokio::test]
async fn nobody_is_told_that_they_may_not_when_nobody_could_be_asked() {
    let practice = practice().await;
    practice.api.is_silent("GET", "/bff/v0/me");
    let mut visitor = practice.composer(&[ECG]).await;
    assert_eq!(drafted(&visitor).len(), 1);
    visitor.press(button("Sign 1 order")).await;
    visitor.press(button("Sign and mark as sent")).await;
    // It cannot be recorded without a name, so it stays on the page.
    assert_eq!(visitor.status(), 422);
    visitor.find(Role::Heading.named("Review 1 order"));
    assert!(practice.ordered(practice.tess, "PRC-ECG").await.is_empty());
}

#[tokio::test]
async fn what_does_not_come_is_said_and_the_list_stays() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[ECG]).await;
    for (path, subject) in [
        ("/bff/v0/problems", "the problem list"),
        ("/bff/v0/orders", "the earlier orders"),
        ("/bff/v0/patients", "the patient list"),
    ] {
        practice.api.is_silent("GET", path);
        visitor.press(button("Search")).await;
        visitor.sees(subject);
        assert_eq!(drafted(&visitor), ["ECG, 12-lead PRC-ECG"]);
    }
    // Nobody can say whether it was ordered before, so nobody is even asked whether to sign it.
    visitor.press(button("Sign 1 order")).await;
    assert_eq!(visitor.status(), 422);
    visitor.finds_no(Role::Dialog);
    visitor.sees("so nobody can say whether the same was ordered before");
    visitor.does_not_see("not certain");
    assert!(practice.ordered(practice.tess, "PRC-ECG").await.is_empty());
}

#[tokio::test]
async fn a_practice_without_patients_has_one_thing_to_do_first() {
    let api = StandIn::start().await;
    let nobody = json!({ "page": 1, "pageSize": 100, "total": 0, "totalPages": 0 });
    api.answers(
        "GET",
        "/bff/v0/patients",
        &json!({ "data": [], "page": nobody }),
    );
    let server = Server::new(testing::app(openrunic_web_encounter::pages()), &api);
    let mut visitor = server.signed_in("clinician");
    visitor.open("/orders/new").await;
    visitor.sees("No patients to order for");
    visitor.sees("Register a patient first; orders always belong to one chart.");
    assert_eq!(
        visitor.find("Go to patients").attribute("href"),
        Some("/patients")
    );
}

#[tokio::test]
async fn a_patient_who_is_not_in_the_first_hundred_can_be_found() {
    let practice = practice().await;
    let few = practice.others(2, 250).await;
    practice.api.answers("GET", "/bff/v0/patients", &few);
    let mut visitor = practice.composer(&[ECG]).await;
    visitor.sees("2 of 250 patients are in the list. A name or a record number finds the others.");
    // Whoever is chosen is in the list, whether they are among the first or not.
    assert_eq!(
        visitor.find(Role::Combobox.named("Ordering for")).chosen(),
        "Patientsson, Tess (OR-100482)"
    );
    visitor.fill("Find a patient", "Exampla");
    visitor.press_enter("Find a patient").await;
    let asked = practice.api.asked();
    let last = asked
        .iter()
        .rfind(|asked| asked.address.starts_with("/bff/v0/patients?"))
        .unwrap();
    assert_eq!(
        last.address,
        "/bff/v0/patients?page=1&pageSize=100&q=Exampla&active=true&sort=familyName&order=asc"
    );
    // It is the name of somebody, so it is not in the address of the page.
    assert!(!visitor.address().contains("Exampla"));
    for (found, words) in [
        (2, "2 patients were found."),
        (1, "1 patient was found."),
        (0, "Nobody was found."),
    ] {
        let few = practice.others(found, u32::try_from(found).unwrap()).await;
        practice.api.answers("GET", "/bff/v0/patients", &few);
        visitor.press_enter("Find a patient").await;
        visitor.sees(words);
    }
    // That a list was cleared is news once, and does not come back when the page is loaded again.
    practice.api.answers("GET", "/bff/v0/patients", &few);
    let whole = format!("/orders/new?patient={}", practice.tess);
    visitor.open(&format!("{whole}&cleared=true")).await;
    visitor.sees("Draft cleared");
    visitor.press_enter("Find a patient").await;
    assert_eq!(visitor.address(), whole);
}

#[tokio::test]
async fn an_empty_list_has_nothing_to_sign() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[]).await;
    visitor.press(button("Sign orders")).await;
    visitor.finds_no(Role::Dialog);
    visitor
        .sees("The draft is empty. Go back and add an order from the favourites or the catalogue.");
    visitor.finds_no(Role::Table);
    for command in [
        "Pend the draft orders",
        "Sign the draft orders",
        "Review the draft orders",
    ] {
        visitor.press(Role::Option.named(command)).await;
        assert_eq!(visitor.status(), 200, "{command}");
        visitor.finds_no(Role::Dialog);
        visitor.does_not_see("pended");
    }
}

#[tokio::test]
async fn everything_can_be_done_from_the_palette() {
    let practice = practice().await;
    let mut visitor = practice.composer(&[]).await;
    assert_eq!(
        visitor.find(search_command()).attribute("href"),
        Some("#composer-search")
    );
    visitor
        .press(Role::Option.named("Order ECG, 12-lead"))
        .await;
    assert_eq!(drafted(&visitor), ["ECG, 12-lead PRC-ECG"]);
    visitor
        .press(Role::Option.named("Review the draft orders"))
        .await;
    visitor.find(Role::Heading.named("Review 1 order"));
    // The catalogue is not on this page, so the same command leads back to it.
    visitor.press(search_command()).await;
    visitor.find(Role::Combobox.named("Search the order catalogue"));
    visitor.press(SIGN).await;
    visitor.find(Role::Dialog.named("Sign these orders"));
    visitor.press(button("Keep editing")).await;
    visitor.press(PEND).await;
    visitor.sees("1 order pended");
}
