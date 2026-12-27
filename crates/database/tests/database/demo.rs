//! The demo practice: that it can be added, and that there is something to see everywhere.

use std::collections::BTreeMap;

use jiff::{SignedDuration, civil::date};
use openrunic_database::{
    Database, Filter, Order, audit, demo,
    tables::{
        Table,
        clinical::MedicationRequest,
        financial::{Claim, ClaimStatus},
        inbox::{Task, TaskStatus, TaskType},
        orders::{AbnormalFlag, DiagnosticReport},
        practice::{Facility, Organisation, User},
        records::AuditEvent,
        registration::Patient,
        stock::{StockLot, StockMovement, StockPosting, StockPostingKind},
    },
    testing,
};
use openrunic_schema::{Day, Instant};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::support::connect_to;

/// The rows as the file has them, under the names of their tables.
fn file() -> Vec<(String, Value)> {
    let file = include_str!("../../seed/demo.jsonl").lines();
    let rows = file.map(|line| serde_json::from_str::<Map<String, Value>>(line).unwrap());
    rows.flatten().collect()
}

/// Every row of one table in a copy of the practice.
async fn all<T: Table>(database: &Database, id: Uuid) -> Vec<T> {
    let practice = database.practice(id).await.unwrap();
    let everything = Filter::default();
    practice.list(&everything, &[], 0..9999).await.unwrap()
}

#[tokio::test]
async fn it_is_added_once_and_completely() {
    let address = testing::empty().await.unwrap();
    let database = Database::at(&address).unwrap();
    database.migrate(testing::APPLICATION).await.unwrap();
    let added = database.seed().await.unwrap();

    let mut expected: Vec<(String, usize)> = Vec::new();
    for (table, _) in file() {
        match expected.last_mut() {
            Some((last, count)) if *last == table => *count += 1,
            _ => expected.push((table, 1)),
        }
    }
    assert_eq!(added, expected);
    assert_eq!(added.len(), 51);
    let found: Vec<Organisation> = all(&database, demo::PRACTICE).await;
    assert_eq!(found[0].name, "Runic Demo Family Practice");
    assert_eq!(all::<Patient>(&database, demo::PRACTICE).await.len(), 20);

    let again = database.seed().await.unwrap_err();
    assert_eq!(again.taken(), Some("Organisation_pkey"));
    assert_eq!(all::<Patient>(&database, demo::PRACTICE).await.len(), 20);
    testing::discard(&address).await.unwrap();
}

/// Nobody at a desk waits for it, so a computer that is busy with something else may take longer than
/// for an answer, and longer than a connection may say nothing.
#[tokio::test]
async fn there_is_time_to_add_it() {
    let address = testing::empty().await.unwrap();
    let database = Database::at(&address).unwrap();
    database.migrate(testing::APPLICATION).await.unwrap();
    let slow = r#"ALTER TABLE "Organisation" ADD COLUMN "slow" TEXT DEFAULT pg_sleep(11)::text"#;
    let owner = connect_to(&address).await;
    owner.batch_execute(slow).await.unwrap();
    database.seed().await.unwrap();
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn every_copy_is_a_practice_of_its_own() {
    let database = testing::database().await.unwrap();
    let (one, other) = (
        testing::demo(&database).await.unwrap(),
        testing::demo(&database).await.unwrap(),
    );
    assert_ne!(one, other);
    let (one, other): (Vec<Patient>, Vec<Patient>) =
        (all(&database, one).await, all(&database, other).await);
    assert_eq!(one.len(), 20);
    for (one, other) in one.iter().zip(&other) {
        assert_ne!(one.id, other.id);
        assert_eq!(
            (&one.mrn, &one.family_name),
            (&other.mrn, &other.family_name)
        );
    }
}

#[test]
fn every_identifier_is_used_once_and_the_time_is_in_it() {
    let mut ids: Vec<Uuid> = file()
        .iter()
        .map(|(_, row)| row["id"].as_str().unwrap().parse().unwrap())
        .collect();
    // All of them are from the second in which the practice was made up.
    let made: Instant = "2026-07-18T00:00:00Z".parse().unwrap();
    assert!(ids.iter().all(|id| {
        let (seconds, _) = id.get_timestamp().unwrap().to_unix();
        id.get_version_num() == 7 && i64::try_from(seconds) == Ok(made.as_second())
    }));
    let count = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), count);
}

#[test]
fn nobody_in_it_can_be_reached() {
    for (table, row) in file() {
        for (column, value) in row.as_object().unwrap() {
            let value = value.as_str().unwrap_or_default();
            // Nobody will ever own a name that ends in `.invalid`, and 555 is for the films.
            if column == "email" || value.contains('@') {
                assert!(value.ends_with(".invalid"), "{table}.{column} is {value}");
            }
            if column.starts_with("phone") {
                assert!(value.starts_with("+1555"), "{table}.{column} is {value}");
            }
        }
    }
}

