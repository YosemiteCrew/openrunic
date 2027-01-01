//! Payments: what is written down about them, where they can go from there, and that no cent is lost.

use openrunic_api_core::{Actor, Page, Principal, testing::Demo};
use openrunic_api_payments::{
    path,
    payments::{AdjustmentGroup, AllocationAnswer, PaymentAnswer},
};
use openrunic_database::{
    Filter,
    tables::{
        financial::{
            ChargeItem, Claim, ClaimLine, Payment, PaymentAllocation, PaymentStatus, Remittance,
        },
        practice::Facility,
        registration::Payer,
    },
    testing,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    Step, biller_at, book, charge, charge_about, claim, claim_about, claim_line, days_ago, entries,
    fifty_dollars, in_the_portal, just_now, noted, patient, payment, practice, refusal, row,
    stranger, with,
};

/// What a payment was applied to, as the biller is told.
async fn applied(demo: &Demo, payment: Uuid) -> Vec<AllocationAnswer> {
    let answer = demo
        .signed_in_as("biller")
        .get(&path::allocations(payment))
        .await;
    assert_eq!(answer.status, 200, "{answer}");
    answer.json::<Page<AllocationAnswer>>().unwrap().data
}

/// Applies a part of a payment to a claim about this patient, behind the back of the API.
async fn apply(demo: &Demo, payment: Uuid, patient: Uuid, cents: i32) -> PaymentAllocation {
    let claim = claim_about(demo, patient).await;
    let part = json!({
        "paymentId": payment, "patientId": patient, "claimId": claim, "amountCents": cents,
    });
    demo.insert(&part).await.unwrap()
}

/// A payment of a payer, which is in nobody's chart.
async fn from_a_payer(demo: &Demo, except: Value) -> Payment {
    let mut payment = json!({
        "payerId": demo.rows::<Payer>(&Filter::default()).await.unwrap()[0].id,
        "source": "PAYER_ERA",
        "method": "EFT",
        "status": "POSTED",
        "amountCents": 10_000,
    });
    payment
        .as_object_mut()
        .unwrap()
        .extend(except.as_object().unwrap().clone());
    demo.insert(&payment).await.unwrap()
}

#[tokio::test]
async fn a_payment_is_recorded_with_what_it_is_applied_to() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let claim = claim_about(&demo, patient).await;
    let charge = charge_about(&demo, patient).await;
    let allocations = json!({ "allocations": [
        { "patientId": patient, "claimId": claim, "amountCents": 3_000 },
        {
            "patientId": patient, "chargeItemId": charge, "amountCents": 2_000,
            "adjustmentGroupCode": "PR", "adjustmentReasonCode": "3",
            "appliedAt": "2026-08-12T10:00:00Z", "note": "Copay.",
        },
    ] });
    let biller = demo.signed_in_as("biller");
    let answer = biller
        .post(path::PAYMENTS, &fifty_dollars(patient, &allocations))
        .await;
    assert_eq!(answer.status, 201, "{answer}");
    let payment: PaymentAnswer = answer.json().unwrap();
    assert_eq!(answer.header("location"), path::payment(payment.id));
    assert_eq!(payment.status, PaymentStatus::Pending);
    assert_eq!(
        (payment.amount_cents, payment.currency.as_str()),
        (5_000, "USD")
    );
    assert_eq!((payment.posted_at, payment.posted_by_id), (None, None));
    let read: PaymentAnswer = biller.get(&path::payment(payment.id)).await.json().unwrap();
    assert_eq!(read, payment);

    let [copay, rest] = applied(&demo, payment.id).await.try_into().unwrap();
    assert_eq!((copay.payment_id, copay.patient_id), (payment.id, patient));
    assert_eq!((copay.claim_id, copay.charge_item_id), (None, Some(charge)));
    assert_eq!(copay.amount_cents, 2_000);
    assert_eq!(copay.adjustment_group_code, Some(AdjustmentGroup::Pr));
    assert_eq!(copay.adjustment_reason_code.as_deref(), Some("3"));
    assert_eq!(copay.applied_at.to_string(), "2026-08-12T10:00:00.000Z");
    assert_eq!(copay.note.as_deref(), Some("Copay."));
    assert_eq!((rest.claim_id, rest.charge_item_id), (Some(claim), None));
    assert_eq!(
        (rest.amount_cents, rest.adjustment_group_code),
        (3_000, None)
    );
    assert_eq!((rest.adjustment_reason_code, rest.note), (None, None));
    assert!(just_now(rest.applied_at), "unless it says when");
}

#[tokio::test]
async fn a_payment_can_be_recorded_before_anybody_knows_what_it_is_for() {
    let demo = practice().await;
    let patient = stranger(&demo).await;
    let biller = demo.signed_in_as("biller");
    let answer = biller
        .post(path::PAYMENTS, &fifty_dollars(patient, &json!({})))
        .await;
    assert_eq!(
        answer.status, 201,
        "nobody has to look after the patient: {answer}"
    );
    let payment: PaymentAnswer = answer.json().unwrap();
    assert!(just_now(payment.received_at));
    assert_eq!((payment.payer_id, payment.remittance_id), (None, None));
    assert_eq!(
        (payment.reference, payment.adapter_ref, payment.note),
        (None, None, None)
    );
    let of_it = Filter::default().is("paymentId", payment.id);
    assert_eq!(demo.rows::<PaymentAllocation>(&of_it).await.unwrap(), []);
}

