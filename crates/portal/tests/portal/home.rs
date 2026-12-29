//! The first page.

use std::collections::BTreeMap;

use openrunic_api_portal::forms::{FormAnswer, FormProgress};
use openrunic_api_portal::home::{ActionItem, BalanceAnswer, HomeAnswer};
use openrunic_api_portal::path;
use openrunic_app_core::testing::{Role, Visitor};

use crate::support::{home, id, money, offers, signed_in, video_call, visit};

/// The first page of somebody with this in their record.
async fn opened(home: &HomeAnswer) -> Visitor {
    let (mut visitor, api) = signed_in().await;
    api.answers("GET", path::HOME, home);
    visitor.open("/").await;
    assert_eq!(visitor.status(), 200);
    visitor
}

fn owing(balance: BalanceAnswer) -> HomeAnswer {
    HomeAnswer {
        balance,
        next_appointment: Some(visit()),
        ..home()
    }
}

#[tokio::test]
async fn the_next_appointment_stands_first_and_in_full() {
    let visitor = opened(&HomeAnswer {
        next_appointment: Some(video_call()),
        ..home()
    })
    .await;
    let headings = visitor.find(Role::Main).all(Role::Heading);
    let headings: Vec<_> = headings.iter().map(|heading| heading.text()).collect();
    assert_eq!(
        headings,
        [
            "Home",
            "Blood pressure review",
            "What you owe",
            "From your care team",
            "Things only you can do"
        ]
    );
    visitor.sees(
        "What needs your attention today. Everything else is in the sections around this page.",
    );
    let card = visitor.find(Role::Region.named("Blood pressure review"));
    card.says("Next appointment");
    card.says("Thursday, September 3, 2026 at 09:30, 20 minutes");
    card.says("Dr. Ada Okafor, Family medicine");
    // The room of a video call helps nobody.
    card.says("A video call. The practice sends you your own link to get in.");
    visitor.does_not_see("Room 4");
}

#[tokio::test]
async fn the_video_call_and_the_way_to_the_practice_are_one_press_away() {
    let mut appointment = video_call();
    let visitor = opened(&HomeAnswer {
        next_appointment: Some(appointment.clone()),
        ..home()
    })
    .await;
    let join = visitor.find(Role::Link.named("Join the video call"));
    assert_eq!(
        join.attribute("href"),
        Some("https://video.example.org/visit")
    );
    visitor.finds_no("Get directions");

    appointment.join_url = None;
    appointment.directions_url = Some("https://maps.example.org/practice".to_owned());
    let mut visitor = opened(&HomeAnswer {
        next_appointment: Some(appointment),
        ..home()
    })
    .await;
    let directions = visitor.find(Role::Link.named("Get directions"));
    assert_eq!(
        directions.attribute("href"),
        Some("https://maps.example.org/practice")
    );
    visitor.finds_no("Join the video call");
    visitor.press("See all appointments").await;
    assert_eq!(visitor.address(), "/appointments");
}

#[tokio::test]
async fn a_visit_whose_room_is_not_known_says_that_the_practice_will_confirm_it() {
    let visitor = opened(&HomeAnswer {
        next_appointment: Some(visit()),
        ..home()
    })
    .await;
    visitor.sees("The practice will confirm the room.");
    visitor.sees("Your care team");
    visitor.sees("1 hour 30 minutes");
}

#[tokio::test]
async fn what_is_owed_has_its_currency_and_the_day_it_is_due() {
    let mut balance = BalanceAnswer {
        outstanding: Some(money(3_850, "USD")),
        due_on: Some("2026-09-15".parse().unwrap()),
        statement_count: 1,
    };
    let mut visitor = opened(&owing(balance.clone())).await;
    let card = visitor.find(Role::Region.named("What you owe"));
    card.says("$38.50 USD");
    card.says("Due by September 15, 2026. Open your bills for the statement details.");
    visitor.press("See your bills").await;
    assert_eq!(visitor.address(), "/bills");

    balance.due_on = None;
    let visitor = opened(&owing(balance)).await;
    visitor.sees("Ask the practice when this is due. Open your bills for the statement details.");
    visitor.does_not_see("Due by");
}

#[tokio::test]
async fn nothing_is_called_due_that_is_not() {
    for (outstanding, count, words, others) in [
        (None, 0, "There is nothing to pay.", "$"),
        (
            Some(money(0, "USD")),
            2,
            "$0.00 USD There is nothing to pay.",
            "due",
        ),
        // The practice owes it to the patient.
        (
            Some(money(-2_000, "USD")),
            1,
            "$20.00 USD credit There is nothing to pay.",
            "due",
        ),
        (
            None,
            2,
            "Your statements are in more than one currency. Open your bills to see what is left to pay on each.",
            "$",
        ),
    ] {
        let visitor = opened(&owing(BalanceAnswer {
            outstanding,
            due_on: None,
            statement_count: count,
        }))
        .await;
        let card = visitor.find(Role::Region.named("What you owe")).text();
        assert!(card.contains(words), "{card}");
        assert!(!card.contains(others), "{card}");
    }
}

#[tokio::test]
async fn messages_that_were_not_read_are_counted_in_words() {
    for (count, words) in [
        (0, "0 messages you have not read."),
        (1, "1 message you have not read."),
        (3, "3 messages you have not read."),
    ] {
        let mut visitor = opened(&HomeAnswer {
            unread_messages: count,
            next_appointment: Some(visit()),
            ..home()
        })
        .await;
        visitor
            .find(Role::Region.named("From your care team"))
            .says(words);
        visitor.press("Open messages").await;
        assert_eq!(visitor.address(), "/messages");
    }
}

