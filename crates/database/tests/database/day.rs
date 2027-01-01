//! The demo practice at work: that it can be laid out on any day, that its rows agree with each other,
//! and that the lists somebody works through hold what the tests of the screens count and name.

use std::collections::{BTreeMap, BTreeSet};

use jiff::{
    SignedDuration,
    civil::{Date, date},
};
use openrunic_database::{
    Database, Error, audit, demo,
    tables::{
        Table,
        care::{CareTeam, CareTeamParticipant},
        clinical::{
            AllergyIntolerance, Condition, Encounter, Immunization, MedicationRequest,
            MedicationStatement, Observation,
        },
        financial::{Claim, ClaimLine},
        forms::{FormDefinition, FormSubmission},
        inbox::Task,
        orders::{DiagnosticReport, ResultObservation, ServiceRequest, Specimen},
        practice::{Facility, Organisation, Role, RoleAssignment, User, UserFacility},
        records::AuditEvent,
        registration::{Coverage, Document, Patient, RelatedPerson},
        scheduling::Appointment,
        stock::{StockItem, StockLot, StockMovement, StockPosting},
    },
    testing,
};
use openrunic_fhir as fhir;
use serde_json::{Map, Value};
use tokio::sync::OnceCell;

use crate::support::{ask_within, connect};

const DEMO: &str = include_str!("../../seed/demo.jsonl");
const DAY: &str = include_str!("../../seed/day.jsonl");

/// The day the tests of the screens know, and the moment on it at which they look.
const TODAY: Date = date(2026, 8, 12);
const NOW: &str = "2026-08-12T10:20:00";

/// That day, laid out once for all the tests that only read it.
async fn known() -> &'static Day {
    static KNOWN: OnceCell<Day> = OnceCell::const_new();
    KNOWN.get_or_init(|| Day::of(TODAY)).await
}

/// Every row of a copy of the practice, and what the clock on the wall says when each booking begins.
struct Day {
    rows: BTreeMap<String, Vec<Value>>,
    clock: Vec<String>,
}

impl Day {
    async fn of(today: Date) -> Self {
        let database = testing::database().await.unwrap();
        let id = testing::demonstration(&database, today.into())
            .await
            .unwrap();
        let client = connect(testing::APPLICATION).await;
        let slug = r#"SELECT "slug" FROM "Organisation""#;
        let slug = ask_within(&client, id, slug).await.unwrap().remove(0);
        // Every copy is a practice of its own. What makes it one is taken away again.
        let (own, all) = (id.to_string(), demo::PRACTICE.to_string());
        let mut rows = BTreeMap::new();
        for (table, count) in counts() {
            let sql = format!(r#"SELECT to_json(t) FROM "{table}" t ORDER BY "id""#);
            let found = ask_within(&client, id, &sql).await.unwrap();
            assert_eq!(found.len(), count, "{table}");
            let found = found.iter().map(|row| {
                let row = row.replace(&slug, "runic-demo-practice");
                serde_json::from_str(&row.replace(&own[19..], &all[19..])).unwrap()
            });
            rows.insert(table, found.collect());
        }
        let clock = r#"SELECT to_char(a."start" AT TIME ZONE 'UTC' AT TIME ZONE f."timezone", 'HH24:MI')
            FROM "Appointment" a JOIN "Facility" f ON f."id" = a."facilityId" ORDER BY a."id""#;
        let clock = ask_within(&client, id, clock).await.unwrap();
        Self { rows, clock }
    }

    fn all(&self, table: &str) -> &[Value] {
        &self.rows[table]
    }

    fn typed<T: Table>(&self) -> Vec<T> {
        let rows = self.all(T::NAME).iter();
        rows.map(|row| serde_json::from_value(row.clone()).unwrap())
            .collect()
    }

    /// The rows of a table that have this in a column.
    fn whose(&self, table: &str, column: &str, value: &Value) -> Vec<&Value> {
        let rows = self.all(table).iter();
        rows.filter(|row| row[column] == *value).collect()
    }

    fn one(&self, table: &str, id: &Value) -> &Value {
        let found = self.whose(table, "id", id);
        assert_eq!(found.len(), 1, "{table} {id}");
        found[0]
    }

    fn name(&self, patient: &Value) -> String {
        if patient.is_null() {
            return "nobody".to_owned();
        }
        let patient = self.one("Patient", patient);
        format!(
            "{} {}",
            text(&patient["givenName"]),
            text(&patient["familyName"])
        )
    }

    fn payer(&self, id: &Value) -> &str {
        text(&self.one("Payer", id)["name"])
    }
}

/// The rows of a file, each with the name of its table.
fn lines(file: &str) -> Vec<(String, Map<String, Value>)> {
    let lines = file.lines();
    let rows = lines.flat_map(|line| serde_json::from_str::<Map<String, Value>>(line).unwrap());
    rows.map(|(table, row)| (table, row.as_object().unwrap().clone()))
        .collect()
}

/// How many rows each table has. A line about a row that is there already is not another one.
fn counts() -> Vec<(String, usize)> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    let mut known = BTreeSet::new();
    for (table, row) in lines(&[DEMO, DAY].concat()) {
        if known.insert(row["id"].to_string()) {
            match counts.iter_mut().find(|(name, _)| *name == table) {
                Some((_, count)) => *count += 1,
                None => counts.push((table, 1)),
            }
        }
    }
    counts
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

/// The day and the minute of a moment, without its year.
fn minute(value: &Value) -> &str {
    &text(value)[5..16]
}

fn sum<'a>(rows: impl IntoIterator<Item = &'a Value>, column: &str) -> i64 {
    let amounts = rows.into_iter().map(|row| row[column].as_i64().unwrap());
    amounts.sum()
}

/// A date or a moment, moved. Whatever else there is, is none.
fn later(value: &Value, days: SignedDuration) -> Option<Value> {
    let (date, rest) = value.as_str()?.split_at_checked(10)?;
    let date = *date.parse::<openrunic_schema::Day>().ok()? + days;
    Some(format!("{date}{rest}").into())
}

