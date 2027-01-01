//! What stands around every page.

use axum::http::Request;
use openrunic_api_portal::home::HomeAnswer;
use openrunic_api_portal::path;
use openrunic_app_core::testing::{Element, Role, Visitor};
use serde_json::json;

use crate::support::{
    TOOLS, appointments, assistant, home, id, portal, problem, signed_in, statement_in_full,
    thread, video_call, visit,
};

/// The sections, in the order of the navigation.
const SECTIONS: [(&str, &str); 6] = [
    ("Home", "/"),
    ("Health record", "/health-record"),
    ("Messages", "/messages"),
    ("Appointments", "/appointments"),
    ("Forms", "/forms"),
    ("Bills", "/bills"),
];

/// The names in the navigation, and where they lead.
fn navigation(visitor: &Visitor) -> Vec<(String, String)> {
    let navigation = visitor.find(Role::Navigation);
    let links = navigation.all(Role::Link);
    links
        .iter()
        .map(|link| (link.name(), link.attribute("href").unwrap().to_owned()))
        .collect()
}

fn named(sections: &[(&str, &str)]) -> Vec<(String, String)> {
    let own = |(name, address): &(&str, &str)| ((*name).to_owned(), (*address).to_owned());
    sections.iter().map(own).collect()
}

#[tokio::test]
async fn every_section_is_a_link_in_the_navigation_once() {
    let (mut visitor, _api) = signed_in().await;
    visitor.open("/").await;
    assert_eq!(visitor.find(Role::Navigation).name(), "Portal sections");
    assert_eq!(navigation(&visitor), named(&SECTIONS));
}

/// A long one says where the bar on a phone may break it. Read out with that in it, it could sound like several words.
#[tokio::test]
async fn a_name_in_the_navigation_is_heard_in_one_piece() {
    let (mut visitor, api) = signed_in().await;
    api.answers("GET", TOOLS, &assistant(&[]));
    for language in ["en", "es"] {
        visitor.reads(language);
        visitor.open("/").await;
        let links = visitor.find(Role::Navigation).all(Role::Link);
        let seen: Vec<_> = links.iter().map(Element::text).collect();
        assert!(seen.iter().any(|name| name.contains('\u{ad}')), "{seen:?}");
        let heard: Vec<_> = links.iter().map(Element::name).collect();
        assert_eq!(
            heard,
            seen.iter()
                .map(|name| name.replace('\u{ad}', ""))
                .collect::<Vec<_>>()
        );
    }
}

#[tokio::test]
async fn the_assistant_is_the_last_section_and_only_where_there_is_one() {
    let (mut visitor, api) = signed_in().await;
    api.answers("GET", TOOLS, &assistant(&[]));
    visitor.open("/").await;
    let with_it = [&SECTIONS[..], &[("Assistant", "/assistant")]].concat();
    assert_eq!(navigation(&visitor), named(&with_it));

    for status in [403, 404, 500, 501] {
        api.says("GET", TOOLS, status, &problem(status, "No."));
        visitor.open("/").await;
        assert_eq!(visitor.status(), 200, "{status}");
        assert_eq!(navigation(&visitor), named(&SECTIONS), "{status}");
    }
    api.is_silent("GET", TOOLS);
    visitor.open("/").await;
    assert_eq!(navigation(&visitor), named(&SECTIONS));
}

#[tokio::test]
async fn the_navigation_says_where_somebody_is_and_not_with_a_colour_alone() {
    let (mut visitor, api) = signed_in().await;
    api.answers("GET", path::MESSAGES, &[thread(7, "Your results")]);
    api.answers("GET", path::STATEMENTS, &[statement_in_full(8)]);
    let message = format!("/messages/{}", crate::support::id(7));
    let bill = format!("/bills/{}", crate::support::id(8));
    for (address, section) in [
        ("/", Some("Home")),
        ("/health-record", Some("Health record")),
        ("/messages", Some("Messages")),
        (&message, Some("Messages")),
        ("/appointments", Some("Appointments")),
        ("/forms/intake", Some("Forms")),
        ("/bills", Some("Bills")),
        (&bill, Some("Bills")),
        // It begins like a section and is none.
        ("/billsandmore", None),
        ("/nowhere", None),
    ] {
        visitor.open(address).await;
        let links = visitor.find(Role::Navigation).all(Role::Link);
        let here = links
            .iter()
            .filter(|link| link.attribute("aria-current") == Some("page"));
        let here: Vec<_> = here.map(Element::name).collect();
        let expected: Vec<_> = section.iter().map(|name| (*name).to_owned()).collect();
        assert_eq!(here, expected, "{address}");
    }
}

