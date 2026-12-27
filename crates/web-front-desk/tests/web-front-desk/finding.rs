//! Finding a free time, with a sentence or with the fields.

use openrunic_api_patients::path::APPOINTMENTS;
use openrunic_app_core::testing::{Role, Visitor};
use serde_json::json;

use crate::clinic::{Clinic, LINDQVIST, OKAFOR, clinic, clinician};

const ASK: &str = "Ask for a slot";

/// The free times that are offered.
fn free(visitor: &Visitor) -> Vec<String> {
    let buttons = visitor.all(Role::Button);
    let names = buttons.iter().map(|button| button.name());
    let times = names.filter_map(|name| name.strip_prefix("Book ").map(str::to_owned));
    times.collect()
}

/// Who, how long, not before and not after, as it stands in the fields.
fn fields(visitor: &Visitor) -> [String; 4] {
    [
        visitor.find("Clinician").chosen(),
        visitor.find("Length").chosen(),
        visitor.find("Not before").value(),
        visitor.find("Ending by").value(),
    ]
}

/// What somebody has to look at before they book.
fn questions(visitor: &Visitor) -> Vec<String> {
    let said = visitor.all(Role::Status);
    let said = said.iter().map(|said| said.text());
    said.filter(|said| said.contains("Check this before booking"))
        .collect()
}

async fn read(clinic: &mut Clinic, sentence: &str) {
    clinic.visitor.fill(ASK, sentence);
    clinic.visitor.press("Read request").await;
}

#[tokio::test]
async fn the_first_five_free_times_are_offered() {
    let mut clinic = clinic().await;
    clinic.open("/schedule").await;
    clinic
        .visitor
        .press(Role::Option.named("Find available slots"))
        .await;
    assert_eq!(clinic.visitor.address(), "/schedule/find?");
    clinic
        .visitor
        .find(Role::Heading.named("Next open 20-minute slots"));
    // Nobody is offered a time that is over.
    let expected = [
        "10:20 with Ada Okafor",
        "10:20 with Pelle Lindqvist",
        "10:30 with Ada Okafor",
        "10:30 with Pelle Lindqvist",
        "10:40 with Ada Okafor",
    ];
    assert_eq!(free(&clinic.visitor), expected);

    let link = clinic.visitor.find(Role::Link.named("Hide open slots"));
    assert_eq!(link.attribute("href"), Some("/schedule"));
    clinic.visitor.press("Hide open slots").await;
    assert!(free(&clinic.visitor).is_empty());
}

#[tokio::test]
async fn no_time_is_offered_at_which_somebody_else_comes() {
    let mut clinic = clinic().await;
    clinic.comes("10:30", 20, json!({}));
    clinic.comes("11:10", 20, json!({ "status": "CANCELLED" }));
    clinic.comes("11:40", 20, json!({ "status": "CHECKED_IN" }));
    let with = format!("/schedule/find?with={OKAFOR}");
    let at = |times: &[&str]| -> Vec<String> {
        times
            .iter()
            .map(|time| format!("{time} with Ada Okafor"))
            .collect()
    };
    clinic.open(&with).await;
    let expected = at(&["10:50", "11:00", "11:10", "11:20", "12:00"]);
    assert_eq!(free(&clinic.visitor), expected);

    // The clinician can have a visit that begins when this one ends.
    clinic
        .open(&format!("{with}&length=10&notAfter=11:00"))
        .await;
    assert_eq!(free(&clinic.visitor), at(&["10:20", "10:50"]));
    clinic.open(&format!("{with}&length=60")).await;
    let expected = at(&["12:00", "12:10", "12:20", "12:30", "12:40"]);
    assert_eq!(free(&clinic.visitor), expected);
}

