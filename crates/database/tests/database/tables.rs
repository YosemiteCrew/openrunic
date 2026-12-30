//! Whether a row is read as what its table holds.

use std::collections::BTreeSet;

use openrunic_database::{
    tables::{
        STAMPED, Table, care::*, clinical::*, financial::*, forms::*, inbox::*, orders::*,
        practice::*, records::*, registration::*, scheduling::*, stock::*,
    },
    testing::OWNER,
};
use openrunic_schema::Measured;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::support::{ask, connect};

/// A column, as Postgres describes it.
#[derive(Deserialize)]
struct Column {
    table: String,
    name: String,
    is_nullable: bool,
    kind: String,
    /// What an enum may be, in its order.
    labels: Vec<String>,
}

const COLUMNS: &str = r"SELECT json_agg(json_build_object(
        'table', c.relname, 'name', a.attname, 'is_nullable', NOT a.attnotnull,
        'kind', format_type(a.atttypid, NULL),
        'labels', ARRAY(SELECT enumlabel FROM pg_enum WHERE enumtypid = a.atttypid ORDER BY enumsortorder)
    ))
    FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid
    WHERE c.relnamespace = 'public'::regnamespace AND c.relkind = 'r'
        AND c.relname <> '_prisma_migrations' AND a.attnum > 0 AND NOT a.attisdropped";

impl Column {
    /// Something the column can hold, as large as it can be, and how the struct writes it.
    fn sample(&self) -> (Value, Value) {
        let value = match self.kind.as_str() {
            "uuid" => json!("01920000-0000-7000-8000-000000000001"),
            "text" => json!("text"),
            "boolean" => json!(true),
            "integer" => json!(i32::MAX),
            "bigint" => json!(i64::MAX),
            "numeric" => json!(1234.5),
            "date" => json!("2026-08-17"),
            // The one that has a struct of its own. Everywhere else it is whatever somebody has put there.
            "jsonb" if self.name == "asked" => {
                let id = "01920000-0000-7000-8000-000000000001";
                let share = json!({ "cents": 2_500, "takenOffCents": 400 });
                let visit = json!({
                    "shares": { id: share }, "paid": [id], "paidForOthers": [id], "charges": [id],
                });
                json!({
                    "balanceCents": 1_300, "visits": { id: visit },
                    "besidesCents": -700, "letOffCents": 500, "takesOffCredits": true,
                })
            }
            "jsonb" => json!({ "any": ["thing", null] }),
            "text[]" => json!(["one", "two"]),
            "integer[]" => json!([1, i32::MAX]),
            "timestamp without time zone" => {
                return (
                    json!("2026-08-17T09:30:00.12"),
                    json!("2026-08-17T09:30:00.120Z"),
                );
            }
            kind => match self.labels.first() {
                Some(label) => json!(label),
                None => panic!("{}.{} is {kind}", self.table, self.name),
            },
        };
        (value.clone(), value)
    }
}

/// Reads a row as its struct, and writes that down again.
type Through = fn(Value) -> serde_json::Result<Value>;

fn through<T: Table + Serialize>(row: Value) -> serde_json::Result<Value> {
    serde_json::to_value(serde_json::from_value::<T>(row)?)
}

macro_rules! structs {
    ($($row:ty),+ $(,)?) => {
        [$((<$row as Table>::NAME, through::<$row> as Through)),+]
    };
}

const STRUCTS: [(&str, Through); 64] = structs![
    AllergyIntolerance,
    Appointment,
    AppointmentStatusHistory,
    AuditEvent,
    BreakGlassGrant,
    CarePlan,
    CareTeam,
    CareTeamParticipant,
    ChargeItem,
    Claim,
    ClaimLine,
    ClaimStatusHistory,
    ClinicalNote,
    Condition,
    ConsentGrant,
    Coverage,
    Device,
    DiagnosticReport,
    Document,
    Encounter,
    Facility,
    FormDefinition,
    FormPromotedValue,
    FormSubmission,
    Goal,
    ImagingStudy,
    Immunization,
    MedicationRequest,
    MedicationStatement,
    Message,
    MessageThread,
    NoteAddendum,
    Observation,
    Organisation,
    Patient,
    PatientIdentifier,
    Payer,
    Payment,
    PaymentAllocation,
    Permission,
    PrescriptionFill,
    Procedure,
    Referral,
    RelatedPerson,
    Remittance,
    RemittanceLine,
    ResultObservation,
    Role,
    RoleAssignment,
    RolePermission,
    ServiceRequest,
    Specimen,
    Statement,
    StockItem,
    StockLot,
    StockLotStatusChange,
    StockMovement,
    StockPosting,
    Task,
    TelehealthVisit,
    TerminologyCode,
    User,
    UserFacility,
    ValueSet,
];

async fn columns() -> Vec<Column> {
    let owner = connect(OWNER).await;
    let columns = ask(&owner, COLUMNS).await.unwrap().remove(0).unwrap();
    serde_json::from_str(&columns).unwrap()
}

#[tokio::test]
async fn every_table_has_a_struct_and_every_struct_a_table() {
    let columns = columns().await;
    let tables: BTreeSet<_> = columns.iter().map(|column| column.table.as_str()).collect();
    let structs: BTreeSet<_> = STRUCTS.iter().map(|(name, _)| *name).collect();
    assert_eq!(tables, structs);
}

/// Whoever adds a column that the database fills with the time learns here that it has to be on the list.
#[tokio::test]
async fn every_time_that_is_now_unless_something_else_is_said_is_on_the_list() {
    let owner = connect(OWNER).await;
    let sql = "SELECT table_name || ' ' || column_name FROM information_schema.columns
        WHERE table_schema = 'public' AND column_default = 'CURRENT_TIMESTAMP'
            AND column_name <> 'createdAt'";
    let filled: BTreeSet<_> = ask(&owner, sql).await.unwrap().into_iter().collect();
    let listed = STAMPED.map(|(table, column)| Some(format!("{table} {column}")));
    assert_eq!(filled, BTreeSet::from(listed));
}