/// Somebody who is no member of staff cannot be named, and the payment says so by naming nobody.
#[tokio::test]
async fn a_payment_that_is_posted_already_says_when_and_by_whom() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let program = demo.signed_in(Principal {
        subject: Uuid::now_v7().to_string(),
        actor: Actor::Service,
        ..demo.principal("biller")
    });
    let posted = fifty_dollars(patient, &json!({ "status": "POSTED" }));
    for (person, by) in [(&biller, Some(biller.user)), (&program, None)] {
        let answer = person.post(path::PAYMENTS, &posted).await;
        assert_eq!(answer.status, 201, "{answer}");
        let payment: PaymentAnswer = answer.json().unwrap();
        assert_eq!(payment.status, PaymentStatus::Posted);
        assert!(just_now(payment.posted_at.unwrap()));
        assert_eq!(payment.posted_by_id, by);
    }
}

#[tokio::test]
async fn a_wrong_payment_is_refused_with_everything_that_is_wrong_with_it() {
    let demo = practice().await;
    let patient = stranger(&demo).await;
    let claim = claim(&demo).await;
    let nobody = ("", "a payment must come from a patient or a payer");
    let no_advice = (
        "remittanceId",
        "an ERA payment must name the remittance it was posted from",
    );
    let too_much = (
        "allocations",
        "allocations must not exceed the payment amount",
    );
    let wrong = [
        (
            json!({ "source": "PATIENT", "method": "CASH", "amountCents": 1 }),
            vec![nobody],
        ),
        (
            fifty_dollars(patient, &json!({ "source": "PAYER_ERA" })),
            vec![no_advice],
        ),
        (
            json!({
                "source": "PAYER_ERA",
                "method": "EFT",
                "amountCents": 1,
                "allocations": [
                    { "patientId": patient, "claimId": claim, "amountCents": 2 },
                    { "patientId": patient, "amountCents": 0 },
                ],
            }),
            vec![
                (
                    "allocations.1",
                    "an allocation must target a claim, a claim line or a charge",
                ),
                (
                    "allocations.1.amountCents",
                    "a zero allocation records nothing; omit it",
                ),
                nobody,
                no_advice,
                too_much,
            ],
        ),
    ];
    let biller = demo.signed_in_as("biller");
    for (body, expected) in wrong {
        let answer = biller.post(path::PAYMENTS, &body).await;
        let (status, detail, issues) = refusal(&answer);
        assert_eq!(
            (status, detail.as_str()),
            (422, "The request body failed validation.")
        );
        let issues: Vec<_> = issues
            .iter()
            .map(|(at, why)| (at.as_str(), why.as_str()))
            .collect();
        assert_eq!(issues, expected);
    }
}

#[tokio::test]
async fn what_makes_no_sense_is_refused_by_the_name_of_its_field() {
    let demo = practice().await;
    let patient = stranger(&demo).await;
    let biller = demo.signed_in_as("biller");
    for (field, value) in [
        ("currency", json!("DOLLARS")),
        ("method", json!("GOLD")),
        ("status", json!("posted")),
        ("amountCents", json!(12.5)),
        ("amountCents", json!("5000")),
        ("amountCents", json!(2_147_483_648_i64)),
        ("receivedAt", json!("yesterday")),
        ("reference", json!("x".repeat(129))),
        ("note", json!("")),
        ("patientId", json!("nobody")),
        ("payerId", json!(null)),
    ] {
        let except = json!({ field: value });
        let answer = biller
            .post(path::PAYMENTS, &fifty_dollars(patient, &except))
            .await;
        let (status, _, issues) = refusal(&answer);
        assert_eq!((status, issues[0].0.as_str()), (422, field), "{answer}");
    }
}

/// The service that takes the money knows it. Here there is no field for it, and what is sent anyway is
/// neither kept nor repeated.
#[tokio::test]
async fn nothing_has_room_for_the_number_of_a_card() {
    let demo = practice().await;
    let patient = stranger(&demo).await;
    let biller = demo.signed_in_as("biller");
    let number = "0000 1111 2222 3333";
    let answer = biller
        .post(
            path::PAYMENTS,
            &fifty_dollars(patient, &json!({ "cardNumber": number })),
        )
        .await;
    let (status, _, issues) = refusal(&answer);
    assert_eq!((status, issues.len()), (422, 1), "{answer}");
    let mut said = demo.log();
    said.push(answer.to_string());
    assert!(said.iter().all(|line| !line.contains(number)));
}

/// The sum is right however large the parts are. Two of them that are too much together do not come out
/// as less than nothing.
#[tokio::test]
async fn no_more_can_be_applied_than_was_paid() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let claim = claim_about(&demo, patient).await;
    let biller = demo.signed_in_as("biller");
    let much = 2_000_000_000;
    let ways = [
        (100, vec![100], 201),
        (100, vec![60, 41], 422),
        (100, vec![150, -50], 201),
        (much, vec![much, much], 422),
        (much, vec![much, much, -much], 201),
        (0, vec![1], 422),
        (-100, vec![-100], 201),
        (-100, vec![-99], 422),
        (-100, vec![], 422),
    ];
    for (amount, parts, expected) in ways {
        let part =
            |cents: &i32| json!({ "patientId": patient, "claimId": claim, "amountCents": cents });
        let allocations: Vec<_> = parts.iter().map(part).collect();
        let except = json!({ "amountCents": amount, "allocations": allocations });
        let answer = biller
            .post(path::PAYMENTS, &fifty_dollars(patient, &except))
            .await;
        assert_eq!(answer.status, expected, "{amount} for {parts:?}: {answer}");
        if expected == 201 {
            let payment: PaymentAnswer = answer.json().unwrap();
            let mut kept: Vec<_> = applied(&demo, payment.id)
                .await
                .iter()
                .map(|part| part.amount_cents)
                .collect();
            kept.sort_unstable();
            let mut sent = parts;
            sent.sort_unstable();
            assert_eq!((payment.amount_cents, kept), (amount, sent));
        }
    }
    // Money that was given back can be recorded before anybody knows what it is taken from.
    let given_back = fifty_dollars(patient, &json!({ "amountCents": -100 }));
    let answer = biller.post(path::PAYMENTS, &given_back).await;
    assert_eq!(answer.status, 201, "{answer}");
}