#[tokio::test]
async fn it_is_added_once_and_completely() {
    let address = testing::empty().await.unwrap();
    let database = Database::at(&address).unwrap();
    database.migrate(testing::APPLICATION).await.unwrap();

    // Nobody can book anything for the day after the last one there is.
    let never = database.demonstrate(Date::MAX.into()).await.unwrap_err();
    assert!(matches!(never, Error::Unreadable(_)), "{never}");

    let added = database.demonstrate(TODAY.into()).await.unwrap();
    assert_eq!(added, counts());
    assert_eq!(added.len(), 56);
    let again = database.demonstrate(TODAY.into()).await.unwrap_err();
    assert_eq!(again.taken(), Some("Organisation_pkey"));
    let practice = database.practice(demo::PRACTICE).await.unwrap();
    let everybody = openrunic_database::Filter::default();
    assert_eq!(practice.count::<Patient>(&everybody).await.unwrap(), 20);
    drop(practice);
    drop(database);
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn it_can_be_laid_out_on_any_day() {
    let known = known().await;
    // A leap day, the two days on which the clocks change in California, and the last day of a year.
    for today in ["2028-02-29", "2026-03-08", "2026-11-01", "2026-12-31"] {
        let today: Date = today.parse().unwrap();
        let day = Day::of(today).await;
        assert_eq!(day.clock, known.clock, "{today}");

        let (mut moved, mut written_out) = (0, BTreeSet::new());
        for (table, rows) in &known.rows {
            for (before, after) in rows.iter().zip(day.all(table)) {
                for (column, value) in before.as_object().unwrap() {
                    let is_birth = ["birthDate", "subscriberBirthDate"].contains(&column.as_str());
                    match later(value, today.duration_since(TODAY)) {
                        Some(later) if !is_birth => {
                            assert_eq!(after[column], later, "{table}.{column}");
                            moved += 1;
                        }
                        _ if after[column] != *value => {
                            written_out.insert(format!("{table}.{column}"));
                        }
                        _ => {}
                    }
                }
            }
        }
        assert!(moved > 4000, "{moved}");
        // Dates inside sentences and answers, and what the audit log makes of all of them.
        let expected = [
            "AuditEvent.hash",
            "AuditEvent.metadata",
            "AuditEvent.prevHash",
            "ClinicalNote.blocks",
            "FormDefinition.description",
            "Message.body",
            "MessageThread.subject",
            "Task.description",
            "Task.title",
        ];
        assert_eq!(written_out, expected.map(str::to_owned).into());

        let tomorrow = today.tomorrow().unwrap().strftime("%A");
        let subject = format!("Moving my {tomorrow} appointment");
        assert!(
            day.all("MessageThread")
                .iter()
                .any(|thread| thread["subject"] == subject)
        );
    }
}

#[tokio::test]
async fn it_is_twenty_past_ten() {
    // Only what is planned or runs out is still to come. No payment is from next week.
    let mut ahead = BTreeSet::new();
    for (table, rows) in &known().await.rows {
        for (column, value) in rows.iter().flat_map(|row| row.as_object().unwrap()) {
            if later(value, SignedDuration::ZERO).is_some() && text(value) > NOW {
                ahead.insert(format!("{table}.{column}"));
            }
        }
    }
    let expected = [
        "Appointment.end",
        "Appointment.start",
        "BreakGlassGrant.expiresAt",
        "Document.expiresAt",
        "StockLot.expiresOn",
        "Task.dueAt",
        "TelehealthVisit.expiresAt",
        "TelehealthVisit.scheduledStart",
    ];
    assert_eq!(ahead, expected.map(str::to_owned).into());

    // Nobody has come to a visit that is still ahead, and nobody waits for one that was.
    for slot in known().await.all("Appointment") {
        let waits = ["BOOKED", "CANCELLED"].contains(&text(&slot["status"]));
        assert_eq!(waits, text(&slot["start"]) >= NOW, "{slot}");
    }
}

#[tokio::test]
async fn nobody_sees_two_patients_at_a_time() {
    let day = known().await;
    for clinician in day.all("User") {
        let mut visits = day.whose("Encounter", "providerId", &clinician["id"]);
        visits.sort_by_key(|visit| text(&visit["startedAt"]));
        for pair in visits.windows(2) {
            let end = pair[0]["endedAt"].as_str();
            let is_over = end.is_some_and(|end| end <= text(&pair[1]["startedAt"]));
            assert!(is_over, "{pair:?}");
        }
    }
}

#[tokio::test]
async fn whatever_a_row_names_was_there_before_it() {
    let day = known().await;
    let rows = day.rows.iter();
    let rows: BTreeMap<&str, (&String, &Value)> = rows
        .flat_map(|(table, rows)| rows.iter().map(move |row| (text(&row["id"]), (table, row))))
        .collect();
    let mut named = 0;
    for (table, row) in rows.values() {
        for (column, value) in row.as_object().unwrap() {
            let id = value.as_str().filter(|text| text.starts_with("019f7285-"));
            let Some(id) = id.filter(|_| column != "id") else {
                continue;
            };
            let (other, found) = rows[id];
            // Patients fill in their form while they wait.
            if (table.as_str(), other.as_str()) != ("FormSubmission", "Encounter") {
                let (made, before) = (text(&row["createdAt"]), text(&found["createdAt"]));
                assert!(before <= made, "{table}.{column} of {}", row["id"]);
            }
            named += 1;
        }
    }
    assert!(named > 4000, "{named}");
}

#[tokio::test]
async fn every_state_agrees_with_its_history() {
    let day = known().await;
    // How a booking and a claim begin, and what may follow.
    let follows = |before: Option<&str>| match before {
        None => &["BOOKED", "DRAFT"][..],
        Some("BOOKED") => &["ARRIVED", "CANCELLED", "NOSHOW"],
        Some("ARRIVED") => &["CHECKED_IN"],
        Some("CHECKED_IN") => &["ROOMED"],
        Some("ROOMED") => &["IN_PROGRESS"],
        Some("IN_PROGRESS") => &["CHECKED_OUT"],
        Some("CHECKED_OUT") => &["FULFILLED"],
        Some("DRAFT") => &["SCRUBBED"],
        Some("SCRUBBED") => &["SUBMITTED"],
        Some("SUBMITTED") => &["ACKNOWLEDGED", "DENIED"],
        Some("ACKNOWLEDGED") => &["PAID", "DENIED"],
        Some("DENIED") => &["REBILLED"],
        _ => &[],
    };
    for (table, history, column, stamps) in [
        (
            "Appointment",
            "AppointmentStatusHistory",
            "appointmentId",
            &[("CHECKED_IN", "checkedInAt")][..],
        ),
        (
            "Claim",
            "ClaimStatusHistory",
            "claimId",
            &[
                ("SUBMITTED", "submittedAt"),
                ("ACKNOWLEDGED", "acknowledgedAt"),
                ("PAID", "adjudicatedAt"),
                ("DENIED", "adjudicatedAt"),
            ],
        ),
    ] {
        for row in day.all(table) {
            let mut steps = day.whose(history, column, &row["id"]);
            steps.sort_by_key(|step| text(&step["occurredAt"]));
            let states: Vec<&str> = steps.iter().map(|step| text(&step["status"])).collect();
            assert_eq!(states.last().copied(), row["status"].as_str(), "{row}");
            // What is said about a step is kept in an object. The API leaves out anything else.
            let is_told = |step: &&Value| step["detail"].is_null() || step["detail"].is_object();
            assert!(steps.iter().all(is_told), "{steps:?}");
            let mut before = None;
            for step in &steps {
                let state = text(&step["status"]);
                // One person was sent back to the waiting room, and it was noted why.
                let is_back = (before, state) == (Some("CHECKED_IN"), "ARRIVED");
                let is_known = follows(before).contains(&state);
                assert!(
                    is_known || is_back && step["note"].is_string(),
                    "{states:?}"
                );
                before = Some(state);
            }
            for column in stamps.iter().map(|(_, column)| column) {
                let of_it = |step: &&&Value| {
                    let state = text(&step["status"]);
                    stamps.contains(&(state, column))
                };
                let step = steps.iter().find(of_it);
                let at = step.map_or(&Value::Null, |step| &step["occurredAt"]);
                assert_eq!(row[column], *at, "{column} of {row}");
            }
        }
    }
}

#[tokio::test]
async fn every_state_comes_with_what_makes_it_one() {
    let day = known().await;
    for (table, column, states) in [
        ("Appointment", "cancelReason", &["CANCELLED"][..]),
        ("ChargeItem", "voidReason", &["VOIDED"]),
        ("ChargeItem", "voidedById", &["VOIDED"]),
        ("ClinicalNote", "lockedAt", &["SIGNED", "AMENDED"]),
        ("ClinicalNote", "signedAt", &["SIGNED", "AMENDED"]),
        ("ClinicalNote", "signedById", &["SIGNED", "AMENDED"]),
        ("DiagnosticReport", "issuedAt", &["FINAL"]),
        ("Document", "filedAt", &["FILED"]),
        ("Encounter", "endedAt", &["COMPLETED"]),
        ("FormDefinition", "publishedAt", &["PUBLISHED"]),
        ("FormSubmission", "completedAt", &["COMPLETED", "SIGNED"]),
        ("MedicationRequest", "transmittedAt", &["TRANSMITTED"]),
        ("Payment", "postedAt", &["POSTED", "VOIDED"]),
        ("Payment", "postedById", &["POSTED", "VOIDED"]),
        ("Remittance", "postedAt", &["POSTED"]),
        ("Remittance", "postedById", &["POSTED"]),
        (
            "ServiceRequest",
            "transmittedAt",
            &["TRANSMITTED", "IN_PROGRESS", "RESULTED", "COMPLETED"],
        ),
        ("Statement", "deliveredAt", &["SENT", "PAID"]),
        ("Statement", "paidAt", &["PAID"]),
        ("Task", "completedAt", &["DONE"]),
        ("Task", "completedById", &["DONE"]),
        ("Task", "outcome", &["DONE"]),
    ] {
        for row in day.all(table) {
            let state = text(row.get("status").unwrap_or(&row["state"]));
            let has_it = !row[column].is_null();
            assert_eq!(has_it, states.contains(&state), "{table}.{column} of {row}");
        }
    }

    for note in day.all("ClinicalNote") {
        let addenda = day.whose("NoteAddendum", "noteId", &note["id"]);
        assert_eq!(note["state"] == "AMENDED", !addenda.is_empty(), "{note}");
        let visit = day.one("Encounter", &note["encounterId"]);
        assert_eq!(visit["patientId"], note["patientId"]);
    }
    for visit in day.all("Encounter") {
        if visit["appointmentId"].is_null() {
            continue;
        }
        let slot = day.one("Appointment", &visit["appointmentId"]);
        for column in ["patientId", "providerId", "facilityId"] {
            assert_eq!(slot[column], visit[column], "{column} of {visit}");
        }
        let left = ["CHECKED_OUT", "FULFILLED"].contains(&text(&slot["status"]));
        assert_eq!(left, visit["status"] == "COMPLETED", "{visit}");
    }
    for report in day.all("DiagnosticReport") {
        let reviewed = !report["reviewedAt"].is_null();
        assert_eq!(reviewed, !report["reviewedById"].is_null(), "{report}");
        if !report["serviceRequestId"].is_null() {
            let order = day.one("ServiceRequest", &report["serviceRequestId"]);
            assert!(["RESULTED", "COMPLETED"].contains(&text(&order["status"])));
            assert_eq!(order["patientId"], report["patientId"]);
        }
        // Somebody is asked to look at every result that nobody has looked at, and at no other.
        let tasks = day.whose("Task", "subjectId", &report["id"]);
        let open = tasks.iter().filter(|task| task["status"] == "OPEN").count();
        assert_eq!(open, usize::from(!reviewed), "{report}");
    }
}

#[tokio::test]
async fn every_charge_is_its_price_times_its_units() {
    let day = known().await;
    for charge in day.all("ChargeItem") {
        let price = charge["unitPriceCents"].as_f64().unwrap() * charge["units"].as_f64().unwrap();
        assert_eq!(charge["totalPriceCents"].as_f64(), Some(price), "{charge}");
    }
}

/// What was given out of the payments that are posted. An allocation with a reason is what the payer struck off, and
/// nobody paid that.
fn allocations(day: &Day) -> Vec<&Value> {
    let parts = day.whose("PaymentAllocation", "adjustmentGroupCode", &Value::Null);
    let parts = parts.into_iter();
    let is_posted = |part: &&Value| day.one("Payment", &part["paymentId"])["status"] == "POSTED";
    parts.filter(is_posted).collect()
}

fn paid_on(parts: &[&Value], column: &str, id: &Value) -> i64 {
    let parts = parts.iter().copied();
    sum(parts.filter(|part| part[column] == *id), "amountCents")
}

#[tokio::test]
async fn every_claim_adds_up_to_its_lines_and_to_what_was_paid() {
    let day = known().await;
    let paid = allocations(day);
    for claim in day.all("Claim") {
        let lines = day.whose("ClaimLine", "claimId", &claim["id"]);
        assert!(!lines.is_empty(), "{claim}");
        for (line, total) in [
            ("chargedCents", "totalChargedCents"),
            ("paidCents", "totalPaidCents"),
            ("adjustedCents", "totalAdjustedCents"),
        ] {
            assert_eq!(sum(lines.clone(), line), sum([claim], total), "{claim}");
        }
        for line in lines {
            let charge = day.one("ChargeItem", &line["chargeItemId"]);
            assert_eq!(charge["status"], "BILLED", "{charge}");
            for (line_column, column) in [
                ("chargedCents", "totalPriceCents"),
                ("code", "code"),
                ("codeSystem", "codeSystem"),
                ("diagnosisPointers", "diagnosisPointers"),
                ("modifiers", "modifiers"),
                ("serviceDateFrom", "serviceDate"),
                ("units", "units"),
            ] {
                assert_eq!(line[line_column], charge[column], "{column} of {line}");
            }
            for column in ["encounterId", "patientId"] {
                assert_eq!(charge[column], claim[column], "{column} of {claim}");
            }
        }

        let by_payer = sum([claim], "totalPaidCents");
        let share = sum([claim], "patientResponsibilityCents");
        let settled = by_payer + share + sum([claim], "totalAdjustedCents");
        if ["PAID", "DENIED"].contains(&text(&claim["status"])) {
            assert_eq!(settled, sum([claim], "totalChargedCents"), "{claim}");
            // The money is here, or it is on a remittance that nobody has posted yet. A claim that
            // was denied and is paid after all has nothing until that is done.
            let coming = day.whose("RemittanceLine", "claimId", &claim["id"]);
            let coming = coming.into_iter().filter(|line| {
                let remittance = day.one("Remittance", &line["remittanceId"]);
                let is_open = line["matched"] == true && remittance["status"] != "POSTED";
                is_open && claim["status"] == "PAID"
            });
            let received = paid_on(&paid, "claimId", &claim["id"]) + sum(coming, "paidCents");
            assert_eq!(by_payer, received, "{claim}");
        } else {
            assert_eq!(
                (settled, paid_on(&paid, "claimId", &claim["id"])),
                (0, 0),
                "{claim}"
            );
        }
        let coverage = day.one("Coverage", &claim["coverageId"]);
        assert_eq!(coverage["payerId"], claim["payerId"], "{claim}");
        assert_eq!(coverage["patientId"], claim["patientId"], "{claim}");
    }
}

#[tokio::test]
async fn every_remittance_adds_up_to_its_lines_and_to_its_payment() {
    let day = known().await;
    for remittance in day.all("Remittance") {
        let lines = day.whose("RemittanceLine", "remittanceId", &remittance["id"]);
        // Somebody has to look at what is not matched, and at what was not paid as the claim says. It says nothing before
        // the payer has decided.
        let exceptions = lines.iter().filter(|line| {
            let billed = day.all("ClaimLine").iter();
            let mut billed = billed.filter(|one| one["id"] == line["claimLineId"]);
            let is_other = |one: &Value| {
                !one["allowedCents"].is_null() && one["paidCents"] != line["paidCents"]
            };
            line["matched"] == false || billed.any(is_other)
        });
        assert_eq!(
            remittance["exceptionCount"],
            exceptions.count(),
            "{remittance}"
        );
        let total = &remittance["totalPaidCents"];
        assert_eq!(sum(lines, "paidCents"), total.as_i64().unwrap());
        let payments = day.whose("Payment", "remittanceId", &remittance["id"]);
        if remittance["status"] == "POSTED" {
            assert_eq!(payments.len(), 1, "{remittance}");
            assert_eq!(payments[0]["amountCents"], *total);
            assert_eq!(payments[0]["payerId"], remittance["payerId"]);
        } else {
            assert!(payments.is_empty(), "{remittance}");
        }
    }
}

#[tokio::test]
async fn no_payment_is_given_out_twice() {
    let day = known().await;
    let paid = allocations(day);
    for payment in day.all("Payment") {
        let spent = paid_on(&paid, "paymentId", &payment["id"]);
        assert!(spent <= sum([payment], "amountCents"), "{payment}");
    }
}

#[tokio::test]
async fn every_statement_says_what_is_left_to_pay() {
    let day = known().await;
    let paid = allocations(day);
    for statement in day.all("Statement") {
        let is_in = |row: &Value, column: &str| {
            let on = &text(&row[column])[..10];
            row["patientId"] == statement["patientId"]
                && text(&statement["periodStart"]) <= on
                && on <= text(&statement["periodEnd"])
        };
        let mut owed = 0;
        for charge in day.all("ChargeItem") {
            if is_in(charge, "serviceDate") && charge["status"] != "VOIDED" {
                let billed = day.whose("ClaimLine", "chargeItemId", &charge["id"]);
                owed += match billed.first() {
                    None => sum([charge], "totalPriceCents"),
                    // The claims behind these statements have one line each.
                    Some(line) => {
                        let claim = day.one("Claim", &line["claimId"]);
                        sum([claim], "patientResponsibilityCents")
                    }
                } - paid_on(&paid, "chargeItemId", &charge["id"])
                    + paid_by_payers(day, &paid, charge);
            }
        }
        for credit in day.whose("Payment", "source", &"ADJUSTMENT".into()) {
            if is_in(credit, "receivedAt") {
                owed -= sum([credit], "amountCents");
            }
        }
        assert_eq!(sum([statement], "balanceCents"), owed, "{statement}");
        let notices = sum([statement], "dunningCycle");
        assert_eq!(notices > 0, !statement["lastNoticeAt"].is_null());
    }
}

/// What a payer paid for something, which is not in the share that is left for the patient.
fn paid_by_payers(day: &Day, allocations: &[&Value], charge: &Value) -> i64 {
    let parts = allocations.iter().copied().filter(|part| {
        let payment = day.one("Payment", &part["paymentId"]);
        part["chargeItemId"] == charge["id"] && payment["source"] == "PAYER_ERA"
    });
    sum(parts, "amountCents")
}

#[tokio::test]
async fn the_shelf_agrees_with_what_left_it() {
    let day = known().await;
    for lot in day.all("StockLot") {
        let mut lines = day.whose("StockMovement", "lotId", &lot["id"]);
        lines.sort_by_key(|line| line["lotSeq"].as_i64());
        let mut left = 0.0;
        for (number, line) in (1..).zip(&lines) {
            assert_eq!(line["lotSeq"], number, "{line}");
            let taken = line["quantity"].as_f64().unwrap();
            left += if line["kind"] == "RECEIPT" {
                taken
            } else {
                -taken.abs()
            };
            assert!(left >= 0.0, "{line}");
        }
        let dates: Vec<&str> = lines.iter().map(|line| text(&line["occurredOn"])).collect();
        assert!(dates.is_sorted(), "{dates:?}");
    }
    let given = day.whose("StockPosting", "kind", &"DISPENSE".into());
    assert_eq!(given.len(), 4);
    for posting in given {
        let prescription = day.one("MedicationRequest", &posting["prescriptionId"]);
        assert_eq!(posting["patientId"], prescription["patientId"]);
        assert!(text(&posting["occurredOn"]) >= &text(&prescription["writtenAt"])[..10]);
        // It was the medicine on the prescription, as much of it as was prescribed, and it was noted.
        let lines = day.whose("StockMovement", "postingId", &posting["id"]);
        assert_eq!(lines.len(), 1, "{posting}");
        let item = day.one("StockItem", &lines[0]["itemId"]);
        assert_eq!(item["rxnormCode"], prescription["rxnormCode"], "{posting}");
        assert_eq!(
            lines[0]["quantity"].as_f64(),
            prescription["quantity"].as_f64()
        );
        let fills = day.whose("PrescriptionFill", "stockPostingId", &posting["id"]);
        assert_eq!(fills.len(), 1, "{posting}");
        assert_eq!(fills[0]["prescriptionId"], posting["prescriptionId"]);
        assert_eq!(fills[0]["filledOn"], posting["occurredOn"]);
    }
}

/// Whether a patient was at a site in the last year or will come, which opens their chart to whoever
/// works there. See the care relationship in the API.
fn is_known_at(day: &Day, site: &Value, patient: &Value) -> bool {
    let year = later(&NOW.into(), SignedDuration::from_hours(24 * -365)).unwrap();
    let visits = day.whose("Encounter", "patientId", patient);
    let slots = day.whose("Appointment", "patientId", patient).into_iter();
    let slots = slots.filter(|slot| slot["status"] != "CANCELLED");
    let visits = visits.iter().map(|visit| (visit, &visit["startedAt"]));
    visits
        .map(|(visit, at)| (&visit["facilityId"], at))
        .chain(slots.map(|slot| (&slot["facilityId"], &slot["start"])))
        .any(|(place, at)| place == site && text(at) > text(&year))
}

#[tokio::test]
async fn everybody_on_a_list_has_a_chart_that_can_be_opened() {
    let day = known().await;
    // Everybody at work on the day is at Cedar Clinic, whoever is on the schedule or in the inbox.
    let cedar = &day.whose("Facility", "name", &"Cedar Clinic".into())[0]["id"];
    let mut listed: Vec<&Value> = day.whose("Task", "status", &"OPEN".into());
    let slots = day.all("Appointment").iter();
    listed.extend(slots.filter(|slot| text(&slot["start"]).starts_with(&TODAY.to_string())));
    listed.retain(|row| !row["patientId"].is_null());
    assert_eq!(listed.len(), 30);
    for row in listed {
        assert!(is_known_at(day, cedar, &row["patientId"]), "{row}");
    }
    for patient in day.all("Patient") {
        let mut sites = day.all("Facility").iter();
        let is_known = sites.any(|site| is_known_at(day, &site["id"], &patient["id"]));
        assert!(is_known, "{patient}");
    }

    let providers = day.whose("User", "isProvider", &true.into());
    for slot in day.all("Appointment") {
        if text(&slot["start"]) < TODAY.to_string().as_str() {
            continue;
        }
        let by = providers
            .iter()
            .find(|user| user["id"] == slot["providerId"]);
        assert_eq!(by.unwrap()["status"], "ACTIVE", "{slot}");
        let sites = day.whose("UserFacility", "userId", &slot["providerId"]);
        assert!(
            sites
                .iter()
                .any(|site| site["facilityId"] == slot["facilityId"]),
            "{slot}"
        );
    }
}

#[tokio::test]
async fn the_schedule_is_the_one_the_screens_know() {
    let day = known().await;
    let mut slots: Vec<&Value> = day.all("Appointment").iter().collect();
    slots.retain(|slot| text(&slot["start"]).starts_with(&TODAY.to_string()));
    slots.sort_by_key(|slot| text(&slot["start"]));
    let slots: Vec<String> = slots
        .iter()
        .map(|slot| {
            let site = day.one("Facility", &slot["facilityId"]);
            assert_eq!(site["name"], "Cedar Clinic");
            format!(
                "{} {} min, {}, {}, {}, {}, {}: {}",
                &minute(&slot["start"])[6..],
                slot["durationMinutes"],
                day.name(&slot["patientId"]),
                text(&slot["typeDisplay"]),
                text(&slot["status"]),
                slot["room"].as_str().unwrap_or("no room"),
                text(&day.one("User", &slot["providerId"])["familyName"]),
                slot["reasonText"].as_str().unwrap_or("None")
            )
        })
        .collect();
    let expected = [
        "08:00 20 min, Testina Patientsson, Follow-up, FULFILLED, Room 2, Okafor: Blood pressure review",
        "08:20 20 min, Exampla Testperson, Chronic care, CHECKED_OUT, Room 2, Okafor: Diabetes review",
        "08:40 30 min, Demonstra Fixtureby, Well-child visit, FULFILLED, Room 4, Lindqvist: Seven-year check",
        "09:00 20 min, Placeholder Nullsson, Acute visit, IN_PROGRESS, Room 1, Okafor: Cough, four days",
        "09:20 20 min, Syntheta Fakeley, Follow-up, ROOMED, Room 3, Okafor: Medication review",
        "09:30 30 min, Sampleton Mockford, Annual physical, CHECKED_IN, no room, Lindqvist: Annual physical",
        "09:40 20 min, Fictitia Notreal, Acute visit, ARRIVED, no room, Okafor: Ankle injury",
        "10:00 20 min, Dummonde Stubbins, Follow-up, NOSHOW, no room, Okafor: Post-discharge review",
        "10:20 20 min, Prototypo Sandboxer, Follow-up, BOOKED, no room, Lindqvist: Thyroid results",
        "10:40 30 min, Simula Testarossa, Immunisation, BOOKED, no room, Lindqvist: School vaccines",
        "11:00 20 min, Quinta Examplebury, Acute visit, BOOKED, no room, Okafor: Rash on forearm",
        "11:20 20 min, Testina Patientsson, Follow-up, CANCELLED, no room, Okafor: None",
        "13:00 40 min, Syntheta Fakeley, Minor procedure, BOOKED, no room, Lindqvist: Skin lesion removal",
        "13:40 20 min, Sampleton Mockford, Telehealth, BOOKED, no room, Okafor: Results discussion",
        "14:00 20 min, Fictitia Notreal, Follow-up, BOOKED, no room, Okafor: Wound check",
        "14:30 30 min, Prototypo Sandboxer, Chronic care, BOOKED, no room, Lindqvist: Asthma review",
    ];
    assert_eq!(slots, expected);
}

#[tokio::test]
async fn the_inbox_and_the_results_are_the_ones_the_screens_know() {
    let day = known().await;
    let mut tasks = day.whose("Task", "status", &"OPEN".into());
    tasks.sort_by_key(|task| text(&task["dueAt"]));
    let tasks: Vec<String> = tasks
        .iter()
        .map(|task| {
            let whose = match task["assigneeUserId"].as_str() {
                Some(_) => text(&day.one("User", &task["assigneeUserId"])["familyName"]),
                None => "the team",
            };
            format!(
                "{} {} for {whose}, {}: {}",
                minute(&task["dueAt"]),
                text(&task["type"]),
                day.name(&task["patientId"]),
                text(&task["title"])
            )
        })
        .collect();
    let expected = [
        "08-11T17:00 REFILL for Okafor, Prototypo Sandboxer: Levothyroxine 75 mcg, portal request",
        "08-11T17:00 COSIGN for Okafor, Placeholder Nullsson: Acute visit note, 9 Aug, awaiting cosign",
        "08-12T11:00 RESULT for Okafor, Exampla Testperson: Critical potassium on a metabolic panel",
        "08-12T12:00 GENERAL for the team, Dummonde Stubbins: Chase Birchwood Imaging for the ankle X-ray",
        "08-12T17:00 MESSAGE for Okafor, Syntheta Fakeley: Asks whether to finish the antibiotic course",
        "08-13T09:00 RESULT for Okafor, Fictitia Notreal: Full blood count back, haemoglobin below range",
        "08-13T09:00 REFILL for the team, Sampleton Mockford: Atorvastatin 20 mg, three refills requested",
        "08-13T12:00 RESULT for the team, Prototypo Sandboxer: Thyroid panel back, TSH above range",
        "08-13T17:00 MESSAGE for the team, Quinta Examplebury: Asks to move the Thursday appointment",
        "08-14T17:00 GENERAL for the team, nobody: Physiotherapy prior authorisation expires on 20 Aug",
        "08-15T17:00 COSIGN for Okafor, Demonstra Fixtureby: Well-child visit note, 8 Aug, Dr. Lindqvist",
    ];
    // After them come the results that wait and that the screens show in another list only.
    assert_eq!(tasks[..11], expected);
    assert_eq!(tasks.len(), 15);
    assert!(tasks[11..].iter().all(|task| task.starts_with("08-17T")));

    let mut waiting = day.whose("DiagnosticReport", "reviewedAt", &Value::Null);
    waiting.sort_by_key(|report| text(&report["issuedAt"]));
    let waiting: Vec<String> = waiting
        .iter()
        .map(|report| {
            format!(
                "{} {}, {}, {}",
                minute(&report["issuedAt"]),
                day.name(&report["patientId"]),
                text(&report["display"]),
                text(&report["abnormalFlag"])
            )
        })
        .collect();
    let expected = [
        "08-06T11:15 Testina Patientsson, Lipid panel, ABNORMAL",
        "08-07T09:30 Demonstra Fixtureby, Chest X-ray, two views, NORMAL",
        "08-08T13:20 Prototypo Sandboxer, Thyroid panel, ABNORMAL",
        "08-11T08:05 Fictitia Notreal, Full blood count with differential, ABNORMAL",
        "08-11T12:05 Syntheta Fakeley, Urinalysis, NORMAL",
        "08-11T15:40 Sampleton Mockford, Basic metabolic panel, NORMAL",
        "08-12T09:40 Exampla Testperson, Comprehensive metabolic panel, CRITICAL",
    ];
    assert_eq!(waiting, expected);
}

#[tokio::test]
async fn the_money_is_the_one_the_screens_know() {
    let day = known().await;
    let mut claims: Vec<String> = day
        .all("Claim")
        .iter()
        .filter_map(|claim| {
            let number = claim["controlNumbers"]["patientControlNumber"].as_str()?;
            let mut steps = day.whose("ClaimStatusHistory", "claimId", &claim["id"]);
            steps.sort_by_key(|step| text(&step["occurredAt"]));
            Some(format!(
                "{number} {}, {}, {} since {}: {} billed, {} paid, {} left",
                day.name(&claim["patientId"]),
                day.payer(&claim["payerId"]),
                text(&claim["status"]),
                minute(&steps.last()?["occurredAt"]),
                claim["totalChargedCents"],
                claim["totalPaidCents"],
                claim["patientResponsibilityCents"]
            ))
        })
        .collect();
    claims.sort();
    let expected = [
        "CLM-24044 Testina Patientsson, Cedar Mutual Health, PAID since 07-27T11:30: 18600 billed, 14200 paid, 3800 left",
        "CLM-24045 Prototypo Sandboxer, Birchwood State Plan, PAID since 07-22T11:30: 12800 billed, 9600 paid, 2000 left",
        "CLM-24046 Sampleton Mockford, Northfield Benefit, PAID since 07-16T11:30: 17200 billed, 15800 paid, 2500 left",
        "CLM-24061 Dummonde Stubbins, Cedar Mutual Health, DENIED since 07-14T11:30: 21400 billed, 0 paid, 0 left",
        "CLM-24062 Exampla Testperson, Birchwood State Plan, DENIED since 07-10T11:30: 2200 billed, 0 paid, 0 left",
        "CLM-24063 Placeholder Nullsson, Northfield Benefit, REBILLED since 08-05T11:30: 16800 billed, 0 paid, 0 left",
        "CLM-24076 Simula Testarossa, Northfield Benefit, SUBMITTED since 07-09T11:30: 4100 billed, 0 paid, 0 left",
        "CLM-24077 Fictitia Notreal, Northfield Benefit, PAID since 07-28T11:30: 7800 billed, 5600 paid, 1400 left",
        "CLM-24081 Syntheta Fakeley, Cedar Mutual Health, ACKNOWLEDGED since 07-25T11:30: 17200 billed, 0 paid, 0 left",
        "CLM-24082 Placeholder Nullsson, Birchwood State Plan, ACKNOWLEDGED since 07-23T11:30: 16800 billed, 0 paid, 0 left",
        "CLM-24098 Exampla Testperson, Cedar Mutual Health, SUBMITTED since 08-03T11:30: 18600 billed, 0 paid, 0 left",
        "CLM-24099 Dummonde Stubbins, Birchwood State Plan, SUBMITTED since 08-01T11:30: 9600 billed, 0 paid, 0 left",
        "CLM-24112 Demonstra Fixtureby, Birchwood State Plan, SCRUBBED since 08-11T11:30: 23000 billed, 0 paid, 0 left",
        "CLM-24113 Fictitia Notreal, Northfield Benefit, SCRUBBED since 08-11T11:30: 7800 billed, 0 paid, 0 left",
        "CLM-24114 Quinta Examplebury, Cedar Mutual Health, SCRUBBED since 08-11T11:30: 12800 billed, 0 paid, 0 left",
        "CLM-24118 Testina Patientsson, Cedar Mutual Health, DRAFT since 08-11T11:30: 18600 billed, 0 paid, 0 left",
        "CLM-24119 Sampleton Mockford, Birchwood State Plan, DRAFT since 08-10T11:30: 12800 billed, 0 paid, 0 left",
        "CLM-24120 Prototypo Sandboxer, Cedar Mutual Health, DRAFT since 08-09T11:30: 21400 billed, 0 paid, 0 left",
    ];
    assert_eq!(claims, expected);

    let mut waiting: Vec<String> = day
        .all("Remittance")
        .iter()
        .filter(|remittance| remittance["status"] != "POSTED")
        .map(|remittance| {
            format!(
                "{} from {}, {}: {}, {} exceptions",
                text(&remittance["checkOrEftNumber"]),
                day.payer(&remittance["payerId"]),
                text(&remittance["status"]),
                remittance["totalPaidCents"],
                remittance["exceptionCount"]
            )
        })
        .collect();
    waiting.sort();
    let expected = [
        "CHK-550194 from Birchwood State Plan, PARSED: 17400, 1 exceptions",
        "EFT-8839002 from Northfield Benefit, PARSED: 20300, 0 exceptions",
        "EFT-8841207 from Cedar Mutual Health, EXCEPTIONS: 39600, 3 exceptions",
    ];
    assert_eq!(waiting, expected);

    let mut owing: Vec<(i64, String)> = day
        .all("Statement")
        .iter()
        .filter(|statement| statement["status"] != "PAID")
        .map(|statement| {
            let since = statement["deliveredAt"].as_str();
            let since = since.unwrap_or(text(&statement["generatedAt"]));
            let days = TODAY.duration_since(since[..10].parse().unwrap());
            let line = format!(
                "{}, {} notices: {}",
                day.name(&statement["patientId"]),
                statement["dunningCycle"],
                statement["balanceCents"]
            );
            (days.as_hours() / 24, line)
        })
        .collect();
    owing.sort_by(|one, other| other.cmp(one));
    let expected = [
        (99, "Dummonde Stubbins, 3 notices: 31000"),
        (87, "Sampleton Mockford, 2 notices: 2500"),
        (64, "Placeholder Nullsson, 2 notices: 6000"),
        (58, "Testina Patientsson, 0 notices: 8450"),
        (45, "Syntheta Fakeley, 1 notices: 3300"),
        (42, "Exampla Testperson, 1 notices: 7500"),
        (1, "Prototypo Sandboxer, 1 notices: 14500"),
        (1, "Anonyma Redactor, 1 notices: 14500"),
        (0, "Testina Patientsson, 0 notices: 3800"),
        (0, "Prototypo Sandboxer, 0 notices: 2000"),
        (0, "Fictitia Notreal, 0 notices: 1400"),
    ];
    assert_eq!(owing, expected.map(|(days, line)| (days, line.to_owned())));
}

#[tokio::test]
async fn the_charts_are_the_ones_the_screens_know() {
    let day = known().await;
    for (name, allergies, problems, medicines) in [
        (
            "Testina",
            &[
                "Penicillin: Hives and facial swelling, SEVERE, 2019-04-11",
                "Peanut: Mouth tingling, MODERATE, 2021-09-02",
            ][..],
            &[
                "I10 Essential hypertension, 2022-02-18",
                "G43.009 Migraine without aura, 2018-06-30",
                "D50.9 Iron deficiency anaemia, 2025-11-20",
                "E55.9 Vitamin D deficiency, 2023-01-09",
            ][..],
            &[
                "Lisinopril 10 mg tablet: ACTIVE since 2022-02-18, PRESCRIBED",
                "Ferrous sulfate 325 mg tablet: ACTIVE since 2025-11-20, PRESCRIBED",
                "Sumatriptan 50 mg tablet: ACTIVE since 2018-07-14, PRESCRIBED",
                "Cholecalciferol 1000 unit capsule: STOPPED since 2023-01-09, REPORTED",
            ][..],
        ),
        (
            "Exampla",
            &["Sulfamethoxazole: Rash, MILD, 2016-03-08"][..],
            &[
                "E11.9 Type 2 diabetes mellitus, 2014-05-21",
                "I10 Essential hypertension, 2012-10-02",
                "E11.319 Diabetic retinopathy screening, 2024-07-11",
            ][..],
            &[
                "Metformin 1000 mg tablet: ACTIVE since 2014-06-04, PRESCRIBED",
                "Amlodipine 5 mg tablet: ACTIVE since 2019-01-15, PRESCRIBED",
                "Atorvastatin 20 mg tablet: ACTIVE since 2020-09-30, RECONCILED",
            ][..],
        ),
        (
            "Demonstra",
            &[][..],
            &["J45.20 Mild intermittent asthma, 2024-03-14"][..],
            &["Salbutamol 100 microgram inhaler: ACTIVE since 2024-03-14, PRESCRIBED"][..],
        ),
    ] {
        let patient = &day.whose("Patient", "givenName", &name.into())[0]["id"];
        let noted = day.whose("AllergyIntolerance", "patientId", patient);
        let noted: Vec<String> = noted
            .iter()
            .filter(|row| !row["reactionText"].is_null())
            .map(|row| {
                let (what, how) = (text(&row["substanceDisplay"]), text(&row["reactionText"]));
                let (severity, on) = (text(&row["severity"]), &text(&row["recordedAt"])[..10]);
                format!("{what}: {how}, {severity}, {on}")
            })
            .collect();
        let known: Vec<String> = day
            .whose("Condition", "patientId", patient)
            .iter()
            .filter(|row| row["category"] == "PROBLEM_LIST_ITEM")
            .map(|row| {
                let (code, what) = (text(&row["code"]), text(&row["display"]));
                format!("{code} {what}, {}", text(&row["onsetDate"]))
            })
            .collect();
        for line in allergies {
            assert!(noted.contains(&(*line).to_owned()), "{line} in {noted:?}");
        }
        for line in problems {
            assert!(known.contains(&(*line).to_owned()), "{line} in {known:?}");
        }

        // The one that was reported last comes first, so no two may be from the same moment.
        let mut taken = day.whose("MedicationStatement", "patientId", patient);
        taken.sort_by_key(|row| text(&row["reportedAt"]));
        let moments: BTreeSet<&str> = taken.iter().map(|row| text(&row["reportedAt"])).collect();
        assert_eq!(moments.len(), taken.len(), "{name}");
        let taken: Vec<String> = taken
            .iter()
            .rev()
            .take(medicines.len())
            .map(|row| {
                let (what, state) = (text(&row["display"]), text(&row["status"]));
                let since = &text(&row["effectiveStart"])[..10];
                format!("{what}: {state} since {since}, {}", text(&row["source"]))
            })
            .collect();
        assert_eq!(taken, medicines);
    }
}

#[tokio::test]
async fn the_portal_is_the_one_its_screens_know() {
    let day = known().await;
    let testina = &day.whose("Patient", "givenName", &"Testina".into())[0]["id"];
    let list = |table: &str, say: &dyn Fn(&Value) -> Option<String>| {
        let mut lines: Vec<String> = day
            .whose(table, "patientId", testina)
            .into_iter()
            .filter_map(say)
            .collect();
        lines.sort();
        lines
    };
    let visits = list("Appointment", &|slot| {
        let when = text(&slot["start"]);
        let video = day.whose("TelehealthVisit", "appointmentId", &slot["id"]);
        let place = video
            .first()
            .map_or(&slot["room"], |video| &video["joinUrl"]);
        (when > NOW && slot["status"] == "BOOKED").then(|| {
            format!(
                "{when} {} min, {} by {}",
                slot["durationMinutes"],
                text(&slot["reasonText"]),
                text(place)
            )
        })
    });
    assert_eq!(
        visits,
        [
            "2026-09-03T09:30:00 20 min, Thyroid review by https://example.invalid/video/appt-2041",
            "2026-09-24T14:00:00 30 min, Blood pressure check by Room 4",
        ]
    );
    let results = list("Observation", &|result| {
        let (low, high) = (&result["referenceLow"], &result["referenceHigh"]);
        (result["category"] == "LABORATORY").then(|| {
            format!(
                "{} {} {}, {low} to {high}",
                text(&result["display"]),
                result["valueNumber"],
                text(&result["unit"])
            )
        })
    });
    assert_eq!(
        results,
        [
            "Haemoglobin 131.0 g/L, 120.0 to 150.0",
            "Thyroid stimulating hormone 6.8 m[IU]/L, 0.4 to 4.0",
            "Vitamin D 58.0 nmol/L, null to null",
        ]
    );
    // What the patient sees of the money are the statements that were sent or paid.
    let statements = list("Statement", &|statement| {
        (statement["status"] != "GENERATED").then(|| {
            format!(
                "{} {}",
                minute(&statement["deliveredAt"]),
                statement["balanceCents"]
            )
        })
    });
    assert_eq!(statements, ["03-04T05:00 -1200", "06-15T05:00 8450"]);
    let unread = list("Message", &|message| {
        let thread = day.one("MessageThread", &message["threadId"]);
        let waits = message["readAt"].is_null() && message["senderType"] != "PATIENT";
        waits.then(|| text(&thread["subject"]).to_owned())
    });
    assert_eq!(unread, ["Thyroid result"]);
    let forms = list("FormSubmission", &|answers| {
        let form = day.one("FormDefinition", &answers["formDefinitionId"]);
        Some(format!(
            "{}: {}",
            text(&form["title"]),
            text(&answers["status"])
        ))
    });
    assert_eq!(
        forms,
        [
            "Before your thyroid review: IN_PROGRESS",
            "Visit intake: COMPLETED"
        ]
    );
}

#[tokio::test]
async fn its_audit_log_is_good() {
    let mut entries: Vec<AuditEvent> = known().await.typed();
    entries.sort_by_key(|entry| entry.seq);
    assert!(entries.is_sorted_by_key(|entry| entry.occurred_at));
    // The copy was given the identifiers of the original, and the log is about its own.
    let database = testing::database().await.unwrap();
    let id = testing::demonstration(&database, TODAY.into())
        .await
        .unwrap();
    let practice = database.practice(id).await.unwrap();
    let order = [openrunic_database::Order::Rising("seq")];
    let own: Vec<AuditEvent> = practice
        .list(&openrunic_database::Filter::default(), &order, 0..999)
        .await
        .unwrap();
    assert_eq!((own.len(), entries.len()), (31, 31));
    let tail = audit::verify(&own, None).unwrap().unwrap();
    assert_eq!(tail.seq, 31);

    // It says in the words of the API why somebody could open a chart, and that is how it was.
    let day = known().await;
    let mut reasons = Vec::new();
    for entry in day.all("AuditEvent") {
        let Some(reason) = entry["metadata"]["relationship"].as_str() else {
            assert!(!text(&entry["action"]).starts_with("chart."), "{entry}");
            continue;
        };
        let (who, patient) = (&entry["actorId"], &entry["patientId"]);
        let holds = if reason == "break-glass" {
            let at = text(&entry["occurredAt"]);
            let grants = day.whose("BreakGlassGrant", "patientId", patient);
            grants.iter().any(|grant| {
                grant["userId"] == *who
                    && (text(&grant["grantedAt"])..text(&grant["expiresAt"])).contains(&at)
            })
        } else {
            let sites = day.whose("UserFacility", "userId", who);
            let mut sites = sites.iter().map(|site| &site["facilityId"]);
            sites.any(|site| is_known_at(day, site, patient))
        };
        assert!(holds, "{entry}");
        assert_eq!(entry["breakglass"], reason == "break-glass", "{entry}");
        reasons.push(reason);
    }
    reasons.sort_unstable();
    assert_eq!(
        reasons,
        ["break-glass", "facility-activity", "facility-activity"]
    );
}

/// Whether nothing in a resource is empty, which FHIR does not allow.
fn is_whole(resource: &Value) -> bool {
    match resource {
        Value::Null => false,
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty() && items.iter().all(is_whole),
        Value::Object(fields) => !fields.is_empty() && fields.values().all(is_whole),
        _ => true,
    }
}

#[tokio::test]
async fn every_row_can_leave_as_a_fhir_resource() {
    let day = known().await;
    let mut resources: Vec<Value> = Vec::new();
    resources.extend(day.typed::<Organisation>().iter().map(fhir::organization));
    resources.extend(day.typed::<Facility>().iter().map(fhir::location));
    resources.extend(day.typed::<User>().iter().map(fhir::practitioner));
    resources.extend(day.typed::<Patient>().iter().map(fhir::patient));
    resources.extend(
        day.typed::<RelatedPerson>()
            .iter()
            .map(fhir::related_person),
    );
    resources.extend(day.typed::<Coverage>().iter().map(fhir::coverage));
    resources.extend(day.typed::<Document>().iter().map(fhir::document_reference));
    resources.extend(day.typed::<Appointment>().iter().map(fhir::appointment));
    resources.extend(day.typed::<Encounter>().iter().map(fhir::encounter));
    resources.extend(day.typed::<Condition>().iter().map(fhir::condition));
    resources.extend(
        day.typed::<AllergyIntolerance>()
            .iter()
            .map(fhir::allergy_intolerance),
    );
    resources.extend(
        day.typed::<MedicationStatement>()
            .iter()
            .map(fhir::medication_statement),
    );
    resources.extend(
        day.typed::<MedicationRequest>()
            .iter()
            .map(fhir::medication_request),
    );
    resources.extend(day.typed::<Immunization>().iter().map(fhir::immunization));
    resources.extend(day.typed::<Observation>().iter().map(fhir::observation));
    resources.extend(
        day.typed::<ServiceRequest>()
            .iter()
            .map(fhir::service_request),
    );
    resources.extend(day.typed::<Specimen>().iter().map(fhir::specimen));
    resources.extend(day.typed::<Task>().iter().map(fhir::task));
    resources.extend(day.typed::<AuditEvent>().iter().map(fhir::provenance));

    let (users, sites) = (day.typed::<User>(), day.typed::<UserFacility>());
    let roles = day.typed::<Role>();
    for row in day.typed::<RoleAssignment>() {
        let role = roles.iter().find(|role| role.id == row.role_id).unwrap();
        let user = users.iter().find(|user| user.id == row.user_id).unwrap();
        let sites: Vec<UserFacility> = sites
            .iter()
            .filter(|site| site.user_id == user.id)
            .cloned()
            .collect();
        resources.push(fhir::practitioner_role(&row, role, user, &sites));
    }
    let members = day.typed::<CareTeamParticipant>();
    for row in day.typed::<CareTeam>() {
        let members: Vec<_> = members
            .iter()
            .filter(|member| member.care_team_id == row.id)
            .cloned()
            .collect();
        assert!(!members.is_empty());
        resources.push(fhir::care_team(&row, &members));
    }
    let (lines, visits) = (day.typed::<ClaimLine>(), day.typed::<Encounter>());
    for row in day.typed::<Claim>() {
        let lines: Vec<_> = lines
            .iter()
            .filter(|line| line.claim_id == row.id)
            .cloned()
            .collect();
        let visit = visits.iter().find(|visit| visit.id == row.encounter_id);
        resources.push(fhir::claim(&row, &lines, visit));
    }
    let results = day.typed::<ResultObservation>();
    for row in day.typed::<DiagnosticReport>() {
        let results: Vec<_> = results
            .iter()
            .filter(|result| result.diagnostic_report_id == row.id)
            .cloned()
            .collect();
        resources.push(fhir::diagnostic_report(&row, &results, &[]));
    }
    let (items, lots) = (day.typed::<StockItem>(), day.typed::<StockLot>());
    let movements = day.typed::<StockMovement>();
    for row in day.typed::<StockPosting>() {
        let taken: Vec<_> = movements
            .iter()
            .filter(|line| line.posting_id == row.id && row.prescription_id.is_some())
            .cloned()
            .collect();
        let Some(first) = taken.first() else { continue };
        let item = items.iter().find(|item| item.id == first.item_id).unwrap();
        let lots: Vec<_> = lots
            .iter()
            .filter(|lot| taken.iter().any(|line| line.lot_id == lot.id))
            .cloned()
            .collect();
        resources.push(fhir::medication_dispense(&row, item, &taken, &lots));
    }
    let base = "https://example.invalid/fhir";
    let mut forms = BTreeMap::new();
    for row in day.typed::<FormDefinition>() {
        let form = fhir::form(&row).unwrap();
        resources.push(fhir::questionnaire(&row, &form, base).0);
        forms.insert(row.id, form);
    }
    for row in day.typed::<FormSubmission>() {
        let form = &forms[&row.form_definition_id];
        resources.push(fhir::questionnaire_response(&row, form, base));
    }

    for resource in &resources {
        assert!(is_whole(resource), "{resource}");
    }
    let mut made: BTreeMap<&str, usize> = BTreeMap::new();
    for resource in &resources {
        *made.entry(text(&resource["resourceType"])).or_default() += 1;
    }
    // Nothing was forgotten above. A charge is not made into a resource, and neither is a single result,
    // which its report names. What was given to patients is a part of the stock.
    let mut expected = BTreeMap::from([("MedicationDispense", 4)]);
    for (table, rows) in &day.rows {
        let kind = fhir::kind_of(table);
        if let Some(kind) = kind.filter(|_| table != "ChargeItem" && table != "ResultObservation") {
            *expected.entry(kind).or_default() += rows.len();
        }
    }
    assert_eq!(made, expected);
}

#[test]
fn every_line_of_the_file_says_something() {
    let known: BTreeMap<String, (String, Map<String, Value>)> = lines(DEMO)
        .into_iter()
        .map(|(table, row)| (row["id"].to_string(), (table, row)))
        .collect();
    let mut seen = BTreeSet::new();
    let mut tables: Vec<String> = Vec::new();
    for (table, row) in lines(DAY) {
        assert!(seen.insert(row["id"].to_string()), "{table} {}", row["id"]);
        if tables.last() != Some(&table) {
            assert!(!tables.contains(&table), "{table} is there twice");
            tables.push(table.clone());
        }
        // A correction names what is different, and nothing that stays as it is.
        if let Some((of, before)) = known.get(&row["id"].to_string()) {
            assert_eq!(*of, table);
            assert!(row.len() > 1, "{table} {}", row["id"]);
            for (column, value) in row.iter().filter(|(column, _)| *column != "id") {
                let was = before.get(column).unwrap_or(&Value::Null);
                assert_ne!(was, value, "{table}.{column} of {}", row["id"]);
            }
        }
    }
    assert!(seen.iter().all(|id| id.starts_with("\"019f7285-")
        && id.ends_with(&format!("{}\"", &demo::PRACTICE.to_string()[13..]))));
}

#[test]
fn what_is_ordered_in_it_is_from_the_list_of_the_staff_app() {
    let mut orders = 0;
    for (table, row) in lines(DAY) {
        // A line without one changes an order of the demo practice, which has another list.
        if let ("ServiceRequest", Some(system)) = (table.as_str(), row.get("codeSystem")) {
            assert_eq!(system, fhir::system::ORDER_CATALOGUE, "{row:?}");
            orders += 1;
        }
    }
    assert!(orders > 100, "{orders}");
}

#[test]
fn nobody_in_it_can_be_reached_and_no_code_in_it_is_licensed() {
    let mut texts: Vec<(String, String, String)> = Vec::new();
    for (table, row) in lines(DAY) {
        for (column, value) in row {
            let mut values = vec![value];
            while let Some(value) = values.pop() {
                match value {
                    Value::String(text) => texts.push((table.clone(), column.clone(), text)),
                    Value::Array(items) => values.extend(items),
                    Value::Object(fields) => {
                        values.extend(fields.into_iter().map(|(_, value)| value))
                    }
                    _ => {}
                }
            }
        }
    }
    assert!(texts.len() > 5000, "{}", texts.len());
    for (table, column, text) in texts {
        if text.contains('@') {
            assert!(text.ends_with(".invalid"), "{table}.{column} is {text}");
        }
        if column.starts_with("phone") {
            let digits: String = text.chars().filter(|c| *c != ' ').collect();
            assert!(digits.starts_with("+1555"), "{table}.{column} is {text}");
        }
        if ["codeSystem", "roleSystem", "system"].contains(&column.as_str()) {
            let free = [
                "http://example.invalid/fs/demo-orders",
                "http://example.invalid/fs/demo-procedures",
                "http://hl7.org/fhir/sid/icd-10-cm",
                "http://loinc.org",
                "http://nucc.org/provider-taxonomy",
                "http://snomed.info/sct",
                fhir::system::ORDER_CATALOGUE,
            ];
            assert!(free.contains(&text.as_str()), "{table}.{column} is {text}");
        }
        // The codes that doctors bill with are five characters long: digits, or a letter among them.
        let is_code = |text: &str| {
            let digits = text.bytes().filter(u8::is_ascii_digit).count();
            let letters = text.bytes().filter(u8::is_ascii_uppercase).count();
            text.len() == 5 && digits >= 4 && digits + letters == 5
        };
        if column != "postalCode" {
            assert!(!is_code(&text), "{table}.{column} is {text}");
        }
    }
}