#[tokio::test]
async fn what_only_the_patient_can_do_has_a_way_there() {
    let item = ActionItem {
        id: "intake".to_owned(),
        title: "Intake form".to_owned(),
        detail: "Before your visit on September 3.".to_owned(),
        href: "/forms/intake".to_owned(),
        action_label: "Fill in the form".to_owned(),
    };
    let visitor = opened(&HomeAnswer {
        action_items: vec![item],
        ..home()
    })
    .await;
    let card = visitor.find(Role::Region.named("Things only you can do"));
    let row = &card.all(Role::ListItem)[0];
    row.says("Intake form To do");
    row.says("Before your visit on September 3.");
    let link = visitor.find(Role::Link.named("Fill in the form"));
    assert_eq!(link.attribute("href"), Some("/forms/intake"));

    // There is something else on the page, and this has nothing.
    let visitor = opened(&owing(home().balance)).await;
    visitor.sees("There is nothing waiting on you.");
}

/// "There is nothing waiting on you" was on the page while a form was waiting for its last answers.
#[tokio::test]
async fn a_form_that_was_begun_and_not_sent_waits_for_the_patient() {
    let form = |number, title: &str, status, editable| FormAnswer {
        id: id(number),
        title: title.to_owned(),
        purpose: format!("What the {title} is for."),
        due_on: None,
        status,
        questions: Vec::new(),
        answers: BTreeMap::new(),
        editable,
    };
    let (mut visitor, api) = signed_in().await;
    let forms = [
        form(7, "intake", FormProgress::InProgress, true),
        form(8, "survey", FormProgress::Submitted, false),
        // It has a question for which the portal has no field, so nobody can go on with it here.
        form(9, "diary", FormProgress::InProgress, false),
    ];
    api.answers("GET", path::FORMS, &forms);
    for (language, badge, go_on) in [
        ("en", "To do", "Continue the form"),
        ("es", "Pendiente", "Continuar el formulario"),
    ] {
        visitor.reads(language);
        // Nothing else is in the record, and the page does not call it empty.
        visitor.open("/").await;
        let rows = visitor.find(Role::Main).all(Role::ListItem);
        let rows: Vec<_> = rows.iter().map(|row| row.text()).collect();
        let row = format!("intake {badge} What the intake is for. {go_on}");
        assert_eq!(rows, [row], "{language}");
        let way = visitor.find(Role::Link.named(go_on));
        let form = format!("/forms/{}", id(7));
        assert_eq!(way.attribute("href"), Some(form.as_str()), "{language}");
    }

    let [_, sent, unknown] = forms;
    api.answers("GET", path::FORMS, &[sent, unknown]);
    visitor.reads("en");
    visitor.open("/").await;
    visitor.sees("Nothing needs your attention.");
}

#[tokio::test]
async fn a_record_with_nothing_in_it_is_calm_and_offers_nothing_that_cannot_be_done() {
    let nothing = HomeAnswer {
        appointment_requests_supported: true,
        ..home()
    };
    let visitor = opened(&nothing).await;
    visitor.sees("Nothing needs your attention.");
    visitor.sees("Your appointments, health record, messages and bills are all still here whenever you want them.");
    visitor.does_not_see("What you owe");
    assert_eq!(offers(&visitor), Vec::<String>::new());

    // One thing is enough for all of the cards.
    let visitor = opened(&HomeAnswer {
        unread_messages: 1,
        ..nothing
    })
    .await;
    visitor.sees("You have no appointments booked");
    visitor.sees("Ask the practice for a slot and they will confirm it by message.");
    assert_eq!(offers(&visitor), ["See your bills", "Open messages"]);
}

#[tokio::test]
async fn money_and_things_to_do_are_not_dressed_as_an_alarm() {
    let visitor = opened(&owing(BalanceAnswer {
        outstanding: Some(money(3_850, "USD")),
        due_on: None,
        statement_count: 1,
    }))
    .await;
    visitor.finds_no(Role::Alert);
    for one in
        [Role::Button, Role::Link, Role::Region].map(|role| visitor.find(Role::Main).all(role))
    {
        for element in one {
            let class = element.attribute("class").unwrap_or_default();
            assert!(!class.contains("danger"), "{}: {class}", element.name());
        }
    }
}

#[tokio::test]
async fn the_first_page_in_spanish_has_the_words_of_the_list_of_appointments() {
    let (mut visitor, api) = signed_in().await;
    api.answers(
        "GET",
        path::HOME,
        &HomeAnswer {
            next_appointment: Some(video_call()),
            ..home()
        },
    );
    let list = crate::support::appointments(vec![video_call()], vec![]);
    api.answers("GET", path::APPOINTMENTS, &list);
    visitor.reads("es");
    visitor.open("/").await;
    visitor.sees("jueves, 3 de septiembre de 2026 a las 09:30, 20 minutos");
    let here = visitor
        .find(Role::Link.named("Entrar en la videollamada"))
        .name();
    visitor.press("Ver todas las citas").await;
    assert_eq!(visitor.address(), "/appointments");
    visitor.find(Role::Link.named(&here));
}
