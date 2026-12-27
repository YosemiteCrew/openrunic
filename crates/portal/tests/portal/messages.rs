//! The conversations of a patient with their care team.

use openrunic_api_inbox::path::read_message;
use openrunic_api_portal::messages::{Author, MessageAnswer, ThreadAnswer};
use openrunic_api_portal::path;
use openrunic_app_core::IDLE;
use openrunic_app_core::testing::{Role, StandIn, Visitor};
use serde_json::json;

use crate::support::{id, offers, portal, problem, signed_in, thread};

const BOX: &str = "Your message";
const SEND: &str = "Send message";
const QUESTION: &str = "Do I have to come in for it?\nI am at work until five.";

/// The same conversation when the patient has not read yet what the practice has said in it.
fn new(mut thread: ThreadAnswer) -> ThreadAnswer {
    thread.unread = true;
    thread.messages[0].unread = true;
    thread
}

/// Two conversations, the newest first.
fn two() -> [ThreadAnswer; 2] {
    [
        new(thread(7, "Your results")),
        ThreadAnswer {
            correspondent: Some("Dr. Ada Okafor".to_owned()),
            ..thread(8, "A repeat prescription")
        },
    ]
}

async fn opened(threads: &[ThreadAnswer], address: &str) -> (Visitor, StandIn) {
    let (mut visitor, api) = signed_in().await;
    api.answers("GET", path::MESSAGES, &threads);
    visitor.open(address).await;
    (visitor, api)
}

/// Whether the API was given an answer to the newest conversation.
fn was_sent(api: &StandIn) -> bool {
    let replies = path::replies(id(7));
    api.asked().iter().any(|asked| asked.address == replies)
}

/// The conversations with one of them marked as the one that is open.
fn listed(visitor: &Visitor) -> Vec<(String, bool)> {
    let list = visitor.find(Role::Region.named("Conversations"));
    let links = list.all(Role::Link);
    links
        .iter()
        .map(|link| (link.name(), link.attribute("aria-current") == Some("true")))
        .collect()
}

#[tokio::test]
async fn the_newest_conversation_is_open_until_somebody_opens_another() {
    let (mut visitor, _) = opened(&two(), "/messages").await;
    visitor.sees(
        "Read what your care team has written and reply. This is not the way to get help quickly.",
    );
    let first = "Your results Care team, Tuesday, August 11, 2026 at 15:05";
    let second = "A repeat prescription Dr. Ada Okafor, Tuesday, August 11, 2026 at 15:05";
    assert_eq!(
        listed(&visitor),
        [(first.to_owned(), true), (second.to_owned(), false)]
    );
    visitor.find(Role::Region.named("Your results"));

    visitor.press(second).await;
    assert_eq!(visitor.address(), format!("/messages/{}", id(8)));
    // This API was told that the first one was read, and says once more that it is new.
    let first = "Your results Unread Care team, Tuesday, August 11, 2026 at 15:05";
    assert_eq!(
        listed(&visitor),
        [(first.to_owned(), false), (second.to_owned(), true)]
    );
    visitor
        .find(Role::Region.named("A repeat prescription"))
        .says("Conversation");
    visitor.finds_no(Role::Region.named("Your results"));
}

#[tokio::test]
async fn what_the_practice_has_said_is_read_once_its_conversation_was_open() {
    let mut letters = new(thread(9, "Two letters"));
    let mut another = letters.messages[0].clone();
    another.id = id(77);
    letters.messages.push(another);
    let threads = [
        new(thread(7, "Your results")),
        letters,
        thread(8, "All read"),
    ];
    let (mut visitor, api) = signed_in().await;
    api.answers("GET", path::MESSAGES, &threads);
    let told = |api: &StandIn| -> Vec<String> {
        let asked = api.asked().into_iter();
        let told = asked.filter(|asked| asked.method == "POST");
        told.map(|asked| asked.address).collect()
    };
    // The first one is open without anybody having asked for it.
    let mut expected = vec![read_message(id(700))];
    visitor.open("/messages").await;
    assert_eq!(told(&api), expected);

    // Two of the practice are new in this one, and what the patient has said is not among them.
    expected.extend([read_message(id(900)), read_message(id(77))]);
    visitor.open(&format!("/messages/{}", id(9))).await;
    assert_eq!(told(&api), expected);
    // The API did not take any of them here, and that is nothing the patient has to know.
    assert_eq!(visitor.status(), 200);
    visitor.find(Role::Region.named("Two letters"));

    visitor.open(&format!("/messages/{}", id(8))).await;
    assert_eq!(told(&api), expected);
}