#[tokio::test]
async fn a_page_has_the_places_a_screen_reader_goes_to() {
    let (mut visitor, _api) = signed_in().await;
    for address in ["/", "/messages", "/appointments", "/bills", "/nowhere"] {
        visitor.open(address).await;
        for place in [
            Role::Banner,
            Role::Main,
            Role::Navigation,
            Role::ContentInfo,
        ] {
            assert_eq!(visitor.all(place).len(), 1, "{address}");
        }
        let main = visitor.find(Role::Main);
        assert_eq!(main.attribute("id"), Some("portal-main"));
        // The browser takes the focus there only when it can have it.
        assert_eq!(main.attribute("tabindex"), Some("-1"));
        let first = &visitor.all(Role::Link)[0];
        assert_eq!(
            (first.name(), first.attribute("href")),
            ("Skip to content".to_owned(), Some("#portal-main"))
        );
    }
}

/// How deep each heading of a page is, in the order of the page.
async fn depths(visitor: &mut Visitor, address: &str) -> Vec<u32> {
    let request = Request::get(address).body(String::new()).unwrap();
    let answer = visitor.send(request).await;
    let page = String::from_utf8(answer.into_body()).unwrap();
    let headings = page.split("<h").skip(1);
    let depths = headings.filter_map(|rest| rest.chars().next()?.to_digit(10));
    depths.collect()
}

#[tokio::test]
async fn the_headings_of_every_page_go_down_one_step_at_a_time() {
    let (mut visitor, api) = signed_in().await;
    let home = HomeAnswer {
        next_appointment: Some(video_call()),
        ..home()
    };
    api.answers("GET", path::HOME, &home);
    let all = appointments(vec![video_call()], vec![visit()]);
    api.answers("GET", path::APPOINTMENTS, &all);
    api.answers("GET", path::MESSAGES, &[thread(1, "Your results")]);
    api.answers("GET", path::STATEMENTS, &[statement_in_full(2)]);
    let conversation = format!("/messages/{}", id(1));
    let bill = format!("/bills/{}", id(2));
    for (address, expected) in [
        ("/", &[1, 2, 2, 2, 2][..]),
        ("/appointments", &[1, 2, 3, 2, 3]),
        ("/messages", &[1, 2, 2]),
        (&conversation, &[1, 2, 2]),
        ("/bills", &[1, 2]),
        (&bill, &[1, 2]),
        ("/nowhere", &[1]),
    ] {
        assert_eq!(depths(&mut visitor, address).await, expected, "{address}");
    }
}

#[tokio::test]
async fn the_page_says_whose_record_it_is() {
    let (mut visitor, _api) = signed_in().await;
    visitor.open("/bills").await;
    let banner = visitor.find(Role::Banner);
    banner.says("Patient portal");
    banner.says("Testina Patientsson");
    banner.says("Record number OR-100482");
    // Whoever signed in is somebody else, as a mother is who reads the record of her child.
    visitor.does_not_see("Alex Example");
}

#[tokio::test]
async fn a_name_that_does_not_come_takes_nothing_else_with_it() {
    let (mut visitor, api) = signed_in().await;
    api.says("GET", path::PATIENT, 500, &problem(500, "It is broken."));
    visitor.open("/appointments").await;
    assert_eq!(visitor.status(), 200);
    visitor.sees("You have no appointments.");
    visitor.does_not_see("Record number");
    visitor.does_not_see("Testina");
    assert_eq!(navigation(&visitor), named(&SECTIONS));
    visitor.find(Role::Button.named("Sign out"));
}

#[tokio::test]
async fn every_page_says_what_the_portal_is_and_what_to_do_in_an_emergency() {
    let (mut visitor, _api) = signed_in().await;
    for address in ["/", "/messages", "/nowhere"] {
        visitor.open(address).await;
        let foot = visitor.find(Role::ContentInfo);
        foot.says("This portal shows the record your care team keeps.");
        foot.says("For a medical emergency, call the emergency services on your local number.");
    }
}