#[tokio::test]
async fn it_has_the_people_that_everything_else_names() {
    let database = testing::database().await.unwrap();
    let id = testing::demo(&database).await.unwrap();
    assert_eq!(all::<Facility>(&database, id).await.len(), 2);
    let users: Vec<User> = all(&database, id).await;
    assert_eq!(users.iter().filter(|user| user.is_provider).count(), 3);
    assert!(users.iter().any(|user| user.family_name == "Okafor"));

    let patients: Vec<Patient> = all(&database, id).await;
    let first = &patients[0];
    let name = (first.given_name.as_str(), first.family_name.as_str());
    assert_eq!(
        (first.mrn.as_str(), name),
        ("OR-100482", ("Testina", "Patientsson"))
    );
}

#[tokio::test]
async fn somebody_has_work_waiting() {
    let database = testing::database().await.unwrap();
    let id = testing::demo(&database).await.unwrap();
    let reports: Vec<DiagnosticReport> = all(&database, id).await;
    assert!(reports.iter().any(|report| {
        report.abnormal_flag == AbnormalFlag::Abnormal && report.reviewed_at.is_none()
    }));
    let tasks: Vec<Task> = all(&database, id).await;
    let is_waiting =
        |task: &Task| task.r#type == TaskType::Result && task.status == TaskStatus::Open;
    assert!(tasks.iter().any(is_waiting));
    let mut statuses: Vec<ClaimStatus> = Vec::new();
    for claim in all::<Claim>(&database, id).await {
        if !statuses.contains(&claim.status) {
            statuses.push(claim.status);
        }
    }
    assert!(statuses.len() > 1, "{statuses:?}");
}

#[tokio::test]
async fn the_shelf_can_be_counted_and_dispensed_from() {
    let database = testing::database().await.unwrap();
    let id = testing::demo(&database).await.unwrap();
    let lots: Vec<StockLot> = all(&database, id).await;
    assert!(
        lots.iter()
            .any(|lot| lot.facility_id != lots[0].facility_id)
    );

    // What expires within thirty days is asked for from today, so something has to do so by then
    // and not have done so already.
    let today = Day::from(date(2026, 8, 17));
    let until = Day::from(*today + SignedDuration::from_hours(24 * 30));
    let expires_soon = |lot: &StockLot| lot.expires_on.is_some_and(|on| on > today && on <= until);
    assert!(lots.iter().any(expires_soon));

    let postings: Vec<StockPosting> = all(&database, id).await;
    let prescriptions: Vec<MedicationRequest> = all(&database, id).await;
    let dispensed: Vec<_> = postings
        .iter()
        .filter(|posting| posting.kind == StockPostingKind::Dispense)
        .collect();
    assert!(!dispensed.is_empty());
    for posting in dispensed {
        let is_theirs =
            |prescription: &MedicationRequest| Some(prescription.id) == posting.prescription_id;
        assert!(prescriptions.iter().any(is_theirs));
    }

    // The lines of a lot are numbered from one without a gap, which is how two people who take
    // from it at once are kept apart.
    let practice = database.practice(id).await.unwrap();
    let order = [Order::Rising("lotSeq")];
    let lines: Vec<StockMovement> = practice
        .list(&Filter::default(), &order, 0..999)
        .await
        .unwrap();
    let mut numbers: BTreeMap<Uuid, Vec<i32>> = BTreeMap::new();
    for line in &lines {
        numbers.entry(line.lot_id).or_default().push(line.lot_seq);
        let lot = lots.iter().find(|lot| lot.id == line.lot_id).unwrap();
        assert_eq!(
            (line.item_id, line.facility_id),
            (lot.item_id, lot.facility_id)
        );
    }
    for numbers in numbers.into_values() {
        let expected: Vec<i32> = (1..).take(numbers.len()).collect();
        assert_eq!(numbers, expected);
    }
}

#[tokio::test]
async fn its_audit_log_is_good() {
    let database = testing::database().await.unwrap();
    let id = testing::demo(&database).await.unwrap();
    let practice = database.practice(id).await.unwrap();
    let order = [Order::Rising("seq")];
    let entries: Vec<AuditEvent> = practice
        .list(&Filter::default(), &order, 0..999)
        .await
        .unwrap();
    assert_eq!(entries.len(), 19);
    let tail = audit::verify(&entries, None).unwrap().unwrap();
    assert_eq!(tail.seq, 19);
}
