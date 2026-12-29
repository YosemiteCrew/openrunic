//! Registering a patient.

use jiff::SignedDuration;
use openrunic_api_patients::path::PATIENTS;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::registration::{AdministrativeGender, SensitivityClass};
use serde_json::{Value, json};

use crate::support::{desk, nobody_yet, patient};

const REGISTER: &str = "Register patient";

/// The four things that everybody is asked for.
fn fill_in(visitor: &mut Visitor) {
    visitor.fill("Given name", "Kai");
    visitor.fill("Family name", "Mockstrom");
    visitor.fill("Date of birth", "1991-02-17");
    visitor.fill("Mobile number", "+1 555 0142 900");
}

/// What the page says about a field after the form was sent with this in it. Nobody else is in the practice.
async fn mistake(field: &str, typed: &str) -> Option<String> {
    let (_, _, mut visitor) = nobody_yet("/patients/new").await;
    fill_in(&mut visitor);
    visitor.fill(field, typed);
    visitor.press(REGISTER).await;
    if !visitor.all(Role::AlertDialog).is_empty() {
        assert_eq!(visitor.status(), 200);
        return None;
    }
    assert_eq!(visitor.status(), 422);
    let mistake = visitor.find(field).mistake();
    assert!(
        mistake.is_some(),
        "there is no question, and nothing is said against {field}"
    );
    mistake
}

#[tokio::test]
async fn the_form_is_in_four_groups_and_says_which_can_wait() {
    let (_, _, visitor) = nobody_yet("/patients/new").await;
    let groups: Vec<_> = visitor
        .all(Role::Heading)
        .iter()
        .map(|heading| heading.name())
        .collect();
    assert_eq!(
        groups,
        [
            REGISTER,
            "Identity",
            "Contact",
            "Address",
            "Access and privacy"
        ]
    );
    assert_eq!(visitor.text().matches("Required").count(), 2);
    assert_eq!(visitor.text().matches("Optional").count(), 2);
    visitor.find("Email").says("");
    assert_eq!(
        visitor.find("Email").description(),
        "Can be left out. openrunic sends nothing to it."
    );
}

#[tokio::test]
async fn an_empty_form_proposes_a_number_that_moves_with_the_clock() {
    let (_, server, mut visitor) = nobody_yet("/patients/new").await;
    assert_eq!(visitor.find("Medical record number").value(), "OR-775500");
    visitor.reload().await;
    assert_eq!(visitor.find("Medical record number").value(), "OR-775500");
    server.passes(SignedDuration::from_mins(1));
    visitor.reload().await;
    assert_eq!(visitor.find("Medical record number").value(), "OR-775501");
    // It always has six digits, also when the count begins again.
    server.passes(SignedDuration::from_mins(1_000_000 - 775_501));
    let mut visitor = server.signed_in("front-desk");
    visitor.open("/patients/new").await;
    assert_eq!(visitor.find("Medical record number").value(), "OR-000000");
}

#[tokio::test]
async fn every_mistake_is_listed_and_leads_to_its_field() {
    let (_, _, mut visitor) = nobody_yet("/patients/new").await;
    visitor.fill("Medical record number", "   ");
    visitor.press(REGISTER).await;
    assert_eq!(visitor.status(), 422);

    let summary = visitor.find(Role::Alert);
    let listed: Vec<_> = summary
        .all(Role::Link)
        .iter()
        .map(|link| link.name())
        .collect();
    let mistakes = [
        (
            "Medical record number",
            "Enter the medical record number to file this record under.",
        ),
        ("Given name", "Enter the given name."),
        ("Family name", "Enter the family name."),
        ("Date of birth", "Enter the date of birth as YYYY-MM-DD."),
        (
            "Mobile number",
            "Enter a contact number. The practice needs one way to reach the patient.",
        ),
    ];
    assert_eq!(listed, mistakes.map(|(field, _)| field));
    for (field, says) in mistakes {
        summary.says(&format!("{field}: {says}"));
        assert_eq!(visitor.find(field).mistake().as_deref(), Some(says));
    }
    // Whoever is registering sees and hears all of it first, and not only the first field.
    let first = visitor.focus().unwrap();
    first.says("Fix these before registering");
    assert_eq!(visitor.find("Email").mistake(), None);
    visitor.finds_no(Role::AlertDialog);

    visitor.press(Role::Link.named("Date of birth")).await;
    assert_eq!(visitor.address(), "/patients/new#register-birthDate");
}