/// The page as the browser gets it, with what it does not show yet.
async fn html(visitor: &mut Visitor, address: &str) -> String {
    let request = Request::get(address)
        .header("sec-fetch-site", "none")
        .body(String::new())
        .unwrap();
    String::from_utf8(visitor.send(request).await.into_body()).unwrap()
}

#[tokio::test]
async fn every_row_has_an_id_by_which_the_browser_knows_it_again() {
    let (mut visitor, api) = signed_in().await;
    let all = appointments(vec![video_call()], vec![visit()]);
    api.answers("GET", path::APPOINTMENTS, &all);
    api.answers("GET", path::MESSAGES, &[thread(7, "Your results")]);
    api.answers("GET", path::STATEMENTS, &[statement_in_full(8)]);
    let statement = format!("statement-{}", id(8));
    for (address, rows) in [
        (
            "/appointments",
            vec![
                format!("appointment-{}", id(1)),
                format!("appointment-{}", id(2)),
            ],
        ),
        (
            "/messages",
            vec![format!("thread-{}", id(7)), format!("message-{}", id(700))],
        ),
        ("/bills", vec![statement.clone()]),
        (
            &format!("/bills/{}", id(8)),
            vec![statement, "line-a".to_owned(), "line-b".to_owned()],
        ),
    ] {
        let page = html(&mut visitor, address).await;
        for row in rows {
            assert!(page.contains(&format!("id=\"{row}\"")), "{address}: {row}");
        }
    }
}

/// What the stylesheet says about this at every width.
fn rule(what: &str) -> &'static str {
    let styles = include_str!("../../src/styles.css");
    let (_, rest) = styles.split_once(&format!("\n{what} {{")).unwrap();
    rest.split_once('}').unwrap().0
}

/// No browser lays out the pages in these tests, so this is about the lines without which it goes wrong in one.
#[test]
fn free_text_stays_in_its_place_and_nothing_lies_on_the_navigation() {
    for (what, line) in [
        // A name may be longer than a phone is wide.
        (".portal__masthead", "overflow-wrap: anywhere;"),
        (".portal__main", "overflow-wrap: anywhere;"),
        // What somebody has written on several lines is read on several lines.
        (".portal-message__body", "white-space: pre-line;"),
        // The bar at the lower edge of a phone covers neither what has the focus nor "Message sent.", or that would
        // cover the bar.
        ("html", "scroll-padding-bottom: var(--portal-bar);"),
        (
            ".or-messages",
            "bottom: calc(var(--portal-bar) + var(--space-5));",
        ),
    ] {
        assert!(rule(what).contains(line), "{what}");
    }
}

#[tokio::test]
async fn whoever_is_cut_off_reads_what_helps_a_patient() {
    let (server, _stranger_api) = portal(&[]).await;
    let mut pages = vec![html(&mut server.visitor(), "/sign-in").await];
    let (mut visitor, _api) = signed_in().await;
    for address in ["/", "/messages", "/nowhere", "/expert"] {
        pages.push(html(&mut visitor, address).await);
    }
    for page in pages {
        assert!(page.contains("Cannot reach the patient portal"));
        // Nobody at home goes on on paper, or has a server to look after.
        assert!(!page.contains("on paper"));
    }
}

