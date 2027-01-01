//! What an app and the document about the routes rely on: that what an app writes is what the server
//! reads, and that every route is where it is said to be.

use std::collections::BTreeSet;

use openrunic_api_core::{
    openapi,
    testing::{query_there_and_back, there_and_back},
};
use openrunic_api_payments::{
    path,
    payments::{NewPayment, PaymentChange, PaymentMove, PaymentQuery},
    routes,
    statements::{
        GenerateStatement, HoldStatement, NewStatement, SendNotice, SendStatement, StatementChange,
        StatementQuery, WriteOffStatement,
    },
    worklist::WorklistQuery,
};
use serde_json::{Value, json};
use uuid::Uuid;

/// What is sent, with every field there is. The answers do the same in every other test that reads one.
#[test]
fn what_an_app_writes_is_what_the_server_reads() {
    let id = Uuid::now_v7();
    let at = "2026-08-12T10:00:00.000Z";
    there_and_back::<NewPayment>(&json!({
        "id": id, "patientId": id, "payerId": id, "remittanceId": id, "source": "PAYER_ERA",
        "method": "EFT", "status": "POSTED", "amountCents": 5_000, "currency": "USD",
        "reference": "CHK-1042", "adapterRef": "test-reference", "receivedAt": at,
        "note": "By post",
        "allocations": [{
            "patientId": id, "claimId": id, "claimLineId": id, "chargeItemId": id,
            "amountCents": -100, "adjustmentGroupCode": "CO", "adjustmentReasonCode": "45",
            "appliedAt": at, "note": "Contract.",
        }],
        "settles": true,
    }))
    .unwrap();
    there_and_back::<PaymentChange>(&json!({
        "patientId": id, "payerId": id, "remittanceId": id, "method": "CHECK",
        "reference": "CHK-1042", "adapterRef": "test-reference", "receivedAt": at,
        "note": "By post",
    }))
    .unwrap();
    there_and_back::<PaymentMove>(&json!({
        "note": "By post", "reason": "Paid twice", "settles": true,
    }))
    .unwrap();
    there_and_back::<NewStatement>(&json!({
        "patientId": id, "status": "SENT", "balanceCents": 14_500, "currency": "USD",
        "dunningCycle": 1, "lastNoticeAt": at, "holdUntil": at, "holdReason": "Disputed.",
        "closedReason": "Uncollectable.", "periodStart": "2026-07-01", "periodEnd": "2026-07-31",
        "generatedAt": at, "deliveredVia": "PORTAL", "pdfStorageKey": "statements/test.pdf",
        "payLinkToken": "l".repeat(32), "payLinkExpiresAt": at,
    }))
    .unwrap();
    there_and_back::<StatementChange>(&json!({
        "balanceCents": 1, "dunningCycle": 2, "periodStart": "2026-07-01",
        "periodEnd": "2026-07-31", "pdfStorageKey": "statements/test.pdf",
    }))
    .unwrap();
    there_and_back::<GenerateStatement>(
        &json!({ "balanceCents": 1, "pdfStorageKey": "statements/test.pdf" }),
    )
    .unwrap();
    there_and_back::<SendStatement>(&json!({
        "deliveredVia": "PRINT", "payLinkToken": "l".repeat(32), "payLinkExpiresAt": at,
    }))
    .unwrap();
    there_and_back::<SendNotice>(&json!({ "deliveredVia": "SMS", "balanceCents": 1 })).unwrap();
    there_and_back::<HoldStatement>(&json!({ "reason": "Disputed.", "until": at })).unwrap();
    there_and_back::<WriteOffStatement>(&json!({ "reason": "Uncollectable." })).unwrap();

    let when = format!("page=2&pageSize=10&patientId={id}&from={at}&to={at}&order=desc");
    query_there_and_back::<PaymentQuery>(&format!(
        "{when}&payerId={id}&remittanceId={id}&status=POSTED&source=PATIENT&sort=amountCents"
    ))
    .unwrap();
    query_there_and_back::<StatementQuery>(&format!(
        "{when}&status=SENT&dunningCycle=2&sort=balanceCents"
    ))
    .unwrap();
    query_there_and_back::<WorklistQuery>("action=write-off").unwrap();
}