#[tokio::test]
async fn a_date_of_birth_is_a_real_day_that_has_been() {
    let format = "Use the format YYYY-MM-DD, for example 1987-03-14.";
    let unreal = "That is not a real date. Check the day and month.";
    let future = "The date of birth is in the future. Check the year.";
    for (typed, says) in [
        ("17/02/1991", Some(format)),
        ("1991-2-17", Some(format)),
        ("1991-02-17T00:00", Some(format)),
        ("+991-02-17", Some(format)),
        ("1991-13-45", Some(unreal)),
        ("1991-02-30", Some(unreal)),
        ("2027-01-01", Some(future)),
        ("2026-08-13", Some(future)),
        ("2026-08-12", None),
        (" 1991-02-17 ", None),
        ("2024-02-29", None),
    ] {
        assert_eq!(
            mistake("Date of birth", typed).await.as_deref(),
            says,
            "{typed}"
        );
    }
}

#[tokio::test]
async fn a_telephone_number_is_taken_the_way_people_write_it() {
    let says = "Enter digits only, with an optional country code.";
    for typed in ["5550142900", "+44 (0)20 7946 0999", "555-0142", "1 234567"] {
        assert_eq!(mistake("Mobile number", typed).await, None, "{typed}");
    }
    for typed in [
        "ring the desk",
        "555014",
        "(555) 0142 900",
        "+1 555 0142 x12",
        "1+5550142",
        "\u{ff}5550142",
    ] {
        assert_eq!(
            mistake("Mobile number", typed).await.as_deref(),
            Some(says),
            "{typed}"
        );
    }
}

#[tokio::test]
async fn an_address_for_email_is_only_refused_when_nothing_could_arrive_there() {
    let says = "Check the email address; it is missing an @ or a domain.";
    for typed in [
        "tess@example.com",
        "a.b+tag@sub.example.com",
        "x@example.invalid",
        "",
    ] {
        assert_eq!(mistake("Email", typed).await, None, "{typed}");
    }
    for typed in [
        "not-an-address",
        "a@b..c",
        "a@example",
        "a@.com",
        "a@b.",
        "@example.com",
        "a b@example.com",
        "a@b@example.com",
    ] {
        assert_eq!(
            mistake("Email", typed).await.as_deref(),
            Some(says),
            "{typed}"
        );
    }
}

#[tokio::test]
async fn the_portal_can_be_opened_to_somebody_without_an_address() {
    let desk = desk().await;
    let mut visitor = desk.at("/patients/new").await;
    fill_in(&mut visitor);
    let hint = visitor.find("Email").description();
    assert_eq!(hint, "Can be left out. openrunic sends nothing to it.");
    visitor.fill("Medical record number", "OR-775500");
    visitor.tick("Open the patient portal to them");
    visitor.press(REGISTER).await;
    visitor.find(Role::AlertDialog);
    visitor.press(REGISTER).await;
    let [kai] = &*desk.with_number("OR-775500").await else {
        panic!("one record, and only one")
    };
    assert_eq!((kai.portal_enabled, kai.email.as_deref()), (true, None));
}

