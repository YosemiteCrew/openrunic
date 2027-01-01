//! The places where the practice sees patients.

use openrunic_api_platform::path;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::practice::Facility;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Practice, names, practice, sends};

const FACILITIES: &str = "/admin/facilities";
const NEW: &str = "/admin/facilities/new";

fn address(facility: Uuid) -> String {
    format!("{FACILITIES}/{facility}")
}

/// The names on the cards, in their order.
fn cards(visitor: &Visitor) -> Vec<String> {
    let headings = names(visitor, Role::Heading).into_iter();
    headings.filter(|name| name != "Facilities").collect()
}

/// The card of one facility, as it is read.
fn card(visitor: &Visitor, name: &str) -> String {
    let items = visitor.all(Role::ListItem).into_iter();
    let mut items = items
        .map(|item| item.text())
        .filter(|text| text.starts_with(name));
    items
        .next()
        .unwrap_or_else(|| panic!("there is no card for {name}"))
}

/// Changes a facility behind the back of whoever has it open.
async fn changes(practice: &Practice, facility: Uuid, change: Value) {
    let open = practice.demo.open().await.unwrap();
    let this = Filter::default().is("id", facility);
    open.update::<Facility>(&this, &change).await.unwrap();
    open.commit().await.unwrap();
}

#[tokio::test]
async fn the_active_facilities_are_listed_with_their_billing_attributes() {
    let practice = practice().await;
    let visitor = practice.admin(FACILITIES).await;
    assert_eq!(
        cards(&visitor),
        [
            "Birchwood Annex",
            "Cedar Clinic",
            "Riverbend Annex",
            "Springfield Main Clinic"
        ]
    );
    let cedar = card(&visitor, "Cedar Clinic");
    for text in [
        "Active",
        "18 Cedar Row, Cedar Falls, IA 50613",
        "POS 11",
        "Office",
    ] {
        assert!(cedar.contains(text), "{cedar}");
    }
}

#[tokio::test]
async fn facilities_that_are_closed_are_kept_and_shown_when_somebody_asks() {
    let practice = practice().await;
    let mut visitor = practice.admin(FACILITIES).await;
    visitor.does_not_see("Rune Street Rooms");
    visitor.tick("Show inactive");
    visitor.press("Apply the filters").await;
    assert_eq!(visitor.address(), "/admin/facilities?inactive=true");
    assert!(visitor.find("Show inactive").is_on());
    let rune = card(&visitor, "Rune Street Rooms");
    for text in ["Inactive", "POS 02", "Telehealth"] {
        assert!(rune.contains(text), "{rune}");
    }
    visitor.press("Edit Rune Street Rooms").await;
    visitor
        .find(Role::Dialog.named("Rune Street Rooms"))
        .says("Inactive");
    visitor.press("Cancel").await;
    assert_eq!(visitor.address(), "/admin/facilities?inactive=true");
}

#[tokio::test]
async fn both_views_are_commands_and_the_main_facility_is_where_somebody_works() {
    let practice = practice().await;
    let mut visitor = practice.admin(FACILITIES).await;
    for _ in 0..2 {
        visitor
            .press(Role::Option.named("Open the main facility"))
            .await;
        visitor.find(Role::Dialog.named("Cedar Clinic"));
        visitor.press("Cancel").await;
    }
    visitor
        .press(Role::Option.named("Show inactive facilities"))
        .await;
    visitor.sees("Rune Street Rooms");
    // Whoever looks at the closed ones as well still does when they come back.
    visitor
        .press(Role::Option.named("Open the main facility"))
        .await;
    visitor.press("Cancel").await;
    assert_eq!(visitor.address(), "/admin/facilities?inactive=true");
}

#[tokio::test]
async fn a_facility_opens_with_everything_on_record_about_it() {
    let practice = practice().await;
    let mut visitor = practice.admin(FACILITIES).await;
    visitor.press("Edit Cedar Clinic").await;
    let dialog = visitor.find(Role::Dialog.named("Cedar Clinic"));
    dialog.says("What is on record about this place");
    dialog.says("Identity and billing");
    for (field, value) in [
        ("Facility name", "Cedar Clinic"),
        ("Phone", "+1 555 0142 000"),
        ("Facility NPI", "9999999979"),
        ("Street", "18 Cedar Row"),
        ("Suite or floor", ""),
        ("City", "Cedar Falls"),
        ("State", "IA"),
        ("ZIP code", "50613"),
        ("Time zone", "UTC"),
    ] {
        assert_eq!(visitor.find(field).value(), value, "{field}");
    }
    assert_eq!(visitor.find("Place of service").chosen(), "11 - Office");
    // It is printed, and the API does not change it any more.
    visitor.finds_no("Short code");
}