#[tokio::test]
async fn a_message_says_who_wrote_it_and_when_and_is_text() {
    let mut one = thread(7, "Your results");
    one.messages[1].body = "<b>bold</b> & \"quoted\"".to_owned();
    let (visitor, _) = opened(&[one], "/messages").await;
    let said = visitor
        .find(Role::Region.named("Your results"))
        .all(Role::ListItem);
    let said: Vec<_> = said.iter().map(|message| message.text()).collect();
    assert_eq!(
        said,
        [
            "Care team, Monday, August 10, 2026 at 08:00 Your results are ready to discuss.",
            "Testina Patientsson, Tuesday, August 11, 2026 at 15:05 <b>bold</b> & \"quoted\"",
        ]
    );
}

#[tokio::test]
async fn that_it_is_not_for_emergencies_stands_above_the_box() {
    let (visitor, _) = opened(&two(), "/messages").await;
    let caution = visitor.find(Role::Complementary.named("Not for emergencies"));
    caution.says("Replies can take a few working days. If you need help now, call the practice.");
    let page = visitor.find(Role::Main).text();
    let place = |words: &str| page.find(words).unwrap();
    assert!(place("Not for emergencies") < place(BOX));
    assert_eq!(
        visitor.find(BOX).attribute("placeholder"),
        Some("Write your reply here.")
    );
}

#[tokio::test]
async fn an_answer_is_sent_and_stands_at_the_end_of_the_conversation() {
    let (mut visitor, api) = opened(&two(), &format!("/messages/{}", id(8))).await;
    let sent = MessageAnswer {
        id: id(99),
        author: Author::Patient,
        author_name: Some("Testina Patientsson".to_owned()),
        sent_at: "2026-08-12T10:20:00Z".parse().unwrap(),
        body: QUESTION.to_owned(),
        unread: false,
    };
    api.says("POST", &path::replies(id(8)), 201, &sent);
    let mut later = two();
    later[1].messages.push(sent);
    api.answers("GET", path::MESSAGES, &later);

    visitor.fill(BOX, QUESTION);
    visitor.press(SEND).await;
    let took = api.took("POST", &path::replies(id(8)));
    // A browser ends a line in a form with two signs, and nobody has typed the first of them.
    assert_eq!(took.json(), json!({ "body": QUESTION }));
    assert_eq!(
        visitor.address(),
        format!("/messages/{}#message-{}", id(8), id(99))
    );
    visitor.sees("Message sent. It is at the end of the conversation.");
    let said = visitor
        .find(Role::Region.named("A repeat prescription"))
        .all(Role::ListItem);
    assert!(
        said.last()
            .unwrap()
            .text()
            .contains("Do I have to come in for it?")
    );
    assert_eq!(visitor.find(BOX).value(), "");

    // It is said once.
    visitor.reload().await;
    visitor.does_not_see("Message sent.");
}

#[tokio::test]
async fn what_was_written_comes_back_when_it_could_not_be_sent() {
    let (mut visitor, api) = opened(&two(), "/messages").await;
    for step in 0..3 {
        match step {
            0 => api.is_silent("POST", &path::replies(id(7))),
            1 => api.says(
                "POST",
                &path::replies(id(7)),
                500,
                &problem(500, "It is broken."),
            ),
            _ => api.says_text("POST", &path::replies(id(7)), 201, "not json"),
        }
        visitor.fill(BOX, QUESTION);
        visitor.press(SEND).await;
        assert_eq!(visitor.status(), 422);
        assert_eq!(visitor.find(BOX).value(), QUESTION);
        // The API may have it, so nothing is said about that.
        visitor
            .find(Role::Alert)
            .says("It is not certain whether this was saved.");
        visitor.does_not_see("Message sent.");
        visitor.find(Role::Region.named("Your results"));
    }
}