#[tokio::test]
async fn a_payment_cannot_point_at_what_is_not_there_or_is_somebody_elses() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let (claim, charge, line) = (
        claim(&demo).await,
        charge(&demo).await,
        claim_line(&demo).await,
    );
    let theirs = claim_about(&demo, patient).await;
    let biller = demo.signed_in_as("biller");
    let nobody = Uuid::now_v7();
    let applied = |to: Value| json!({ "allocations": [to] });
    let ways = [
        (json!({ "patientId": nobody }), 404, None),
        (json!({ "payerId": nobody }), 422, Some("payerId")),
        (json!({ "remittanceId": nobody }), 422, Some("remittanceId")),
        (
            applied(json!({ "patientId": nobody, "claimId": claim, "amountCents": 1 })),
            404,
            None,
        ),
        (
            applied(json!({ "patientId": patient, "claimId": nobody, "amountCents": 1 })),
            422,
            Some("allocations.0.claimId"),
        ),
        (
            applied(json!({ "patientId": patient, "claimLineId": nobody, "amountCents": 1 })),
            422,
            Some("allocations.0.claimLineId"),
        ),
        (
            applied(json!({ "patientId": patient, "chargeItemId": nobody, "amountCents": 1 })),
            422,
            Some("allocations.0.chargeItemId"),
        ),
        (
            json!({ "allocations": [
                { "patientId": patient, "claimId": theirs, "amountCents": 1 },
                { "patientId": patient, "claimId": nobody, "amountCents": 1 },
            ] }),
            422,
            Some("allocations.1.claimId"),
        ),
        // It would be on the statement of neither, and one of them would be asked for the money again.
        (
            applied(json!({ "patientId": patient, "claimId": claim, "amountCents": 1 })),
            422,
            Some("allocations.0.claimId"),
        ),
        (
            applied(json!({ "patientId": patient, "chargeItemId": charge, "amountCents": 1 })),
            422,
            Some("allocations.0.chargeItemId"),
        ),
        (
            applied(json!({ "patientId": patient, "claimLineId": line, "amountCents": 1 })),
            422,
            Some("allocations.0.claimLineId"),
        ),
    ];
    for (except, expected, field) in ways {
        let answer = biller
            .post(path::PAYMENTS, &fifty_dollars(patient, &except))
            .await;
        let (status, detail, issues) = refusal(&answer);
        assert_eq!(status, expected, "{except}: {detail}");
        assert_eq!(issues.first().map(|(at, _)| at.as_str()), field, "{except}");
    }
    let of_them = Filter::default().is("patientId", patient);
    assert_eq!(
        demo.rows::<Payment>(&of_them).await.unwrap(),
        [],
        "nothing of it was kept"
    );
}

#[tokio::test]
async fn payments_are_found_by_what_they_are_and_when_they_came() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let payer = demo.rows::<Payer>(&Filter::default()).await.unwrap()[0].id;
    let advice: Remittance = demo.insert(&json!({ "payerId": payer })).await.unwrap();
    let first = payment(
        &demo,
        patient,
        json!({ "receivedAt": "2001-01-05T09:00:00Z", "createdAt": "2001-01-20T09:00:00Z" }),
    );
    let first = first.await.id;
    let second = from_a_payer(
        &demo,
        json!({
            "remittanceId": advice.id,
            "receivedAt": "2001-01-12T09:00:00Z",
            "createdAt": "2001-01-13T09:00:00Z",
        }),
    );
    let second = second.await.id;

    let biller = demo.signed_in_as("biller");
    let found = async |query: &str| -> Vec<Uuid> {
        let answer = biller.get(&format!("{}?{query}", path::PAYMENTS)).await;
        assert_eq!(answer.status, 200, "{query}: {answer}");
        let page: Page<PaymentAnswer> = answer.json().unwrap();
        page.data.iter().map(|payment| payment.id).collect()
    };
    let that_month = "from=2001-01-01T00:00:00Z&to=2001-02-01T00:00:00Z";
    let ways = [
        (String::new(), vec![first, second]),
        (format!("patientId={patient}"), vec![first]),
        (format!("payerId={payer}"), vec![second]),
        (format!("remittanceId={}", advice.id), vec![second]),
        ("status=POSTED".to_owned(), vec![second]),
        ("source=PATIENT".to_owned(), vec![first]),
        ("order=asc".to_owned(), vec![first, second]),
        ("order=desc".to_owned(), vec![second, first]),
        (
            "sort=amountCents&order=desc".to_owned(),
            vec![second, first],
        ),
        ("sort=createdAt".to_owned(), vec![second, first]),
        ("pageSize=1&page=2".to_owned(), vec![second]),
        (format!("status=POSTED&patientId={patient}"), vec![]),
    ];
    for (query, expected) in ways {
        assert_eq!(
            found(&format!("{that_month}&{query}")).await,
            expected,
            "{query}"
        );
    }
    let since = "from=2001-01-12T09:00:00Z&to=2001-02-01T00:00:00Z";
    assert_eq!(
        found(since).await,
        [second],
        "the first moment belongs to it"
    );
    let until = "from=2001-01-01T00:00:00Z&to=2001-01-12T09:00:00Z";
    assert_eq!(found(until).await, [first], "and the last one does not");
}