#[tokio::test]
async fn whoever_signs_out_leaves_nothing_behind() {
    let (mut visitor, api) = signed_in().await;
    api.answers("GET", path::MESSAGES, &[thread(7, "Your results")]);
    visitor.open("/messages").await;
    assert_eq!(visitor.header("cache-control"), Some("no-store"));
    // The program in the browser knows this form by its address, which is also that of the form for an empty room, and
    // empties the page before the browser itself sends it.
    let page = html(&mut visitor, "/messages").await;
    assert_eq!(page.matches(r#" action="/sign-out""#).count(), 2, "{page}");
    assert!(page.contains(r#" action="/sign-out" data-plain"#), "{page}");
    visitor.press("Sign out").await;
    assert_eq!(visitor.address(), "/sign-in");
    visitor.does_not_see("Your results");
    visitor.does_not_see("Testina");
    let asked = api.asked().len();
    visitor.open("/messages").await;
    assert_eq!(
        visitor.address(),
        "/sign-in?next=%2Fmessages&reason=expired"
    );
    assert_eq!(
        api.asked().len(),
        asked,
        "nobody is signed in, and the API was asked"
    );
}

/// What a page says about a failure, in the words for the staff.
const FOR_THE_STAFF: [&str; 5] = [
    "role",
    "admin",
    "server",
    "identifier",
    "openrunic could not",
];

#[tokio::test]
async fn a_page_that_does_not_come_says_so_in_the_words_of_its_section_and_tries_again() {
    for (address, api_path, heading, lede, words) in [
        (
            "/",
            path::HOME,
            "Home",
            "What needs your attention today.",
            "Your home summary did not load.",
        ),
        (
            "/messages",
            path::MESSAGES,
            "Messages",
            "Read what your care team has written and reply.",
            "Your messages did not load.",
        ),
        (
            "/appointments",
            path::APPOINTMENTS,
            "Appointments",
            "What is booked and what has already happened.",
            "Your appointments did not load.",
        ),
        (
            "/bills",
            path::STATEMENTS,
            "Bills",
            "Every statement the practice has issued",
            "Your statements did not load.",
        ),
    ] {
        let (mut visitor, api) = signed_in().await;
        api.says("GET", api_path, 500, &problem(500, "It is broken."));
        visitor.open(address).await;
        assert_eq!(visitor.status(), 500, "{address}");
        assert_eq!(visitor.tab(), format!("{heading} - patient portal"));
        visitor.sees(lede);
        let alert = visitor.find(Role::Alert);
        alert.says(words);
        alert.says(
            "Check your connection, then try again. If it keeps failing, message your care team.",
        );
        // The portal is nobody who could say "we", and it does not raise its voice.
        let said = alert.text().to_lowercase();
        assert!(!said.contains('!') && !said.split_whitespace().any(|word| word == "we"));
        for word in FOR_THE_STAFF {
            visitor.does_not_see(word);
        }

        api.says("GET", api_path, 501, &problem(501, "Not yet."));
        visitor.press("Try again").await;
        visitor.sees("This page is not here.");
        visitor.does_not_see(lede);
        visitor.finds_no("Try again");
    }
}

#[tokio::test]
async fn trying_again_helps_when_the_api_is_back() {
    let (mut visitor, api) = signed_in().await;
    api.is_silent("GET", path::MESSAGES);
    visitor.open("/messages").await;
    visitor.sees("Your messages did not load.");
    api.answers("GET", path::MESSAGES, &[thread(7, "Your results")]);
    visitor.press("Try again").await;
    assert_eq!(visitor.address(), "/messages");
    visitor.sees("Is Thursday possible?");
}

#[tokio::test]
async fn trying_again_leads_to_where_somebody_was() {
    let (mut visitor, api) = signed_in().await;
    api.is_silent("GET", path::HEALTH_RECORD);
    let address = format!("/health-record?ask={}", id(3));
    visitor.open(&address).await;
    visitor.sees("Your health record did not load.");
    let again = visitor.find(Role::Link.named("Try again"));
    assert_eq!(again.attribute("href"), Some(address.as_str()));
}

#[tokio::test]
async fn somebody_whose_access_was_switched_off_is_told_whom_to_ask() {
    let (mut visitor, api) = signed_in().await;
    for path in [path::PATIENT, path::HOME] {
        api.says(
            "GET",
            path,
            403,
            &problem(403, "The portal is not enabled."),
        );
    }
    visitor.open("/").await;
    assert_eq!(visitor.status(), 403);
    visitor.sees("You cannot open this.");
    visitor
        .sees("Your access to the portal may have been switched off. Ask your practice about it.");
    visitor.finds_no("Try again");
    visitor.find(Role::Button.named("Sign out"));
}

#[tokio::test]
async fn an_address_that_leads_nowhere_says_so_and_has_the_sections() {
    let (mut visitor, _api) = signed_in().await;
    for address in ["/nowhere", "/bills/7/lines", "/messages/not-a-number"] {
        visitor.open(address).await;
        assert_eq!(visitor.status(), 404, "{address}");
        visitor.sees("This page is not here.");
        visitor.finds_no("Try again");
        assert_eq!(navigation(&visitor), named(&SECTIONS));
        for word in FOR_THE_STAFF {
            visitor.does_not_see(word);
        }
    }
}

#[tokio::test]
async fn the_assistant_is_offered_where_it_can_answer_and_nowhere_else() {
    let (mut visitor, api) = signed_in().await;
    api.answers("GET", TOOLS, &assistant(&["visits.list", "bills.list"]));
    for (address, offer) in [
        (
            "/appointments",
            Some((
                "Ask the assistant about your appointments",
                "/assistant?about=visits",
            )),
        ),
        (
            "/bills",
            Some((
                "Ask the assistant about your bills",
                "/assistant?about=bills",
            )),
        ),
        ("/", None),
        ("/messages", None),
        ("/nowhere", None),
    ] {
        visitor.open(address).await;
        let links = visitor.find(Role::Main).all(Role::Link);
        let links = links
            .iter()
            .filter(|link| link.name().starts_with("Ask the assistant"));
        let found: Vec<_> = links
            .map(|link| (link.name(), link.attribute("href").unwrap().to_owned()))
            .collect();
        let expected = offer.map(|(name, address)| (name.to_owned(), address.to_owned()));
        assert_eq!(found, Vec::from_iter(expected), "{address}");
    }

    // The practice has let it read the record, and nothing about visits.
    api.answers("GET", TOOLS, &assistant(&["record.list", "bills.list"]));
    visitor.open("/appointments").await;
    visitor.does_not_see("Ask the assistant");
}

#[tokio::test]
async fn the_page_of_the_assistant_is_a_section_like_every_other() {
    let (mut visitor, api) = signed_in().await;
    api.answers("GET", TOOLS, &assistant(&["record.list"]));
    visitor.open("/assistant").await;
    let main = visitor.find(Role::Main);
    main.says(
        "Your record Assistant Ask a question about what your care team has written down, and see the records each answer \
         came from. What this can and cannot do",
    );
    visitor.find("Your question");
    let here = visitor.find(Role::Navigation).all(Role::Link);
    let here = here
        .iter()
        .find(|link| link.attribute("aria-current") == Some("page"));
    assert_eq!(here.unwrap().name(), "Assistant");
    // The assistant is not offered on its own page.
    visitor.does_not_see("Ask the assistant");
    assert_eq!(depths(&mut visitor, "/assistant").await, [1]);
}

#[tokio::test]
async fn without_an_assistant_its_address_is_one_that_leads_nowhere() {
    let (mut visitor, api) = signed_in().await;
    for status in [404, 500] {
        api.says("GET", TOOLS, status, &problem(status, "No."));
        visitor.open("/nowhere").await;
        let nowhere = visitor.text();
        visitor.open("/assistant").await;
        assert_eq!(visitor.status(), 404);
        assert_eq!(visitor.text(), nowhere);
        assert_eq!(visitor.tab(), "This page is not here. - patient portal");
    }
    // Where there is one, its page can still fail, and then it is that page.
    api.answers("GET", TOOLS, &assistant(&["record.list"]));
    api.says("GET", path::PATIENT, 500, &problem(500, "It is broken."));
    visitor.open("/assistant").await;
    assert_eq!(visitor.status(), 500);
    let main = visitor.find(Role::Main);
    main.says("Your record Assistant");
    main.says("Your record did not load.");
}

/// The browser keeps the rules of the first page it has loaded, so a page without the assistant names its services as well.
#[tokio::test]
async fn a_page_may_only_speak_to_the_services_of_an_assistant_that_is_there() {
    let voice = [
        (
            "OPENRUNIC_HOSTED_VOICE_ENDPOINT",
            "https://read.example.org/v1",
        ),
        ("OPENRUNIC_HOSTED_VOICE_AGREEMENT", "agreement-1"),
    ];
    let mut listens = assistant(&["record.list"]);
    listens["dictation"] = json!({
        "endpoint": "https://listen.example.org/v1", "agreement": "agreement-2", "languages": [], "turnDetection": "server",
    });
    let (reads, writes) = ("https://read.example.org", "https://listen.example.org");
    for (settings, tools, services) in [
        (&voice[..], Some(&listens), &[reads, writes][..]),
        (&[], Some(&listens), &[writes]),
        (&voice, Some(&assistant(&["record.list"])), &[reads]),
        (&voice, None, &[]),
    ] {
        let (server, api) = portal(settings).await;
        if let Some(tools) = tools {
            api.answers("GET", TOOLS, tools);
        }
        let mut visitor = server.signed_in("patient-portal");
        visitor.open("/bills").await;
        let rules = visitor.header("content-security-policy").unwrap();
        let mut rules = rules.split(';').map(str::trim);
        let connects = rules
            .find_map(|rule| rule.strip_prefix("connect-src "))
            .unwrap();
        let expected = [&["'self'"], services].concat();
        assert_eq!(connects.split(' ').collect::<Vec<_>>(), expected);
    }
}

#[tokio::test]
async fn an_offer_stands_below_the_heading_whether_the_page_came_or_not() {
    let (mut visitor, api) = signed_in().await;
    api.answers("GET", TOOLS, &assistant(&["visits.list"]));
    api.says(
        "GET",
        path::APPOINTMENTS,
        500,
        &problem(500, "It is broken."),
    );
    visitor.open("/appointments").await;
    let main = visitor.find(Role::Main).text();
    let place = |words: &str| main.find(words).unwrap();
    assert!(place("A question about your appointments?") > place("Your visits"));
    assert!(
        place("A question about your appointments?") < place("Your appointments did not load.")
    );
}

#[tokio::test]
async fn somebody_who_reads_spanish_reads_the_portal_in_spanish() {
    let (mut visitor, _api) = signed_in().await;
    visitor.reads("es-MX,es;q=0.9,en;q=0.8");
    let mut tabs = Vec::new();
    for address in ["/", "/messages", "/appointments", "/bills"] {
        visitor.open(address).await;
        tabs.push(visitor.tab());
    }
    assert_eq!(
        tabs,
        ["Inicio", "Mensajes", "Citas", "Facturas"]
            .map(|page| format!("{page} - portal del paciente")),
    );
    visitor
        .find(Role::Banner)
        .says("Número de historia OR-100482");
    visitor.find(Role::Button.named("Cerrar sesión"));
    visitor.open("/nowhere").await;
    visitor.sees("Esta página no está aquí.");
}

#[tokio::test]
async fn every_page_has_a_tab_of_its_own() {
    let (mut visitor, _api) = signed_in().await;
    let mut tabs = Vec::new();
    for address in ["/", "/messages", "/appointments", "/bills", "/nowhere"] {
        visitor.open(address).await;
        tabs.push(visitor.tab());
    }
    let count = tabs.len();
    tabs.sort();
    tabs.dedup();
    assert_eq!(tabs.len(), count, "{tabs:?}");
    assert!(
        tabs.iter().all(|tab| tab.ends_with(" - patient portal")),
        "{tabs:?}"
    );
}

#[tokio::test]
async fn a_page_is_not_given_to_somebody_who_has_not_signed_in() {
    let (server, api) = portal(&[]).await;
    let mut visitor = server.visitor();
    for address in ["/", "/messages", "/appointments", "/bills", "/nowhere"] {
        visitor.open(address).await;
        assert!(visitor.address().starts_with("/sign-in?next="), "{address}");
        visitor.does_not_see("Testina");
    }
    assert!(api.asked().is_empty());
}

#[tokio::test]
async fn an_expert_has_no_patient_and_no_sections_around_the_workspace() {
    let (server, api) = portal(&[]).await;
    let mut visitor = server.signed_in("expert");
    visitor.open("/expert").await;
    let main = visitor.find(Role::Main);
    assert_eq!(main.attribute("id"), Some("portal-main"));
    main.says("External expert portal");
    assert_eq!(visitor.all(Role::Heading)[0].name(), "Expert workspace");
    visitor.finds_no(Role::Navigation);
    visitor.finds_no(Role::Banner);
    visitor.does_not_see("Testina");
    let asked = api.asked();
    let about_a_patient = asked.iter().find(|asked| asked.address != TOOLS);
    assert!(
        about_a_patient.is_none(),
        "nobody's record is needed for it"
    );
}

/// No browser lays out the pages in these tests, so this is about the lines without which it goes wrong in one: at 320
/// pixels some buttons have more words than there is room for, and the whole page could be moved sideways.
#[test]
fn the_words_of_a_button_go_on_in_a_second_line_on_a_small_phone() {
    let styles = include_str!("../../src/styles.css");
    let (_, small) = styles.split_once("@media (max-width: 400px) {").unwrap();
    let (buttons, lines) = small.split_once('{').unwrap();
    for place in [".portal .or-btn", ".portal-sign-in .or-btn"] {
        assert!(buttons.contains(place), "{place}");
    }
    let lines = lines.split_once('}').unwrap().0;
    assert!(lines.contains("white-space: normal;") && lines.contains("height: auto;"));
}