#[tokio::test]
async fn free_times_are_on_the_day_that_is_shown_and_within_its_hours() {
    let mut clinic = clinic().await;
    let with = format!("with={OKAFOR}");
    for (day, limits, expected) in [
        (
            "2026-08-13",
            "",
            vec!["08:00", "08:10", "08:20", "08:30", "08:40"],
        ),
        ("2026-08-11", "", vec![]),
        ("2026-08-12", "notBefore=16:35", vec!["16:40"]),
        ("2026-08-12", "notBefore=16:41", vec![]),
        (
            "2026-08-12",
            "notBefore=09:00&notAfter=11:00",
            vec!["10:20", "10:30", "10:40"],
        ),
        (
            "2026-08-13",
            "notBefore=07:00&notAfter=08:20",
            vec!["08:00"],
        ),
        (
            "2026-08-13",
            "notAfter=23:00&notBefore=16:30",
            vec!["16:30", "16:40"],
        ),
        ("2026-08-13", "notBefore=11:00&notAfter=09:00", vec![]),
        (
            "2026-08-12",
            "length=240",
            vec!["10:20", "10:30", "10:40", "10:50", "11:00"],
        ),
    ] {
        clinic
            .open(&format!("/schedule/find?day={day}&{with}&{limits}"))
            .await;
        let expected: Vec<_> = expected
            .iter()
            .map(|time| format!("{time} with Ada Okafor"))
            .collect();
        assert_eq!(free(&clinic.visitor), expected, "{day} {limits}");
        if expected.is_empty() {
            clinic.visitor.sees("No slot fits 20 minutes on this day.");
        }
    }
}

#[tokio::test]
async fn only_the_clinician_that_is_shown_is_searched() {
    let mut clinic = clinic().await;
    clinic
        .open(&format!("/schedule/find?provider={LINDQVIST}"))
        .await;
    let free = free(&clinic.visitor);
    assert_eq!(free.len(), 5);
    assert!(
        free.iter().all(|time| time.ends_with("Pelle Lindqvist")),
        "{free:?}"
    );
    // The other one cannot be chosen now. The field says that anybody will do, and these are the times of anybody.
    clinic
        .open(&format!(
            "/schedule/find?provider={LINDQVIST}&with={OKAFOR}"
        ))
        .await;
    let visitor = &clinic.visitor;
    assert_eq!(fields(visitor)[0], "Any clinician on this day");
    assert_eq!(self::free(visitor), free);
}

#[tokio::test]
async fn a_sentence_fills_in_the_fields_below_it() {
    let any = "Any clinician on this day";
    let (okafor, lindqvist) = ("Ada Okafor", "Pelle Lindqvist");
    for (sentence, with, minutes, not_before, not_after) in [
        (
            "Tomorrow afternoon with Okafor, 45 minutes",
            okafor,
            45,
            "12:00",
            "",
        ),
        ("today, morning", any, 20, "", "12:00"),
        ("whenever it suits", any, 20, "", ""),
        ("30 mins", any, 30, "", ""),
        ("45min", any, 45, "", ""),
        ("2 hours", any, 120, "", ""),
        ("half an hour", any, 30, "", ""),
        ("an hour", any, 60, "", ""),
        // Nobody comes for that long, or for so short.
        ("3 minutes", any, 20, "", ""),
        ("5 minutes", any, 5, "", ""),
        ("240 minutes", any, 240, "", ""),
        ("241 minutes", any, 20, "", ""),
        // What is said in minutes is meant, whatever else is said.
        ("90 minutes, not half an hour", any, 90, "", ""),
        ("1 hour, not half an hour", any, 60, "", ""),
        ("after 2 p.m. and before 16:30", any, 20, "14:00", "16:30"),
        ("after 2pm until 4 PM", any, 20, "14:00", "16:00"),
        ("after 12 am", any, 20, "00:00", ""),
        ("from 12 pm", any, 20, "12:00", ""),
        ("after 13:05", any, 20, "13:05", ""),
        ("after about 14:15", any, 20, "14:15", ""),
        // "Not before" has "before" in it, and says the contrary.
        ("not before 14:00", any, 20, "14:00", ""),
        ("not after 15:00", any, 20, "", "15:00"),
        (
            "not before 13:00 and not after 15:00",
            any,
            20,
            "13:00",
            "15:00",
        ),
        ("morning, but not before 9:30 am", any, 20, "09:30", "12:00"),
        // None of these is a time.
        ("after 25", any, 20, "", ""),
        ("after 10:75", any, 20, "", ""),
        ("after 13 pm", any, 20, "", ""),
        ("after 0 am", any, 20, "", ""),
        ("after 10:5", any, 20, "", ""),
        ("with LINDQVIST", lindqvist, 20, "", ""),
        ("with pelle", lindqvist, 20, "", ""),
        ("with Lindqvist's room", lindqvist, 20, "", ""),
        // Two letters are in too many words.
        ("with Li", any, 20, "", ""),
    ] {
        let mut clinic = clinic().await;
        clinic.open("/schedule/find").await;
        read(&mut clinic, sentence).await;
        let expected = [
            with.to_owned(),
            format!("{minutes} minutes"),
            not_before.to_owned(),
            not_after.to_owned(),
        ];
        assert_eq!(fields(&clinic.visitor), expected, "{sentence}");
        assert_eq!(
            questions(&clinic.visitor),
            Vec::<String>::new(),
            "{sentence}"
        );
        // The sentence stands there still, for whoever wants to say it better.
        assert_eq!(clinic.visitor.find(ASK).value(), sentence);
    }
}