#[tokio::test]
async fn a_field_says_what_is_wrong_with_it_once_somebody_has_left_it() {
    let (_, _, mut visitor) = nobody_yet("/patients/new").await;
    visitor.leave("Given name").await;
    assert_eq!(
        visitor.find("Given name").mistake().as_deref(),
        Some("Enter the given name.")
    );
    // The rest has not been touched, and nobody is told off for it.
    assert_eq!(visitor.find("Family name").mistake(), None);
    visitor.finds_no(Role::Alert);
    assert_eq!(
        (visitor.status(), visitor.address()),
        (200, "/patients/new")
    );

    visitor.fill("Given name", "Kai");
    visitor.fill("Email", "not-an-address");
    visitor.leave("Email").await;
    assert_eq!(visitor.find("Given name").mistake(), None);
    assert_eq!(visitor.find("Given name").value(), "Kai");
    assert!(visitor.find("Email").mistake().is_some());
    visitor.fill("Email", "kai@example.org");
    visitor.leave("Email").await;
    assert_eq!(visitor.find("Email").mistake(), None);
}

#[tokio::test]
async fn looking_a_form_over_registers_nobody() {
    let (api, _, mut visitor) = nobody_yet("/patients/new").await;
    fill_in(&mut visitor);
    // Whichever button somebody pressed before, this only looks.
    for _ in 0..2 {
        visitor.leave("Mobile number").await;
        visitor.finds_no(Role::AlertDialog);
    }
    assert!(api.asked().iter().all(|asked| asked.method == "GET"));
}

#[tokio::test]
async fn somebody_is_registered_from_four_fields_and_a_question() {
    let desk = desk().await;
    let mut visitor = desk.at("/patients/new").await;
    fill_in(&mut visitor);
    visitor.press(REGISTER).await;
    let question = visitor.find(Role::AlertDialog.named("Register this patient"));
    question.says(
        "Create a record for Kai Mockstrom, born 1991-02-17, under OR-775500. The record becomes bookable \
         immediately.",
    );
    assert!(
        desk.with_number("OR-775500").await.is_empty(),
        "nobody has said yes yet"
    );

    visitor.press(REGISTER).await;
    visitor.finds_no(Role::AlertDialog);
    assert_eq!(
        (visitor.status(), visitor.address()),
        (200, "/patients/new")
    );
    let [kai] = &*desk.with_number("OR-775500").await else {
        panic!("one record, and only one")
    };
    assert_eq!(
        (kai.given_name.as_str(), kai.family_name.as_str()),
        ("Kai", "Mockstrom")
    );
    visitor.find(Role::Status).says("Patient registered");
    visitor
        .find(Role::Status)
        .says("Kai Mockstrom is in the practice under OR-775500 and can be booked.");
    // Nobody has seen them yet, so their chart is still closed to everybody. This leads to what comes next.
    visitor
        .press(Role::Link.named("Find a time for them"))
        .await;
    assert_eq!(
        (visitor.status(), visitor.address()),
        (200, "/schedule/find")
    );
    visitor.find("Ask for a slot");
    visitor.open("/patients/new").await;

    // The form is there for the next one, and the message is not said twice.
    assert_eq!(visitor.find("Given name").value(), "");
    desk.server.passes(SignedDuration::from_mins(1));
    visitor.reload().await;
    visitor.does_not_see("Patient registered");
    assert_eq!(visitor.find("Medical record number").value(), "OR-775501");
}