#[tokio::test]
async fn what_was_written_comes_back_even_when_the_conversations_do_not() {
    let (mut visitor, api) = opened(&two(), "/messages").await;
    api.is_silent("POST", &path::replies(id(7)));
    for is_over in [false, true] {
        if is_over {
            let over = problem(401, "Sign in again.");
            api.says("GET", path::MESSAGES, 401, &over);
        } else {
            api.is_silent("GET", path::MESSAGES);
        }
        visitor.fill(BOX, QUESTION);
        visitor.press(SEND).await;
        assert_eq!(visitor.status(), 422);
        assert_eq!(visitor.find(BOX).value(), QUESTION);
        visitor.find(Role::Alert).says("No answer from the server");
        visitor.sees("Your messages did not load.");
    }

    // It is the same box, and sends when the API is back.
    let sent = &thread(7, "Your results").messages[1];
    api.says("POST", &path::replies(id(7)), 201, sent);
    api.answers("GET", path::MESSAGES, &two());
    visitor.press(SEND).await;
    assert_eq!(
        api.took("POST", &path::replies(id(7))).json(),
        json!({ "body": QUESTION })
    );
    visitor.sees("Message sent.");
    visitor.does_not_see("did not load");
}

#[tokio::test]
async fn what_was_sent_is_confirmed_also_when_the_conversation_does_not_come() {
    let (mut visitor, api) = opened(&two(), "/messages").await;
    let sent = &thread(7, "Your results").messages[1];
    api.says("POST", &path::replies(id(7)), 201, sent);
    api.is_silent("GET", path::MESSAGES);
    visitor.fill(BOX, QUESTION);
    visitor.press(SEND).await;
    // Whoever does not learn that it was sent writes it again.
    visitor.sees("Your messages did not load.");
    visitor.sees("Message sent.");
    visitor.does_not_see("was not sent");

    api.answers("GET", path::MESSAGES, &two());
    visitor.press("Try again").await;
    visitor.does_not_see("Message sent.");
}

#[tokio::test]
async fn a_message_that_says_nothing_is_not_sent() {
    let (mut visitor, api) = opened(&two(), "/messages").await;
    let button = visitor.find(Role::Button.named(SEND));
    let field = visitor.find(BOX);
    assert_eq!(
        button
            .attribute("data-needs")
            .map(|id| id.trim_start_matches('#')),
        field.attribute("id")
    );
    for text in ["", "  \n "] {
        visitor.fill(BOX, text);
        visitor.press(SEND).await;
        assert_eq!(visitor.status(), 422);
        assert_eq!(
            visitor.find(BOX).mistake().as_deref(),
            Some("Write your message first.")
        );
        assert_eq!(visitor.focus().unwrap().name(), BOX);
    }
    assert!(!was_sent(&api));
}

#[tokio::test]
async fn a_draft_does_not_move_to_another_conversation() {
    let (mut visitor, api) = opened(&two(), "/messages").await;
    api.is_silent("POST", &path::replies(id(7)));
    visitor.fill(BOX, QUESTION);
    visitor.press(SEND).await;
    assert_eq!(visitor.find(BOX).value(), QUESTION);
    visitor.open(&format!("/messages/{}", id(8))).await;
    assert_eq!(visitor.find(BOX).value(), "");
}

#[tokio::test]
async fn a_closed_conversation_has_no_box() {
    let mut closed = thread(7, "Your results");
    closed.reply_supported = false;
    let (visitor, _) = opened(&[closed], "/messages").await;
    visitor.sees("This conversation is closed to replies.");
    visitor.sees("Is Thursday possible?");
    visitor.finds_no(BOX);
    visitor.does_not_see("Not for emergencies");
    assert_eq!(offers(&visitor), Vec::<String>::new());
}

/// Somebody writes this and sends it, and meanwhile the practice closes the conversation.
async fn closed_meanwhile(visitor: &mut Visitor, api: &StandIn, text: &str) {
    let mut later = two();
    later[0].reply_supported = false;
    api.answers("GET", path::MESSAGES, &two());
    visitor.open("/messages").await;
    api.answers("GET", path::MESSAGES, &later);
    visitor.fill(BOX, text);
    visitor.press(SEND).await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("This conversation is closed to replies.");
    let field = visitor.find(BOX);
    assert_eq!(field.value(), text);
    assert!(field.attribute("readonly").is_some());
    assert_eq!(offers(visitor), Vec::<String>::new());
}