#[tokio::test]
async fn a_sentence_is_read_in_the_language_of_the_page() {
    for (sentence, expected, asks_for) in [
        (
            "mañana por la tarde con Lindqvist, media hora",
            ["Pelle Lindqvist", "30 minutos", "12:00", ""],
            Some("13"),
        ),
        // "Mañana" is tomorrow, and "por la mañana" is this morning.
        ("hoy por la mañana", ["", "20 minutos", "", "12:00"], None),
        (
            "por la mañana con Okafor",
            ["Ada Okafor", "20 minutos", "", "12:00"],
            None,
        ),
        (
            "antes de las 16, una hora",
            ["", "60 minutos", "", "16:00"],
            None,
        ),
        (
            "después de las 13:30",
            ["", "20 minutos", "13:30", ""],
            None,
        ),
        // A device that writes what it hears may leave the accents out.
        (
            "manana despues de las 13:30",
            ["", "20 minutos", "13:30", ""],
            Some("13"),
        ),
    ] {
        let mut clinic = clinic().await;
        clinic.visitor.reads("es");
        clinic.open("/schedule/find").await;
        let visitor = &mut clinic.visitor;
        visitor.fill("Pedir un espacio", sentence);
        visitor.press("Leer la solicitud").await;
        // The filter above the page has the same name in this language.
        let fields = visitor.all(Role::Combobox);
        let mut clinicians = fields.iter().filter(|field| field.name() == "Profesional");
        let clinician = clinicians.next_back().unwrap().chosen();
        let clinician = clinician.replace("Cualquier profesional de este día", "");
        let read = [
            clinician,
            visitor.find("Duración").chosen(),
            visitor.find("No antes de").value(),
            visitor.find("Terminar antes de").value(),
        ];
        assert_eq!(read, expected, "{sentence}");
        let buttons = visitor.all(Role::Button);
        let is_offered = |name: String| name.starts_with("Reservar las");
        let is_open = buttons.iter().any(|button| is_offered(button.name()));
        assert_eq!(is_open, asks_for.is_none(), "{sentence}");
    }
}

#[tokio::test]
async fn a_sentence_and_the_fields_by_hand_find_the_same_times() {
    let mut clinic = clinic().await;
    clinic.open("/schedule/find").await;
    read(&mut clinic, "with Okafor after 1 pm, 45 minutes").await;
    let by_words = free(&clinic.visitor);
    assert_eq!(by_words[0], "13:00 with Ada Okafor");

    clinic.open("/schedule/find").await;
    clinic.visitor.choose("Clinician", "Ada Okafor");
    clinic.visitor.choose("Length", "45 minutes");
    clinic.visitor.fill("Not before", "13:00");
    // Nobody has to press anything. The times change as soon as a field is left.
    clinic.visitor.leave("Not before").await;
    assert_eq!(free(&clinic.visitor), by_words);
    clinic
        .visitor
        .find(Role::Heading.named("Next open 45-minute slots"));
}

