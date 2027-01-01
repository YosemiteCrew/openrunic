//! Who gets to a payment or a statement, route by route.
//!
//! Every route about one of them is a door here. It comes with something to send and with the state in
//! which it opens for those who may use it, so that a refusal is never about the state.

use std::fmt;

use openrunic_api_core::testing::{Answered, Demo, Person};
use openrunic_api_payments::path;
use openrunic_database::{
    Practice,
    tables::financial::{Payment, Statement},
    testing,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    Step, bill, biller_at, entries, fifty_dollars, newcomer, patient, payment, practice, row,
    statement,
};

/// What is behind a door.
#[derive(Clone, Copy, Debug)]
enum Behind {
    Payment,
    Statement,
}

impl Behind {
    async fn add(self, practice: &Practice, patient: Uuid, except: &Value) -> Uuid {
        match self {
            Self::Payment => {
                let payment = fifty_dollars(patient, except);
                practice.insert::<Payment>(&payment).await.unwrap().id
            }
            Self::Statement => {
                let bill = bill(patient, except);
                practice.insert::<Statement>(&bill).await.unwrap().id
            }
        }
    }

    async fn as_it_is(self, demo: &Demo, id: Uuid) -> Value {
        match self {
            Self::Payment => json!(row::<Payment>(demo, id).await),
            Self::Statement => json!(row::<Statement>(demo, id).await),
        }
    }
}

struct Door {
    behind: Behind,
    method: &'static str,
    address: Step,
    sent: Value,
    /// What the row has to say for the door to open.
    row: Value,
}

impl fmt::Display for Door {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.method, (self.address)(Uuid::nil()))
    }
}

impl Door {
    async fn tried_by(&self, person: &Person<'_>, id: Uuid) -> Answered {
        let address = (self.address)(id);
        match self.method {
            "GET" => person.get(&address).await,
            "PATCH" => person.patch(&address, &self.sent).await,
            _ => person.post(&address, &self.sent).await,
        }
    }
}

fn doors() -> Vec<Door> {
    let payment = |method, address, sent, row| Door {
        behind: Behind::Payment,
        method,
        address,
        sent,
        row,
    };
    let statement = |method, address, sent, row| Door {
        behind: Behind::Statement,
        method,
        address,
        sent,
        row,
    };
    let nothing = || json!({});
    vec![
        payment("GET", path::payment, nothing(), nothing()),
        payment("GET", path::allocations, nothing(), nothing()),
        payment(
            "PATCH",
            path::payment,
            json!({ "note": "By telephone" }),
            nothing(),
        ),
        payment("POST", path::post_payment, nothing(), nothing()),
        payment("POST", path::void_payment, nothing(), nothing()),
        payment(
            "POST",
            path::refund_payment,
            nothing(),
            json!({ "status": "POSTED" }),
        ),
        statement("GET", path::statement, nothing(), nothing()),
        statement("GET", path::statement_lines, nothing(), nothing()),
        statement(
            "PATCH",
            path::statement,
            json!({ "balanceCents": 1 }),
            nothing(),
        ),
        statement("POST", path::generate_statement, nothing(), nothing()),
        statement(
            "POST",
            path::send_statement,
            json!({ "deliveredVia": "EMAIL" }),
            json!({ "status": "GENERATED" }),
        ),
        statement(
            "POST",
            path::send_notice,
            json!({ "deliveredVia": "EMAIL" }),
            json!({ "status": "GENERATED" }),
        ),
        statement(
            "POST",
            path::hold_statement,
            json!({ "reason": "Disputed by the patient.", "until": "2100-01-01T00:00:00Z" }),
            json!({ "status": "SENT" }),
        ),
        statement(
            "POST",
            path::write_off_statement,
            json!({ "reason": "Uncollectable after three notices." }),
            json!({ "status": "SENT" }),
        ),
    ]
}

#[tokio::test]
async fn nobody_gets_past_a_route_who_should_not() {
    practice().await.check_gates().await.unwrap();
}

/// The patient has only ever been to the main site. Whoever works at the annex has nothing to do with
/// them and is told what somebody is told who asks for something that is not there.
#[tokio::test]
async fn whoever_has_nothing_to_do_with_the_patient_finds_every_door_closed() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let theirs = biller_at(&demo, "SPR").await;
    let elsewhere = biller_at(&demo, "RIV").await;
    let doors = doors();
    for door in &doors {
        let practice = demo.open().await.unwrap();
        let id = door.behind.add(&practice, patient, &door.row).await;
        practice.commit().await.unwrap();
        let before = door.behind.as_it_is(&demo, id).await;

        let refused = door.tried_by(&elsewhere, id).await;
        assert_eq!(refused.status, 404, "{door}: {refused}");
        let nothing_there = door.tried_by(&elsewhere, Uuid::now_v7()).await;
        assert_eq!(
            refused.problem().unwrap().detail,
            nothing_there.problem().unwrap().detail,
            "{door}"
        );
        assert_eq!(door.behind.as_it_is(&demo, id).await, before, "{door}");

        let served = door.tried_by(&theirs, id).await;
        assert_eq!(served.status, 200, "{door}: {served}");
    }
    let denied = entries(&demo, "chart.access.denied").await;
    assert_eq!(denied.len(), doors.len());
    assert!(denied.iter().all(|entry| entry.patient_id == Some(patient)));
    assert!(
        denied
            .iter()
            .all(|entry| entry.actor_id == elsewhere.user.to_string())
    );
}

#[tokio::test]
async fn what_belongs_to_another_practice_is_not_there() {
    let demo = practice().await;
    let other = testing::practice(&demo.database).await.unwrap();
    let doors = doors();
    let theirs = demo.database.practice(other).await.unwrap();
    let patient = newcomer(&theirs).await;
    let mut rows = Vec::new();
    for door in &doors {
        rows.push(door.behind.add(&theirs, patient, &door.row).await);
    }
    theirs.commit().await.unwrap();

    let admin = demo.signed_in_as("admin");
    for (door, id) in doors.iter().zip(rows) {
        let answer = door.tried_by(&admin, id).await;
        assert_eq!(answer.status, 404, "{door}: {answer}");
        let nothing_there = door.tried_by(&admin, Uuid::now_v7()).await;
        assert_eq!(
            answer.problem().unwrap().detail,
            nothing_there.problem().unwrap().detail,
            "{door}"
        );
    }
}

#[tokio::test]
async fn a_list_with_one_closed_chart_in_it_is_closed() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    payment(&demo, patient, json!({})).await;
    statement(&demo, patient, json!({})).await;
    let theirs = biller_at(&demo, "SPR").await;
    let elsewhere = biller_at(&demo, "RIV").await;
    for list in [path::PAYMENTS, path::STATEMENTS] {
        let of_the_patient = format!("{list}?patientId={patient}");
        let answer = elsewhere.get(&of_the_patient).await;
        assert_eq!(answer.status, 404, "{answer}");
        assert_eq!(answer.problem().unwrap().detail, "No such patient.");
        assert_eq!(theirs.get(&of_the_patient).await.status, 200);
    }
}