#[tokio::test]
async fn a_correction_changes_what_it_names_and_nothing_else() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let somebody_else = crate::support::patient(&demo).await;
    let payer = demo.rows::<Payer>(&Filter::default()).await.unwrap()[0].id;
    let advice: Remittance = demo.insert(&json!({ "payerId": payer })).await.unwrap();
    let before = PaymentAnswer::from(
        payment(
            &demo,
            patient,
            json!({ "note": "By post", "reference": "CHK-1" }),
        )
        .await,
    );
    let biller = demo.signed_in_as("biller");
    let change = async |change: Value| -> PaymentAnswer {
        let answer = biller.patch(&path::payment(before.id), &change).await;
        assert_eq!(answer.status, 200, "{answer}");
        answer.json().unwrap()
    };

    let after = change(json!({ "note": "Deposited late." })).await;
    let expected = PaymentAnswer {
        note: Some("Deposited late.".to_owned()),
        updated_at: after.updated_at,
        ..before.clone()
    };
    assert_eq!(after, expected);

    let after = change(json!({
        "patientId": somebody_else,
        "payerId": payer,
        "remittanceId": advice.id,
        "method": "CHECK",
        "reference": "CHK-1042",
        "adapterRef": "test-reference",
        "receivedAt": "2026-08-11T09:00:00Z",
        "note": "Split cheque.",
    }))
    .await;
    assert_eq!(after.patient_id, Some(somebody_else));
    assert_eq!(
        (after.payer_id, after.remittance_id),
        (Some(payer), Some(advice.id))
    );
    assert_eq!(json!(after.method), "CHECK");
    assert_eq!(after.reference.as_deref(), Some("CHK-1042"));
    assert_eq!(after.adapter_ref.as_deref(), Some("test-reference"));
    assert_eq!(after.received_at.to_string(), "2026-08-11T09:00:00.000Z");
    assert_eq!(after.note.as_deref(), Some("Split cheque."));
    assert_eq!(
        (after.amount_cents, after.status),
        (before.amount_cents, before.status)
    );
}

/// What came in came in, and what became of it has a route of its own.
#[tokio::test]
async fn an_amount_and_a_state_cannot_be_corrected() {
    let demo = practice().await;
    let before = payment(&demo, patient(&demo).await, json!({})).await;
    let biller = demo.signed_in_as("biller");
    for change in [
        json!({ "amountCents": 1 }),
        json!({ "status": "POSTED" }),
        json!({ "postedAt": "2026-08-11T09:00:00Z" }),
        json!({}),
    ] {
        let answer = biller.patch(&path::payment(before.id), &change).await;
        assert_eq!(answer.status, 422, "{change}: {answer}");
    }
    assert_eq!(row::<Payment>(&demo, before.id).await, before);
}

/// Or it could be looked at afterwards by nobody who knows the patient, not even by whoever did it.
#[tokio::test]
async fn a_correction_cannot_put_a_payment_out_of_reach() {
    let demo = practice().await;
    let before = from_a_payer(&demo, json!({})).await;
    let stranger = stranger(&demo).await;
    let biller = demo.signed_in_as("biller");
    let change = json!({ "patientId": stranger });
    let answer = biller.patch(&path::payment(before.id), &change).await;
    assert_eq!(
        refusal(&answer),
        (404, "No such patient.".to_owned(), vec![])
    );
    assert_eq!(row::<Payment>(&demo, before.id).await, before);

    book(&demo, stranger, "SPR").await;
    let answer = biller.patch(&path::payment(before.id), &change).await;
    assert_eq!(
        answer.json::<PaymentAnswer>().unwrap().patient_id,
        Some(stranger)
    );
}

#[tokio::test]
async fn posting_a_payment_says_when_and_by_whom() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let noted = payment(&demo, patient, json!({ "note": "By post" })).await;
    let answer = biller
        .post(
            &path::post_payment(noted.id),
            &json!({ "note": "Batch deposit." }),
        )
        .await;
    assert_eq!(answer.status, 200, "{answer}");
    let posted: PaymentAnswer = answer.json().unwrap();
    assert_eq!(posted.status, PaymentStatus::Posted);
    assert_eq!(posted.posted_by_id, Some(biller.user));
    assert!(just_now(posted.posted_at.unwrap()));
    assert_eq!(posted.note.as_deref(), Some("Batch deposit."));

    for (before, said, after) in [
        (
            Some("By post"),
            json!({ "reason": "Late" }),
            "By post. Late",
        ),
        (
            Some("By post. "),
            json!({ "reason": "Late" }),
            "By post. Late",
        ),
        (
            Some("By post?"),
            json!({ "reason": "Late" }),
            "By post? Late",
        ),
        (None, json!({ "reason": "Late" }), "Late"),
        (
            Some("By post"),
            json!({ "note": "By hand", "reason": "Late" }),
            "By hand. Late",
        ),
    ] {
        let noted = payment(&demo, patient, json!({ "note": before })).await;
        let posted = biller.post(&path::post_payment(noted.id), &said).await;
        assert_eq!(posted.status, 200, "{posted}");
        let posted: PaymentAnswer = posted.json().unwrap();
        assert_eq!(posted.note.as_deref(), Some(after));
    }

    let noted = payment(&demo, patient, json!({ "note": "By post" })).await;
    let posted = biller.post(&path::post_payment(noted.id), &json!({})).await;
    let posted: PaymentAnswer = posted.json().unwrap();
    assert_eq!(
        posted.note.as_deref(),
        Some("By post"),
        "it keeps the note it has"
    );

    let program = demo.signed_in(Principal {
        actor: Actor::Service,
        ..demo.principal("biller")
    });
    let pending = payment(&demo, patient, json!({})).await;
    let answer = program
        .post(&path::post_payment(pending.id), &json!({}))
        .await;
    assert_eq!(answer.status, 403, "somebody has to have done it: {answer}");
    assert_eq!(row::<Payment>(&demo, pending.id).await, pending);
}