#[tokio::test]
async fn what_a_sentence_leaves_open_is_asked_until_somebody_answers() {
    let mut clinic = clinic().await;
    let bayo = "00000000-0000-4000-8000-00000000b003";
    clinic
        .clinicians
        .push(clinician(bayo, "Bayo", "Okafor", json!({})));
    clinic.open("/schedule/find").await;
    read(&mut clinic, "with Okafor after 2 before 11").await;
    let visitor = &mut clinic.visitor;
    let any = "Any clinician on this day";
    assert_eq!(fields(visitor), [any, "20 minutes", "14:00", "11:00"]);
    let asks = questions(visitor);
    let expected = [
        "\"2\" could be morning or afternoon. It was read as 14:00;",
        "\"11\" could be morning or afternoon. It was read as 11:00;",
        "More than one clinician matches that name: Ada Okafor, Bayo Okafor. Choose one in the Clinician field.",
    ];
    assert_eq!(asks.len(), expected.len(), "{asks:?}");
    for (asked, expected) in asks.iter().zip(expected) {
        assert!(asked.contains(expected), "{asked}");
    }

    // Each answer takes its question away, and they do not come back on the next day.
    visitor.fill("Not before", "09:00");
    visitor.leave("Not before").await;
    assert_eq!(questions(visitor).len(), 2);
    visitor.choose("Clinician", "Bayo Okafor");
    visitor.leave("Clinician").await;
    let left = questions(visitor);
    assert_eq!(left.len(), 1);
    assert!(left[0].contains("11:00"), "{left:?}");
    visitor.press("Next day").await;
    assert_eq!(questions(visitor), left);

    // Both names together are one person.
    clinic.open("/schedule/find").await;
    read(&mut clinic, "with Bayo Okafor").await;
    assert_eq!(fields(&clinic.visitor)[0], "Bayo Okafor");
    assert!(questions(&clinic.visitor).is_empty());
}

#[tokio::test]
async fn a_correction_leaves_what_it_does_not_mention() {
    let mut clinic = clinic().await;
    // Whoever writes the name without its accent means the same person.
    let rosa = "00000000-0000-4000-8000-00000000b004";
    let rosa = clinician(rosa, "Rosa", "Núñez", json!({}));
    clinic.clinicians.push(rosa);
    clinic.open("/schedule/find").await;
    read(&mut clinic, "with nunez").await;
    assert_eq!(fields(&clinic.visitor)[0], "Rosa Núñez");
    read(&mut clinic, "with Okafor in the morning, 45 minutes").await;
    let first = fields(&clinic.visitor);
    assert_eq!(first, ["Ada Okafor", "45 minutes", "", "12:00"]);
    // The noon of the morning must not end the afternoon.
    read(&mut clinic, "afternoon").await;
    let then = fields(&clinic.visitor);
    assert_eq!(then, ["Ada Okafor", "45 minutes", "12:00", ""]);
    read(&mut clinic, "with Lindqvist").await;
    let then = fields(&clinic.visitor);
    assert_eq!(then, ["Pelle Lindqvist", "45 minutes", "12:00", ""]);
}

#[tokio::test]
async fn another_day_is_searched_when_somebody_goes_there() {
    let mut clinic = clinic().await;
    clinic.open("/schedule/find").await;
    let sentence = "tomorrow after 2 pm with Okafor";
    read(&mut clinic, sentence).await;
    let visitor = &mut clinic.visitor;
    visitor.sees(
        "The request asks for 13 Aug 2026, and the schedule is showing 12 Aug 2026. No slots are listed until the day is settled.",
    );
    assert!(free(visitor).is_empty());
    visitor.press("Show 13 Aug 2026").await;
    visitor.sees("13 Aug 2026 at Cedar Test Clinic.");
    assert_eq!(free(visitor)[0], "14:00 with Ada Okafor");
    assert_eq!(visitor.find(ASK).value(), sentence);

    // Or on the day that is shown, when somebody says that it is the right one.
    clinic.open("/schedule/find").await;
    read(&mut clinic, sentence).await;
    clinic.visitor.press("Search 12 Aug 2026 instead").await;
    clinic.visitor.sees("12 Aug 2026 at Cedar Test Clinic.");
    assert_eq!(free(&clinic.visitor)[0], "14:00 with Ada Okafor");
    clinic.visitor.does_not_see("The request asks for");
    // Another sentence is another question.
    read(&mut clinic, "tomorrow").await;
    clinic.visitor.sees("The request asks for 13 Aug 2026");
    // Whoever turns the page has seen which day it is.
    clinic.visitor.press("Previous day").await;
    clinic.visitor.does_not_see("The request asks for");
    clinic.visitor.sees("11 Aug 2026 at Cedar Test Clinic.");
}