#[tokio::test]
async fn everything_typed_reaches_the_record_without_the_spaces_around_it() {
    let desk = desk().await;
    let mut visitor = desk.at("/patients/new").await;
    visitor.fill("Medical record number", " OR-424242 ");
    visitor.fill("Given name", "  Kai  ");
    visitor.fill("Family name", " Mockstrom ");
    visitor.fill("Preferred name", " Kai-Lee ");
    visitor.fill("Date of birth", " 1991-02-17 ");
    visitor.choose("Sex at birth", "Female");
    visitor.fill("Pronouns", " they/them ");
    visitor.fill("Mobile number", " +1 555 0142 900 ");
    visitor.fill("Email", "kai@example.org");
    visitor.fill("Street address", " 14 Alder Row ");
    visitor.fill("City", " Birchwood ");
    visitor.fill("State", " OR ");
    visitor.fill("Postal code", " 97031 ");
    visitor.choose("Preferred language", "Spanish (US)");
    visitor.choose("Record sensitivity", "Restricted");
    visitor.tick("Open the patient portal to them");
    visitor.press(REGISTER).await;
    visitor
        .find(Role::AlertDialog)
        .says("Create a record for Kai-Lee Mockstrom, born 1991-02-17, under OR-424242.");
    visitor.press(REGISTER).await;
    visitor
        .find(Role::Status)
        .says("Kai-Lee Mockstrom is in the practice under OR-424242");

    let [kai] = &*desk.with_number("OR-424242").await else {
        panic!("one record, and only one")
    };
    assert_eq!((&*kai.given_name, &*kai.family_name), ("Kai", "Mockstrom"));
    let told = [
        &kai.preferred_name,
        &kai.pronouns,
        &kai.phone_mobile,
        &kai.email,
        &kai.address_line1,
        &kai.city,
        &kai.state,
        &kai.postal_code,
    ];
    let expected = [
        "Kai-Lee",
        "they/them",
        "+1 555 0142 900",
        "kai@example.org",
        "14 Alder Row",
        "Birchwood",
        "OR",
        "97031",
    ];
    assert_eq!(
        told.map(|text| text.as_deref().unwrap_or_default()),
        expected
    );
    assert_eq!(kai.sex_at_birth, AdministrativeGender::Female);
    assert_eq!(kai.sensitivity_class, SensitivityClass::Restricted);
    assert_eq!(
        (kai.language_code.as_str(), kai.portal_enabled),
        ("es-US", true)
    );
}

#[tokio::test]
async fn a_field_left_empty_is_not_sent_at_all() {
    let (api, _, mut visitor) = nobody_yet("/patients/new").await;
    api.says(
        "POST",
        PATIENTS,
        201,
        &patient("OR-775500", "Kai", "Mockstrom", json!({})),
    );
    fill_in(&mut visitor);
    visitor.fill("Pronouns", "   ");
    visitor.press(REGISTER).await;
    visitor.press(REGISTER).await;
    let expected = json!({
        "mrn": "OR-775500",
        "givenName": "Kai",
        "familyName": "Mockstrom",
        "birthDate": "1991-02-17",
        "phoneMobile": "+1 555 0142 900",
        "languageCode": "en-US",
        "sensitivityClass": "NORMAL",
        "portalEnabled": false,
    });
    let mut sent = api.took("POST", PATIENTS).json();
    if let Value::Object(sent) = &mut sent {
        sent.retain(|_, value| !value.is_null());
    }
    assert_eq!(sent, expected);
}

#[tokio::test]
async fn a_number_that_is_taken_is_said_in_the_question_and_nothing_typed_is_lost() {
    let desk = desk().await;
    desk.has(json!({ "mrn": "OR-100001" })).await;
    let mut visitor = desk.at("/patients/new").await;
    fill_in(&mut visitor);
    visitor.fill("Medical record number", "OR-100001");
    visitor.press(REGISTER).await;
    visitor.press(REGISTER).await;
    assert_eq!(visitor.status(), 422);
    // While a question is open nothing else on the page can be reached, so this is the alert inside it.
    visitor
        .find(Role::Alert)
        .says("A patient with MRN OR-100001 already exists.");
    visitor
        .find(Role::AlertDialog)
        .says("Create a record for Kai Mockstrom");
    visitor.finds_no(Role::Status);

    visitor.press("Cancel").await;
    visitor.finds_no(Role::AlertDialog);
    assert_eq!(visitor.find("Given name").value(), "Kai");
    visitor.fill("Medical record number", "OR-100002");
    visitor.press(REGISTER).await;
    visitor.press(REGISTER).await;
    visitor
        .find(Role::Status)
        .says("Kai Mockstrom is in the practice under OR-100002");
}