#[tokio::test]
async fn what_somebody_corrects_is_saved_and_said() {
    let practice = practice().await;
    let cedar = practice.facility("Cedar Clinic").await;
    let mut visitor = practice.admin(&address(cedar.id)).await;
    visitor.fill("Phone", "+1 555 0142 001");
    visitor.choose("Place of service", "19 - Off-campus outpatient");
    visitor.fill("Suite or floor", "Floor 2");
    visitor.press("Save facility").await;
    assert_eq!(visitor.address(), FACILITIES);
    visitor.sees("Cedar Clinic was saved");
    let saved = practice.facility("Cedar Clinic").await;
    assert_eq!(saved.phone.as_deref(), Some("+1 555 0142 001"));
    assert_eq!(saved.pos_code.as_deref(), Some("19"));
    assert_eq!(saved.address_line2.as_deref(), Some("Floor 2"));
    // Everything else is as it was.
    assert_eq!(
        (saved.name, saved.npi, saved.city),
        (cedar.name, cedar.npi, cedar.city)
    );
    assert!(saved.active);
}

/// Two people have the same form open. Whoever is second sees what the first one has saved, keeps what they have typed,
/// and decides.
#[tokio::test]
async fn a_facility_that_somebody_else_has_changed_is_not_written_over() {
    let practice = practice().await;
    let cedar = practice.facility("Cedar Clinic").await;
    let mut visitor = practice.admin(&address(cedar.id)).await;
    changes(&practice, cedar.id, json!({ "phone": "+1 555 0142 777" })).await;
    visitor.fill("Phone", "+1 555 0142 001");
    visitor.press("Save facility").await;

    assert_eq!(visitor.status(), 422);
    visitor.sees("Somebody else changed this in the meantime");
    let phone = visitor.find("Phone");
    assert_eq!(phone.value(), "+1 555 0142 001");
    assert_eq!(phone.description(), "Saved now: +1 555 0142 777");
    assert_eq!(visitor.find("City").description(), "");
    let kept = practice.facility("Cedar Clinic").await;
    assert_eq!(kept.phone.as_deref(), Some("+1 555 0142 777"));

    visitor.press("Save facility").await;
    visitor.sees("Cedar Clinic was saved");
    let saved = practice.facility("Cedar Clinic").await;
    assert_eq!(saved.phone.as_deref(), Some("+1 555 0142 001"));
}

/// The form of whoever comes second still says what was there before, also in the fields that they have not touched.
#[tokio::test]
async fn whoever_comes_second_saves_only_what_they_have_typed() {
    let practice = practice().await;
    let cedar = practice.facility("Cedar Clinic").await;
    let mut visitor = practice.admin(&address(cedar.id)).await;
    let theirs = json!({ "phone": "+1 555 0142 777", "city": "Placeholder Falls" });
    changes(&practice, cedar.id, theirs).await;
    visitor.fill("Facility NPI", "1999999992");
    visitor.press("Save facility").await;

    visitor.sees("Somebody else changed this in the meantime");
    assert_eq!(visitor.find("Phone").value(), "+1 555 0142 777");
    assert_eq!(visitor.find("Phone").description(), "");
    assert_eq!(visitor.find("Facility NPI").value(), "1999999992");
    visitor.press("Save facility").await;
    visitor.sees("Cedar Clinic was saved");
    let saved = practice.facility("Cedar Clinic").await;
    let saved = (saved.phone, saved.city, saved.npi);
    let expected = ["+1 555 0142 777", "Placeholder Falls", "1999999992"];
    let expected = expected.map(|value| Some(value.to_owned()));
    let [phone, city, npi] = expected;
    assert_eq!(saved, (phone, city, npi));
}

/// The answer got lost, and the change was saved all the same. Whoever tries again must not read that somebody else was
/// faster: it was they themselves.
#[tokio::test]
async fn a_change_whose_answer_got_lost_can_be_sent_again() {
    let practice = practice().await;
    let cedar = practice.facility("Cedar Clinic").await;
    let mut visitor = practice.admin(&address(cedar.id)).await;
    visitor.fill("Phone", "+1 555 0142 001");
    practice.api.is_silent("PATCH", &path::facility(cedar.id));
    visitor.press("Save facility").await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("It is not certain whether this was saved.");
    visitor.does_not_see("Somebody else changed this");
    assert_eq!(visitor.find("Phone").value(), "+1 555 0142 001");

    changes(&practice, cedar.id, json!({ "phone": "+1 555 0142 001" })).await;
    visitor.press("Save facility").await;
    assert_eq!(visitor.address(), FACILITIES);
    visitor.sees("Cedar Clinic was saved");
}