#[tokio::test]
async fn today_is_today_and_the_day_that_is_shown_another() {
    let mut clinic = clinic().await;
    clinic.open("/schedule/find?day=2026-08-14").await;
    read(&mut clinic, "today with Okafor").await;
    clinic
        .visitor
        .sees("The request asks for 12 Aug 2026, and the schedule is showing 14 Aug 2026.");
    clinic.visitor.press("Show 12 Aug 2026").await;
    assert_eq!(free(&clinic.visitor)[0], "10:20 with Ada Okafor");
}

#[tokio::test]
async fn what_was_asked_for_stays_whatever_else_is_pressed() {
    let mut clinic = clinic().await;
    clinic.comes("10:40", 20, json!({}));
    clinic.open("/schedule/find").await;
    let sentence = "with Okafor, 45 minutes";
    clinic.visitor.fill(ASK, sentence);
    let visitor = &mut clinic.visitor;
    visitor
        .press("10:40 to 11:00, Testina Patientsson, Follow-up, Ada Okafor, Booked")
        .await;
    visitor.sees("Selected visit");
    assert_eq!(visitor.find(ASK).value(), sentence);
    // Nobody has asked for it to be read yet.
    assert_eq!(fields(visitor)[1], "20 minutes");
    visitor.press_enter(ASK).await;
    assert_eq!(fields(visitor)[1], "45 minutes");

    visitor.choose("Length", "60 minutes");
    visitor.press("Next day").await;
    visitor.press("Today").await;
    visitor.sees("12 Aug 2026 at Cedar Test Clinic.");
    assert_eq!(fields(visitor)[..2], ["Ada Okafor", "60 minutes"]);
    // Enter in a field below looks for these limits, and does not read the sentence over them.
    visitor.press_enter("Not before").await;
    assert_eq!(fields(visitor)[1], "60 minutes");
    visitor.choose("Provider", "Pelle Lindqvist");
    visitor.press("Show").await;
    assert_eq!(visitor.find(ASK).value(), sentence);
    clinic.visitor.sees("Next open 60-minute slots");
}

#[tokio::test]
async fn nobody_reads_the_sentence_in_an_address_or_in_the_log() {
    let mut clinic = clinic().await;
    clinic.open("/schedule/find").await;
    read(&mut clinic, "for Testina Patientsson tomorrow").await;
    assert!(!clinic.visitor.address().contains("Testina"));
    clinic.visitor.press("Next day").await;
    assert!(!clinic.visitor.address().contains("Testina"));
    let log = clinic.server.log().join("\n");
    assert!(!log.contains("Testina"), "{log}");
    let asked = clinic.api.asked();
    assert!(asked.iter().all(|asked| !asked.address.contains("Testina")));
}