#[tokio::test]
async fn a_payment_goes_only_where_it_can_go() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let steps: [(Step, &str); 3] = [
        (path::post_payment, "POSTED"),
        (path::void_payment, "VOIDED"),
        (path::refund_payment, "REFUNDED"),
    ];
    let ways = [
        ("PENDING", "POSTED, VOIDED"),
        ("POSTED", "REFUNDED, VOIDED"),
        ("FAILED", "nothing"),
        ("REFUNDED", "nothing"),
        ("VOIDED", "nothing"),
    ];
    for (from, open) in ways {
        for (address, to) in steps {
            let payment = payment(&demo, patient, json!({ "status": from })).await;
            let answer = biller.post(&address(payment.id), &json!({})).await;
            let is_open = open.split(", ").any(|state| state == to);
            let now = row::<Payment>(&demo, payment.id).await.status;
            if is_open {
                assert_eq!(answer.status, 200, "{from} to {to}: {answer}");
                assert_eq!(json!(answer.json::<PaymentAnswer>().unwrap().status), to);
                assert_eq!(json!(now), to);
            } else {
                let sentence =
                    format!("A payment in {from} cannot move to {to}. It can move to: {open}.");
                let issue = ("status".to_owned(), format!("expected one of {open}"));
                assert_eq!(refusal(&answer), (409, sentence, vec![issue]));
                assert_eq!(json!(now), from);
            }
        }
    }
}

/// The amount of the payment stays what it was. What a patient owes is what was charged minus what was
/// allocated, and after this nothing is allocated any more, to no claim and to no charge.
#[tokio::test]
async fn whoever_gives_money_back_takes_back_everything_it_was_applied_to() {
    let demo = practice().await;
    let (patient, relative) = (patient(&demo).await, patient(&demo).await);
    let claim = claim_about(&demo, patient).await;
    // One payment can be for a whole family.
    let charge = charge_about(&demo, relative).await;
    let another = demo.rows::<Payment>(&Filter::default()).await.unwrap()[0].id;
    let biller = demo.signed_in_as("biller");
    let allocations = json!({ "status": "POSTED", "note": "Cash", "allocations": [
        { "patientId": patient, "claimId": claim, "amountCents": 3_000 },
        { "patientId": relative, "chargeItemId": charge, "amountCents": 1_999 },
        {
            "patientId": patient, "claimId": claim, "amountCents": -700,
            "adjustmentGroupCode": "CO", "adjustmentReasonCode": "45",
        },
    ] });
    // A note takes the place of the one that the payment has, and a reason stands behind it.
    let steps: [(Step, PaymentStatus, &str, &str); 2] = [
        (path::refund_payment, PaymentStatus::Refunded, "note", ""),
        (
            path::void_payment,
            PaymentStatus::Voided,
            "reason",
            "Cash. ",
        ),
    ];
    for (address, status, said, still) in steps {
        let payment = biller
            .post(path::PAYMENTS, &fifty_dollars(patient, &allocations))
            .await;
        let payment: PaymentAnswer = payment.json().unwrap();
        let before = applied(&demo, payment.id).await;

        // The table takes nothing that takes back a part of another payment or for somebody else, whoever writes it.
        let part: PaymentAllocation = row(&demo, before[0].id).await;
        let own = json!({ "id": Uuid::now_v7(), "reversesAllocationId": part.id });
        let own = with(json!(part), &own);
        for wrong in [
            json!({ "paymentId": another }),
            json!({ "patientId": relative }),
        ] {
            let wrong = with(own.clone(), &wrong);
            let refused = demo.insert::<PaymentAllocation>(&wrong).await.unwrap_err();
            let refused = refused.to_string();
            let rule = "PaymentAllocation_reversesAllocationId_fkey";
            assert!(refused.contains(rule), "{refused}");
        }

        let answer = biller
            .post(&address(payment.id), &json!({ said: "Paid twice" }))
            .await;
        assert_eq!(answer.status, 200, "{answer}");
        let ended: PaymentAnswer = answer.json().unwrap();
        assert_eq!((ended.status, ended.amount_cents), (status, 5_000));
        assert_eq!(ended.note, Some(format!("{still}Paid twice")));

        let after = applied(&demo, payment.id).await;
        let (kept, back) = after.split_at(before.len());
        assert_eq!(kept, before, "what was written down stays as it was");
        assert_eq!(back.len(), before.len());
        let what = |part: &AllocationAnswer, cents: i32| {
            let target = (
                part.patient_id,
                part.claim_id,
                part.claim_line_id,
                part.charge_item_id,
            );
            let code = (
                json!(part.adjustment_group_code),
                part.adjustment_reason_code.clone(),
            );
            (cents, target, code)
        };
        for given in kept {
            assert_eq!(given.reverses_allocation_id, None);
            let takes_it_back =
                |part: &&AllocationAnswer| part.reverses_allocation_id == Some(given.id);
            let taken: Vec<_> = back.iter().filter(takes_it_back).collect();
            let [part] = taken[..] else {
                panic!("{given:?} is taken back by {taken:?}");
            };
            assert_eq!(
                what(part, -part.amount_cents),
                what(given, given.amount_cents)
            );
            assert_eq!(part.note.as_deref(), Some("Paid twice"));
            assert!(just_now(part.applied_at));

            // The table has room for one of them.
            let once_more: PaymentAllocation = row(&demo, part.id).await;
            let once_more = with(json!(once_more), &json!({ "id": Uuid::now_v7() }));
            let refused = demo.insert::<PaymentAllocation>(&once_more).await;
            let refused = refused.unwrap_err().to_string();
            let rule = "PaymentAllocation_tenantId_reversesAllocationId_key";
            assert!(refused.contains(rule), "{refused}");
        }

        let entries = entries(&demo, "paymentAllocation.created").await;
        let of_it = |entry: &&_| noted(entry)["paymentId"] == json!(payment.id);
        let mut told: Vec<_> = entries
            .iter()
            .filter(of_it)
            .map(|entry| {
                (
                    noted(entry)["amountCents"].as_i64().unwrap(),
                    entry.patient_id,
                )
            })
            .collect();
        told.sort_unstable();
        let expected = [
            (-3_000, Some(patient)),
            (-1_999, Some(relative)),
            (700, Some(patient)),
        ];
        assert_eq!(
            told, expected,
            "everybody whose account changed can find it"
        );
    }
}

