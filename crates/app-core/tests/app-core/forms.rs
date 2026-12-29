//! Forms: what comes back onto the page when something is wrong, and what is taken from a browser at all.

use axum::Router;
use axum::http::Request;
use axum::routing::{get, post};
use maud::html;
use openrunic_app_core::testing::{self, Role, Server, StandIn, Visitor};
use openrunic_app_core::{
    Answer, Asked, Change, Form, Message, Mistakes, Page, PostForm, Reply, Visit, field, name, rows,
};
use openrunic_i18n::Language;
use openrunic_schema::Day;
use openrunic_ui::{Button, Press, Textarea};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

/// Where the API takes what this form sends.
const BOOKINGS: &str = "/bff/v0/bookings";

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Kind {
    Office,
    VideoCall,
}

/// One of every kind of field there is.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Booking {
    version: u32,
    patient: Patient,
    reason: String,
    r#type: Option<Kind>,
    is_urgent: bool,
    is_reminded: bool,
    place: String,
    needs: Vec<String>,
    lines: Vec<Line>,
    #[serde(skip_serializing)]
    step: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Patient {
    given: String,
    family_name: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Line {
    code: String,
    unit_count: String,
}

fn pages() -> Router {
    Router::new()
        .route("/booking", get(blank).post(save))
        .route("/booking/check", post(check))
        .route("/booking/cancel", post(cancel))
        .route("/booking/skip", post(skip))
        .route("/people", get(search).post(found))
        .route("/note", get(empty_note).post(refuse_note))
        .route("/place", get(empty_note).post(refuse_place))
        .route("/place/check", post(check_place))
        .route("/day", get(day))
}

async fn blank(visit: Visit) -> Answer {
    let draft = Booking {
        version: 3,
        place: "main".to_owned(),
        lines: vec![Line::default(), Line::default()],
        ..Booking::default()
    };
    Ok(page(&visit, &Form::new(&draft)))
}

async fn save(change: Change<Booking>) -> Answer<Reply> {
    let mut mistakes = change.values.check();
    if mistakes.is_empty() {
        match change.post::<Value>(BOOKINGS, &change.values).await {
            Ok(_) => return change.done("/booking", Message::done("Booked", "")),
            Err(refused) => mistakes = refused,
        }
    }
    let page = page(&change, &change.form(&mistakes));
    change.again(&mistakes, page)
}

async fn check(change: Change<Booking>) -> Answer<Reply> {
    let mistakes = change.values.check();
    change.ask(page(&change, &change.form_so_far(&mistakes)))
}

/// A button by itself, without a field.
async fn cancel(change: Change<()>) -> Answer<Reply> {
    change.done("/booking", Message::done("Cancelled", ""))
}

/// A button that only leads on.
async fn skip(change: Change<()>) -> Answer<Reply> {
    change.go("/booking")
}

impl Booking {
    fn check(&self) -> Mistakes {
        let mut mistakes = Mistakes::default();
        if self.patient.given.is_empty() {
            mistakes.at(name!(self.patient.given), "Enter a given name.");
        }
        if self.patient.family_name.is_empty() {
            mistakes.at(name!(self.patient.family_name), "Enter a family name.");
        }
        if self.r#type.is_none() {
            mistakes.at(name!(self.r#type), "Choose a kind of visit.");
        }
        if self.needs.len() > 1 {
            mistakes.at(name!(self.needs), "Choose one of them.");
        }
        for (row, line) in self.lines.iter().enumerate() {
            mistakes.within(name!(self.lines), row, line.check());
        }
        mistakes
    }
}

impl Line {
    fn check(&self) -> Mistakes {
        let mut mistakes = Mistakes::default();
        if !self.unit_count.chars().all(|c| c.is_ascii_digit()) {
            mistakes.at(name!(self.unit_count), "Enter a number.");
        }
        mistakes
    }
}

fn page(visit: &Visit, form: &Form<Booking>) -> Page {
    let kinds = [
        (None, "Not decided"),
        (Some(Kind::Office), "In the office"),
        (Some(Kind::VideoCall), "By video"),
    ];
    let (kind, place, needs) = (field!(form.r#type), field!(form.place), field!(form.needs));
    let body = html! {
        (field!(form.version).version())
        (field!(form.patient.given).input("Given name"))
        (field!(form.patient.family_name).input("Family name"))
        (field!(form.reason).textarea("Reason"))
        (kind.select("Kind of visit", kinds))
        (field!(form.is_urgent).checkbox("Urgent"))
        (field!(form.is_reminded).switch("Remind them"))
        (place.group("Where", html! {
            (place.radio("Main clinic", "main"))
            (place.radio("Harbour clinic", "harbour"))
        }))
        (needs.group("What they need", html! {
            (needs.option("A wheelchair", "wheelchair"))
            (needs.option("An interpreter", "interpreter"))
        }))
        @for (row, line) in rows!(form.lines).enumerate() {
            fieldset {
                legend { "Line " (row + 1) }
                (field!(line.code).input("Code"))
                (field!(line.unit_count).input("Units"))
            }
        }
        (Button {
            label: "Book",
            press: Press::SubmitAs { name: "step", value: "book" },
            ..Button::default()
        })
    };
    let form = PostForm {
        label: "Booking",
        class: "booking",
        live: "/booking/check",
        into: "#form",
        ..PostForm::new(visit.t, form, "/booking", body)
    };
    Page::new("Booking", html! { (form) })
}

/// What somebody has chosen from a list, by the identifiers of its rows.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Chosen {
    rows: Vec<Uuid>,
    step: String,
}

const SENT: &str = "/bff/v0/sent";

fn row(number: u8) -> Uuid {
    Uuid::from_bytes([number; 16])
}

fn list(visit: &Visit, form: &Form<Chosen>) -> Page {
    let rows = field!(form.rows);
    let press = |value| Press::SubmitAs {
        name: "step",
        value,
    };
    let body = html! {
        @if form.values.step == "ask" {
            (rows.hidden())
            (Button { label: "Yes, send them", press: press("send"), ..Button::default() })
            (Button { label: "Go back", press: press("back"), ..Button::default() })
        } @else {
            (rows.group("To send", html! {
                @for (number, label) in [(1, "The first"), (2, "The second"), (3, "The third")] {
                    (rows.option(label, &row(number).to_string()))
                }
            }))
            (Button { label: "Send", press: press("ask"), ..Button::default() })
        }
    };
    Page::new(
        "List",
        html! { (PostForm::new(visit.t, form, "/list", body)) },
    )
}

async fn choose(change: Change<Chosen>) -> Answer<Reply> {
    if change.values.step == "send" {
        let _: Value = change.check(SENT, &change.values).await?;
        return change.go("/list");
    }
    let nothing = Mistakes::default();
    change.ask(list(&change, &change.form(&nothing)))
}

#[tokio::test]
async fn several_rows_are_chosen_by_their_identifiers_and_go_along_with_the_question() {
    let api = StandIn::start().await;
    api.answers("POST", SENT, &json!({}));
    let blank = async |visit: Visit| list(&visit, &Form::new(&Chosen::default()));
    let app = testing::app(Router::new().route("/list", get(blank).post(choose)));
    let mut visitor = Server::new(app, &api).signed_in("biller");
    visitor.open("/list").await;
    visitor.tick("The first");
    visitor.tick("The third");
    visitor.press("Send").await;
    visitor.press("Go back").await;
    let ticked = ["The first", "The second", "The third"].map(|label| visitor.find(label).is_on());
    assert_eq!(ticked, [true, false, true]);
    visitor.press("Send").await;
    visitor.press("Yes, send them").await;
    assert_eq!(
        api.took("POST", SENT).json()["rows"],
        json!([row(1), row(3)])
    );
}

/// What has a form to itself: something to write, or a question with several answers.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Note {
    text: String,
    place: String,
}

async fn empty_note(visit: Visit) -> Answer {
    let note = Note::default();
    let form = Form::new(&note);
    Ok(alone(&visit, &form, visit.path == "/place"))
}

async fn refuse_note(change: Change<Note>) -> Answer<Reply> {
    let mut mistakes = Mistakes::default();
    mistakes.at(name!(change.values.text), "Write what happened.");
    let page = alone(&change, &change.form(&mistakes), false);
    change.again(&mistakes, page)
}

fn without_a_place(change: &Change<Note>) -> Mistakes {
    let mut mistakes = Mistakes::default();
    mistakes.at(name!(change.values.place), "Choose one.");
    mistakes
}

async fn refuse_place(change: Change<Note>) -> Answer<Reply> {
    let mistakes = without_a_place(&change);
    let page = alone(&change, &change.form(&mistakes), true);
    change.again(&mistakes, page)
}

async fn check_place(change: Change<Note>) -> Answer<Reply> {
    let mistakes = without_a_place(&change);
    change.ask(alone(&change, &change.form_so_far(&mistakes), true))
}

fn alone(visit: &Visit, form: &Form<Note>, is_place: bool) -> Page {
    let place = field!(form.place);
    let (address, live) = if is_place {
        ("/place", "/place/check")
    } else {
        ("/note", "")
    };
    let body = html! {
        @if is_place {
            (place.group("Where", html! { (place.radio("Main clinic", "main")) }))
        } @else {
            // It has the cursor from the beginning, because there is nothing else to do here.
            (Textarea { autofocus: true, ..field!(form.text).textarea("Note") })
        }
        (Button { label: "Send", ..Button::default() })
    };
    Page::new(
        "Note",
        html! { (PostForm { live, ..PostForm::new(visit.t, form, address, body) }) },
    )
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Search {
    q: String,
}

async fn search(visit: Visit) -> Answer {
    roster(&visit, &Form::new(&Search::default()), Ok(Vec::new()))
}

async fn found(change: Change<Search>) -> Answer<Reply> {
    let people = change.find("/bff/v0/people", &change.values).await;
    let mistakes = Mistakes::default();
    let page = roster(&change, &change.form(&mistakes), people)?;
    change.ask(page)
}

fn roster(visit: &Visit, form: &Form<Search>, people: Answer<Vec<String>>) -> Answer {
    let search = html! {
        (field!(form.q).input("Search"))
        (Button { label: "Look", ..Button::default() })
    };
    let list = form.part(visit, "the people", people, |people| {
        html! { ul { @for person in people { li { (person) } } } }
    })?;
    Ok(Page::new(
        "People",
        html! { (PostForm::new(visit.t, form, "/people", search)) (list) },
    ))
}

/// What an address can say about a day.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Shown {
    day: Option<Day>,
    page: Option<u32>,
    q: String,
    kind: Option<Kind>,
    only: Vec<String>,
    room: Option<Room>,
    is_open: Option<bool>,
}

#[derive(Deserialize)]
struct Room(u32);

async fn day(_: Visit, Asked(shown): Asked<Shown>) -> Answer {
    let said = format!(
        "{:?} {:?} {} {:?} {:?} {:?} {:?}",
        shown.day,
        shown.page,
        shown.q,
        shown.kind,
        shown.only,
        shown.room.map(|room| room.0),
        shown.is_open
    );
    Ok(Page::new("Day", html! { p { (said) } }))
}

async fn desk() -> (StandIn, Visitor) {
    let api = StandIn::start().await;
    api.says("POST", BOOKINGS, 201, &json!({}));
    let mut visitor = Server::new(testing::app(pages()), &api).signed_in("front-desk");
    visitor.open("/booking").await;
    (api, visitor)
}

/// Fills in everything, right or wrong.
fn fill_in(visitor: &mut Visitor) {
    visitor.fill("Given name", "Testina <b>");
    visitor.fill("Reason", "Cough\nsince Monday");
    visitor.choose("Kind of visit", "By video");
    visitor.tick("Urgent");
    visitor.tick("Remind them");
    visitor.choose("Where", "Harbour clinic");
    visitor.tick("An interpreter");
    visitor.fill(
        Role::TextBox.named("Code").within(Role::Group, "Line 1"),
        "99213",
    );
    visitor.fill(
        Role::TextBox.named("Units").within(Role::Group, "Line 2"),
        "two",
    );
}

#[tokio::test]
async fn whatever_was_typed_or_chosen_is_still_there_when_something_is_wrong() {
    let (api, mut visitor) = desk().await;
    fill_in(&mut visitor);
    visitor.press("Book").await;
    assert_eq!((visitor.status(), visitor.address()), (422, "/booking"));
    assert_eq!(visitor.find("Given name").value(), "Testina <b>");
    assert_eq!(visitor.find("Reason").value(), "Cough\nsince Monday");
    assert_eq!(visitor.find("Kind of visit").chosen(), "By video");
    assert!(visitor.find("Urgent").is_on() && visitor.find("Remind them").is_on());
    assert!(visitor.find("Harbour clinic").is_on() && !visitor.find("Main clinic").is_on());
    assert!(visitor.find("An interpreter").is_on() && !visitor.find("A wheelchair").is_on());
    let code = Role::TextBox.named("Code");
    assert_eq!(
        visitor.find(code.within(Role::Group, "Line 1")).value(),
        "99213"
    );
    assert_eq!(visitor.find(code.within(Role::Group, "Line 2")).value(), "");
    assert!(
        api.asked().is_empty(),
        "nothing was right, so nothing was sent"
    );
}

#[tokio::test]
async fn every_mistake_stands_at_its_field_and_above_the_form_with_a_way_there() {
    let (_, mut visitor) = desk().await;
    fill_in(&mut visitor);
    visitor.tick("A wheelchair");
    visitor.press("Book").await;
    let units = Role::TextBox.named("Units").within(Role::Group, "Line 2");
    assert_eq!(
        visitor.find("Family name").mistake().as_deref(),
        Some("Enter a family name.")
    );
    assert_eq!(
        visitor
            .find(Role::Group.named("What they need"))
            .mistake()
            .as_deref(),
        Some("Choose one of them.")
    );
    assert_eq!(
        visitor.find(units).mistake().as_deref(),
        Some("Enter a number.")
    );
    assert_eq!(visitor.find("Given name").mistake(), None);
    let summary = visitor.find(Role::Alert);
    summary.says("Fix these first");
    // In the order of the page, and not in the one in which they were found.
    let links: Vec<_> = summary
        .all(Role::Link)
        .iter()
        .map(|link| link.name())
        .collect();
    assert_eq!(links, ["Family name", "What they need", "Units"]);
    for mistake in [
        "Family name: Enter a family name.",
        "What they need: Choose one of them.",
        "Units: Enter a number.",
    ] {
        summary.says(mistake);
    }
    // The page begins with all of them, also for somebody who does not see it.
    visitor.focus().unwrap().says("Fix these first");
    visitor.press(Role::Link.named("Units")).await;
    assert_eq!(visitor.address(), "/booking#form-lines-1-unitCount");
}

/// A list can lose a row while somebody is choosing something in another one.
#[test]
fn a_row_can_have_ids_that_say_what_it_is_about() {
    let line = |code: &str| Line {
        code: code.to_owned(),
        ..Line::default()
    };
    let booking = Booking {
        lines: vec![line("ecg"), line("ferritin")],
        ..Booking::default()
    };
    let mut mistakes = Mistakes::default();
    mistakes.at("lines.1.unitCount", "Enter a number.");
    let form = Form::sent(&booking, &mistakes).named("booking");
    let fields: Vec<_> = rows!(form.lines)
        .map(|line| {
            let code = &line.values.code;
            let line = line.known_as(code);
            let units = field!(line.unit_count);
            units.draw("Units");
            [units.name, units.id]
        })
        .collect();
    // What it is sent as still goes by its place, or nobody could read the list.
    assert_eq!(
        fields,
        [
            ["lines.0.unitCount", "booking-ecg-unitCount"],
            ["lines.1.unitCount", "booking-ferritin-unitCount"]
        ]
    );
    let summary = form.summary(Language::En).into_string();
    assert!(
        summary.contains("\"#booking-ferritin-unitCount\""),
        "{summary}"
    );
}

#[tokio::test]
async fn a_form_with_a_single_field_has_the_cursor_in_it_and_no_list() {
    let (_, mut visitor) = desk().await;
    for (address, role, field, begins_there, says) in [
        ("/note", Role::TextBox, "Note", true, "Write what happened."),
        ("/place", Role::Group, "Where", false, "Choose one."),
    ] {
        visitor.open(address).await;
        assert_eq!(visitor.focus().is_some(), begins_there);
        visitor.press("Send").await;
        assert_eq!((visitor.status(), visitor.address()), (422, address));
        visitor.finds_no(Role::Alert);
        let wrong = visitor.find(role.named(field)).mistake();
        assert_eq!(wrong.as_deref(), Some(says));
        assert_eq!(visitor.focus().unwrap().name(), field);
    }
    // While somebody is there, the cursor stays where they are.
    visitor.leave("Main clinic").await;
    let wrong = visitor.find(Role::Group.named("Where")).mistake();
    assert_eq!(wrong.as_deref(), Some("Choose one."));
    assert!(visitor.focus().is_none());
    // What somebody writes is never taken for a part of the page.
    let typed = r#"x" id="form-text" autofocus"#;
    visitor.open("/note").await;
    visitor.fill("Note", typed);
    visitor.press("Send").await;
    assert_eq!(visitor.find("Note").value(), typed);
}

#[tokio::test]
async fn what_is_sent_is_what_was_shown_in_the_words_of_the_api() {
    let (api, mut visitor) = desk().await;
    fill_in(&mut visitor);
    visitor.fill("Family name", "Patientsson");
    visitor.fill(
        Role::TextBox.named("Units").within(Role::Group, "Line 2"),
        "2",
    );
    visitor.press("Book").await;
    visitor.sees("Booked");
    assert_eq!(
        api.took("POST", BOOKINGS).json(),
        json!({
            "version": 3,
            "patient": { "given": "Testina <b>", "familyName": "Patientsson" },
            "reason": "Cough\nsince Monday",
            "type": "VIDEO_CALL",
            "isUrgent": true,
            "isReminded": true,
            "place": "harbour",
            "needs": ["interpreter"],
            "lines": [{ "code": "99213", "unitCount": "" }, { "code": "", "unitCount": "2" }],
        })
    );
}

#[test]
fn what_is_wrong_with_all_of_a_form_is_not_in_one_of_its_fields() {
    let mut mistakes = Mistakes::default();
    assert!(!mistakes.are_in_fields());
    // A question that was confirmed stays open for this one, because there is no field behind it to put right.
    mistakes.at("", "Somebody has changed it.");
    assert!(!mistakes.are_in_fields() && !mistakes.is_empty());
    mistakes.at("reason", "Say why.");
    assert!(mistakes.are_in_fields());
}

#[tokio::test]
async fn what_the_api_refuses_stands_at_the_field_that_it_names() {
    let (api, mut visitor) = desk().await;
    let issues = json!([
        { "path": "lines.0.code", "message": "There is no such code." },
        { "path": "insurance", "message": "The coverage has ended." },
    ]);
    api.says(
        "POST",
        BOOKINGS,
        422,
        &json!({ "title": "Not valid", "errors": issues }),
    );
    fill_in(&mut visitor);
    visitor.fill("Family name", "Patientsson");
    visitor.fill(
        Role::TextBox.named("Units").within(Role::Group, "Line 2"),
        "2",
    );
    visitor.press("Book").await;
    assert_eq!(visitor.status(), 422);
    let code = visitor.find(Role::TextBox.named("Code").within(Role::Group, "Line 1"));
    assert_eq!(code.mistake().as_deref(), Some("There is no such code."));
    let summary = visitor.find(Role::Alert);
    summary.says("Code: There is no such code.");
    // No field shows this one, and it must not get lost.
    summary.says("The coverage has ended.");
    assert_eq!(summary.all(Role::Link).len(), 1);
    // Only the API knows it, so whoever looked the form over while somebody goes on typing would take it away.
    let form = visitor.find(Role::Form.named("Booking"));
    assert_eq!(form.attribute("data-live"), None);
}

#[tokio::test]
async fn a_change_that_was_refused_as_a_whole_says_why_and_one_without_an_answer_claims_nothing() {
    let (api, mut visitor) = desk().await;
    fill_in(&mut visitor);
    visitor.fill("Family name", "Patientsson");
    visitor.fill(
        Role::TextBox.named("Units").within(Role::Group, "Line 2"),
        "2",
    );
    let detail = "The room is taken at that time.";
    api.says(
        "POST",
        BOOKINGS,
        409,
        &json!({ "title": "Conflict", "detail": detail, "requestId": "req-7" }),
    );
    visitor.press("Book").await;
    let summary = visitor.find(Role::Alert);
    summary.says("That request was refused");
    summary.says(detail);
    summary.says("Request id req-7");
    // No field is wrong, so what is said gets the cursor.
    assert!(
        visitor
            .focus()
            .is_some_and(|focus| focus.text().contains(detail))
    );
    // What is gone is not the screen that somebody is looking at, and only the API knows what it is.
    let gone = json!({ "title": "Not found", "detail": "No such patient." });
    api.says("POST", BOOKINGS, 404, &gone);
    visitor.press("Book").await;
    let summary = visitor.find(Role::Alert);
    summary.says("Not found No such patient.");
    api.is_silent("POST", BOOKINGS);
    visitor.press("Book").await;
    let summary = visitor.find(Role::Alert);
    summary.says("No answer from the server");
    summary.says("It is not certain whether this was saved.");
    assert_eq!(visitor.find("Family name").value(), "Patientsson");
    // Without a session there is no form to go back to.
    api.says("POST", BOOKINGS, 401, &json!({ "title": "Unauthorized" }));
    visitor.press("Book").await;
    assert_eq!(visitor.address(), "/sign-in?next=%2Fbooking&reason=expired");
}

#[tokio::test]
async fn while_somebody_fills_it_in_only_the_fields_they_have_left_say_something() {
    let (api, mut visitor) = desk().await;
    visitor.leave("Given name").await;
    assert_eq!((visitor.status(), visitor.address()), (200, "/booking"));
    assert_eq!(
        visitor.find("Given name").mistake().as_deref(),
        Some("Enter a given name.")
    );
    assert_eq!(visitor.find("Family name").mistake(), None);
    visitor.finds_no(Role::Alert);
    // The cursor is where they are, and nothing takes it away.
    assert!(visitor.focus().is_none());
    visitor.fill("Given name", "Testina");
    let units = Role::TextBox.named("Units").within(Role::Group, "Line 1");
    visitor.fill(units, "two");
    visitor.leave(units).await;
    assert_eq!(visitor.find("Given name").mistake(), None);
    assert_eq!(
        visitor.find(units).mistake().as_deref(),
        Some("Enter a number.")
    );
    visitor.leave("Family name").await;
    // What was left earlier still counts.
    assert_eq!(
        visitor.find(units).mistake().as_deref(),
        Some("Enter a number.")
    );
    assert_eq!(
        visitor.find("Family name").mistake().as_deref(),
        Some("Enter a family name.")
    );
    assert!(
        api.asked().is_empty(),
        "looking a form over records nothing"
    );
}

#[tokio::test]
async fn once_it_was_sent_every_mistake_stays_until_it_is_put_right() {
    let (_, mut visitor) = desk().await;
    let listed = |visitor: &Visitor| {
        let links = visitor.all(Role::Alert).into_iter().flat_map(|alert| {
            let links = alert.all(Role::Link).into_iter();
            links.map(|link| link.name()).collect::<Vec<_>>()
        });
        links.collect::<Vec<_>>()
    };
    let (given, family, kind) = ("Given name", "Family name", "Kind of visit");
    visitor.press("Book").await;
    assert_eq!(listed(&visitor), [given, family, kind]);
    visitor.fill("Given name", "Testina");
    visitor.leave("Given name").await;
    assert_eq!((visitor.status(), visitor.address()), (200, "/booking"));
    assert_eq!(listed(&visitor), [family, kind]);
    assert_eq!(
        visitor.find("Family name").mistake().as_deref(),
        Some("Enter a family name.")
    );
    // The cursor is where they are, and nothing takes it away.
    assert!(visitor.focus().is_none());
    visitor.fill("Given name", "");
    visitor.fill("Family name", "Patientsson");
    visitor.leave("Family name").await;
    assert_eq!(listed(&visitor), [given, kind]);
    visitor.fill("Given name", "Testina");
    visitor.choose("Kind of visit", "By video");
    visitor.leave("Kind of visit").await;
    assert!(listed(&visitor).is_empty());
    visitor.press("Book").await;
    assert_eq!(visitor.status(), 200);
    visitor.sees("Booked");
}

#[test]
fn nobody_looks_a_form_over_that_a_dialog_covers() {
    let draft = Booking::default();
    let drawn = |form: &Form<Booking>, body| {
        let form = PostForm {
            live: "/booking/check",
            ..PostForm::new(Language::En, form, "/booking", body)
        };
        html! { (form) }.into_string()
    };
    let form = Form::new(&draft);
    assert!(drawn(&form, html! {}).contains("data-live"));
    // What is wrong is said in the dialog then, and this is how the form knows of it.
    let dialog = html! { dialog open { (form.summary(Language::En)) } };
    assert!(!drawn(&form, dialog).contains("data-live"));
}

#[test]
fn the_state_a_record_was_seen_in_is_not_which_record_it_is() {
    let draft = Booking::default();
    let form = Form::new(&draft);
    let written = field!(form.version).version().into_string();
    assert_eq!(
        written,
        r#"<input type="hidden" name="version" value="0" data-version>"#
    );
    let written = field!(form.version).hidden().into_string();
    assert_eq!(written, r#"<input type="hidden" name="version" value="0">"#);
}

#[tokio::test]
async fn a_form_says_everything_that_the_program_in_the_browser_needs() {
    let (_, visitor) = desk().await;
    let form = visitor.find(Role::Form.named("Booking"));
    for (name, value) in [
        ("id", "form"),
        ("method", "post"),
        ("action", "/booking"),
        ("class", "booking"),
        ("data-live", "/booking/check"),
        ("data-into", "#form"),
    ] {
        assert_eq!(form.attribute(name), Some(value), "{name}");
    }
    // The browser would say what is wrong in its own words, one field at a time.
    assert!(form.attribute("novalidate").is_some());
    assert_eq!(form.attribute("data-plain"), None);
}

#[tokio::test]
async fn two_forms_on_a_page_have_names_of_their_own() {
    let visitor = crate::support::shown(html! {
        @for (id, label) in [("search", "Search"), ("invite", "Invite")] {
            @let search = Search::default();
            @let form = Form::new(&search).named(id);
            (PostForm { label, plain: id == "invite", ..PostForm::new(
                openrunic_i18n::Language::En,
                &form,
                "/people",
                html! { (field!(form.q).input(label)) },
            ) })
        }
    })
    .await;
    assert_eq!(
        visitor.find(Role::TextBox.named("Invite")).attribute("id"),
        Some("invite-q")
    );
    assert_eq!(
        visitor.find(Role::Form.named("Search")).attribute("id"),
        Some("search")
    );
    assert!(
        visitor
            .find(Role::Form.named("Invite"))
            .attribute("data-plain")
            .is_some()
    );
}

#[tokio::test]
async fn a_search_that_failed_is_tried_again_with_the_same_words() {
    let api = StandIn::start().await;
    let mut visitor = Server::new(testing::app(pages()), &api).signed_in("front-desk");
    visitor.open("/people").await;
    visitor.fill("Search", "Tess");
    api.is_silent("GET", "/bff/v0/people");
    visitor.press("Look").await;
    visitor
        .find(Role::Alert)
        .says("openrunic could not reach the server, so the people did not load.");
    assert_eq!(visitor.find("Search").value(), "Tess");
    api.answers("GET", "/bff/v0/people", &["Testina Patientsson"]);
    visitor.press("Try again").await;
    visitor.sees("Testina Patientsson");
    assert_eq!(visitor.find("Search").value(), "Tess");
    assert_eq!(
        api.took("GET", "/bff/v0/people").address,
        "/bff/v0/people?q=Tess"
    );
    // An address is kept, sent on and written into logs, and whom somebody looks for is nobody else's business.
    assert_eq!(visitor.address(), "/people");
}

/// What the server says about a form that was sent with this in it.
async fn sent(address: &str, body: &str) -> (u16, String) {
    let (_, mut visitor) = desk().await;
    let request = Request::post(address)
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body.to_owned())
        .unwrap();
    let answer = visitor.send(request).await;
    (
        answer.status().as_u16(),
        String::from_utf8(answer.into_body()).unwrap(),
    )
}

#[tokio::test]
async fn what_no_form_of_ours_sends_is_refused_and_not_passed_over() {
    let deep = ["a"; 9].join(".");
    for (body, why) in [
        // Somebody typed something into this field, and it would be gone without a word.
        (
            "nickname=Tess",
            "the form has no field &quot;nickname&quot;",
        ),
        (
            "patient.nickname=Tess",
            "the form has no field &quot;nickname&quot;",
        ),
        ("reason=a&reason=b", "a field was sent twice"),
        ("patient=Tess", "a text where a group of fields belongs"),
        ("reason.more=x", "a group of fields where a text belongs"),
        ("version=many", "a text that is not a number"),
        ("version=-1", "a text that is not a number"),
        ("isUrgent=on", "a text that is neither true nor false"),
        ("lines.first.code=x", "a list whose rows are not numbered"),
        (&format!("{deep}=x"), "a name with too many parts"),
    ] {
        let (status, page) = sent("/booking", body).await;
        assert_eq!(status, 400, "{body}");
        assert!(page.contains(why), "{body}: {page}");
    }
    assert_eq!(sent("/booking/cancel", "reason=x").await.0, 400);
    assert_eq!(sent("/booking/cancel", "").await.0, 303);
}

#[tokio::test]
async fn a_button_that_only_leads_on_leads_there_without_a_word() {
    let (_, mut visitor) = desk().await;
    let mut press = async |address: &str| {
        let request = Request::post(address)
            .header("sec-fetch-site", "same-origin")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(String::new())
            .unwrap();
        let answer = visitor.send(request).await;
        assert_eq!(answer.status(), 303, "{address}");
        assert_eq!(answer.headers()["location"], "/booking", "{address}");
        let mut cookies = answer.headers().get_all("set-cookie").iter();
        cookies.any(|cookie| cookie.to_str().unwrap().contains("said"))
    };
    assert!(press("/booking/cancel").await, "whatever is done is said");
    assert!(!press("/booking/skip").await);
}

#[tokio::test]
async fn rows_come_in_the_order_of_their_numbers_and_an_end_of_a_line_is_one_sign() {
    let (api, mut visitor) = desk().await;
    let body = "patient.given=A&patient.familyName=B&type=OFFICE&reason=one%0D%0Atwo\
                &lines.10.code=ten&lines.9.code=nine&lines.0.code=none";
    let request = Request::post("/booking")
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body.to_owned())
        .unwrap();
    assert_eq!(visitor.send(request).await.status(), 303);
    let sent = api.took("POST", BOOKINGS).json();
    let codes: Vec<_> = sent["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["code"].clone())
        .collect();
    assert_eq!(codes, ["none", "nine", "ten"]);
    assert_eq!(sent["reason"], "one\ntwo");
}

#[tokio::test]
async fn an_address_shows_the_page_whatever_it_says() {
    let (_, mut visitor) = desk().await;
    for (query, understood) in [
        ("", "None None  None [] None None"),
        (
            "?day=2026-08-12&page=2&q=Tess&kind=OFFICE",
            "Some(Day(2026-08-12)) Some(2) Tess Some(Office) [] None None",
        ),
        // One word that makes no sense does not take the others with it.
        (
            "?day=tomorrow&page=2&kind=NONE&q=Tess",
            "None Some(2) Tess None [] None None",
        ),
        // Other programs add to an address, and some people type into it.
        ("?utm_source=mail&page=2", "None Some(2)  None [] None None"),
        (
            "?q=one&q=two&only=a&only=b",
            "None None one None [\"a\", \"b\"] None None",
        ),
        ("?page=", "None None  None [] None None"),
        ("?q.more=x&page=3", "None Some(3)  None [] None None"),
        (
            "?room=7&is_open=false",
            "None None  None [] Some(7) Some(false)",
        ),
        ("?room=none&is_open=no", "None None  None [] None None"),
    ] {
        visitor.open(&format!("/day{query}")).await;
        assert_eq!(visitor.status(), 200, "{query}");
        visitor.sees(understood);
    }
}
