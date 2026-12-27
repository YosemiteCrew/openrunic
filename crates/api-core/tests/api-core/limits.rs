//! The list of how far each table is within reach, held against the tables themselves.

use openrunic_api_core::{
    limits::{Chart, Kept, Limits, PartOf, Site},
    testing::Demo,
};
use openrunic_database::{
    Database, Filter,
    tables::{
        Table,
        care::{CarePlan, CareTeam, CareTeamParticipant, Device, Goal},
        clinical::{
            AllergyIntolerance, ClinicalNote, Condition, Encounter, EncounterStatus, Immunization,
            MedicationRequest, MedicationStatement, NoteAddendum, Observation, PrescriptionFill,
            Procedure,
        },
        financial::{
            ChargeItem, Claim, ClaimLine, ClaimStatus, ClaimStatusHistory, Payment,
            PaymentAllocation, PaymentStatus, Remittance, RemittanceLine, Statement,
            StatementStatus,
        },
        forms::{
            FormDefinition, FormPromotedValue, FormStatus, FormSubmission, FormSubmissionStatus,
        },
        inbox::{Message, MessageThread, Task, TaskStatus},
        orders::{
            DiagnosticReport, DiagnosticReportStatus, ImagingStudy, Referral, ResultObservation,
            ServiceRequest, Specimen,
        },
        practice::{
            Facility, Organisation, Permission, Role, RoleAssignment, RolePermission, User,
            UserFacility,
        },
        records::{BreakGlassGrant, ConsentGrant, TerminologyCode, ValueSet},
        registration::{Coverage, Document, Patient, PatientIdentifier, Payer, RelatedPerson},
        scheduling::{Appointment, AppointmentStatusHistory, TelehealthVisit},
        stock::{StockItem, StockLot, StockLotStatusChange, StockMovement, StockPosting},
    },
    testing,
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

/// Whether a table has this column. Every question has a transaction of its own, because Postgres
/// answers nothing more after one that made no sense.
async fn has<T: Table>(database: &Database, column: &str) -> bool {
    // Nothing is given back: these are the few names in the list and in the sentences.
    let column = String::leak(column.to_owned());
    let practice = database.practice(Uuid::now_v7()).await.unwrap();
    let filter = Filter::default().is_set(column, true);
    let counted = practice.count::<T>(&filter).await;
    // A database that did not answer has not said that there is no such column.
    if let Err(error) = &counted {
        assert!(error.to_string().ends_with("(42703)"), "{error}");
    }
    counted.is_ok()
}

/// What the list says about a table is so.
async fn check<T: Kept>(database: &Database) {
    let (table, limits) = (T::NAME, T::LIMITS);
    let has = async |column: &str| has::<T>(database, column).await;
    match limits.chart {
        Chart::Itself => assert_eq!(table, "Patient"),
        Chart::Of(column) | Chart::OfAppointment(column) => assert!(has(column).await, "{table}"),
        // What is about a patient has to be in the chart of that patient.
        Chart::Shared | Chart::Staff => assert!(!has("patientId").await, "{table}"),
    }
    match limits.site {
        Site::At(column) | Site::RegisteredAt(column) => assert!(has(column).await, "{table}"),
        // What happened at a site has to be out of reach for the others.
        Site::None => assert!(!has("facilityId").await, "{table}"),
    }
    let sentence = limits.taken.unwrap_or_default();
    for name in sentence.split('{').skip(1) {
        let (name, _) = name.split_once('}').unwrap();
        assert!(has(name).await, "{table} has no {name}");
    }
    assert!(sentence.is_empty() || sentence.ends_with('.'), "{sentence}");
    let is_a_word = |text: &str| !text.is_empty() && !text.contains(['.', '_']);
    assert!(is_a_word(limits.one), "{table} is called {}", limits.one);
    assert!(
        limits.action.split('.').all(is_a_word),
        "{table} is called {}",
        limits.action
    );
}

#[tokio::test]
async fn a_table_that_is_about_a_patient_or_a_site_says_so() {
    let database = &testing::database().await.unwrap();
    check::<Patient>(database).await;
    check::<RelatedPerson>(database).await;
    check::<BreakGlassGrant>(database).await;
    check::<Appointment>(database).await;
    check::<TelehealthVisit>(database).await;
    check::<Encounter>(database).await;
    check::<ClinicalNote>(database).await;
    check::<Condition>(database).await;
    check::<Procedure>(database).await;
    check::<MedicationStatement>(database).await;
    check::<MedicationRequest>(database).await;
    check::<PrescriptionFill>(database).await;
    check::<AllergyIntolerance>(database).await;
    check::<Immunization>(database).await;
    check::<Observation>(database).await;
    check::<CareTeam>(database).await;
    check::<CareTeamParticipant>(database).await;
    check::<CarePlan>(database).await;
    check::<Goal>(database).await;
    check::<Device>(database).await;
    check::<ServiceRequest>(database).await;
    check::<Specimen>(database).await;
    check::<DiagnosticReport>(database).await;
    check::<ResultObservation>(database).await;
    check::<ImagingStudy>(database).await;
    check::<Referral>(database).await;
    check::<Document>(database).await;
    check::<Task>(database).await;
    check::<MessageThread>(database).await;
    check::<Message>(database).await;
    check::<Coverage>(database).await;
    check::<Payer>(database).await;
    check::<ChargeItem>(database).await;
    check::<Claim>(database).await;
    check::<Payment>(database).await;
    check::<PaymentAllocation>(database).await;
    check::<Remittance>(database).await;
    check::<Statement>(database).await;
    check::<StockItem>(database).await;
    check::<StockLot>(database).await;
    check::<StockPosting>(database).await;
    check::<StockMovement>(database).await;
    check::<FormDefinition>(database).await;
    check::<FormSubmission>(database).await;
    check::<Organisation>(database).await;
    check::<Facility>(database).await;
    check::<User>(database).await;
    check::<Role>(database).await;
    check::<Permission>(database).await;
    check::<RoleAssignment>(database).await;
    check::<UserFacility>(database).await;
    check::<TerminologyCode>(database).await;
    check::<ValueSet>(database).await;
    // The question itself can be answered with no.
    assert!(!has::<Patient>(database, "shoeSize").await);
}

/// What the list says about the parts of a table is so. `alone` are the columns that a part has to
/// itself although others take them from the whole.
async fn check_part<Whole: Kept, Part: PartOf<Whole>>(database: &Database, alone: &[&str]) {
    let (whole, part) = (Whole::NAME, Part::NAME);
    assert!(has::<Part>(database, Part::COLUMN).await, "{part}");
    for column in Part::COMMON {
        assert!(
            has::<Part>(database, column).await,
            "{part} has no {column}"
        );
        assert!(
            has::<Whole>(database, column).await,
            "{whole} has no {column}"
        );
    }
    // Whose it is and where it was cannot be something else than for the whole.
    for column in ["patientId", "facilityId"] {
        let follows = Part::COLUMN == column || Part::COMMON.contains(&column);
        let is_alone = alone.contains(&column) || !has::<Part>(database, column).await;
        assert!(
            follows != is_alone,
            "{column} of a {part}, which is a part of a {whole}"
        );
    }
}

#[tokio::test]
async fn a_part_takes_from_the_whole_whose_it_is_and_where_it_was() {
    let database = &testing::database().await.unwrap();
    check_part::<Patient, PatientIdentifier>(database, &[]).await;
    check_part::<Patient, ConsentGrant>(database, &[]).await;
    check_part::<Appointment, AppointmentStatusHistory>(database, &[]).await;
    check_part::<ClinicalNote, NoteAddendum>(database, &[]).await;
    check_part::<DiagnosticReport, ResultObservation>(database, &[]).await;
    check_part::<Claim, ClaimLine>(database, &[]).await;
    check_part::<Claim, ClaimStatusHistory>(database, &[]).await;
    // An insurer pays for many patients at once.
    check_part::<Payment, PaymentAllocation>(database, &["patientId"]).await;
    check_part::<Remittance, RemittanceLine>(database, &[]).await;
    check_part::<StockLot, StockLotStatusChange>(database, &[]).await;
    check_part::<StockPosting, StockMovement>(database, &[]).await;
    check_part::<StockPosting, PrescriptionFill>(database, &[]).await;
    check_part::<FormSubmission, FormPromotedValue>(database, &[]).await;
    check_part::<Role, RolePermission>(database, &[]).await;
}

/// Both lists above are written by hand, and a table that is missing in them would be checked by nobody.
#[test]
fn no_table_is_forgotten_here() {
    let (limits, here) = (
        include_str!("../../src/limits.rs"),
        include_str!("limits.rs"),
    );
    let mut tables = 0;
    for line in limits.lines() {
        let line = line.trim_end_matches(" {");
        let whole_and_part = line
            .strip_prefix("impl PartOf<")
            .and_then(|rest| rest.split_once("> for "));
        let checked = match (line.strip_prefix("impl Kept for "), whole_and_part) {
            (Some(table), _) => format!("    check::<{table}>("),
            (_, Some((whole, part))) => format!("    check_part::<{whole}, {part}>("),
            _ => continue,
        };
        assert!(here.contains(&checked), "nothing checks: {line}");
        tables += 1;
    }
    assert!(tables > 60, "{tables}");
}

/// The first row of a table in the demo practice.
async fn first<T: Table>(demo: &Demo) -> T {
    demo.rows::<T>(&Filter::default()).await.unwrap().remove(0)
}

/// What an entry about a row says besides the names of its fields.
fn facts<T: Kept>(row: &T, before: Option<&T>) -> Value {
    (T::LIMITS.noted)(row, before)
}

/// A new one is told with these facts, one that was moved with where from and where to and with those
/// that every entry has, and one that stayed where it was with nothing more than those.
fn told<T: Kept>(row: &T, new: &Value, moved: &T, from_to: [&str; 2], always: &Value) {
    let table = T::NAME;
    assert_eq!(facts(row, None), *new, "{table}");
    let with = |facts: Value| {
        let mut all = always.clone();
        all.as_object_mut()
            .unwrap()
            .extend(facts.as_object().unwrap().clone());
        all
    };
    let [from, to] = from_to;
    let expected = with(json!({ "statusFrom": from, "statusTo": to }));
    assert_eq!(facts(moved, Some(row)), expected, "{table}");
    assert_eq!(facts(row, Some(row)), with(json!({})), "{table}");
}

#[tokio::test]
async fn an_entry_about_money_says_how_much_and_from_where_to_where() {
    let demo = Demo::new(Vec::new()).await.unwrap();
    let none = json!({});

    let claim = Claim {
        status: ClaimStatus::Submitted,
        ..first(&demo).await
    };
    let new = json!({
        "status": "SUBMITTED",
        "payerId": claim.payer_id,
        "totalChargedCents": claim.total_charged_cents,
    });
    let moved = Claim {
        status: ClaimStatus::Denied,
        ..claim.clone()
    };
    told(&claim, &new, &moved, ["SUBMITTED", "DENIED"], &none);

    let payment = Payment {
        status: PaymentStatus::Pending,
        ..first(&demo).await
    };
    let new = json!({
        "status": "PENDING", "amountCents": payment.amount_cents, "source": payment.source,
    });
    let moved = Payment {
        status: PaymentStatus::Posted,
        ..payment.clone()
    };
    told(&payment, &new, &moved, ["PENDING", "POSTED"], &none);

    let statement: Statement = first(&demo).await;
    let statement = Statement {
        status: StatementStatus::Sent,
        hold_until: None,
        closed_reason: None,
        ..statement
    };
    let new = json!({
        "status": "SENT",
        "balanceCents": statement.balance_cents,
        "dunningCycle": statement.dunning_cycle,
    });
    let until: Instant = "2026-09-01T00:00:00Z".parse().unwrap();
    let moved = Statement {
        status: StatementStatus::Paid,
        ..statement.clone()
    };
    told(&statement, &new, &moved, ["SENT", "PAID"], &none);
    let held = Statement {
        hold_until: Some(until),
        closed_reason: Some("Moved away".to_owned()),
        ..statement.clone()
    };
    let facts = facts(&held, None);
    assert_eq!(
        (&facts["holdUntil"], &facts["closedReason"]),
        (&json!(until), &json!("Moved away"))
    );

    let charge: ChargeItem = first(&demo).await;
    let price = json!({
        "status": charge.status, "code": charge.code, "totalPriceCents": charge.total_price_cents,
    });
    assert_eq!(self::facts(&charge, None), price);
    let coverage: Coverage = first(&demo).await;
    let rank = json!({ "status": coverage.status, "rank": coverage.rank });
    assert_eq!(self::facts(&coverage, None), rank);
    let remittance: Remittance = first(&demo).await;
    let paid = json!({
        "status": remittance.status,
        "payerId": remittance.payer_id,
        "totalPaidCents": remittance.total_paid_cents,
    });
    assert_eq!(self::facts(&remittance, None), paid);
    let share: PaymentAllocation = first(&demo).await;
    let amount = json!({ "paymentId": share.payment_id, "amountCents": share.amount_cents });
    assert_eq!(self::facts(&share, None), amount);
}

#[tokio::test]
async fn an_entry_about_care_says_what_kind_it_is_and_from_where_to_where() {
    let demo = Demo::new(Vec::new()).await.unwrap();
    let none = json!({});

    let visit: Encounter = first(&demo).await;
    let visit = Encounter {
        status: EncounterStatus::Planned,
        signed_at: None,
        ..visit
    };
    let new = json!({ "status": "PLANNED", "class": visit.class });
    let moved = Encounter {
        status: EncounterStatus::InProgress,
        ..visit.clone()
    };
    told(&visit, &new, &moved, ["PLANNED", "IN_PROGRESS"], &none);
    // Signing it is what matters, and the state follows from it.
    let signed = Encounter {
        signed_at: Some(Instant::now()),
        status: EncounterStatus::Completed,
        ..visit.clone()
    };
    assert_eq!(facts(&signed, Some(&visit)), json!({ "signed": true }));
    let reopened = facts(&visit, Some(&signed));
    assert_eq!(
        reopened,
        json!({ "statusFrom": "COMPLETED", "statusTo": "PLANNED" })
    );

    let report: DiagnosticReport = first(&demo).await;
    let report = DiagnosticReport {
        status: DiagnosticReportStatus::Preliminary,
        ..report
    };
    let flag = json!({ "abnormalFlag": report.abnormal_flag });
    let new = json!({ "status": "PRELIMINARY", "abnormalFlag": report.abnormal_flag });
    let moved = DiagnosticReport {
        status: DiagnosticReportStatus::Final,
        ..report.clone()
    };
    told(&report, &new, &moved, ["PRELIMINARY", "FINAL"], &flag);

    let task = Task {
        status: TaskStatus::Open,
        ..first(&demo).await
    };
    let kind = json!({ "type": task.r#type });
    let new = json!({ "type": task.r#type, "status": "OPEN" });
    let moved = Task {
        status: TaskStatus::Done,
        ..task.clone()
    };
    told(&task, &new, &moved, ["OPEN", "DONE"], &kind);

    let order: ServiceRequest = first(&demo).await;
    let code = json!({ "code": order.code });
    assert_eq!(
        facts(&order, None),
        json!({ "code": order.code, "status": order.status })
    );
    assert_eq!(facts(&order, Some(&order)), code);
    let paper: Document = first(&demo).await;
    let category = json!({ "category": paper.category });
    assert_eq!(
        facts(&paper, None),
        json!({ "category": paper.category, "status": paper.status })
    );
    assert_eq!(facts(&paper, Some(&paper)), category);
    let request: MedicationRequest = first(&demo).await;
    let intent = json!({ "status": request.status, "intent": request.intent });
    assert_eq!(facts(&request, None), intent);
    let specimen: Specimen = first(&demo).await;
    assert_eq!(facts(&specimen, None), json!({ "status": specimen.status }));
    let thread: MessageThread = first(&demo).await;
    assert_eq!(
        facts(&thread, Some(&thread)),
        json!({ "kind": thread.kind })
    );
}

#[tokio::test]
async fn an_entry_about_the_practice_says_which_one_is_meant() {
    let demo = Demo::new(Vec::new()).await.unwrap();
    let form: FormDefinition = first(&demo).await;
    let form = FormDefinition {
        status: FormStatus::Draft,
        ..form
    };
    let new = json!({ "key": form.key, "version": form.version, "status": "DRAFT" });
    let moved = FormDefinition {
        status: FormStatus::Published,
        ..form.clone()
    };
    told(&form, &new, &moved, ["DRAFT", "PUBLISHED"], &json!({}));
    let filled: FormSubmission = first(&demo).await;
    let filled = FormSubmission {
        status: FormSubmissionStatus::InProgress,
        ..filled
    };
    let new = json!({ "formDefinitionId": filled.form_definition_id, "status": "IN_PROGRESS" });
    let moved = FormSubmission {
        status: FormSubmissionStatus::Completed,
        ..filled.clone()
    };
    told(
        &filled,
        &new,
        &moved,
        ["IN_PROGRESS", "COMPLETED"],
        &json!({}),
    );

    let site: Facility = first(&demo).await;
    let user: User = first(&demo).await;
    let role: Role = first(&demo).await;
    let assigned: RoleAssignment = first(&demo).await;
    let works_at: UserFacility = first(&demo).await;
    let code: TerminologyCode = first(&demo).await;
    let item: StockItem = first(&demo).await;
    let lot: StockLot = first(&demo).await;
    let posting: StockPosting = first(&demo).await;
    let movement: StockMovement = first(&demo).await;
    for (said, expected) in [
        (
            facts(&site, None),
            json!({ "code": site.code, "active": site.active }),
        ),
        (
            facts(&user, None),
            json!({ "status": user.status, "isProvider": user.is_provider }),
        ),
        (
            facts(&role, None),
            json!({ "key": role.key, "isSystem": role.is_system }),
        ),
        (
            facts(&assigned, None),
            json!({ "roleId": assigned.role_id, "facilityId": assigned.facility_id }),
        ),
        (
            facts(&works_at, None),
            json!({ "facilityId": works_at.facility_id, "isPrimary": works_at.is_primary }),
        ),
        (
            facts(&code, None),
            json!({ "system": code.system, "code": code.code }),
        ),
        (
            facts(&item, None),
            json!({ "sku": item.sku, "unit": item.unit }),
        ),
        (
            facts(&lot, None),
            json!({ "lotNumber": lot.lot_number, "status": lot.status }),
        ),
        (facts(&posting, None), json!({ "kind": posting.kind })),
        (
            facts(&movement, None),
            json!({ "kind": movement.kind, "lotSeq": movement.lot_seq }),
        ),
    ] {
        assert_eq!(said, expected);
    }
}

/// What nobody has said anything about is in a chart, and nobody but its patient and those who look after them
/// can read it there.
#[test]
fn a_row_is_in_a_chart_unless_somebody_has_said_otherwise() {
    let one = Limits::<Task>::of_a_patient("task", "task");
    assert_eq!((one.chart, one.site), (Chart::Of("patientId"), Site::None));
    assert_eq!((one.one, one.action, one.taken), ("task", "task", None));
    assert_eq!(Limits::<Task>::shared("task", "task").chart, Chart::Shared);
    let staff = Limits::<Task>::for_staff("task", "task");
    assert_eq!(staff.chart, Chart::Staff);
}