/// Whatever a part names was accepted when it was written down. So it is taken back as it is, or the money could
/// never be given back.
#[tokio::test]
async fn a_payment_can_be_given_back_when_a_part_names_somebody_elses_claim() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let payment = payment(&demo, patient, json!({ "status": "POSTED" }))
        .await
        .id;
    let (claim, charge, line) = (
        claim(&demo).await,
        charge(&demo).await,
        claim_line(&demo).await,
    );
    let part = json!({
        "paymentId": payment, "patientId": patient, "claimId": claim, "chargeItemId": charge,
        "claimLineId": line, "amountCents": 700,
    });
    demo.insert::<PaymentAllocation>(&part).await.unwrap();
    let biller = demo.signed_in_as("biller");
    let answer = biller
        .post(&path::refund_payment(payment), &json!({}))
        .await;
    assert_eq!(answer.status, 200, "{answer}");
    let [given, taken] = applied(&demo, payment).await.try_into().unwrap();
    assert_eq!((given.amount_cents, taken.amount_cents), (700, -700));
    assert_eq!(
        (taken.claim_id, taken.charge_item_id, taken.claim_line_id),
        (Some(claim), Some(charge), Some(line))
    );
}

/// Whoever is second waits for the first, and then finds that there is nothing left to give back.
#[tokio::test]
async fn at_the_same_moment_a_payment_is_given_back_once() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let colleague = demo.signed_in_as("biller");
    for second in [path::refund_payment as Step, path::void_payment] {
        let payment = payment(&demo, patient, json!({ "status": "POSTED" })).await;
        apply(&demo, payment.id, patient, 5_000).await;
        let nothing = json!({});
        let (first, second) = (path::refund_payment(payment.id), second(payment.id));
        let (one, other) = tokio::join!(
            biller.post(&first, &nothing),
            colleague.post(&second, &nothing)
        );
        let mut statuses = [one.status, other.status];
        statuses.sort_unstable();
        assert_eq!(statuses, [200, 409], "{one}\n{other}");
        let cents: Vec<_> = applied(&demo, payment.id)
            .await
            .iter()
            .map(|part| part.amount_cents)
            .collect();
        assert_eq!(cents, [5_000, -5_000]);
    }
}

/// The payment itself is in nobody's chart, but what it was applied to is in one.
#[tokio::test]
async fn a_payer_who_paid_for_a_stranger_does_not_open_their_chart() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let elsewhere = biller_at(&demo, "RIV").await;
    let payment = from_a_payer(&demo, json!({})).await;
    let part = apply(&demo, payment.id, patient, 10_000).await;
    assert_eq!(elsewhere.get(&path::payment(payment.id)).await.status, 200);

    let nothing = json!({});
    for answer in [
        elsewhere.get(&path::allocations(payment.id)).await,
        elsewhere
            .post(&path::refund_payment(payment.id), &nothing)
            .await,
        elsewhere
            .post(&path::void_payment(payment.id), &nothing)
            .await,
    ] {
        assert_eq!(
            refusal(&answer),
            (404, "No such patient.".to_owned(), vec![])
        );
    }
    assert_eq!(row::<Payment>(&demo, payment.id).await, payment);
    let of_it = Filter::default().is("paymentId", payment.id);
    assert_eq!(
        demo.rows::<PaymentAllocation>(&of_it).await.unwrap(),
        [part]
    );
    let denied = entries(&demo, "chart.access.denied").await;
    assert_eq!(denied.len(), 3);
    assert!(denied.iter().all(|entry| entry.patient_id == Some(patient)));

    book(&demo, patient, "RIV").await;
    let answer = elsewhere.get(&path::allocations(payment.id)).await;
    assert_eq!(
        answer.json::<Page<AllocationAnswer>>().unwrap().data.len(),
        1
    );
    let answer = elsewhere
        .post(&path::refund_payment(payment.id), &nothing)
        .await;
    assert_eq!(answer.status, 200, "{answer}");
}

