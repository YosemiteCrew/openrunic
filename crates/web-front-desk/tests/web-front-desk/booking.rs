//! Booking somebody into a free time.

use jiff::{SignedDuration, Timestamp};
use openrunic_api_patients::path::{APPOINTMENTS, PATIENTS};
use openrunic_app_core::testing::{Asked, Element, Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::practice::{Facility, User};
use openrunic_database::tables::scheduling::{Appointment, AppointmentStatus};
use openrunic_schema::Instant;
use serde_json::{Value, json};

use crate::clinic::{Clinic, EXAMPLA, LINDQVIST, OKAFOR, SITE, TESTINA, clinic, problem, rows_of};
use crate::support::{desk, patient};

const QUESTION: &str = "Book appointment";
/// 11:00 with Ada Okafor.
const ELEVEN: &str =
    "/schedule/book?slot=00000000-0000-4000-8000-00000000b001%402026-08-12T11%3A00%3A00.000Z%4020";

/// What was sent to the API to be booked.
fn booked(clinic: &Clinic) -> Vec<Value> {
    let asked = clinic.api.asked();
    let sent = asked.iter().filter(|asked| asked.method == "POST");
    sent.map(Asked::json).collect()
}

/// The appointment that the API gives back for one that starts at eleven.
fn answer(clinic: &mut Clinic, different: Value) -> Value {
    clinic.comes("11:00", 20, different);
    clinic.visits.pop().unwrap()
}

/// The first button that offers a time.
fn offered(visitor: &Visitor) -> String {
    let buttons = visitor.all(Role::Button);
    let mut names = buttons.iter().map(Element::name);
    names.find(|name| name.starts_with("Book ")).unwrap()
}

#[tokio::test]
async fn somebody_is_booked_into_a_free_time_and_the_day_has_them() {
    let desk = desk().await;
    let before = desk
        .demo
        .rows::<Appointment>(&Filter::default())
        .await
        .unwrap();
    let mut visitor = desk.at("/schedule").await;
    visitor
        .press(Role::Option.named("Find available slots"))
        .await;
    visitor.fill("Ask for a slot", "after 11, 45 minutes");
    visitor.press("Read request").await;
    let time = offered(&visitor);
    visitor.press(&time).await;

    let question = visitor.find(Role::Dialog.named(QUESTION));
    question.says("Booking holds the slot immediately.");
    let choices = visitor.find("Patient").all(Role::Option);
    let choices: Vec<_> = choices.iter().map(Element::name).collect();
    let (first, other) = (&choices[0], &choices[1]);
    let given = |choice: &str| {
        let (_, given) = choice.split_once(", ").unwrap();
        given.split_once(' ').unwrap().0.to_owned()
    };
    let (first, other_name) = (given(first), given(other));
    visitor.choose("Patient", other);
    visitor.choose("Visit type", "Acute visit");
    visitor.fill("Reason for visit", " Synthetic sore throat ");
    // The button still has the name that stood there before. Nobody is booked whom it does not name.
    visitor.press(&format!("Book {first}")).await;
    let count = desk
        .demo
        .rows::<Appointment>(&Filter::default())
        .await
        .unwrap();
    assert_eq!(count.len(), before.len());
    visitor.press(&format!("Book {other_name}")).await;
    visitor.sees("Appointment booked");
    visitor.sees(" for a acute visit.");

    let mut rows = desk
        .demo
        .rows::<Appointment>(&Filter::default())
        .await
        .unwrap();
    rows.retain(|row| before.iter().all(|before| before.id != row.id));
    let [row] = rows.as_slice() else {
        panic!("{} were booked", rows.len());
    };
    assert_eq!(row.status, AppointmentStatus::Booked);
    assert_eq!(row.duration_minutes, 45);
    assert_eq!(row.type_code, "ACUTE");
    assert_eq!(row.type_display, "Acute visit");
    assert_eq!(row.reason_text.as_deref(), Some("Synthetic sore throat"));
    assert!(visitor.address().starts_with("/schedule/find?"));
    // It stands in the grid now, and its time is not offered any more.
    let start = &time["Book ".len()..]["11:00".len()..];
    let clinician = start.strip_prefix(" with ").unwrap();
    let buttons = visitor.all(Role::Button);
    let mut names = buttons.iter().map(Element::name);
    assert!(names.any(|name| {
        name.contains(&format!("Acute visit, {clinician}, Booked")) && name.contains(&other_name)
    }));
    visitor.finds_no(Role::Button.named(&time));
    visitor.finds_no(Role::Dialog.named(QUESTION));
}

#[tokio::test]
async fn what_is_sent_is_what_was_chosen() {
    let mut clinic = clinic().await;
    let time = ELEVEN.strip_suffix("20").unwrap();
    clinic.open(&format!("{time}45")).await;
    let visitor = &mut clinic.visitor;
    visitor
        .find(Role::Dialog.named(QUESTION))
        .says("12 Aug 2026, 11:00 to 11:45 with Ada Okafor. Booking holds the slot immediately.");
    // How long it is stands above, and no kind of visit changes that.
    assert_eq!(visitor.find("Visit type").description(), "");
    let busy = visitor
        .find("Book Testina")
        .attribute("data-busy")
        .map(str::to_owned);
    // Whoever presses it a second time while it is under way books nobody twice.
    assert_eq!(busy.as_deref(), Some("Booking..."));
    let new = answer(&mut clinic, json!({}));
    clinic.api.says("POST", APPOINTMENTS, 201, &new);
    clinic.visitor.press("Book Testina").await;
    clinic
        .visitor
        .sees("Testina Patientsson is booked on 12 Aug 2026 at 11:00 for a follow-up.");
    let expected = json!({
        "facilityId": SITE,
        "patientId": crate::clinic::TESTINA,
        "providerId": OKAFOR,
        "typeCode": "FOLLOWUP",
        "typeDisplay": "Follow-up",
        "status": null,
        "start": "2026-08-12T11:00:00.000Z",
        "end": "2026-08-12T11:45:00.000Z",
        "durationMinutes": 45,
        "room": null,
        "reasonText": null,
        "recurrenceGroupId": null,
        "recurrenceRule": null,
        "createdVia": null,
    });
    let sent = booked(&clinic);
    let [sent] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    for (name, value) in expected.as_object().unwrap() {
        assert_eq!(&sent[name], value, "{name}");
    }
    // The next one can be as long.
    assert_eq!(clinic.visitor.address(), "/schedule/find");
}

#[tokio::test]
async fn the_page_says_what_the_api_has_booked() {
    let mut clinic = clinic().await;
    clinic.open(ELEVEN).await;
    // It has another day and time and a kind of its own, and that is what somebody has to tell the patient.
    let kind = json!({ "code": "ACUTE", "display": "Acute visit" });
    let start = "2026-08-13T11:10:00.000Z";
    let new = answer(
        &mut clinic,
        json!({ "patientId": EXAMPLA, "type": kind, "start": start }),
    );
    clinic.api.says("POST", APPOINTMENTS, 201, &new);
    clinic.visitor.press("Book Testina").await;
    clinic
        .visitor
        .sees("Exampla Samplewell is booked on 13 Aug 2026 at 11:10 for a acute visit.");

    clinic.open(ELEVEN).await;
    let new = answer(&mut clinic, json!({ "patientId": null }));
    clinic.api.says("POST", APPOINTMENTS, 201, &new);
    clinic.visitor.press("Book Testina").await;
    clinic
        .visitor
        .sees("The patient is booked on 12 Aug 2026 at 11:00 for a follow-up.");
}

#[tokio::test]
async fn the_question_says_for_which_day_it_is() {
    let mut clinic = clinic().await;
    let tomorrow = ELEVEN.replace("2026-08-12", "2026-08-13");
    let tomorrow = format!("{tomorrow}&day=2026-08-13");
    for (language, question, expected) in [
        (
            "en",
            QUESTION,
            "13 Aug 2026, 11:00 to 11:20 with Ada Okafor.",
        ),
        (
            "es",
            "Reservar cita",
            "13 ago 2026, de 11:00 a 11:20 con Ada Okafor.",
        ),
    ] {
        clinic.visitor.reads(language);
        clinic.open(&tomorrow).await;
        let question = clinic.visitor.find(Role::Dialog.named(question));
        question.says(expected);
    }
}

#[tokio::test]
async fn a_time_that_was_taken_in_between_is_not_booked_twice() {
    let mut clinic = clinic().await;
    clinic.open(ELEVEN).await;
    clinic.visitor.fill("Reason for visit", "Synthetic cough");
    clinic.comes("10:50", 20, json!({ "patientId": EXAMPLA }));
    clinic.tells();
    clinic.visitor.press("Book Testina").await;
    assert_eq!(clinic.visitor.status(), 422);
    let question = clinic.visitor.find(Role::Dialog.named(QUESTION));
    question.says("This time is not free any more. Close this and choose another one.");
    assert!(booked(&clinic).is_empty());
    // Whoever books at another time does not type it again.
    assert_eq!(
        clinic.visitor.find("Reason for visit").value(),
        "Synthetic cough"
    );

    // An address with a time that is taken leads to those that are free.
    clinic.visitor.open(ELEVEN).await;
    clinic.visitor.finds_no(Role::Dialog.named(QUESTION));
    clinic.visitor.sees("Next open 20-minute slots");
    let taken = "This time is not free any more. Choose another one.";
    clinic.visitor.sees(taken);
}

#[tokio::test]
async fn a_clinician_who_is_at_another_site_then_is_not_booked() {
    let desk = desk().await;
    let mut visitor = desk.at("/schedule/find").await;
    let site = visitor.find(Role::Combobox.named("Facility")).chosen();
    let mut others = desk
        .demo
        .rows::<Facility>(&Filter::default())
        .await
        .unwrap();
    others.retain(|other| other.name != site);
    let time = offered(&visitor);
    let id = visitor.find(&*time).attribute("id").unwrap().to_owned();
    let mut slot = id.strip_prefix("slot-").unwrap().split('@');
    let (with, start) = (slot.next().unwrap(), slot.next().unwrap());
    visitor.press(&time).await;
    let question = visitor.find(Role::Dialog.named(QUESTION));
    let buttons = question.all(Role::Button);
    let mut buttons = buttons.iter().map(Element::name);
    let book = buttons.find(|name| name.starts_with("Book ")).unwrap();

    let start: Timestamp = start.parse().unwrap();
    let visit = json!({
        "facilityId": others[0].id,
        "providerId": with,
        "typeCode": "FOLLOWUP",
        "typeDisplay": "Follow-up",
        "start": start,
        "end": start + SignedDuration::from_mins(20),
        "durationMinutes": 20,
    });
    desk.demo.insert::<Appointment>(&visit).await.unwrap();
    visitor.press(&book).await;
    assert_eq!(visitor.status(), 422);
    let question = visitor.find(Role::Dialog.named(QUESTION));
    question.says("This time is not free any more.");
    let asked = desk.api.asked();
    assert!(asked.iter().all(|asked| asked.method == "GET"));
    visitor.open("/schedule/find").await;
    visitor.finds_no(Role::Button.named(&time));
}

/// The page of a day has the visits that begin on it, and more than those take the time of a clinician.
#[tokio::test]
async fn nobody_is_booked_while_a_visit_from_before_midnight_goes_on() {
    let desk = desk().await;
    let demo = &desk.demo;
    let okafor = demo.id_of::<User>("email", "a.okafor@demo.invalid");
    let okafor = okafor.await.unwrap();
    let page = desk.at("/schedule").await;
    let site = page.find(Role::Combobox.named("Facility")).chosen();
    let sites: Vec<Facility> = demo.rows(&Filter::default()).await.unwrap();
    let (here, others): (Vec<_>, Vec<_>) = sites.iter().partition(|known| known.name == site);
    let (here, there) = (here[0].id, others[0].id);

    // In minutes from midnight, so what is below zero was the day before.
    let night = (-60, 500);
    let short = (-10, 20);
    let week = 7 * 24 * 60;
    let cases = [
        (480, night, json!({}), false),
        (490, night, json!({}), false),
        // One can come when the other leaves.
        (500, night, json!({}), true),
        (480, night, json!({ "facilityId": there }), false),
        (480, night, json!({ "status": "CANCELLED" }), true),
        (480, (-week, week), json!({}), false),
        (0, short, json!({}), false),
        (20, short, json!({}), true),
    ];
    for (month, (slot, (start, end), different, can_be)) in (0..).zip(cases) {
        let case = format!("{slot}, {start} to {end}, {different}");
        let first: Timestamp = "2027-03-01T00:00:00Z".parse().unwrap();
        let midnight = first + SignedDuration::from_hours(24 * 30 * month);
        let at = |minutes: i64| midnight + SignedDuration::from_mins(minutes);
        let has = async |start: i64, end: i64, different: &Value| {
            let mut visit = json!({
                "facilityId": here,
                "providerId": okafor,
                "typeCode": "NIGHT",
                "typeDisplay": "Watch over the night",
                "start": at(start),
                "end": at(end),
                "durationMinutes": 20,
            });
            let different = different.as_object().unwrap().clone();
            visit.as_object_mut().unwrap().extend(different);
            demo.insert::<Appointment>(&visit).await.unwrap();
        };
        // Because of this one the day begins at midnight.
        has(40, 60, &json!({ "typeDisplay": "Early visit" })).await;
        let day = midnight.strftime("%Y-%m-%d");
        let time = at(slot).strftime("%H:%M").to_string();
        let slot = format!("{okafor}@{}@20", Instant::from(at(slot)));
        let mut visitor = desk
            .at(&format!("/schedule/book?day={day}&slot={slot}"))
            .await;
        let question = visitor.find(Role::Dialog.named(QUESTION));
        let buttons = question.all(Role::Button);
        let mut buttons = buttons.iter().map(Element::name);
        let book = buttons.find(|name| name.starts_with("Book ")).unwrap();
        has(start, end, &different).await;

        let search = format!("/schedule/find?day={day}&with={okafor}&notBefore={time}");
        let search = desk.at(&search).await;
        let begins = format!("Book {time} ");
        let mut buttons = search.all(Role::Button).into_iter();
        let is_offered = buttons.any(|button| button.name().starts_with(&begins));
        assert_eq!(is_offered, can_be, "{case}");
        // It is on the page of the day on which it began.
        search.does_not_see("Watch over the night");
        visitor.press(&book).await;
        if can_be {
            visitor.sees(" is booked on ");
        } else {
            assert_eq!(visitor.status(), 422, "{case}");
            visitor.sees("This time is not free any more.");
        }
    }
}

/// The question can be asked for a time that ends on the next day, and that day begins with a visit.
#[tokio::test]
async fn a_visit_that_goes_on_past_midnight_leaves_the_next_day_its_visits() {
    let desk = desk().await;
    let demo = &desk.demo;
    let okafor = demo.id_of::<User>("email", "a.okafor@demo.invalid");
    let okafor = okafor.await.unwrap();
    let sites: Vec<Facility> = demo.rows(&Filter::default()).await.unwrap();
    for (day, minutes, start, can_be) in [
        ("2027-03-01", 20, "2027-03-02T00:00:00Z", false),
        ("2027-03-04", 20, "2027-03-05T00:09:00Z", false),
        ("2027-03-07", 20, "2027-03-08T00:10:00Z", true),
        // The longest that there is.
        ("2027-03-10", 240, "2027-03-11T03:49:00Z", false),
        ("2027-03-13", 240, "2027-03-14T03:50:00Z", true),
    ] {
        let start: Timestamp = start.parse().unwrap();
        let visit = json!({
            "facilityId": sites[0].id,
            "providerId": okafor,
            "typeCode": "FOLLOWUP",
            "typeDisplay": "Follow-up",
            "start": start,
            "end": start + SignedDuration::from_mins(20),
            "durationMinutes": 20,
        });
        demo.insert::<Appointment>(&visit).await.unwrap();
        let slot = format!("{okafor}@{day}T23:50:00.000Z@{minutes}");
        let question = desk
            .at(&format!("/schedule/book?day={day}&slot={slot}"))
            .await;
        let is_asked = question.all(Role::Dialog).len() == 1;
        assert_eq!(is_asked, can_be, "{day}");
    }
}

#[tokio::test]
async fn a_time_that_is_over_is_not_booked_and_one_that_has_begun_is() {
    let mut clinic = clinic().await;
    let sends = format!("patientId={TESTINA}&named={TESTINA}");
    let new = answer(&mut clinic, json!({}));
    clinic.api.says("POST", APPOINTMENTS, 201, &new);
    for (start, can_be) in [
        ("2026-08-11T11:00", false),
        ("2026-08-12T10:00", false),
        // Somebody needs a moment for the question.
        ("2026-08-12T10:10", true),
    ] {
        let day = &start[..10];
        let address = format!("/schedule/book?day={day}&slot={OKAFOR}@{start}:00.000Z@20");
        clinic.open(&address).await;
        let is_asked = clinic.visitor.all(Role::Dialog).len() == 1;
        assert_eq!(is_asked, can_be, "{start}");
        let before = booked(&clinic).len();
        let (status, _) = clinic.sends(&address, &sends).await;
        assert_eq!(status, if can_be { 303 } else { 422 }, "{start}");
        let sent = booked(&clinic).len() - before;
        assert_eq!(sent, usize::from(can_be), "{start}");
    }
}

#[tokio::test]
async fn nobody_is_booked_with_somebody_who_cannot_be_booked() {
    let mut clinic = clinic().await;
    for slot in [
        // Nobody knows this clinician.
        format!("{EXAMPLA}@2026-08-12T11:00:00.000Z@20"),
        // This is on another day.
        format!("{OKAFOR}@2026-08-13T11:00:00.000Z@20"),
        format!("{OKAFOR}@at eleven@20"),
        format!("{OKAFOR}@2026-08-12T11:00:00.000Z"),
        OKAFOR.to_owned(),
        String::from("@"),
    ] {
        clinic.open(&format!("/schedule/book?slot={slot}")).await;
        clinic.visitor.finds_no(Role::Dialog.named(QUESTION));
        clinic.visitor.sees("Next open 20-minute slots");
    }
    // When only one clinician is shown, nobody else is booked by mistake.
    let one = format!("{ELEVEN}&provider={LINDQVIST}");
    clinic.open(&one).await;
    clinic.visitor.finds_no(Role::Dialog.named(QUESTION));
}

#[tokio::test]
async fn what_the_api_refuses_stands_in_the_question_with_all_that_was_typed() {
    let mut clinic = clinic().await;
    clinic.open(ELEVEN).await;
    clinic
        .visitor
        .choose("Patient", "Samplewell, Exampla (OR-000002)");
    clinic.visitor.leave("Patient").await;
    clinic.visitor.choose("Visit type", "Telehealth");
    clinic.visitor.fill("Reason for visit", "Synthetic cough");
    let refusal = problem(409, "The clinician is away on this day.");
    clinic.api.says("POST", APPOINTMENTS, 409, &refusal);
    clinic.visitor.press("Book Exampla").await;
    let visitor = &clinic.visitor;
    let question = visitor.find(Role::Dialog.named(QUESTION));
    question.says("The clinician is away on this day.");
    assert_eq!(visitor.focus().unwrap().attribute("role"), Some("alert"));
    visitor.does_not_see("Appointment booked");
    assert_eq!(
        visitor.find("Patient").chosen(),
        "Samplewell, Exampla (OR-000002)"
    );
    assert_eq!(visitor.find("Visit type").chosen(), "Telehealth");
    assert_eq!(visitor.find("Reason for visit").value(), "Synthetic cough");

    let mut refusal = problem(422, "The request is not valid.");
    refusal["errors"] = json!([{ "path": "reasonText", "message": "Say it in one line." }]);
    clinic.api.says("POST", APPOINTMENTS, 422, &refusal);
    clinic.visitor.press("Book Exampla").await;
    let mistake = clinic.visitor.find("Reason for visit").mistake();
    assert_eq!(mistake.as_deref(), Some("Say it in one line."));
}

#[tokio::test]
async fn without_an_answer_nobody_says_that_it_was_not_booked() {
    let mut clinic = clinic().await;
    clinic.open(ELEVEN).await;
    clinic.api.is_silent("POST", APPOINTMENTS);
    clinic.visitor.press("Book Testina").await;
    let question = clinic.visitor.find(Role::Dialog.named(QUESTION));
    question.says("It is not certain whether this was saved");
    clinic.visitor.does_not_see("Appointment booked");
}

#[tokio::test]
async fn whoever_backs_out_has_booked_nobody_and_finds_the_search_as_it_was() {
    let mut clinic = clinic().await;
    clinic
        .open(&format!("{ELEVEN}&length=45&with={OKAFOR}"))
        .await;
    let panel = format!("/schedule/find?with={OKAFOR}&length=45");
    for close in ["Cancel", "Close"] {
        let way_back = clinic.visitor.find(close);
        assert_eq!(way_back.attribute("href"), Some(&*panel), "{close}");
    }
    clinic.visitor.press("Cancel").await;
    clinic.visitor.finds_no(Role::Dialog.named(QUESTION));
    assert_eq!(clinic.visitor.find("Length").chosen(), "45 minutes");

    // What was typed is in no address, and is there all the same.
    let sentence = "with Okafor, 45 minutes";
    clinic.visitor.fill("Ask for a slot", sentence);
    clinic.visitor.press("Read request").await;
    let opener = "Book 10:20 with Ada Okafor";
    let id = clinic
        .visitor
        .find(opener)
        .attribute("id")
        .unwrap()
        .to_owned();
    clinic.visitor.press(opener).await;
    clinic.visitor.find(Role::Dialog.named(QUESTION));
    clinic.visitor.press("Cancel").await;
    clinic.visitor.finds_no(Role::Dialog.named(QUESTION));
    // The focus goes back to what opened the question, which is found by its `id`.
    assert_eq!(clinic.visitor.find(opener).attribute("id"), Some(&*id));
    assert_eq!(clinic.visitor.find("Ask for a slot").value(), sentence);
    assert_eq!(clinic.visitor.find("Clinician").chosen(), "Ada Okafor");
    assert!(booked(&clinic).is_empty());
}

#[tokio::test]
async fn enter_books_nobody() {
    let mut clinic = clinic().await;
    clinic.open(ELEVEN).await;
    clinic.visitor.fill("Reason for visit", "Synthetic cough");
    clinic.visitor.press_enter("Reason for visit").await;
    clinic.visitor.find(Role::Dialog.named(QUESTION));
    assert_eq!(
        clinic.visitor.find("Reason for visit").value(),
        "Synthetic cough"
    );
    assert!(booked(&clinic).is_empty());
}

#[tokio::test]
async fn a_walk_in_gets_the_first_time_that_is_free() {
    let mut clinic = clinic().await;
    clinic.comes("10:20", 20, json!({ "providerId": LINDQVIST }));
    let walk_in = Role::Option.named("Add walk-in");
    let expected =
        "12 Aug 2026, 10:20 to 10:40 with Ada Okafor. Booking holds the slot immediately.";
    clinic.open("/schedule").await;
    let buttons = clinic.visitor.all(Role::Button);
    let buttons = buttons
        .iter()
        .filter(|button| button.name() == "Add walk-in");
    // One is with the page and the other one with the numbers beside it.
    assert_eq!(buttons.count(), 2);
    clinic.visitor.press(walk_in).await;
    clinic
        .visitor
        .find(Role::Dialog.named(QUESTION))
        .says(expected);
    assert_eq!(clinic.visitor.address(), "/schedule/book?");

    // The same while the search is open, whatever is looked for there, and it is as long as the question says.
    let search = "/schedule/find?length=60&notBefore=14%3A00";
    clinic.open(search).await;
    clinic.visitor.press(walk_in).await;
    clinic
        .visitor
        .find(Role::Dialog.named(QUESTION))
        .says(expected);
    clinic
        .api
        .answers("POST", APPOINTMENTS, &clinic.visits[0].clone());
    clinic.visitor.press("Book Testina").await;
    let booked = clinic.api.took("POST", APPOINTMENTS).json();
    assert_eq!(booked["end"], "2026-08-12T10:40:00.000Z");
    assert_eq!(booked["durationMinutes"], 20);
    let there = format!("/schedule/find?facility={SITE}&length=60&notBefore=14%3A00");
    assert_eq!(clinic.visitor.address(), there);

    // At the end of the day there is none left, and the page says so.
    clinic.is_at("2026-08-12T16:50:00Z");
    clinic.open("/schedule").await;
    clinic.visitor.press(walk_in).await;
    clinic.visitor.finds_no(Role::Dialog.named(QUESTION));
    clinic.visitor.sees("No slot fits 20 minutes on this day.");
    clinic.visitor.does_not_see("not free any more");
}

#[tokio::test]
async fn whoever_stands_at_the_desk_is_there_today() {
    let mut clinic = clinic().await;
    for page in ["/schedule", "/schedule/find"] {
        for (day, is_today) in [
            ("2026-08-11", false),
            ("2026-08-12", true),
            ("2026-08-13", false),
        ] {
            clinic.open(&format!("{page}?day={day}")).await;
            let offers = |role| {
                let names = clinic.visitor.all(role);
                names
                    .iter()
                    .filter(|one| one.name() == "Add walk-in")
                    .count()
            };
            let offers = (offers(Role::Button), offers(Role::Option));
            let expected = if is_today { (2, 1) } else { (0, 0) };
            assert_eq!(offers, expected, "{page} {day}");
        }
    }
    // An address that was kept, or a page that was drawn the day before, leads to the free times of its day.
    clinic.open("/schedule/book?day=2026-08-13").await;
    clinic.visitor.finds_no(Role::Dialog.named(QUESTION));
    clinic.visitor.sees("Next open 20-minute slots");
    let search = "/schedule/find?day=2026-08-13";
    let (status, page) = clinic.sends(search, "length=20&step=walkIn").await;
    assert_eq!(status, 200);
    assert!(!page.contains("<dialog"), "{page}");
}

#[tokio::test]
async fn without_a_patient_nobody_can_be_booked() {
    let mut clinic = clinic().await;
    clinic.patients.clear();
    clinic.open(ELEVEN).await;
    let book = clinic.visitor.find(Role::Button.named(QUESTION));
    assert!(book.is_disabled());

    // They did not come, which is something else.
    clinic.api.says("GET", PATIENTS, 500, &json!({}));
    clinic.visitor.open(ELEVEN).await;
    let question = clinic.visitor.find(Role::Dialog.named(QUESTION));
    question.says("The server could not answer");
    question.says("11:00 to 11:20 with Ada Okafor.");
    assert!(
        clinic
            .visitor
            .find(Role::Button.named(QUESTION))
            .is_disabled()
    );
}

/// The list holds a hundred, and a practice has more patients than that.
#[tokio::test]
async fn anybody_can_be_found_and_booked() {
    let mut clinic = clinic().await;
    clinic.open(ELEVEN).await;
    // They all fit into the list, so nobody has to look for one.
    clinic.visitor.finds_no("Find a patient");
    let tess = patient("OR-000003", "Testina", "Exampleson", json!({}));
    let tess_name = json!({ "name": { "preferred": "Tess" } });
    let tess = {
        let mut tess = tess;
        crate::support::put(&mut tess, tess_name);
        tess
    };
    clinic.api.answers("GET", PATIENTS, &rows_of(&[tess], 340));
    clinic.visitor.open(ELEVEN).await;
    clinic
        .visitor
        .sees("1 of 340 patients are in the list. A name or a record number finds the others.");
    let asked = clinic.api.took("GET", PATIENTS).address;
    for part in ["pageSize=100", "active=true"] {
        assert!(asked.contains(part), "{asked}");
    }
    assert!(!asked.contains("q="), "{asked}");
    // The name that somebody is called by stands on the button.
    clinic.visitor.find("Book Tess");

    let zoe = patient("OR-000340", "Zoe", "Placeholder", json!({}));
    clinic
        .api
        .answers("GET", PATIENTS, &rows_of(std::slice::from_ref(&zoe), 1));
    clinic.visitor.fill("Find a patient", " place zo ");
    clinic.visitor.fill("Reason for visit", "Synthetic cough");
    clinic.visitor.leave("Find a patient").await;
    let asked = clinic.api.took("GET", PATIENTS).address;
    assert!(asked.contains("q=place+zo&"), "{asked}");
    clinic.visitor.sees("1 patient was found.");
    let chosen = clinic.visitor.find("Patient").chosen();
    assert_eq!(chosen, "Placeholder, Zoe (OR-000340)");
    let visit = answer(&mut clinic, json!({ "patientId": zoe["id"] }));
    clinic.api.answers("POST", APPOINTMENTS, &visit);
    clinic.visitor.press("Book Zoe").await;
    clinic
        .visitor
        .sees("Zoe Placeholder is booked on 12 Aug 2026 at 11:00");
    let [sent] = &booked(&clinic)[..] else {
        panic!("one visit is booked");
    };
    assert_eq!(sent["patientId"], zoe["id"]);
    assert_eq!(sent["reasonText"], "Synthetic cough");
}

#[tokio::test]
async fn a_search_that_finds_nobody_books_nobody() {
    let mut clinic = clinic().await;
    let everybody = clinic.patients.clone();
    clinic.tells();
    clinic
        .api
        .answers("GET", PATIENTS, &rows_of(&everybody, 340));
    clinic.visitor.open(ELEVEN).await;
    clinic.api.answers("GET", PATIENTS, &rows_of(&[], 0));
    clinic.visitor.fill("Find a patient", "Nobodyson");
    clinic.visitor.leave("Find a patient").await;
    clinic.visitor.sees("Nobody was found.");
    assert!(clinic.visitor.find("Patient").all(Role::Option).is_empty());
    assert!(
        clinic
            .visitor
            .find(Role::Button.named(QUESTION))
            .is_disabled()
    );
    // Without the words everybody is there again.
    clinic
        .api
        .answers("GET", PATIENTS, &rows_of(&everybody, 340));
    clinic.visitor.fill("Find a patient", "");
    clinic.visitor.leave("Find a patient").await;
    // The list has not changed yet, and the button names somebody. Whoever presses it has read that name.
    clinic.api.answers("GET", PATIENTS, &rows_of(&[], 0));
    let visit = answer(&mut clinic, json!({ "patientId": TESTINA }));
    clinic.api.answers("POST", APPOINTMENTS, &visit);
    clinic.visitor.fill("Find a patient", "Nobodyson");
    clinic.visitor.press("Book Testina").await;
    let [sent] = &booked(&clinic)[..] else {
        panic!("one visit is booked");
    };
    assert_eq!(sent["patientId"], TESTINA);
}

#[tokio::test]
async fn whoever_presses_twice_has_booked_once() {
    let mut clinic = clinic().await;
    for (different, is_theirs) in [
        (json!({}), true),
        (json!({ "patientId": EXAMPLA }), false),
        (json!({ "reasonText": null }), false),
        (
            json!({ "type": { "code": "ACUTE", "display": "Acute visit" } }),
            false,
        ),
        (json!({ "start": "2026-08-12T10:50:00.000Z" }), false),
        (json!({ "end": "2026-08-12T11:30:00.000Z" }), false),
    ] {
        clinic.visits.clear();
        clinic.open(ELEVEN).await;
        clinic.visitor.fill("Reason for visit", "Synthetic cough");
        // The first press has booked it and its answer got lost, or somebody else has taken the time.
        clinic.comes("11:00", 20, json!({ "reasonText": "Synthetic cough" }));
        let visit = clinic.visits[0].as_object_mut().unwrap();
        visit.extend(different.as_object().unwrap().clone());
        clinic.tells();
        clinic.visitor.press("Book Testina").await;
        let visitor = &clinic.visitor;
        if is_theirs {
            visitor.sees("Testina Patientsson is booked on 12 Aug 2026 at 11:00 for a follow-up.");
        } else {
            assert_eq!(visitor.status(), 422, "{different}");
            visitor.sees("This time is not free any more.");
        }
        assert!(booked(&clinic).is_empty());
    }
}

#[tokio::test]
async fn an_address_books_nobody_for_a_whole_day_or_for_no_time_at_all() {
    let mut clinic = clinic().await;
    let place = ELEVEN.strip_suffix("20").unwrap();
    for (minutes, can_be) in [("0", false), ("5", true), ("240", true), ("1440", false)] {
        clinic.open(&format!("{place}{minutes}")).await;
        let is_asked = clinic.visitor.all(Role::Dialog).len() == 1;
        assert_eq!(is_asked, can_be, "{minutes}");
    }
}