/// Nobody knows what is on record while the server is gone. What was typed is in the form all the same.
#[tokio::test]
async fn everything_typed_stays_when_the_server_does_not_answer() {
    let practice = practice().await;
    let cedar = practice.facility("Cedar Clinic").await;
    let mut visitor = practice.admin(&address(cedar.id)).await;
    visitor.fill("Phone", "+1 555 0142 001");
    visitor.fill("City", "Testville");
    for silent in [path::facility(cedar.id), path::FACILITIES.to_owned()] {
        practice.api.is_silent("GET", &silent);
    }
    // Twice: the form that comes back can be sent as well.
    for _ in 0..2 {
        visitor.press("Save facility").await;
        assert_eq!(visitor.status(), 422);
        visitor
            .find(Role::Dialog.named("Cedar Clinic"))
            .says("No answer from the server");
        assert_eq!(visitor.find("Phone").value(), "+1 555 0142 001");
        assert_eq!(visitor.find("City").value(), "Testville");
        assert_eq!(visitor.find("Street").value(), "18 Cedar Row");
        assert_eq!(visitor.find("Place of service").chosen(), "11 - Office");
    }

    practice.api.is_silent("POST", path::FACILITIES);
    let new = "name=Example+House&code=EXH&phone=%2B1+555+0142+002";
    let (status, page) = sends(&mut visitor, NEW, new).await;
    assert_eq!(status, 422);
    for typed in ["Example House", "EXH", "+1 555 0142 002"] {
        assert!(page.contains(&format!(r#"value="{typed}""#)), "{typed}");
    }
}

/// The API leaves alone what is not said. Without this the page would say "saved", and the old number would still be there.
#[tokio::test]
async fn a_value_that_is_there_cannot_be_emptied() {
    let practice = practice().await;
    let cedar = practice.facility("Cedar Clinic").await;
    let mut visitor = practice.admin(&address(cedar.id)).await;
    visitor.fill("Phone", "");
    visitor.press("Save facility").await;
    assert_eq!(visitor.status(), 422);
    let phone = visitor.find("Phone");
    assert_eq!(
        phone.mistake().as_deref(),
        Some("This can be changed, but not emptied.")
    );
    assert_eq!(practice.facility("Cedar Clinic").await.phone, cedar.phone);
}

#[tokio::test]
async fn what_the_api_has_against_it_stands_at_its_field() {
    let practice = practice().await;
    let cedar = practice.facility("Cedar Clinic").await;
    let mut visitor = practice.admin(&address(cedar.id)).await;
    visitor.fill("Time zone", "Middle/Nowhere");
    visitor.fill("Phone", "+1 555 0142 001");
    visitor.press("Save facility").await;
    assert_eq!(visitor.status(), 422);
    assert!(visitor.find("Time zone").mistake().is_some());
    assert_eq!(visitor.find("Phone").value(), "+1 555 0142 001");
    assert_eq!(practice.facility("Cedar Clinic").await.phone, cedar.phone);
}

/// A code that has no name here must still be there after somebody has corrected something else.
#[tokio::test]
async fn a_place_of_service_that_is_not_in_the_list_stays_what_it_is() {
    let practice = practice().await;
    let cedar = practice.facility("Cedar Clinic").await;
    changes(&practice, cedar.id, json!({ "posCode": "72" })).await;
    let mut visitor = practice.admin(FACILITIES).await;
    let read = card(&visitor, "Cedar Clinic");
    assert!(
        read.contains("POS 72") && !read.contains("Office"),
        "{read}"
    );
    visitor.press("Edit Cedar Clinic").await;
    assert_eq!(visitor.find("Place of service").chosen(), "72");
    visitor.fill("City", "Testville");
    visitor.press("Save facility").await;
    let saved = practice.facility("Cedar Clinic").await;
    assert_eq!(saved.pos_code.as_deref(), Some("72"));
    assert_eq!(saved.city.as_deref(), Some("Testville"));
}

/// The facility is there, nobody hears of it, and the session is over by then. Whoever signs in again gets the form back
/// as they typed it, and nothing is added a second time before they have looked.
#[tokio::test]
async fn a_facility_whose_answer_got_lost_with_the_session_is_not_added_a_second_time() {
    let practice = practice().await;
    let mut visitor = practice.admin(NEW).await;
    visitor.fill("Facility name", "Example House");
    visitor.fill("Short code", "EXH");
    practice.api.loses_the_answer("POST", path::FACILITIES);
    let over = json!({ "title": "Nobody is signed in" });
    practice.api.says_once("GET", path::FACILITIES, 401, &over);
    visitor.press("Save facility").await;
    assert_eq!(visitor.status(), 401);
    visitor.sees("What you typed is still here and is not shown.");
    visitor.does_not_see("Example House");
    practice.facility("Example House").await;
    for (name, value) in practice.server.signed_in("admin").cookies() {
        visitor.plant(&name, &value);
    }
    visitor.press("Send it again").await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("It is not certain whether this was saved.");
    visitor.does_not_see("Example House was added");
    assert_eq!(visitor.find("Facility name").value(), "Example House");
    let asked = practice.api.asked();
    assert_eq!(
        asked.iter().filter(|asked| asked.method == "POST").count(),
        1
    );
}

#[tokio::test]
async fn a_new_facility_is_added_with_its_code() {
    let practice = practice().await;
    let mut visitor = practice.admin(FACILITIES).await;
    visitor.press("Add a facility").await;
    assert_eq!(visitor.address(), NEW);
    visitor.find(Role::Dialog.named("Add a facility"));
    assert_eq!(
        visitor.find("Time zone").value(),
        "UTC",
        "that of the main facility"
    );
    visitor.fill("Facility name", "Example House");
    visitor.press("Save facility").await;
    assert_eq!(visitor.status(), 422);
    let code = visitor.find("Short code");
    assert_eq!(
        code.mistake().as_deref(),
        Some("Short code cannot be left empty.")
    );

    visitor.fill("Short code", "CEDAR");
    visitor.press("Save facility").await;
    visitor.sees("A facility with the code CEDAR already exists.");
    assert_eq!(visitor.find("Facility name").value(), "Example House");

    visitor.fill("Short code", "EXH");
    visitor.press("Save facility").await;
    assert_eq!(visitor.address(), FACILITIES);
    visitor.sees("Example House was added");
    let added = practice.facility("Example House").await;
    assert_eq!((added.code.as_str(), added.active), ("EXH", true));
    assert_eq!(added.pos_code, None);
}

#[tokio::test]
async fn whoever_may_not_change_facilities_can_look_at_them() {
    let practice = practice().await;
    let cedar = practice.facility("Cedar Clinic").await;
    let mut visitor = practice.at("auditor", FACILITIES).await;
    visitor.finds_no("Add a facility");
    visitor.press("Look at Cedar Clinic").await;
    assert_eq!(visitor.address(), address(cedar.id));
    visitor.sees("You can look at this facility, but not change it.");
    visitor.finds_no("Save facility");
    assert_eq!(visitor.find("Phone").value(), "+1 555 0142 000");

    visitor.open(NEW).await;
    assert_eq!(visitor.status(), 403);
    // Whoever sends the form without having seen one gets no further than the API.
    let seen = cedar.updated_at.to_string().replace(':', "%3A");
    let form = format!("name=Mine&timezone=UTC&phone=%2B1+555+0000&npi=1&seen={seen}");
    let (status, _) = sends(&mut visitor, &address(cedar.id), &form).await;
    assert_ne!(status, 303);
    assert_eq!(practice.facility("Cedar Clinic").await.phone, cedar.phone);
}

#[tokio::test]
async fn a_practice_without_facilities_is_told_what_one_is() {
    let practice = practice().await;
    let nothing =
        json!({ "data": [], "page": { "page": 1, "pageSize": 100, "total": 0, "totalPages": 0 } });
    practice.api.answers("GET", path::FACILITIES, &nothing);
    let visitor = practice.admin(FACILITIES).await;
    visitor.find(Role::Heading.named("No facilities yet"));
    visitor.sees("A facility is the physical place a visit happens.");
    let adding = names(&visitor, Role::Link)
        .into_iter()
        .filter(|name| name == "Add a facility");
    assert_eq!(adding.count(), 2);
}

#[tokio::test]
async fn facilities_that_did_not_come_are_not_shown_as_none() {
    let practice = practice().await;
    practice.api.says("GET", path::FACILITIES, 500, &json!({}));
    let visitor = practice.admin(FACILITIES).await;
    let alert = visitor.find(Role::Alert);
    alert.says("The server could not answer");
    alert.says("facilities");
    visitor.find("Try again");
    visitor.does_not_see("No facilities yet");
}

#[tokio::test]
async fn a_facility_that_is_not_there_is_not_found() {
    let practice = practice().await;
    let mut visitor = practice.admin(&address(Uuid::nil())).await;
    assert_eq!(visitor.status(), 404);
    visitor
        .find(Role::Alert)
        .says("could not find this facility");
    let (status, _) = sends(&mut visitor, &address(Uuid::nil()), "name=Mine").await;
    assert_eq!(status, 404);
}