/// Whoever may see payments at all sees one that is in nobody's chart, and may deal with it. That ends
/// where the practice ends. An old part can name the claim of somebody else, or a line of it. Who that is,
/// and what was done for them, is only for people who look after them, and nobody has to for a list of
/// what this patient paid.
#[tokio::test]
async fn a_part_that_names_somebody_elses_claim_tells_nothing_about_them() {
    let demo = practice().await;
    let near = biller_at(&demo, "RIV").await;
    let (theirs, closed) = (stranger(&demo).await, stranger(&demo).await);
    book(&demo, theirs, "RIV").await;
    let payment = payment(&demo, theirs, json!({})).await.id;
    let claim = claim_about(&demo, closed).await;
    let visit = row::<Claim>(&demo, claim).await.encounter_id;
    let done: ChargeItem = row(&demo, charge(&demo).await).await;
    let near_by = demo.id_of::<Facility>("code", "RIV").await.unwrap();
    let own = json!({
        "id": Uuid::now_v7(), "patientId": closed, "encounterId": visit, "facilityId": near_by,
    });
    let done: ChargeItem = demo.insert(&with(json!(done), &own)).await.unwrap();
    let line: ClaimLine = row(&demo, claim_line(&demo).await).await;
    let own = json!({ "id": Uuid::now_v7(), "claimId": claim, "chargeItemId": done.id });
    let line: ClaimLine = demo.insert(&with(json!(line), &own)).await.unwrap();
    for named in [
        json!({ "claimId": claim }),
        json!({ "claimLineId": line.id }),
    ] {
        let part = json!({ "paymentId": payment, "patientId": theirs, "amountCents": 700 });
        demo.insert::<PaymentAllocation>(&with(part, &named))
            .await
            .unwrap();
    }
    let answer = near.get(&path::allocations(payment)).await;
    assert_eq!(answer.status, 200, "{answer}");
    let parts = answer.json::<Page<AllocationAnswer>>().unwrap().data;
    let mut named: Vec<_> = parts
        .iter()
        .map(|part| (part.claim_id, part.claim_line_id))
        .collect();
    named.sort_unstable();
    assert_eq!(named, [(None, Some(line.id)), (Some(claim), None)]);
    for part in &parts {
        assert_eq!((part.encounter_id, part.service_date), (None, None));
        assert!(part.services.is_empty());
    }
    let denied = entries(&demo, "chart.access.denied").await;
    assert_eq!(denied.len(), 0);
    // So nothing of it was read by anybody.
    for entry in entries(&demo, "phi.read").await {
        let read = noted(&entry).to_string();
        for id in [closed, claim, line.id, done.id] {
            assert!(!read.contains(&id.to_string()), "{read}");
        }
    }

    // Nor does it for somebody who looks after both, when another part is for the other patient.
    let other = json!({
        "paymentId": payment, "patientId": closed, "claimId": claim, "amountCents": 300,
    });
    demo.insert::<PaymentAllocation>(&other).await.unwrap();
    book(&demo, closed, "RIV").await;
    let answer = near.get(&path::allocations(payment)).await;
    let parts = answer.json::<Page<AllocationAnswer>>().unwrap().data;
    let mut visits: Vec<_> = parts
        .iter()
        .map(|part| (part.amount_cents, part.encounter_id))
        .collect();
    visits.sort_unstable();
    assert_eq!(visits, [(300, Some(visit)), (700, None), (700, None)]);
}

#[tokio::test]
async fn a_payment_that_is_in_nobodys_chart_is_there_for_the_whole_practice() {
    let demo = practice().await;
    let other = testing::practice(&demo.database).await.unwrap();
    let theirs = demo.database.practice(other).await.unwrap();
    let elsewhere = json!({ "source": "PAYER_ERA", "method": "EFT", "amountCents": 1 });
    let elsewhere = theirs.insert::<Payment>(&elsewhere).await.unwrap().id;
    theirs.commit().await.unwrap();
    let nobody = demo.signed_in(Principal {
        facilities: vec![],
        ..demo.principal("biller")
    });
    let payment = from_a_payer(&demo, json!({ "status": "PENDING" })).await;
    let nothing = json!({});
    for answer in [
        nobody.get(&path::payment(payment.id)).await,
        nobody
            .patch(&path::payment(payment.id), &json!({ "note": "Seen" }))
            .await,
        nobody.get(&path::allocations(payment.id)).await,
        nobody.post(&path::post_payment(payment.id), &nothing).await,
        nobody.post(&path::void_payment(payment.id), &nothing).await,
    ] {
        assert_eq!(answer.status, 200, "{answer}");
    }
    for answer in [
        nobody.get(&path::payment(elsewhere)).await,
        nobody.get(&path::allocations(elsewhere)).await,
        nobody.post(&path::post_payment(elsewhere), &nothing).await,
        nobody.post(&path::void_payment(elsewhere), &nothing).await,
    ] {
        assert_eq!(answer.status, 404, "{answer}");
    }
}

/// The smallest number a column can hold has no counterpart in it. Nothing recorded here can be as
/// small, but a row can be older than that rule.
#[tokio::test]
async fn an_allocation_without_a_counterpart_is_not_turned_into_another_number() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let smallest = json!({ "amountCents": i32::MIN, "allocations": [
        { "patientId": patient, "claimId": claim(&demo).await, "amountCents": i32::MIN },
    ] });
    let answer = biller
        .post(path::PAYMENTS, &fifty_dollars(patient, &smallest))
        .await;
    let (status, _, issues) = refusal(&answer);
    assert_eq!((status, issues.len()), (422, 1), "{answer}");
    assert_eq!(issues[0].0, "allocations.0.amountCents");

    let payment = payment(&demo, patient, json!({ "status": "POSTED" })).await;
    apply(&demo, payment.id, patient, i32::MIN).await;
    let answer = biller
        .post(&path::refund_payment(payment.id), &json!({}))
        .await;
    assert_eq!(answer.status, 422, "{answer}");
    assert_eq!(row::<Payment>(&demo, payment.id).await, payment);
    assert_eq!(applied(&demo, payment.id).await.len(), 1);
}