#[tokio::test]
async fn what_the_api_has_against_a_field_stands_at_that_field() {
    let (api, _, mut visitor) = nobody_yet("/patients/new").await;
    let issue = json!({ "path": "familyName", "message": "That name is too long." });
    let refusal = json!({ "title": "Validation failed", "status": 400, "errors": [issue] });
    api.says("POST", PATIENTS, 400, &refusal);
    fill_in(&mut visitor);
    visitor.press(REGISTER).await;
    visitor.press(REGISTER).await;
    // The question would cover the field.
    visitor.finds_no(Role::AlertDialog);
    assert_eq!(
        visitor.find("Family name").mistake().as_deref(),
        Some("That name is too long.")
    );
    assert_eq!(visitor.find("Given name").value(), "Kai");
}

#[tokio::test]
async fn an_answer_that_was_lost_is_not_called_a_refusal() {
    let (api, _, mut visitor) = nobody_yet("/patients/new").await;
    api.is_silent("POST", PATIENTS);
    fill_in(&mut visitor);
    visitor.press(REGISTER).await;
    visitor.press(REGISTER).await;
    // Whether the record is there is not known, so the page says that, and the question stays.
    visitor
        .find(Role::AlertDialog)
        .says("Create a record for Kai Mockstrom");
    visitor.find(Role::Alert);
    visitor.finds_no(Role::Status);
    assert_eq!(visitor.status(), 422);
}

#[tokio::test]
async fn what_was_typed_is_kept_when_the_session_ends_before_it_is_sent() {
    let (api, server, mut visitor) = nobody_yet("/patients/new").await;
    fill_in(&mut visitor);
    server.passes(openrunic_app_core::IDLE);
    visitor.press(REGISTER).await;
    assert_eq!(visitor.status(), 401);
    visitor.does_not_see("Mockstrom");
    for (name, value) in server.signed_in("front-desk").cookies() {
        visitor.plant(&name, &value);
    }
    visitor.press("Send it again").await;
    // It goes on where it was: with the question, and nobody is registered before the answer.
    visitor.find(Role::AlertDialog).says("Kai Mockstrom");
    assert!(api.asked().iter().all(|asked| asked.method == "GET"));
    visitor.press("Cancel").await;
    assert_eq!(visitor.find("Mobile number").value(), "+1 555 0142 900");
}

#[tokio::test]
async fn the_question_can_be_left_without_registering_anybody() {
    for way in ["Cancel", "Close"] {
        let (api, _, mut visitor) = nobody_yet("/patients/new").await;
        fill_in(&mut visitor);
        visitor.fill("City", "Birchwood");
        visitor.press(REGISTER).await;
        visitor.press(way).await;
        visitor.finds_no(Role::AlertDialog);
        visitor.finds_no(Role::Status);
        assert_eq!(visitor.find("City").value(), "Birchwood");
        assert!(api.asked().iter().all(|asked| asked.method == "GET"));
    }
}

#[tokio::test]
async fn registering_and_clearing_are_commands_as_well() {
    let (_, _, mut visitor) = nobody_yet("/patients/new").await;
    visitor.fill("Given name", "Kai");
    visitor.press("Register this patient").await;
    assert!(visitor.find("Family name").mistake().is_some());

    visitor.press("Clear the registration form").await;
    assert_eq!(visitor.find("Given name").value(), "");
    assert_eq!(visitor.find("Family name").mistake(), None);
    visitor.finds_no(Role::Alert);

    fill_in(&mut visitor);
    visitor.press("Register this patient").await;
    visitor
        .find(Role::AlertDialog)
        .says("Create a record for Kai Mockstrom");
}

#[tokio::test]
async fn enter_in_a_field_asks_the_question_and_registers_nobody() {
    let (api, _, mut visitor) = nobody_yet("/patients/new").await;
    fill_in(&mut visitor);
    visitor.press_enter("Mobile number").await;
    visitor.find(Role::AlertDialog);
    assert!(api.asked().iter().all(|asked| asked.method == "GET"));
}

#[tokio::test]
async fn the_way_back_leads_to_the_list() {
    let (_, _, mut visitor) = nobody_yet("/patients/new").await;
    visitor.press("Back to patients").await;
    assert_eq!(visitor.address(), "/patients");
}