#[tokio::test]
async fn whoever_writes_while_the_practice_closes_the_conversation_gets_the_words_back() {
    let (mut visitor, api) = signed_in().await;
    let conflict = problem(409, "That patient thread is closed.");
    api.says("POST", &path::replies(id(7)), 409, &conflict);
    // Nobody is told to shorten what they cannot change any more.
    for text in [QUESTION, &"It hurts. ".repeat(1_001)] {
        closed_meanwhile(&mut visitor, &api, text).await;
        assert_eq!(
            visitor.find(BOX).mistake().as_deref(),
            Some(
                "Your message was not sent. What you wrote is still here, so that you can copy it."
            )
        );
        // The page starts with it, and says it once.
        assert_eq!(visitor.focus().unwrap().name(), BOX);
        visitor.finds_no(Role::Alert);
    }
}

#[tokio::test]
async fn nobody_says_that_a_message_was_not_sent_when_it_may_have_been() {
    let (mut visitor, api) = signed_in().await;
    api.is_silent("POST", &path::replies(id(7)));
    closed_meanwhile(&mut visitor, &api, QUESTION).await;
    visitor
        .focus()
        .unwrap()
        .says("No answer from the server It is not certain whether this was saved.");
    assert_eq!(visitor.find(BOX).mistake(), None);
    visitor.does_not_see("was not sent");
}

#[tokio::test]
async fn what_was_written_outlives_the_visit() {
    let (server, api) = portal(&[]).await;
    api.answers("GET", path::MESSAGES, &two());
    let mut visitor = server.signed_in("patient-portal");
    visitor.open("/messages").await;
    visitor.fill(BOX, QUESTION);
    server.passes(IDLE);
    visitor.press(SEND).await;
    visitor.sees("What you typed is still here and is not shown.");
    visitor.does_not_see("Do I have to come in");
    assert!(!was_sent(&api));
}

#[tokio::test]
async fn whoever_has_no_messages_is_told_when_there_will_be_one() {
    let (visitor, _) = opened(&[], "/messages").await;
    assert_eq!(visitor.status(), 200);
    visitor.sees("You have no messages.");
    visitor.sees("When your care team writes to you, the conversation appears here.");
    visitor.finds_no(BOX);
}

#[tokio::test]
async fn a_conversation_that_is_not_among_their_own_is_not_there() {
    let (mut visitor, api) = opened(&two(), &format!("/messages/{}", id(9))).await;
    assert_eq!(visitor.status(), 404);
    visitor.sees("This page is not here.");
    visitor.finds_no(BOX);

    // The practice has taken it away while somebody was writing. They get their words back.
    api.says(
        "POST",
        &path::replies(id(8)),
        404,
        &problem(404, "No such patient thread."),
    );
    visitor.open(&format!("/messages/{}", id(8))).await;
    api.answers("GET", path::MESSAGES, &[thread(7, "Your results")]);
    visitor.fill(BOX, QUESTION);
    visitor.press(SEND).await;
    assert_eq!(visitor.status(), 422);
    assert_eq!(visitor.find(BOX).value(), QUESTION);
    visitor.does_not_see("A repeat prescription");
    visitor.does_not_see("did not load");
}

#[tokio::test]
async fn a_message_that_was_refused_says_so_in_the_words_of_the_portal() {
    let (mut visitor, api) = opened(&two(), "/messages").await;
    for status in [400, 403, 404, 409, 422, 501] {
        let why = problem(status, "Something about threads.");
        api.says("POST", &path::replies(id(7)), status, &why);
        visitor.fill(BOX, QUESTION);
        visitor.press(SEND).await;
        assert_eq!(visitor.status(), 422, "{status}");
        let field = visitor.find(BOX);
        assert_eq!(field.value(), QUESTION);
        assert_eq!(
            field.mistake().as_deref(),
            Some(
                "Your message was not sent. What you wrote is still here, so that you can copy it."
            )
        );
        visitor.does_not_see("Something about threads.");
        visitor.does_not_see("not certain");
    }
    // It is the same when the portal was switched off for them in between, and nothing else can be read any more.
    api.says(
        "GET",
        path::MESSAGES,
        403,
        &problem(403, "Something about access."),
    );
    visitor.press(SEND).await;
    assert_eq!(visitor.status(), 422);
    assert_eq!(visitor.find(BOX).value(), QUESTION);
    visitor.sees("Your messages did not load.");
    visitor.does_not_see("Something about access.");
}