#[tokio::test]
async fn a_struct_has_the_columns_of_its_table() {
    let columns = columns().await;
    for (table, through) in STRUCTS {
        let columns = columns.iter().filter(|column| column.table == table);
        // Once with everything filled in, and once with nothing that may be left empty.
        for is_full in [true, false] {
            let (mut stored, mut written) = (Map::new(), Map::new());
            for column in columns.clone() {
                let (value, kept) = match column.is_nullable && !is_full {
                    true if column.kind.ends_with("[]") => (Value::Null, json!([])),
                    true => (Value::Null, Value::Null),
                    false => column.sample(),
                };
                stored.insert(column.name.clone(), value);
                written.insert(column.name.clone(), kept);
            }
            let read = through(Value::Object(stored)).unwrap_or_else(|error| {
                panic!("{table} cannot be read: {error}");
            });
            assert_eq!(read, Value::Object(written), "{table}");
        }
    }
}

#[tokio::test]
async fn a_column_that_is_never_empty_is_not_an_option() {
    let columns = columns().await;
    for (table, through) in STRUCTS {
        let columns: Vec<_> = columns
            .iter()
            .filter(|column| column.table == table)
            .collect();
        let full = columns
            .iter()
            .map(|column| (column.name.clone(), column.sample().0));
        let full: Map<String, Value> = full.collect();
        // JSON is read as whatever is there, null included.
        for column in columns
            .iter()
            .filter(|column| !column.is_nullable && column.kind != "jsonb")
        {
            let mut row = full.clone();
            row.insert(column.name.clone(), Value::Null);
            assert!(
                through(Value::Object(row)).is_err(),
                "{table}.{}",
                column.name
            );
        }
    }
}

#[tokio::test]
async fn an_enum_has_the_values_that_its_column_may_hold() {
    let columns = columns().await;
    let mut seen = 0;
    for (table, through) in STRUCTS {
        let columns: Vec<_> = columns
            .iter()
            .filter(|column| column.table == table)
            .collect();
        let full = columns
            .iter()
            .map(|column| (column.name.clone(), column.sample().0));
        let full: Map<String, Value> = full.collect();
        for column in columns.iter().filter(|column| !column.labels.is_empty()) {
            let read = |label: &str| {
                let mut row = full.clone();
                row.insert(column.name.clone(), label.into());
                through(Value::Object(row))
            };
            for label in &column.labels {
                let read = read(label).unwrap();
                assert_eq!(read[&column.name], *label, "{table}.{}", column.name);
            }
            // What is said about any other value lists all that there are.
            let refused = read("SOMETHING_ELSE").unwrap_err().to_string();
            let known: BTreeSet<_> = refused.split('`').skip(3).step_by(2).collect();
            let labels: BTreeSet<_> = column.labels.iter().map(String::as_str).collect();
            assert_eq!(known, labels, "{table}.{}: {refused}", column.name);
            seen += 1;
        }
    }
    assert!(seen > 75, "only {seen} columns are enums");
}

#[test]
fn the_code_of_a_laboratory_says_how_far_from_normal_a_value_is() {
    use AbnormalFlag::{Abnormal, Critical, Normal};
    for (codes, flag) in [
        (&["N", " N "][..], Some(Normal)),
        (
            &["A", "H", "HU", "H>", "L", "LU", "L<", "H "],
            Some(Abnormal),
        ),
        (&["AA", "HH", "LL"], Some(Critical)),
        // A value that is off the scale, has risen or shows something can be normal or not.
        (&["<", ">", "U", "POS", "QCF", "n", ""], None),
    ] {
        for code in codes {
            assert_eq!(AbnormalFlag::by_code(code), flag, "{code:?}");
        }
    }
}

/// Whoever reads the number alone does not see that it was not measured.
#[test]
fn a_value_comes_with_everything_that_stands_beside_its_number() {
    let (id, at) = (Uuid::nil(), "2026-06-01T09:00:00.000Z");
    let mut row = json!({
        "id": id, "tenantId": id, "patientId": id, "diagnosticReportId": id,
        "createdAt": at, "updatedAt": at, "effectiveAt": at,
        "category": "LABORATORY", "status": "FINAL", "abnormalFlag": "NORMAL", "sequence": 0,
        "code": "EXAMPLE", "codeSystem": "http://loinc.org", "display": "Example",
        "unit": "mg/dL", "interpretationCode": "L",
    });
    let measured = Measured {
        number: 20.0,
        words: Some("<20"),
        unit: Some("mg/dL"),
        code: Some("L"),
    };
    let coded = Measured {
        words: Some("HEM"),
        ..measured
    };
    for (number, words, code, expected) in [
        (json!(20), json!("<20"), json!(null), Some(measured)),
        // Somebody can say it with a code. Words say more than that.
        (json!(20), json!(null), json!("HEM"), Some(coded)),
        (json!(20), json!("<20"), json!("HEM"), Some(measured)),
        // Neither of them is a number.
        (json!(null), json!("<20"), json!("HEM"), None),
    ] {
        row["valueNumber"] = number;
        row["valueText"] = words;
        row["valueCode"] = code;
        let own: Observation = serde_json::from_value(row.clone()).unwrap();
        let theirs: ResultObservation = serde_json::from_value(row.clone()).unwrap();
        assert_eq!(own.measured(), expected);
        assert_eq!(theirs.measured(), expected);
    }
}
