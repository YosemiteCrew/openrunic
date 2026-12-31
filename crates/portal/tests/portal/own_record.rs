//! A patient sees their own record and nothing else, whatever address they type. Behind these pages is the API itself.

use jiff::SignedDuration;
use openrunic_api_core::DEMO_STAFF;
use openrunic_api_core::testing::Demo;
use openrunic_app_core::testing::{self, Role, Server, StandIn, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::financial::Statement;
use openrunic_database::tables::inbox::{Message, MessageThread};
use openrunic_database::tables::practice::{Facility, User};
use openrunic_database::tables::registration::Patient;
use openrunic_database::tables::scheduling::Appointment;
use openrunic_schema::Instant;
use serde_json::json;
use uuid::Uuid;

/// The record number of the patient whom everybody finds in the demo practice.
const HER_NUMBER: &str = "Record number OR-100482";

/// The portal of the demo practice, for whoever tries it out.
struct Portal {
    server: Server,
    demo: Demo,
    _api: StandIn,
}

async fn portal() -> Portal {
    let (api, demo) = testing::demo(openrunic_api_portal::routes()).await;
    let settings = [
        ("OPENRUNIC_API_INTERNAL_URL", api.address()),
        ("OPENRUNIC_ENV", "development"),
    ];
    let server = Server::with(openrunic_portal::app(), &settings);
    Portal {
        server,
        demo,
        _api: api,
    }
}

impl Portal {
    /// The patient of the demo practice, who has signed in on the page for it.
    async fn testina(&self) -> Visitor {
        let mut visitor = self.server.visitor();
        visitor.open("/sign-in").await;
        visitor.press("Open development record").await;
        assert_eq!(visitor.address(), "/");
        visitor
    }

    /// Something of everything on these pages for this patient, and the numbers of the conversation and the statement.
    async fn write_down(&self, patient: Uuid, whose: &str) -> (Uuid, Uuid) {
        let thread = json!({
            "patientId": patient,
            "kind": "PATIENT",
            "subject": format!("A question of {whose}"),
            "lastMessageAt": self.server.now(),
        });
        let thread: MessageThread = self.demo.insert(&thread).await.unwrap();
        let message = json!({
            "threadId": thread.id,
            "patientId": patient,
            "senderType": "USER",
            "body": format!("An answer for {whose}"),
            "sentAt": self.server.now(),
        });
        self.demo.insert::<Message>(&message).await.unwrap();
        let statement = json!({
            "patientId": patient,
            "status": "SENT",
            "balanceCents": 77_777,
            "currency": "USD",
        });
        let statement: Statement = self.demo.insert(&statement).await.unwrap();
        (thread.id, statement.id)
    }

    /// Somebody else of the same practice, who uses the portal as well.
    async fn somebody_else(&self) -> Uuid {
        let row = json!({
            "mrn": "OR-900001",
            "givenName": "Exampla",
            "familyName": "Otherwise",
            "birthDate": "1990-02-03",
            "portalEnabled": true,
        });
        self.demo.insert::<Patient>(&row).await.unwrap().id
    }

    /// How many messages are in this conversation.
    async fn said(&self, thread: Uuid) -> usize {
        let filter = Filter::default().is("threadId", thread);
        self.demo.rows::<Message>(&filter).await.unwrap().len()
    }

    /// The patient of the demo practice, as the practice has her.
    async fn testinas_id(&self) -> Uuid {
        let id = self.demo.id_of::<Patient>("familyName", "Patientsson");
        id.await.unwrap()
    }
}

#[tokio::test]
async fn a_patient_reads_their_own_record_on_every_page() {
    let portal = portal().await;
    let testina = portal.testinas_id().await;
    let (thread, _) = portal.write_down(testina, "Testina").await;
    let mut visitor = portal.testina().await;
    for (address, words) in [
        ("/", "What you owe"),
        ("/appointments", "Upcoming"),
        ("/messages", "An answer for Testina"),
        (&format!("/messages/{thread}"), "An answer for Testina"),
        ("/bills", "$777.77 USD"),
    ] {
        visitor.open(address).await;
        assert_eq!(visitor.status(), 200, "{address}");
        visitor.sees(words);
        visitor.find(Role::Banner).says(HER_NUMBER);
    }
}

#[tokio::test]
async fn the_number_of_something_that_belongs_to_somebody_else_leads_nowhere() {
    let portal = portal().await;
    let other = portal.somebody_else().await;
    let (thread, statement) = portal.write_down(other, "Exampla").await;
    let mut visitor = portal.testina().await;
    for address in [
        "/".to_owned(),
        "/appointments".to_owned(),
        "/messages".to_owned(),
        format!("/messages/{thread}"),
        "/bills".to_owned(),
        format!("/bills/{statement}"),
    ] {
        visitor.open(&address).await;
        let is_hers =
            !address.contains(&thread.to_string()) && !address.contains(&statement.to_string());
        assert_eq!(
            visitor.status(),
            if is_hers { 200 } else { 404 },
            "{address}"
        );
        visitor.does_not_see("Exampla");
        visitor.does_not_see("Otherwise");
        visitor.does_not_see("777.77");
        visitor.find(Role::Banner).says(HER_NUMBER);
    }
}

#[tokio::test]
async fn nobody_writes_into_a_conversation_of_somebody_else() {
    let portal = portal().await;
    let own = portal
        .write_down(portal.testinas_id().await, "Testina")
        .await
        .0;
    let other = portal
        .write_down(portal.somebody_else().await, "Exampla")
        .await
        .0;
    let mut visitor = portal.testina().await;
    visitor.open(&format!("/messages/{own}")).await;
    visitor.fill("Your message", "Thank you.");
    // The same form, sent to the other address by hand.
    let request = axum::http::Request::post(format!("/messages/{other}"))
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/x-www-form-urlencoded")
        .body("body=Thank+you.")
        .unwrap();
    let answer = visitor.send(request).await;
    assert_eq!(answer.status(), 422);
    let page = String::from_utf8(answer.into_body()).unwrap();
    assert!(page.contains("Your message was not sent."));
    assert!(!page.contains("Exampla"));
    assert_eq!(
        portal.said(other).await,
        1,
        "somebody wrote into the conversation of Exampla"
    );

    visitor.press("Send message").await;
    visitor.sees("Message sent.");
    visitor.sees("Thank you.");
    assert_eq!(portal.said(own).await, 2);
}

#[tokio::test]
async fn nobody_who_works_at_the_practice_gets_in() {
    let portal = portal().await;
    for person in &DEMO_STAFF {
        let mut visitor = portal.server.visitor();
        visitor.open("/sign-in").await;
        visitor.fill("Access token", person.token);
        visitor.press("Sign in").await;
        assert_eq!(visitor.status(), 422, "{}", person.role);
        visitor.sees("That access token was not accepted.");
        visitor.finds_no(Role::Banner);
    }
}

#[tokio::test]
async fn an_appointment_that_is_booked_is_the_next_one() {
    let portal = portal().await;
    let testina = portal.testinas_id().await;
    let other = portal.somebody_else().await;
    // The API has the day of the tests, and not the one of the practice, which stands at a morning in August.
    let tomorrow = *Instant::now() + SignedDuration::from_hours(24);
    let facility = portal.demo.id_of::<Facility>("code", "SPR").await.unwrap();
    let provider = portal.demo.id_of::<User>("email", "a.okafor@demo.invalid");
    let provider = provider.await.unwrap();
    for (patient, reason, hours) in [
        (testina, "Blood pressure check", 1),
        (other, "A check for Exampla", 0),
    ] {
        let start = tomorrow + SignedDuration::from_hours(hours);
        let row = json!({
            "patientId": patient,
            "facilityId": facility,
            "providerId": provider,
            "typeCode": "FOLLOWUP",
            "typeDisplay": "Follow-up",
            "start": start,
            "end": start + SignedDuration::from_mins(20),
            "durationMinutes": 20,
            "reasonText": reason,
        });
        portal.demo.insert::<Appointment>(&row).await.unwrap();
    }
    let mut visitor = portal.testina().await;
    visitor
        .find(Role::Region.named("Blood pressure check"))
        .says("Next appointment");
    visitor.does_not_see("Exampla");
    visitor.open("/appointments").await;
    let upcoming = visitor.find(Role::Region.named("Upcoming appointments"));
    upcoming.says("Blood pressure check");
    visitor.does_not_see("Exampla");
}

#[tokio::test]
async fn an_answer_may_be_as_long_as_the_api_takes_it_and_no_longer() {
    let portal = portal().await;
    let own = portal
        .write_down(portal.testinas_id().await, "Testina")
        .await
        .0;
    let mut visitor = portal.testina().await;
    visitor.open(&format!("/messages/{own}")).await;
    // The API counts signs, and an emoji is one of them. What is blank around the words is not a part of them.
    let longest = format!("It hurts \u{1f615}{}", "!".repeat(9_990));
    let too_long = format!("{longest}!");
    visitor.fill("Your message", &too_long);
    visitor.press("Send message").await;
    assert_eq!(visitor.status(), 422);
    let field = visitor.find("Your message");
    assert_eq!(field.value(), too_long);
    let why = "This is too long for one message. Shorten it, or send it in two.";
    assert_eq!(field.mistake().as_deref(), Some(why));
    assert_eq!(portal.said(own).await, 1);

    visitor.fill("Your message", &format!("\n {longest} \n"));
    visitor.press("Send message").await;
    visitor.sees("Message sent.");
    assert_eq!(portal.said(own).await, 2);
}