/// There is no second page to ask for, so all of it has to be on the first, however much it is.
#[tokio::test]
async fn what_a_payment_was_applied_to_comes_whole_and_oldest_first() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let claim = claim(&demo).await;
    let biller = demo.signed_in_as("biller");
    let payment = payment(&demo, patient, json!({})).await;
    let page = async || -> Page<AllocationAnswer> {
        biller
            .get(&path::allocations(payment.id))
            .await
            .json()
            .unwrap()
    };
    let empty = page().await;
    assert_eq!(
        (empty.data.len(), empty.page.total, empty.page.total_pages),
        (0, 0, 1)
    );
    assert_eq!((empty.page.page, empty.page.page_size), (1, 500));

    let practice = demo.open().await.unwrap();
    for day in 0..501_i32 {
        let part = json!({
            "paymentId": payment.id, "patientId": patient, "claimId": claim,
            "amountCents": day + 1, "appliedAt": days_ago(day.into()),
            // A word that is none of theirs, as another program may have written it.
            "adjustmentGroupCode": (day == 0).then_some("ZZ"),
        });
        practice.insert::<PaymentAllocation>(&part).await.unwrap();
    }
    practice.commit().await.unwrap();
    let full = page().await;
    let cents: Vec<_> = full.data.iter().map(|part| part.amount_cents).collect();
    assert_eq!(cents, (1..=501).rev().collect::<Vec<_>>());
    assert_eq!(full.data.last().unwrap().adjustment_group_code, None);
    assert_eq!((full.page.page, full.page.page_size), (1, 501));
    assert_eq!((full.page.total, full.page.total_pages), (501, 1));
}

/// A payer pays for patients of every site at once, and whoever looks at its payment works at one of them.
#[tokio::test]
async fn the_parts_of_a_payment_that_are_open_come_without_the_others() {
    let demo = practice().await;
    let (near, far) = (stranger(&demo).await, patient(&demo).await);
    book(&demo, near, "RIV").await;
    let payment = from_a_payer(&demo, json!({})).await;
    let open = apply(&demo, payment.id, near, 3_000).await;
    apply(&demo, payment.id, far, 2_000).await;

    let biller = biller_at(&demo, "RIV").await;
    let parts = path::allocations(payment.id);
    let refused = (404, "No such patient.".to_owned(), vec![]);
    assert_eq!(refusal(&biller.get(&parts).await), refused);
    let page: Page<AllocationAnswer> = biller
        .get(&format!("{parts}?leaveOutClosed=true"))
        .await
        .json()
        .unwrap();
    assert_eq!(page.data, [AllocationAnswer::from(open)]);
    assert_eq!((page.page.total, page.left_out), (1, Some(1)));
}

/// A parent pays for the family. In the portal they see their own part of it, and the child sees a part
/// of a payment only as far as somebody shows them the payment.
#[tokio::test]
async fn patients_see_their_own_payments_and_their_own_part_of_them() {
    let demo = practice().await;
    let (parent, child) = (stranger(&demo).await, stranger(&demo).await);
    let payment = payment(&demo, parent, json!({})).await;
    let own = apply(&demo, payment.id, parent, 3_000).await;
    apply(&demo, payment.id, child, 2_000).await;

    let portal = in_the_portal(&demo, parent);
    let listed: Page<PaymentAnswer> = portal.get(path::PAYMENTS).await.json().unwrap();
    assert_eq!(listed.data, [PaymentAnswer::from(payment.clone())]);
    assert_eq!(listed.page.total, 1);
    assert_eq!(portal.get(&path::payment(payment.id)).await.status, 200);
    let parts = portal.get(&path::allocations(payment.id)).await;
    let parts: Page<AllocationAnswer> = parts.json().unwrap();
    assert_eq!(parts.data, [AllocationAnswer::from(own)]);
    assert_eq!(parts.page.total, 1);

    let portal = in_the_portal(&demo, child);
    let listed: Page<PaymentAnswer> = portal.get(path::PAYMENTS).await.json().unwrap();
    assert_eq!(listed.data, []);
    for closed in [path::payment(payment.id), path::allocations(payment.id)] {
        assert_eq!(portal.get(&closed).await.status, 404);
    }
}

#[tokio::test]
async fn what_happens_to_a_payment_is_written_down() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let new = fifty_dollars(
        patient,
        &json!({ "allocations": [
            {
                "patientId": patient, "claimId": claim_about(&demo, patient).await,
                "amountCents": 1,
            },
        ] }),
    );
    let payment: PaymentAnswer = biller.post(path::PAYMENTS, &new).await.json().unwrap();
    let [created] = entries(&demo, "payment.created").await.try_into().unwrap();
    assert_eq!(
        (created.target_type.as_str(), created.patient_id),
        ("Payment", Some(patient))
    );
    assert_eq!(created.target_id, Some(payment.id.to_string()));
    assert_eq!(created.actor_id, biller.user.to_string());
    let said = noted(&created);
    assert_eq!(
        (&said["status"], &said["amountCents"], &said["source"]),
        (&json!("PENDING"), &json!(5_000), &json!("PATIENT"))
    );
    assert_eq!(entries(&demo, "paymentAllocation.created").await, []);

    let address = path::payment(payment.id);
    assert_eq!(
        biller
            .patch(&address, &json!({ "note": "Seen" }))
            .await
            .status,
        200
    );
    assert_eq!(
        biller
            .post(&path::post_payment(payment.id), &json!({}))
            .await
            .status,
        200
    );
    let [corrected, posted] = entries(&demo, "payment.updated").await.try_into().unwrap();
    assert_eq!(noted(&corrected), json!({ "fields": ["note"] }));
    assert_eq!(
        noted(&posted),
        json!({
            "fields": ["status", "postedAt", "postedById"],
            "statusFrom": "PENDING",
            "statusTo": "POSTED",
        })
    );
    let refused = entries(&demo, "payment.updated").await.len();
    assert_eq!(
        biller
            .post(&path::post_payment(payment.id), &json!({}))
            .await
            .status,
        409
    );
    assert_eq!(
        entries(&demo, "payment.updated").await.len(),
        refused,
        "nothing was done"
    );
}