#[test]
fn every_route_is_published_where_it_was() {
    let document = openapi::document(&routes()).unwrap();
    let id = "{id}";
    let expected = [
        (
            "get",
            path::PAYMENTS.to_owned(),
            "listPayments",
            "payment.read",
        ),
        (
            "post",
            path::PAYMENTS.to_owned(),
            "createPayment",
            "payment.write",
        ),
        ("get", path::payment(id), "readPayment", "payment.read"),
        ("patch", path::payment(id), "updatePayment", "payment.write"),
        (
            "get",
            path::allocations(id),
            "listPaymentAllocations",
            "payment.read",
        ),
        (
            "post",
            path::post_payment(id),
            "postPayment",
            "payment.write",
        ),
        (
            "post",
            path::void_payment(id),
            "voidPayment",
            "payment.write",
        ),
        (
            "post",
            path::refund_payment(id),
            "refundPayment",
            "payment.write",
        ),
        (
            "get",
            path::STATEMENTS.to_owned(),
            "listStatements",
            "payment.read",
        ),
        (
            "post",
            path::STATEMENTS.to_owned(),
            "createStatement",
            "payment.write",
        ),
        ("get", path::statement(id), "readStatement", "payment.read"),
        (
            "patch",
            path::statement(id),
            "updateStatement",
            "payment.write",
        ),
        (
            "get",
            path::statement_lines(id),
            "listStatementLines",
            "payment.read",
        ),
        (
            "get",
            path::balance(id),
            "readPatientBalance",
            "payment.read",
        ),
        (
            "post",
            path::generate_statement(id),
            "generateStatement",
            "payment.write",
        ),
        (
            "post",
            path::send_statement(id),
            "sendStatement",
            "payment.write",
        ),
        (
            "post",
            path::send_notice(id),
            "sendStatementNotice",
            "payment.write",
        ),
        (
            "post",
            path::hold_statement(id),
            "holdStatement",
            "payment.write",
        ),
        (
            "post",
            path::write_off_statement(id),
            "writeOffStatement",
            "payment.write",
        ),
        (
            "get",
            path::WORKLIST.to_owned(),
            "listCollectionsWorklist",
            "payment.read",
        ),
    ];
    let mut published = BTreeSet::new();
    for (path, operations) in document["paths"].as_object().unwrap() {
        for (method, operation) in operations.as_object().unwrap() {
            let said = |name: &str| operation[name].as_str().unwrap().to_owned();
            let named = (said("operationId"), said("x-openrunic-permission"));
            published.insert((method.clone(), path.clone(), named.0, named.1));
        }
    }
    let expected: BTreeSet<_> = expected
        .into_iter()
        .map(|(method, path, operation, permission)| {
            (
                method.to_owned(),
                path,
                operation.to_owned(),
                permission.to_owned(),
            )
        })
        .collect();
    assert_eq!(published, expected);
}

/// The description of a bill has no place for the link, so nobody who reads it asks for one.
#[test]
fn no_answer_is_said_to_have_the_link() {
    let document = openapi::document(&routes()).unwrap();
    let mut answers = Vec::new();
    for operations in document["paths"].as_object().unwrap().values() {
        for operation in operations.as_object().unwrap().values() {
            answers.push(operation["responses"].to_string());
        }
    }
    let schemas = document["components"]["schemas"].as_object();
    let of_answers =
        |(name, schema): (&String, &Value)| (name.ends_with("Answer")).then(|| schema.to_string());
    answers.extend(schemas.into_iter().flatten().filter_map(of_answers));
    assert!(answers.iter().any(|answer| answer.contains("payLinkSet")));
    assert!(
        answers
            .iter()
            .all(|answer| !answer.contains("payLinkToken"))
    );
}
