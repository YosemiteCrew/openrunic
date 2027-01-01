//! The portal with something behind it that stands in for the API, and what that says.

use openrunic_api_portal::appointments::{AppointmentAnswer, AppointmentsAnswer, VisitMode};
use openrunic_api_portal::home::{BalanceAnswer, HomeAnswer};
use openrunic_api_portal::messages::{Author, MessageAnswer, ThreadAnswer};
use openrunic_api_portal::path;
use openrunic_api_portal::patient::PatientAnswer;
use openrunic_api_portal::statements::{Money, Owed, StatementAnswer, StatementLine};
use openrunic_app_core::testing::{Role, Server, StandIn, Visitor};
use serde_json::{Value, json};
use uuid::Uuid;

/// Where the API says what the assistant can do.
pub const TOOLS: &str = "/bff/v0/agent/tools";

/// The portal with these settings. Its API knows Testina Patientsson, who has nothing in her record.
pub async fn portal(settings: &[(&str, &str)]) -> (Server, StandIn) {
    let api = StandIn::start().await;
    api.answers("GET", path::PATIENT, &patient());
    api.says("GET", TOOLS, 404, &problem(404, "There is no assistant."));
    api.answers("GET", path::HOME, &home());
    api.answers("GET", path::FORMS, &json!([]));
    api.answers("GET", path::MESSAGES, &json!([]));
    api.answers("GET", path::APPOINTMENTS, &appointments(vec![], vec![]));
    api.answers("GET", path::STATEMENTS, &json!([]));
    let mut all = vec![("OPENRUNIC_API_INTERNAL_URL", api.address())];
    all.extend_from_slice(settings);
    (Server::with(openrunic_portal::app(), &all), api)
}

/// The same, and somebody who has signed in.
pub async fn signed_in() -> (Visitor, StandIn) {
    let (server, api) = portal(&[]).await;
    (server.signed_in("patient-portal"), api)
}

/// How the API says that something did not work.
pub fn problem(status: u16, detail: &str) -> Value {
    json!({ "type": "about:blank", "title": "Problem", "status": status, "detail": detail })
}

/// What the API says about an assistant with these tools.
pub fn assistant(tools: &[&str]) -> Value {
    let tools = tools.iter().map(|id| {
        json!({ "id": id, "tier": "read", "summary": "Reads.", "requiredScopes": [], "approval": "none" })
    });
    json!({
        "model": {
            "modelId": "model", "endpointHost": "model.example.org", "remote": false, "dataLeavesDeployment": false,
        },
        "tools": tools.collect::<Vec<_>>(),
        "dictation": null,
    })
}

/// Its number is easy to tell from the others.
pub fn id(number: u128) -> Uuid {
    Uuid::from_u128(number)
}

pub fn patient() -> PatientAnswer {
    PatientAnswer {
        id: id(100_482),
        name: "Testina Patientsson".to_owned(),
        mrn: "OR-100482".to_owned(),
        date_of_birth: "1987-03-14".parse().unwrap(),
    }
}

/// The first page of somebody with nothing in their record.
pub fn home() -> HomeAnswer {
    HomeAnswer {
        patient: patient(),
        next_appointment: None,
        balance: BalanceAnswer {
            outstanding: None,
            due_on: None,
            statement_count: 0,
        },
        unread_messages: 0,
        action_items: Vec::new(),
        appointment_requests_supported: false,
    }
}

pub fn appointments(
    upcoming: Vec<AppointmentAnswer>,
    past: Vec<AppointmentAnswer>,
) -> AppointmentsAnswer {
    AppointmentsAnswer {
        upcoming,
        past,
        requests_supported: false,
    }
}

/// A video call on a Thursday in September, with somebody who has a name.
pub fn video_call() -> AppointmentAnswer {
    AppointmentAnswer {
        id: id(1),
        starts_at: "2026-09-03T09:30:00Z".parse().unwrap(),
        duration_minutes: 20,
        reason: "Blood pressure review".to_owned(),
        clinician: Some("Dr. Ada Okafor".to_owned()),
        department: Some("Family medicine".to_owned()),
        mode: Some(VisitMode::Video),
        location: Some("Room 4".to_owned()),
        join_url: Some("https://video.example.org/visit".to_owned()),
        directions_url: None,
        cancelled: false,
        cancelled_reason: None,
        cancellation_supported: false,
        reschedule_supported: false,
    }
}

/// A visit to the practice, about which the API knows no more than it has to.
pub fn visit() -> AppointmentAnswer {
    AppointmentAnswer {
        id: id(2),
        reason: "Annual review".to_owned(),
        clinician: None,
        department: None,
        mode: Some(VisitMode::InPerson),
        location: None,
        join_url: None,
        duration_minutes: 90,
        ..video_call()
    }
}

/// A conversation in which the care team has written and the patient has answered.
pub fn thread(number: u128, subject: &str) -> ThreadAnswer {
    let message = |id, author, name: Option<&str>, sent_at: &str, body: &str| MessageAnswer {
        id,
        author,
        author_name: name.map(str::to_owned),
        sent_at: sent_at.parse().unwrap(),
        body: body.to_owned(),
        unread: false,
    };
    ThreadAnswer {
        id: id(number),
        subject: subject.to_owned(),
        correspondent: None,
        last_message_at: "2026-08-11T15:05:00Z".parse().unwrap(),
        unread: false,
        reply_supported: true,
        messages: vec![
            message(
                id(number * 100),
                Author::CareTeam,
                None,
                "2026-08-10T08:00:00Z",
                "Your results are ready to discuss.",
            ),
            message(
                id(number * 100 + 1),
                Author::Patient,
                Some("Testina Patientsson"),
                "2026-08-11T15:05:00Z",
                "Thank you. Is Thursday possible?",
            ),
        ],
    }
}

pub fn money(amount_minor: i64, currency: &str) -> Money {
    Money {
        amount_minor,
        currency: currency.to_owned(),
    }
}

/// A statement of which only the balance is known, as the API gives them today.
pub fn statement(number: u128, status: Owed, balance: i64) -> StatementAnswer {
    StatementAnswer {
        id: id(number),
        reference: format!("ST-{number}"),
        issued_on: "2026-08-01T00:00:00Z".parse().unwrap(),
        due_on: None,
        status,
        total: None,
        balance: money(balance, "USD"),
        also_on_later: None,
        lines: Vec::new(),
        details_available: false,
        payment_available: false,
    }
}

/// The same with its lines.
pub fn statement_in_full(number: u128) -> StatementAnswer {
    let line = |id: &str, description: &str, code: &str, quantity, amount| StatementLine {
        id: id.to_owned(),
        description: description.to_owned(),
        code: code.to_owned(),
        quantity,
        amount: money(amount, "USD"),
    };
    StatementAnswer {
        due_on: Some("2026-09-15".parse().unwrap()),
        total: Some(money(123_450, "USD")),
        lines: vec![
            line("a", "A visit of 20 minutes", "99213", 1.0, 125_000),
            line("b", "A dose of a vaccine", "90471", 2.5, -1_550),
        ],
        details_available: true,
        ..statement(number, Owed::Due, 3_800)
    }
}

/// The names of the buttons, and of the links that look like one, inside of the page.
pub fn offers(visitor: &Visitor) -> Vec<String> {
    let main = visitor.find(Role::Main);
    let links = main.all(Role::Link).into_iter().filter(|link| {
        let class = link.attribute("class");
        class.is_some_and(|class| class.contains("or-btn"))
    });
    let buttons = main.all(Role::Button).into_iter();
    buttons.chain(links).map(|one| one.name()).collect()
}