#[tokio::test]
async fn a_time_that_is_none_is_said_at_its_field() {
    let mut clinic = clinic().await;
    clinic
        .open("/schedule/find?notBefore=soon&notAfter=late")
        .await;
    // Whatever cannot be read limits nothing.
    assert_eq!(free(&clinic.visitor).len(), 5);
    // A browser that has no field for a time sends whatever somebody has typed.
    let sent = "notBefore=soon&notAfter=late&length=20&step=enter";
    let (status, page) = clinic.sends("/schedule/find", sent).await;
    assert_eq!(status, 422);
    for (field, typed) in [("notBefore", "soon"), ("notAfter", "late")] {
        let name = format!(r#" name="{field}""#);
        let tag = page.split('<').find(|tag| tag.contains(&name)).unwrap();
        assert!(tag.contains(&format!(r#"value="{typed}""#)), "{tag}");
        assert!(tag.contains(r#"aria-invalid="true""#), "{tag}");
    }
    assert!(page.contains("Write the time like this: 09:30"));
}

#[tokio::test]
async fn the_search_stays_when_the_day_does_not_come() {
    let mut clinic = clinic().await;
    clinic.open("/schedule/find").await;
    read(&mut clinic, "with Okafor, 45 minutes, after 1 pm").await;
    clinic.api.says("GET", APPOINTMENTS, 500, &json!({}));
    clinic.visitor.press("Next day").await;
    let alert = clinic.visitor.find(Role::Alert);
    alert.says("The server could not answer");
    assert!(free(&clinic.visitor).is_empty());
    clinic.tells();
    clinic.visitor.press("Try again").await;
    let expected = ["Ada Okafor", "45 minutes", "13:00", ""];
    assert_eq!(fields(&clinic.visitor), expected);
    clinic.visitor.sees("13 Aug 2026 at Cedar Test Clinic.");
}

#[tokio::test]
async fn the_sentence_can_be_spoken_where_the_device_writes_by_itself() {
    let mut clinic = clinic().await;
    let source = clinic.source("/schedule/find").await;
    // The browser program looks for it, shows it, and puts the words into this field.
    let (_, control) = source
        .split_once(r##"data-dictate="#find-text" hidden"##)
        .unwrap();
    assert!(source.contains(r#"id="find-text""#));
    for part in ["start", "stop", "status", "heard", "note"] {
        assert!(
            control.contains(&format!(r#"data-part="{part}""#)),
            "{part}"
        );
    }
    for said in [
        "Say the request",
        "nothing is sent anywhere",
        "The microphone was not allowed",
        "Nothing was heard",
    ] {
        assert!(source.contains(said), "{said}");
    }
}

#[tokio::test]
async fn a_time_that_is_not_free_any_more_is_said_to_be_taken() {
    let mut clinic = clinic().await;
    clinic
        .open(&format!("/schedule/find?with={OKAFOR}&length=45"))
        .await;
    let sentence = "as soon as possible";
    clinic.visitor.fill(ASK, sentence);
    clinic.comes("10:30", 20, json!({}));
    clinic.tells();
    clinic.visitor.press("Book 10:20 with Ada Okafor").await;
    let visitor = &clinic.visitor;
    assert_eq!(visitor.status(), 422);
    let alert = visitor.find(Role::Alert);
    alert.says("This time is not free any more. Choose another one.");
    assert_eq!(visitor.focus().unwrap().text(), alert.text());
    visitor.finds_no(Role::Dialog);
    assert_eq!(free(visitor)[0], "10:50 with Ada Okafor");
    assert_eq!(visitor.find(ASK).value(), sentence);
    clinic.visitor.press("Book 10:50 with Ada Okafor").await;
    clinic.visitor.find(Role::Dialog.named("Book appointment"));
}

/// What the program in the browser knows the search by: where it is sent, and what goes with it in fields of the type
/// `hidden`.
fn known_by(page: &str) -> Vec<String> {
    let (_, form) = page.split_once(r#"<form id="find""#).unwrap();
    let (form, _) = form.split_once("</form>").unwrap();
    let (tag, inside) = form.split_once('>').unwrap();
    let (_, action) = tag.split_once(" action=").unwrap();
    let hidden = inside
        .split('<')
        .filter(|tag| tag.starts_with(r#"input type="hidden""#));
    let known = [action.split_whitespace().next().unwrap()].into_iter();
    known.chain(hidden).map(str::to_owned).collect()
}

#[tokio::test]
async fn a_search_that_was_read_is_still_the_same_form() {
    let mut clinic = clinic().await;
    let before = clinic.source("/schedule/find").await;
    let sentence = "step=enter&text=with+Okafor,+45+minutes&length=20";
    let (status, after) = clinic.sends("/schedule/find", sentence).await;
    assert_eq!(status, 200);
    // It was read, and the page has something to remember.
    assert!(after.contains(r#"name="heard" value="with Okafor, 45 minutes" hidden"#));
    assert_eq!(known_by(&before), known_by(&after));
    assert!(known_by(&before)[0].contains("/schedule/find?facility="));
    // And so it is behind a question.
    let question = format!("{sentence}&step=walkIn").replace("step=enter&", "");
    let (_, behind) = clinic.sends("/schedule/find", &question).await;
    assert!(behind.contains("<dialog"));
    assert_eq!(known_by(&before), known_by(&behind));
}

#[tokio::test]
async fn an_address_asks_for_a_length_that_a_visit_can_have() {
    let mut clinic = clinic().await;
    for (length, expected) in [
        ("0", "20"),
        ("4", "20"),
        ("5", "5"),
        ("240", "240"),
        ("241", "20"),
        ("4294967295", "20"),
    ] {
        clinic
            .open(&format!("/schedule/find?length={length}"))
            .await;
        let shown = &fields(&clinic.visitor)[1];
        assert_eq!(*shown, format!("{expected} minutes"), "{length}");
    }
}
