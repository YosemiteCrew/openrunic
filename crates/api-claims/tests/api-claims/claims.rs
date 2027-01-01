//! Asking a payer for the money, and what became of it.

use openrunic_api_claims::{
    claims::{ClaimAnswer, ClaimHistoryAnswer, ClaimLineAnswer, ClaimTotals},
    path,
};
use openrunic_api_core::{Actor, Page, Principal};
use openrunic_database::{
    Filter,
    tables::{
        clinical::Encounter,
        financial::{ChargeItem, Claim, ClaimFrequency, ClaimLine, ClaimStatus},
    },
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Office, changes_only, just, listed, refused, says, told, with, wrong};

/// Everything there is to say about a claim that can also be said later.
fn everything(office: &Office) -> Value {
    json!({
        "coverageId": office.coverage,
        "payerId": office.other_payer,
        "frequency": "REPLACEMENT",
        "diagnosisCodes": ["J06.9", "R05"],
        "controlNumbers": { "ST": "0001" },
        "snapshot": { "built": true, "segments": [1, 2] },
    })
}

/// The lines of a claim as they are answered.
async fn lines_of(office: &Office, claim: Uuid) -> Page<ClaimLineAnswer> {
    told(&office.biller().get(&path::claim_lines(claim)).await, 200)
}

/// The history of a claim as it is answered.
async fn history_of(office: &Office, claim: &Claim) -> Page<ClaimHistoryAnswer> {
    told(
        &office.biller().get(&path::claim_history(claim.id)).await,
        200,
    )
}

#[tokio::test]
async fn a_claim_is_a_draft_that_asks_for_what_its_lines_add_up_to() {
    let office = Office::open().await;
    let answer = office
        .biller()
        .post(path::CLAIMS, &office.new_claim())
        .await;
    let recorded: ClaimAnswer = told(&answer, 201);
    assert_eq!(answer.header("location"), path::claim(recorded.id));
    let expected = ClaimAnswer {
        id: recorded.id,
        patient_id: office.patient,
        encounter_id: office.visit,
        coverage_id: office.coverage,
        payer_id: office.payer,
        status: ClaimStatus::Draft,
        frequency: ClaimFrequency::Original,
        diagnosis_codes: vec!["J06.9".to_owned()],
        totals: ClaimTotals {
            charged_cents: 15_700,
            paid_cents: 0,
            adjusted_cents: 0,
            patient_responsibility_cents: 0,
            open_cents: Some(15_700),
            open_is_worked_out: false,
        },
        secondary_of_id: None,
        prior_claim_id: None,
        control_numbers: Some(serde_json::Map::new()),
        snapshot: Some(serde_json::Map::new()),
        status_reason: None,
        status_since: recorded.created_at,
        service_date: Some("2026-08-01".parse().unwrap()),
        submitted_at: None,
        acknowledged_at: None,
        adjudicated_at: None,
        created_at: recorded.created_at,
        updated_at: recorded.updated_at,
    };
    assert_eq!(recorded, expected);
    let read = office.biller().get(&path::claim(recorded.id)).await;
    assert_eq!(told::<ClaimAnswer>(&read, 200), recorded);

    let lines = lines_of(&office, recorded.id).await;
    assert_eq!((lines.page.page, lines.page.page_size), (1, 50));
    assert_eq!((lines.page.total, lines.page.total_pages), (2, 1));
    let [first, second] = &lines.data[..] else {
        panic!("{lines:?}")
    };
    let expected = ClaimLineAnswer {
        id: first.id,
        claim_id: recorded.id,
        charge_item_id: office.charge,
        sequence: 1,
        code: "DEMO-VISIT-3".to_owned(),
        code_system: "http://www.ama-assn.org/go/cpt".to_owned(),
        modifiers: Vec::new(),
        units: 1.0,
        charged_cents: 12_500,
        allowed_cents: None,
        paid_cents: 0,
        adjusted_cents: 0,
        diagnosis_pointers: Vec::new(),
        service_date_from: "2026-08-01".parse().unwrap(),
        service_date_to: None,
        status_reason: None,
        created_at: first.created_at,
        updated_at: first.updated_at,
    };
    assert_eq!(first, &expected);
    assert_eq!((second.sequence, second.charged_cents), (2, 3_200));
}

#[tokio::test]
async fn everything_that_is_said_about_a_claim_is_kept() {
    let office = Office::open().await;
    let biller = office.biller();
    let prior = office.claim_in(ClaimStatus::Denied).await.id;
    let new = json!({
        "status": "SCRUBBED",
        "totalChargedCents": 9_000,
        "secondaryOfId": prior,
        "priorClaimId": prior,
    });
    let line = json!({
        "chargeItemId": office.charge,
        "sequence": 7,
        "code": "DEMO-VISIT-4",
        "codeSystem": "http://example.invalid/fs/demo-procedures",
        "modifiers": ["25", "59"],
        "units": 1.5,
        "chargedCents": 10_000,
        "allowedCents": 8_000,
        "paidCents": 6_000,
        "adjustedCents": -2_000,
        "diagnosisPointers": [2, 1],
        "serviceDateFrom": "2026-08-01",
        "serviceDateTo": "2026-08-03",
        "statusReason": "Paid as agreed.",
    });
    let new = with(with(office.new_claim(), everything(&office)), new);
    let answer = biller
        .post(path::CLAIMS, &with(new, json!({ "lines": [line] })))
        .await;
    let recorded: ClaimAnswer = told(&answer, 201);
    says(&answer, 201, &everything(&office));
    // What was said about the total counts, and not what the lines add up to.
    let totals = json!({
        "chargedCents": 9_000, "paidCents": 0, "adjustedCents": 0, "patientResponsibilityCents": 0,
        // The first payer has said no, and has left nothing to the second one.
        "openCents": 0,
    });
    let rest = json!({
        "status": "SCRUBBED", "totals": totals, "secondaryOfId": prior, "priorClaimId": prior,
    });
    says(&answer, 201, &rest);
    let lines = biller.get(&path::claim_lines(recorded.id)).await;
    let page: Value = told(&lines, 200);
    for (name, value) in line.as_object().unwrap() {
        assert_eq!(&page["data"][0][name], value, "{name} in {lines}");
    }

    let money = json!({
        "totalChargedCents": 16_000,
        "totalPaidCents": 1_000,
        "totalAdjustedCents": -500,
        "patientResponsibilityCents": 250,
        "statusReason": "Rebuilt after a coding correction.",
    });
    let claim = office.claim_in(ClaimStatus::Draft).await;
    let change = with(everything(&office), money);
    let answer = biller.patch(&path::claim(claim.id), &change).await;
    says(&answer, 200, &everything(&office));
    let totals = json!({
        "chargedCents": 16_000,
        "paidCents": 1_000,
        "adjustedCents": -500,
        "patientResponsibilityCents": 250,
        "openCents": 15_250,
    });
    let reason = "Rebuilt after a coding correction.";
    says(
        &answer,
        200,
        &json!({ "totals": totals, "statusReason": reason, "status": "DRAFT" }),
    );
}

#[tokio::test]
async fn a_claim_can_ask_for_nothing() {
    let office = Office::open().await;
    let nothing = with(office.new_claim(), json!({ "totalChargedCents": 0 }));
    let answer = office.biller().post(path::CLAIMS, &nothing).await;
    assert_eq!(told::<ClaimAnswer>(&answer, 201).totals.charged_cents, 0);
}

#[tokio::test]
async fn a_claim_stays_as_it_is_where_a_change_says_nothing() {
    let office = Office::open().await;
    let claim = path::claim(office.claim_in(ClaimStatus::Denied).await.id);
    changes_only(
        &office.biller(),
        &claim,
        json!({ "statusReason": "Timely filing" }),
    )
    .await;
    changes_only(
        &office.biller(),
        &claim,
        json!({ "payerId": office.other_payer }),
    )
    .await;
}

#[tokio::test]
async fn whose_claim_it_is_and_how_far_it_is_are_no_part_of_a_change() {
    let office = Office::open().await;
    let claim = office.claim_in(ClaimStatus::Draft).await;
    for change in [
        json!({ "status": "PAID" }),
        json!({ "patientId": office.patient }),
        json!({ "encounterId": office.visit }),
    ] {
        let answer = office.biller().patch(&path::claim(claim.id), &change).await;
        let [issue] = &wrong(&answer)[..] else {
            panic!("{answer}")
        };
        assert!(issue.contains("Unrecognized key"), "{issue}");
    }
    assert_eq!(office.row::<Claim>(claim.id).await, claim);
}

#[tokio::test]
async fn a_claim_that_contradicts_itself_is_not_recorded() {
    let office = Office::open().await;
    let biller = office.biller();
    let refusals = async |fields: Value| {
        wrong(
            &biller
                .post(path::CLAIMS, &with(office.new_claim(), fields))
                .await,
        )
    };
    let twice = json!({ "lines": [office.new_line(1, 100), office.new_line(1, 200)] });
    assert_eq!(
        refusals(twice).await,
        ["lines: claim line sequences must be unique"]
    );
    assert_eq!(
        refusals(json!({ "frequency": "REPLACEMENT" })).await,
        ["priorClaimId: a replacement claim must name the claim it replaces"]
    );
    let line = with(
        office.new_line(1, 100),
        json!({ "diagnosisPointers": [1, 2] }),
    );
    assert_eq!(
        refusals(json!({ "lines": [line.clone()] })).await,
        ["lines: a diagnosis pointer references a diagnosis the claim does not carry"]
    );
    let both = json!({ "lines": [line], "diagnosisCodes": ["J06.9", "R05"] });
    assert_eq!(
        biller
            .post(path::CLAIMS, &with(office.new_claim(), both))
            .await
            .status,
        201
    );
}

#[tokio::test]
async fn a_claim_has_as_many_lines_and_diagnoses_as_its_form_has_room_for() {
    let office = Office::open().await;
    let biller = office.biller();
    let recorded = async |lines: i32, diagnoses: usize| {
        let lines: Vec<_> = (1..=lines)
            .map(|place| office.new_line(place, 100))
            .collect();
        let fields = json!({ "lines": lines, "diagnosisCodes": vec!["J06.9"; diagnoses] });
        biller
            .post(path::CLAIMS, &with(office.new_claim(), fields))
            .await
    };
    let full: ClaimAnswer = told(&recorded(50, 12).await, 201);
    assert_eq!(full.totals.charged_cents, 5_000);
    assert_eq!(lines_of(&office, full.id).await.data.len(), 50);
    for (lines, diagnoses, field) in [
        (0, 1, "lines"),
        (51, 1, "lines"),
        (1, 0, "diagnosisCodes"),
        (1, 13, "diagnosisCodes"),
    ] {
        let answer = recorded(lines, diagnoses).await;
        let issues = wrong(&answer);
        assert!(
            issues.iter().all(|issue| issue.starts_with(field)),
            "{issues:?}"
        );
    }
}

#[tokio::test]
async fn a_claim_asks_for_no_more_than_the_database_can_hold() {
    let office = Office::open().await;
    let biller = office.biller();
    let lines = json!([office.new_line(1, i32::MAX), office.new_line(2, 1)]);
    let too_much = with(office.new_claim(), json!({ "lines": lines }));
    let answer = biller.post(path::CLAIMS, &too_much).await;
    assert_eq!(
        wrong(&answer),
        ["lines: the lines ask for more than one claim can"]
    );

    // Whoever says what the total is does not need the sum.
    let said = with(too_much, json!({ "totalChargedCents": i32::MAX }));
    let answer = biller.post(path::CLAIMS, &said).await;
    assert_eq!(
        told::<ClaimAnswer>(&answer, 201).totals.charged_cents,
        i32::MAX
    );

    let units = with(office.new_line(1, 100), json!({ "units": 1_000_000 }));
    let claim = with(office.new_claim(), json!({ "lines": [units] }));
    let answer = biller.post(path::CLAIMS, &claim).await;
    assert_eq!(
        wrong(&answer),
        ["lines.0.units: expected a number from 0.001 to 999999.999"]
    );
}

#[tokio::test]
async fn the_claim_that_has_waited_longest_comes_first() {
    let office = Office::open().await;
    let biller = office.biller();
    let another = async |fields: Value| {
        let claim = json!({
            "patientId": office.patient,
            "encounterId": office.visit,
            "coverageId": office.coverage,
            "payerId": office.other_payer,
            "diagnosisCodes": ["J06.9"],
        });
        office
            .demo
            .insert::<Claim>(&with(claim, fields))
            .await
            .unwrap()
            .id
    };
    let denied = another(json!({
        "status": "DENIED",
        "totalChargedCents": 300,
        "createdAt": "2025-03-01T08:00:00.000Z",
        "submittedAt": "2025-03-05T08:00:00.000Z",
    }))
    .await;
    let draft = another(json!({
        "status": "DRAFT",
        "totalChargedCents": 100,
        "createdAt": "2025-03-02T08:00:00.000Z",
    }))
    .await;
    let paid = another(json!({
        "status": "PAID",
        "totalChargedCents": 200,
        "createdAt": "2025-03-03T08:00:00.000Z",
        "submittedAt": "2025-03-04T08:00:00.000Z",
        "adjudicatedAt": "2025-03-06T08:00:00.000Z",
    }))
    .await;
    let found =
        async |query: String| listed(&biller.get(&format!("{}?{query}", path::CLAIMS)).await);
    let theirs = async |more: &str| found(format!("payerId={}{more}", office.other_payer)).await;
    assert_eq!(theirs("").await, [denied, draft, paid]);
    assert_eq!(theirs("&order=desc").await, [paid, draft, denied]);
    assert_eq!(
        theirs("&sort=totalChargedCents").await,
        [draft, paid, denied]
    );
    // The one that was never submitted comes last.
    assert_eq!(theirs("&sort=submittedAt").await, [paid, denied, draft]);
    assert_eq!(theirs("&status=DENIED").await, [denied]);
    let visit = found(format!("encounterId={}&status=DRAFT", office.visit)).await;
    assert_eq!(visit, [draft]);
    let nobodys = Uuid::nil();
    let visits = found(format!(
        "encounterIds={nobodys},{}&status=DRAFT",
        office.visit
    ))
    .await;
    assert_eq!(visits, [draft]);
    assert!(found(format!("encounterIds={nobodys}")).await.is_empty());
    let patient = found(format!("patientId={}&status=DENIED", office.patient)).await;
    assert_eq!(patient, [denied]);

    // A period begins with its first moment and ends before its last.
    let period = "&from=2025-03-02T08:00:00.000Z&to=2025-03-03T08:00:00.000Z";
    assert_eq!(theirs(period).await, [draft]);
    let submitted = "&window=submittedAt&from=2025-03-04T08:00:00Z&to=2025-03-05T08:00:00Z";
    assert_eq!(theirs(submitted).await, [paid]);
    let decided = async |from: u8| {
        let to = from + 1;
        let period = format!("&from=2025-03-0{from}T00:00:00Z&to=2025-03-0{to}T00:00:00Z");
        theirs(&format!("&window=adjudicatedAt{period}")).await
    };
    assert_eq!(decided(6).await, [paid]);
    // That is when it was recorded, and the decision came later.
    assert!(decided(3).await.is_empty());
    // This one was decided on before it was recorded, and nobody has said when. The other has no decision yet.
    assert_eq!(decided(1).await, [denied]);
    assert!(decided(2).await.is_empty());
    let any_time = theirs("&window=adjudicatedAt").await;
    assert_eq!(any_time, [denied, draft, paid]);
}

#[tokio::test]
async fn a_list_says_when_the_service_was_and_since_when_a_claim_is_where_it_is() {
    let office = Office::open().await;
    let biller = office.biller();
    let new = async |days: [&str; 2]| {
        let line = |sequence: i32, day: &str| {
            with(
                office.new_line(sequence, 100),
                json!({ "serviceDateFrom": day }),
            )
        };
        let lines = json!({ "lines": [line(1, days[0]), line(2, days[1])] });
        let answer = biller
            .post(path::CLAIMS, &with(office.new_claim(), lines))
            .await;
        told::<ClaimAnswer>(&answer, 201)
    };
    let (moved, waiting) = (
        new(["2026-08-05", "2026-08-03"]).await,
        new(["2026-08-07", "2026-08-07"]).await,
    );
    let day = |day: &str| Some(day.parse().unwrap());
    assert_eq!(moved.service_date, day("2026-08-03"));

    just(&biller, &path::scrub_claim(moved.id)).await;
    let answer = just(&biller, &path::submit_claim(moved.id)).await;
    let submitted: ClaimAnswer = told(&answer, 200);
    assert_eq!(Some(submitted.status_since), submitted.submitted_at);
    // A payer says when it decided, and that can be before anything the practice wrote down.
    let denied = json!({
        "status": "DENIED", "source": "835", "occurredAt": "2025-01-02T08:00:00.000Z",
    });
    let answer = biller.post(&path::claim_status(moved.id), &denied).await;
    let denied: ClaimAnswer = told(&answer, 200);
    assert_eq!(
        denied.status_since,
        "2025-01-02T08:00:00Z".parse::<Instant>().unwrap()
    );

    let address = format!("{}?encounterId={}&pageSize=100", path::CLAIMS, office.visit);
    let page: Page<ClaimAnswer> = told(&biller.get(&address).await, 200);
    let listed = |id| page.iter().find(|claim| claim.id == id).unwrap();
    assert_eq!(listed(moved.id), &denied);
    assert_eq!(listed(waiting.id), &waiting);
    assert_eq!(waiting.status_since, waiting.created_at);
    assert_eq!(waiting.service_date, day("2026-08-07"));
}

#[tokio::test]
async fn a_claim_that_is_refused_once_more_waits_since_the_second_time() {
    let office = Office::open().await;
    let claim = office.claim_in(ClaimStatus::Submitted).await.id;
    // The first letter says a day that is later than the one of the second.
    for (status, at) in [
        ("DENIED", "2026-08-20T10:00:00.000Z"),
        ("REBILLED", "2026-08-21T10:00:00.000Z"),
        ("SCRUBBED", "2026-08-21T11:00:00.000Z"),
        ("SUBMITTED", "2026-08-21T12:00:00.000Z"),
        ("DENIED", "2026-08-18T10:00:00.000Z"),
    ] {
        let outcome = json!({ "status": status, "source": "user", "occurredAt": at });
        let answer = office
            .biller()
            .post(&path::claim_status(claim), &outcome)
            .await;
        says(
            &answer,
            200,
            &json!({ "status": status, "statusSince": at }),
        );
    }
}

const EVERY_STATE: [ClaimStatus; 10] = [
    ClaimStatus::Draft,
    ClaimStatus::Scrubbed,
    ClaimStatus::Submitted,
    ClaimStatus::Acknowledged,
    ClaimStatus::Rejected,
    ClaimStatus::Paid,
    ClaimStatus::Partial,
    ClaimStatus::Denied,
    ClaimStatus::Rebilled,
    ClaimStatus::Void,
];

/// The states a claim can get to from each one.
fn from(status: ClaimStatus) -> Vec<ClaimStatus> {
    match status {
        ClaimStatus::Draft => vec![ClaimStatus::Scrubbed, ClaimStatus::Void],
        ClaimStatus::Scrubbed => vec![ClaimStatus::Draft, ClaimStatus::Submitted],
        ClaimStatus::Submitted => {
            vec![
                ClaimStatus::Acknowledged,
                ClaimStatus::Rejected,
                ClaimStatus::Denied,
            ]
        }
        ClaimStatus::Acknowledged => {
            vec![ClaimStatus::Paid, ClaimStatus::Partial, ClaimStatus::Denied]
        }
        ClaimStatus::Rejected | ClaimStatus::Denied => {
            vec![ClaimStatus::Rebilled, ClaimStatus::Void]
        }
        ClaimStatus::Partial => vec![ClaimStatus::Paid, ClaimStatus::Denied],
        ClaimStatus::Paid => vec![ClaimStatus::Void],
        ClaimStatus::Rebilled => vec![ClaimStatus::Scrubbed],
        ClaimStatus::Void => Vec::new(),
    }
}

#[tokio::test]
async fn a_claim_goes_only_where_one_can_go_from_its_state() {
    let office = Office::open().await;
    let biller = office.biller();
    for before in EVERY_STATE {
        for after in EVERY_STATE {
            let claim = office.claim_in(before).await;
            let outcome = json!({ "status": after, "source": "user" });
            let answer = biller.post(&path::claim_status(claim.id), &outcome).await;
            let row: Claim = office.row(claim.id).await;
            if from(before).contains(&after) {
                assert_eq!(answer.status, 200, "{before:?} to {after:?}: {answer}");
                assert_eq!(row.status, after);
                assert_eq!(history_of(&office, &claim).await.data.len(), 1);
            } else {
                assert_eq!(answer.status, 409, "{before:?} to {after:?}: {answer}");
                assert_eq!(row, claim);
                assert_eq!(history_of(&office, &claim).await.data, []);
            }
        }
    }
}

#[tokio::test]
async fn whoever_wants_too_much_is_told_what_is_possible() {
    let office = Office::open().await;
    let claim = office.claim_in(ClaimStatus::Submitted).await;
    let paid = json!({ "status": "PAID", "source": "835" });
    let answer = office
        .biller()
        .post(&path::claim_status(claim.id), &paid)
        .await;
    let problem = refused(&answer, 409);
    assert!(
        answer
            .text()
            .contains("https://openrunic.org/problems/invalid-transition")
    );
    assert_eq!(
        problem.detail,
        "A claim in SUBMITTED cannot move to PAID. It can move to: ACKNOWLEDGED, DENIED, REJECTED."
    );
}

#[tokio::test]
async fn a_claim_is_checked_and_then_submitted() {
    let office = Office::open().await;
    let biller = office.biller();
    let claim = office.claim_in(ClaimStatus::Draft).await;
    // Nobody can submit what nobody has checked.
    let early = just(&biller, &path::submit_claim(claim.id)).await;
    assert_eq!(
        refused(&early, 409).detail,
        "A claim in DRAFT cannot move to SUBMITTED. It can move to: SCRUBBED, VOID."
    );

    let checked = just(&biller, &path::scrub_claim(claim.id)).await;
    says(
        &checked,
        200,
        &json!({ "status": "SCRUBBED", "submittedAt": null, "statusReason": null }),
    );
    let before = Instant::now();
    let step = json!({ "statusReason": "Batch 7", "detail": { "batch": 7 } });
    let answer = biller.post(&path::submit_claim(claim.id), &step).await;
    let submitted: ClaimAnswer = told(&answer, 200);
    assert_eq!(submitted.status, ClaimStatus::Submitted);
    assert_eq!(submitted.status_reason.as_deref(), Some("Batch 7"));
    let at = submitted.submitted_at.unwrap();
    assert!((before..=Instant::now()).contains(&at), "{answer}");
    assert_eq!(
        (submitted.acknowledged_at, submitted.adjudicated_at),
        (None, None)
    );

    let history = history_of(&office, &claim).await;
    assert_eq!((history.page.page_size, history.page.total), (200, 2));
    let [first, second] = &history.data[..] else {
        panic!("{history:?}")
    };
    assert_eq!(
        (first.status, first.source.as_str()),
        (ClaimStatus::Scrubbed, "system")
    );
    assert_eq!(first.detail, None);
    let expected = ClaimHistoryAnswer {
        id: second.id,
        claim_id: claim.id,
        status: ClaimStatus::Submitted,
        occurred_at: at,
        source: "system".to_owned(),
        detail: json!({ "batch": 7 }).as_object().cloned(),
        by_user_id: Some(biller.user),
        created_at: second.created_at,
        updated_at: second.updated_at,
    };
    assert_eq!(second, &expected);
}

#[tokio::test]
async fn each_state_that_has_a_moment_keeps_it() {
    let office = Office::open().await;
    let biller = office.biller();
    let at = "2026-08-10T07:30:00.000Z";
    let decided = |status: &str| (status == "decided").then_some(at);
    for (before, after, moment) in [
        (ClaimStatus::Scrubbed, ClaimStatus::Submitted, "submittedAt"),
        (
            ClaimStatus::Submitted,
            ClaimStatus::Acknowledged,
            "acknowledgedAt",
        ),
        (ClaimStatus::Submitted, ClaimStatus::Denied, "adjudicatedAt"),
        (
            ClaimStatus::Acknowledged,
            ClaimStatus::Paid,
            "adjudicatedAt",
        ),
        (
            ClaimStatus::Acknowledged,
            ClaimStatus::Partial,
            "adjudicatedAt",
        ),
        // Nobody has decided on a claim that could not even be read.
        (ClaimStatus::Submitted, ClaimStatus::Rejected, "none"),
        (ClaimStatus::Denied, ClaimStatus::Rebilled, "none"),
    ] {
        let claim = office.claim_in(before).await;
        let outcome = json!({ "status": after, "occurredAt": at, "source": "277" });
        let answer = biller.post(&path::claim_status(claim.id), &outcome).await;
        for name in ["submittedAt", "acknowledgedAt", "adjudicatedAt"] {
            let expected = decided(if name == moment { "decided" } else { "" });
            says(&answer, 200, &json!({ name: expected }));
        }
        let history = history_of(&office, &claim).await;
        assert_eq!(history.data[0].occurred_at.to_string(), at);
        assert_eq!(history.data[0].source, "277");
    }
}

#[tokio::test]
async fn what_is_known_of_a_claim_stays_when_it_moves() {
    let office = Office::open().await;
    let claim = office.claim_in(ClaimStatus::Submitted).await;
    let reason = json!({ "statusReason": "Sent by post" });
    says(
        &office.biller().patch(&path::claim(claim.id), &reason).await,
        200,
        &reason,
    );
    let address = path::claim_status(claim.id);
    let denied = json!({ "status": "DENIED", "source": "835" });
    says(&office.biller().post(&address, &denied).await, 200, &reason);
    let rebilled = json!({ "status": "REBILLED", "source": "user", "statusReason": "New codes" });
    let answer = office.biller().post(&address, &rebilled).await;
    let answer: ClaimAnswer = told(&answer, 200);
    assert_eq!(answer.status_reason.as_deref(), Some("New codes"));
    // Rebilling does not undo that the payer has decided once.
    assert!(answer.adjudicated_at.is_some());
}

#[tokio::test]
async fn the_history_of_a_claim_begins_with_what_happened_first() {
    let office = Office::open().await;
    let biller = office.biller();
    let claim = office.claim_in(ClaimStatus::Submitted).await;
    let address = path::claim_status(claim.id);
    // What the payer sent arrives in the wrong order.
    let read =
        json!({ "status": "ACKNOWLEDGED", "occurredAt": "2026-08-12T00:00:00Z", "source": "999" });
    says(
        &biller.post(&address, &read).await,
        200,
        &json!({ "status": "ACKNOWLEDGED" }),
    );
    let paid = json!({ "status": "PAID", "occurredAt": "2026-08-11T00:00:00Z", "source": "835" });
    says(
        &biller.post(&address, &paid).await,
        200,
        &json!({ "status": "PAID" }),
    );
    let history = history_of(&office, &claim).await;
    let states: Vec<_> = history.data.iter().map(|entry| entry.status).collect();
    assert_eq!(states, [ClaimStatus::Paid, ClaimStatus::Acknowledged]);
}

#[tokio::test]
async fn a_program_can_say_what_a_payer_answered_and_is_not_taken_for_a_person() {
    let office = Office::open().await;
    let program = office.demo.signed_in(Principal {
        actor: Actor::Service,
        ..office.demo.principal("biller")
    });
    let claim = office.claim_in(ClaimStatus::Submitted).await;
    let read = json!({ "status": "ACKNOWLEDGED", "source": "999" });
    let answer = program.post(&path::claim_status(claim.id), &read).await;
    says(&answer, 200, &json!({ "status": "ACKNOWLEDGED" }));
    assert_eq!(history_of(&office, &claim).await.data[0].by_user_id, None);
}

#[tokio::test]
async fn a_claim_is_submitted_once() {
    let office = Office::open().await;
    let claim = office.claim_in(ClaimStatus::Scrubbed).await;
    let address = path::submit_claim(claim.id);
    let (biller, admin) = (office.biller(), office.demo.signed_in_as("admin"));
    let (one, other) = tokio::join!(just(&biller, &address), just(&admin, &address));
    let mut both = [one.status, other.status];
    both.sort_unstable();
    assert_eq!(both, [200, 409], "{one}\n{other}");
    assert_eq!(history_of(&office, &claim).await.data.len(), 1);
}

#[tokio::test]
async fn an_outcome_says_what_happened_and_who_says_so() {
    let office = Office::open().await;
    let claim = office.claim_in(ClaimStatus::Submitted).await;
    let address = path::claim_status(claim.id);
    let nothing = wrong(&just(&office.biller(), &address).await);
    let [status, source] = &nothing[..] else {
        panic!("{nothing:?}")
    };
    assert!(status.starts_with("status: "), "{status}");
    assert!(source.starts_with("source: "), "{source}");
    for outcome in [
        json!({ "status": "DENIED", "source": "fax" }),
        json!({ "status": "LOST", "source": "user" }),
        json!({ "status": "DENIED", "source": "user", "occurredAt": "yesterday" }),
        json!({ "status": "DENIED", "source": "user", "detail": "no object" }),
    ] {
        let answer = office.biller().post(&address, &outcome).await;
        assert_eq!(wrong(&answer).len(), 1, "{answer}");
    }
    assert_eq!(office.row::<Claim>(claim.id).await, claim);
}

#[tokio::test]
async fn the_lines_of_a_claim_come_in_their_order() {
    let office = Office::open().await;
    let claim = office.claim_in(ClaimStatus::Draft).await;
    for sequence in [3, 1, 2] {
        let line = with(
            office.new_line(sequence, 100),
            json!({ "claimId": claim.id }),
        );
        office.demo.insert::<ClaimLine>(&line).await.unwrap();
    }
    let lines = lines_of(&office, claim.id).await;
    let places: Vec<_> = lines.data.iter().map(|line| line.sequence).collect();
    assert_eq!(places, [1, 2, 3]);
}

/// What was paid, what was taken off, and what is for the patient.
type Settled = [i32; 3];

/// What a payer has decided about a claim, and the amounts of that.
type Decided = (ClaimStatus, Settled);

/// The office, and nobody has billed the visit.
async fn unbilled() -> Office {
    let office = Office::open().await;
    for claim in office.rows::<Claim>("encounterId", office.visit).await {
        office
            .becomes(claim.id, json!({ "status": ClaimStatus::Void }))
            .await;
    }
    office
}

/// A claim over 100 dollars in this state, and what has become of them.
async fn over_100_dollars(
    office: &Office,
    status: ClaimStatus,
    [paid, adjusted, for_patient]: Settled,
    except: Value,
) -> Claim {
    let mut claim = with(
        office.new_claim(),
        json!({
            "status": status,
            "totalChargedCents": 10_000,
            "totalPaidCents": paid,
            "totalAdjustedCents": adjusted,
            "patientResponsibilityCents": for_patient,
        }),
    );
    claim.as_object_mut().unwrap().remove("lines");
    let claim: Claim = office.demo.insert(&with(claim, except)).await.unwrap();
    asks_for(office, claim.id, office.charge).await;
    claim
}

/// The claim asks for this charge as well.
async fn asks_for(office: &Office, claim: Uuid, charge: Uuid) {
    let sequence = office.rows::<ClaimLine>("claimId", claim).await.len() + 1;
    let line = office.new_line(i32::try_from(sequence).unwrap(), 10_000);
    let line = with(line, json!({ "claimId": claim, "chargeItemId": charge }));
    office.demo.insert::<ClaimLine>(&line).await.unwrap();
}

/// What is open on a claim, as it says itself and as the list of claims does.
async fn open_on(office: &Office, claim: Uuid) -> i64 {
    let biller = office.biller();
    let alone: ClaimAnswer = told(&biller.get(&path::claim(claim)).await, 200);
    let all = format!("{}?encounterId={}", path::CLAIMS, office.visit);
    let all: Page<ClaimAnswer> = told(&biller.get(&all).await, 200);
    let in_list = all.data.iter().find(|one| one.id == claim).unwrap();
    assert_eq!(in_list.totals, alone.totals);
    alone.totals.open_cents.unwrap()
}

#[tokio::test]
async fn a_claim_says_what_its_payer_has_still_to_pay() {
    use ClaimStatus::{
        Acknowledged, Denied, Draft, Paid, Partial, Rebilled, Rejected, Scrubbed, Submitted, Void,
    };
    let office = unbilled().await;
    for (status, open) in [
        (Draft, 500),
        (Scrubbed, 500),
        (Submitted, 500),
        (Acknowledged, 500),
        (Rejected, 500),
        (Partial, 500),
        // What a payer does not want to pay is still to be paid while the claim stands.
        (Denied, 2_000),
        (Paid, 0),
        (Rebilled, 0),
        (Void, 0),
    ] {
        let claim = over_100_dollars(&office, status, [6_000, 1_500, 2_000], json!({})).await;
        assert_eq!(open_on(&office, claim.id).await, open, "{status:?}");
    }
    // A payer can also add to what is owed, and that is an adjustment below nothing.
    let more = over_100_dollars(&office, Submitted, [0, -250, 0], json!({})).await;
    assert_eq!(open_on(&office, more.id).await, 10_250);
    // It has paid 20 dollars too much, whatever it says about the patient.
    for for_patient in [0, 500] {
        let settled = [12_000, 0, for_patient];
        let credit = over_100_dollars(&office, Partial, settled, json!({})).await;
        assert_eq!(open_on(&office, credit.id).await, -2_000);
    }
}

#[tokio::test]
async fn a_second_payer_has_open_what_the_first_one_has_left() {
    use ClaimStatus::{Denied, Paid, Partial, Rebilled, Submitted, Void};
    const NOTHING: Settled = [0, 0, 0];
    const LEAVES_20: Settled = [6_000, 2_000, 2_000];
    let cases: [(Decided, Decided, i64); 14] = [
        // Nobody knows what is left before the first one has decided.
        ((Submitted, NOTHING), (Submitted, NOTHING), 0),
        ((Paid, LEAVES_20), (Submitted, NOTHING), 2_000),
        // Nobody has said whose the rest is.
        ((Paid, [6_000, 2_000, 0]), (Submitted, NOTHING), 2_000),
        // It says more about the patient than it has left.
        ((Paid, [6_000, 2_000, 3_000]), (Submitted, NOTHING), 2_000),
        (
            (Partial, [4_000, 3_000, 5_000]),
            (Submitted, NOTHING),
            3_000,
        ),
        // The other 30 dollars are still open on the first claim.
        (
            (Partial, [4_000, 1_000, 2_000]),
            (Submitted, NOTHING),
            2_000,
        ),
        ((Denied, [0, 7_000, 3_000]), (Submitted, NOTHING), 3_000),
        ((Rebilled, LEAVES_20), (Submitted, NOTHING), 2_000),
        // A void claim has left nothing to anybody.
        ((Void, LEAVES_20), (Submitted, NOTHING), 10_000),
        ((Paid, LEAVES_20), (Partial, [1_000, 200, 0]), 800),
        // The second one has taken off once more what the first one had paid and taken off.
        ((Paid, LEAVES_20), (Partial, [1_000, 8_000, 0]), 1_000),
        ((Paid, LEAVES_20), (Denied, [0, 10_000, 0]), 2_000),
        // More than there was to pay.
        ((Paid, LEAVES_20), (Partial, [2_500, 0, 0]), 0),
        ((Paid, LEAVES_20), (Paid, [1_500, 0, 500]), 0),
    ];
    for (first, second, open) in cases {
        let office = unbilled().await;
        let one = over_100_dollars(&office, first.0, first.1, json!({})).await;
        let after = json!({ "secondaryOfId": one.id });
        let other = over_100_dollars(&office, second.0, second.1, after).await;
        let is_open = open_on(&office, other.id).await;
        assert_eq!(is_open, open, "{second:?} after {first:?}");
    }
}

#[tokio::test]
async fn a_third_payer_has_open_what_the_second_one_has_left() {
    use ClaimStatus::{Paid, Submitted};
    // Whether the second one says what the first one had paid and taken off or not.
    for second in [[1_500, 200, 300], [1_500, 8_200, 300]] {
        let office = unbilled().await;
        let nobody = json!({});
        let first = over_100_dollars(&office, Paid, [6_000, 2_000, 2_000], nobody).await;
        let after = json!({ "secondaryOfId": first.id });
        let second = over_100_dollars(&office, Paid, second, after).await;
        let after = json!({ "secondaryOfId": second.id });
        let third = over_100_dollars(&office, Submitted, [0, 0, 0], after).await;
        assert_eq!(open_on(&office, third.id).await, 300);
    }
}

/// A second payer can go by the whole charge. Then what it says that the patient has to pay has in it what the first one had
/// settled, and nobody is asked for that again. What is open on both claims and what the second one has paid never comes to more
/// than the first one has left.
#[tokio::test]
async fn a_third_payer_has_open_no_more_than_the_second_one_was_asked_for() {
    use ClaimStatus::{Denied, Paid, Partial, Rebilled, Submitted};
    let cases: [(Decided, [i64; 2]); 13] = [
        ((Denied, [0, 0, 10_000]), [0, 2_000]),
        ((Denied, [0, 1_000, 9_000]), [1_000, 1_000]),
        ((Denied, [0, 1_500, 500]), [1_500, 500]),
        ((Partial, [500, 0, 9_500]), [0, 1_500]),
        // It allows more than the first one did, so it takes off less.
        ((Partial, [500, 1_000, 8_500]), [0, 1_500]),
        ((Partial, [500, 200, 300]), [1_000, 300]),
        ((Partial, [500, 8_000, 300]), [1_200, 300]),
        // It says more about the patient than it has left. That is no credit.
        ((Partial, [500, 8_000, 3_000]), [0, 1_500]),
        // It has paid more than there was to pay.
        ((Partial, [2_500, 0, 500]), [0, 0]),
        ((Rebilled, [0, 0, 10_000]), [0, 2_000]),
        // Nothing is open on a paid claim. What it says about the patient is left all the same.
        ((Paid, [0, 3_000, 7_000]), [0, 2_000]),
        ((Paid, [500, 6_500, 3_000]), [0, 1_500]),
        ((Paid, [500, 1_500, 0]), [0, 0]),
    ];
    for (second, open) in cases {
        let office = unbilled().await;
        let claim = |status, settled, except| over_100_dollars(&office, status, settled, except);
        let first = claim(Paid, [6_000, 2_000, 2_000], json!({})).await.id;
        let after = json!({ "secondaryOfId": first });
        let after = claim(second.0, second.1, after).await.id;
        let third = json!({ "secondaryOfId": after });
        let third = claim(Submitted, [0, 0, 0], third).await.id;
        let are_open = [open_on(&office, after).await, open_on(&office, third).await];
        assert_eq!(are_open, open, "{second:?}");
    }
}

/// Whatever the second payer answers, no dollar of what the first one has left is asked for twice.
#[tokio::test]
async fn nothing_is_asked_of_two_payers_whatever_the_second_one_says() {
    use ClaimStatus::{Denied, Paid, Partial, Rebilled, Submitted};
    let office = unbilled().await;
    let claim = |status, settled, except| over_100_dollars(&office, status, settled, except);
    let first = claim(Paid, [6_000, 2_000, 2_000], json!({})).await.id;
    let second = json!({ "secondaryOfId": first });
    let second = claim(Partial, [0, 0, 0], second).await.id;
    let third = json!({ "secondaryOfId": second });
    let third = claim(Submitted, [0, 0, 0], third).await.id;
    for status in [Denied, Partial, Rebilled, Paid] {
        for paid in [0, 500, 2_000] {
            for adjusted in [0, 1_500, 5_000, 8_000] {
                for for_patient in [0, 500, 3_000, 10_000] {
                    let says = json!({
                        "status": status,
                        "totalPaidCents": paid,
                        "totalAdjustedCents": adjusted,
                        "patientResponsibilityCents": for_patient,
                    });
                    office.becomes(second, says.clone()).await;
                    let second = open_on(&office, second).await;
                    let third = open_on(&office, third).await;
                    assert!(second >= 0 && third >= 0, "{says}");
                    assert!(paid + second + third <= 2_000, "{says}");
                }
            }
        }
    }
}

#[tokio::test]
async fn the_claim_that_replaces_the_first_one_says_what_is_left() {
    use ClaimStatus::{Paid, Rebilled, Submitted, Void};
    let office = unbilled().await;
    let claim = |status, settled, except| over_100_dollars(&office, status, settled, except);
    let first = claim(Rebilled, [6_000, 2_000, 2_000], json!({})).await.id;
    let second = claim(Submitted, [0, 0, 0], json!({ "secondaryOfId": first })).await;
    // A void claim replaces nothing.
    claim(Void, [0, 0, 9_000], json!({ "priorClaimId": first })).await;
    assert_eq!(open_on(&office, second.id).await, 2_000);
    let corrected = json!({ "priorClaimId": first });
    let corrected = claim(Paid, [7_000, 2_000, 1_000], corrected).await;
    assert_eq!(open_on(&office, second.id).await, 1_000);
    let again = json!({ "priorClaimId": corrected.id });
    claim(Paid, [7_500, 2_000, 500], again).await;
    assert_eq!(open_on(&office, second.id).await, 500);
}

/// Nobody means that, and the list of claims is there all the same.
#[tokio::test]
async fn claims_that_name_each_other_have_an_end() {
    use ClaimStatus::{Paid, Submitted};
    let settled = [6_000, 2_000, 2_000];
    for name in ["secondaryOfId", "priorClaimId"] {
        let office = unbilled().await;
        let claim = |status, settled, except| over_100_dollars(&office, status, settled, except);
        let one = claim(Paid, settled, json!({})).await.id;
        let other = claim(Paid, settled, json!({ name: one })).await.id;
        office.becomes(one, json!({ name: other })).await;
        let after = json!({ "secondaryOfId": one });
        let after = claim(Submitted, [0, 0, 0], after).await.id;
        assert_eq!(open_on(&office, after).await, 2_000, "{name}");
    }
}

#[tokio::test]
async fn a_second_claim_that_was_just_recorded_says_what_is_open() {
    let office = unbilled().await;
    let settled = [6_000, 2_000, 2_000];
    let first = over_100_dollars(&office, ClaimStatus::Paid, settled, json!({})).await;
    let second = with(office.new_claim(), json!({ "secondaryOfId": first.id }));
    let answer = office.biller().post(path::CLAIMS, &second).await;
    let recorded: ClaimAnswer = told(&answer, 201);
    assert_eq!(recorded.totals.charged_cents, 15_700);
    assert_eq!(recorded.totals.open_cents, Some(2_000));
}

/// The claims of two visits are on one list, and what one of them says does not depend on what else is there.
#[tokio::test]
async fn a_claim_about_another_visit_has_left_nothing_to_this_one() {
    use ClaimStatus::{Paid, Submitted};
    let office = unbilled().await;
    let claim = |status, settled, except| over_100_dollars(&office, status, settled, except);
    let first = claim(Paid, [6_000, 2_000, 2_000], json!({})).await.id;
    claim(Submitted, [0, 0, 0], json!({ "secondaryOfId": first })).await;
    let visits = office.every::<Encounter>().await;
    let another = visits.iter().find(|visit| visit.id != office.visit);
    let another = json!({ "secondaryOfId": first, "encounterId": another.unwrap().id });
    let another = claim(Submitted, [0, 0, 0], another).await.id;
    let biller = office.biller();
    let alone: ClaimAnswer = told(&biller.get(&path::claim(another)).await, 200);
    let both: Page<ClaimAnswer> = told(&biller.get(path::CLAIMS).await, 200);
    let both = both.data.into_iter().find(|claim| claim.id == another);
    assert_eq!(both.as_ref(), Some(&alone));
    // Nobody else is asked for what was done on that day.
    assert_eq!(alone.totals.open_cents, Some(10_000));
}

/// Whoever wrote the first claim anew did not say so, and the second one still names the void one.
#[tokio::test]
async fn a_second_payer_waits_for_the_claim_that_was_written_anew() {
    use ClaimStatus::{Paid, Submitted, Void};
    let office = unbilled().await;
    let claim = |status, settled, except| over_100_dollars(&office, status, settled, except);
    let first = claim(Void, [6_000, 2_000, 2_000], json!({})).await.id;
    let second = json!({ "secondaryOfId": first });
    let second = claim(Submitted, [0, 0, 0], second).await.id;
    assert_eq!(open_on(&office, second).await, 10_000);
    let anew = claim(Submitted, [0, 0, 0], json!({})).await.id;
    let open = [open_on(&office, anew).await, open_on(&office, second).await];
    assert_eq!(open, [10_000, 0]);
    let decided = json!({
        "status": Paid,
        "totalPaidCents": 7_000,
        "totalAdjustedCents": 1_500,
        "patientResponsibilityCents": 1_500,
    });
    office.becomes(anew, decided).await;
    let open = [open_on(&office, anew).await, open_on(&office, second).await];
    assert_eq!(open, [0, 1_500]);
}

#[tokio::test]
async fn a_claim_that_names_the_wrong_one_waits_for_the_one_about_the_same_charge() {
    use ClaimStatus::{Paid, Submitted};
    let office = unbilled().await;
    let claim = |status, settled, except| over_100_dollars(&office, status, settled, except);
    let visits = office.every::<Encounter>().await;
    let another = visits.iter().find(|visit| visit.id != office.visit);
    let another = json!({ "encounterId": another.unwrap().id });
    let another = claim(Paid, [6_000, 2_000, 2_000], another).await.id;
    let first = claim(Submitted, [0, 0, 0], json!({})).await.id;
    let second = json!({ "secondaryOfId": another });
    let second = claim(Submitted, [0, 0, 0], second).await.id;
    let open = [
        open_on(&office, first).await,
        open_on(&office, second).await,
    ];
    assert_eq!(open, [10_000, 0]);
}

/// Both name the first claim, and what that one has left is asked for once.
#[tokio::test]
async fn of_two_that_come_after_the_same_claim_the_one_recorded_first_is_asked_first() {
    use ClaimStatus::{Paid, Submitted};
    let office = unbilled().await;
    let claim = |status, settled, except| over_100_dollars(&office, status, settled, except);
    let first = claim(Paid, [6_000, 2_000, 2_000], json!({})).await.id;
    let after = || json!({ "secondaryOfId": first });
    let second = claim(Submitted, [0, 0, 0], after()).await.id;
    let third = claim(Submitted, [0, 0, 0], after()).await.id;
    let open = [
        open_on(&office, second).await,
        open_on(&office, third).await,
    ];
    assert_eq!(open, [2_000, 0]);
    let decided = json!({
        "status": Paid,
        "totalPaidCents": 1_500,
        "patientResponsibilityCents": 500,
    });
    office.becomes(second, decided).await;
    let open = [
        open_on(&office, second).await,
        open_on(&office, third).await,
    ];
    assert_eq!(open, [0, 500]);
}

/// The fee sheet writes a claim like that: it says which one it replaces, and not that it goes to a second payer.
#[tokio::test]
async fn a_corrected_second_claim_has_open_what_the_first_one_has_left() {
    use ClaimStatus::{Draft, Paid, Rebilled, Submitted};
    let office = unbilled().await;
    let claim = |status, settled, except| over_100_dollars(&office, status, settled, except);
    let first = claim(Paid, [6_000, 2_000, 2_000], json!({})).await.id;
    let second = json!({ "secondaryOfId": first });
    let second = claim(Rebilled, [0, 0, 0], second).await.id;
    let third = json!({ "secondaryOfId": second });
    let third = claim(Submitted, [0, 0, 0], third).await.id;
    let corrected = json!({ "priorClaimId": second });
    let corrected = claim(Draft, [0, 0, 0], corrected).await.id;
    let open = [
        open_on(&office, second).await,
        open_on(&office, corrected).await,
        open_on(&office, third).await,
    ];
    assert_eq!(open, [0, 2_000, 0]);
}

/// Nobody has said that one of them goes to a second payer.
#[tokio::test]
async fn two_claims_to_a_first_payer_both_count() {
    use ClaimStatus::{Rebilled, Submitted};
    let office = unbilled().await;
    let claim = |status, settled, except| over_100_dollars(&office, status, settled, except);
    let one = claim(Submitted, [0, 0, 0], json!({})).await.id;
    let other = claim(Rebilled, [0, 0, 0], json!({})).await.id;
    let other = json!({ "priorClaimId": other });
    let other = claim(Submitted, [0, 0, 0], other).await.id;
    let open = [open_on(&office, one).await, open_on(&office, other).await];
    assert_eq!(open, [10_000, 10_000]);
}

#[tokio::test]
async fn two_claims_about_different_charges_do_not_wait_for_each_other() {
    use ClaimStatus::{Denied, Paid, Submitted};
    let office = unbilled().await;
    let claim = |status, settled, except| over_100_dollars(&office, status, settled, except);
    let first = claim(Paid, [6_000, 2_000, 2_000], json!({})).await.id;
    let second = json!({ "secondaryOfId": first });
    let second = claim(Submitted, [0, 0, 0], second).await.id;
    let charge: ChargeItem = office.demo.insert(&office.new_charge()).await.unwrap();
    let mut others = Vec::new();
    for (status, settled, except) in [
        (Denied, [0, 9_000, 1_000], json!({})),
        (Submitted, [0, 0, 0], json!({ "secondaryOfId": first })),
    ] {
        let other = claim(status, settled, except).await.id;
        let practice = office.demo.open().await.unwrap();
        let lines = Filter::default().is("claimId", other);
        let another = json!({ "chargeItemId": charge.id });
        practice
            .update::<ClaimLine>(&lines, &another)
            .await
            .unwrap();
        practice.commit().await.unwrap();
        others.push(other);
    }
    assert_eq!(open_on(&office, second).await, 2_000);
    assert_eq!(open_on(&office, others[0]).await, 9_000);
    assert_eq!(open_on(&office, others[1]).await, 1_000);
    // The last one before it counts, charge by charge: one has left 10 dollars, and the other has not decided yet.
    asks_for(&office, others[1], office.charge).await;
    assert_eq!(open_on(&office, others[1]).await, 1_000);
    assert_eq!(open_on(&office, second).await, 2_000);
}

/// A claim with this state that asks for these charges.
async fn about(
    office: &Office,
    (status, [paid, adjusted, for_patient]): Decided,
    charges: &[(Uuid, i32)],
    except: Value,
) -> Uuid {
    let asks: i32 = charges.iter().map(|(_, cents)| cents).sum();
    let amounts = json!({
        "status": status,
        "totalChargedCents": asks,
        "totalPaidCents": paid,
        "totalAdjustedCents": adjusted,
        "patientResponsibilityCents": for_patient,
    });
    let mut claim = with(with(office.new_claim(), amounts), except);
    claim.as_object_mut().unwrap().remove("lines");
    let claim: Claim = office.demo.insert(&claim).await.unwrap();
    for (sequence, (charge, cents)) in (1..).zip(charges) {
        let asks = json!({ "claimId": claim.id, "chargeItemId": charge });
        let line = with(office.new_line(sequence, *cents), asks);
        office.demo.insert::<ClaimLine>(&line).await.unwrap();
    }
    claim.id
}

/// An office where nobody has billed the visit, and two charges of it: one over 100 dollars and one over 50.
async fn two_charges() -> (Office, [(Uuid, i32); 2]) {
    let office = unbilled().await;
    let another: ChargeItem = office.demo.insert(&office.new_charge()).await.unwrap();
    let charges = [(office.charge, 10_000), (another.id, 5_000)];
    (office, charges)
}

#[tokio::test]
async fn what_only_the_second_payer_is_asked_for_is_open_there() {
    use ClaimStatus::{Paid, Partial, Submitted};
    const NOTHING: Settled = [0, 0, 0];
    let (office, both) = two_charges().await;
    let first = about(&office, (Submitted, NOTHING), &both[..1], json!({})).await;
    let after = json!({ "secondaryOfId": first });
    let second = about(&office, (Submitted, NOTHING), &both, after).await;
    let after = json!({ "secondaryOfId": second });
    let third = about(&office, (Submitted, NOTHING), &both[1..], after).await;
    let open = async || {
        [
            open_on(&office, first).await,
            open_on(&office, second).await,
            open_on(&office, third).await,
        ]
    };
    let decides = async |claim, status, [paid, adjusted, for_patient]: Settled| {
        let decided = json!({
            "status": status,
            "totalPaidCents": paid,
            "totalAdjustedCents": adjusted,
            "patientResponsibilityCents": for_patient,
        });
        office.becomes(claim, decided).await;
    };
    assert_eq!(open().await, [10_000, 5_000, 0]);
    // What the first one has paid too much pays for nothing that it was not asked for.
    decides(first, Paid, [9_000, 2_000, 0]).await;
    assert_eq!(open().await, [0, 5_000, 0]);
    decides(first, Paid, [6_000, 2_000, 2_000]).await;
    assert_eq!(open().await, [0, 7_000, 0]);
    decides(second, Partial, [5_000, 0, 500]).await;
    assert_eq!(open().await, [0, 1_500, 500]);
    // The same when the second one says once more what the first one has paid and taken off.
    decides(second, Partial, [5_000, 8_000, 500]).await;
    assert_eq!(open().await, [0, 1_500, 500]);
    decides(second, Paid, [6_000, 8_300, 700]).await;
    assert_eq!(open().await, [0, 0, 700]);
}

#[tokio::test]
async fn a_second_payer_has_open_what_each_claim_before_has_left() {
    use ClaimStatus::{Paid, Submitted};
    let (office, both) = two_charges().await;
    let one = (Paid, [6_000, 2_000, 2_000]);
    let one = about(&office, one, &both[..1], json!({})).await;
    let other = (Submitted, [0, 0, 0]);
    let other = about(&office, other, &both[1..], json!({})).await;
    let after = json!({ "secondaryOfId": one });
    let second = about(&office, (Submitted, [0, 0, 0]), &both, after).await;
    let open = [
        open_on(&office, other).await,
        open_on(&office, second).await,
    ];
    assert_eq!(open, [5_000, 2_000]);
    let decided = json!({
        "status": Paid,
        "totalPaidCents": 4_000,
        "patientResponsibilityCents": 1_000,
    });
    office.becomes(other, decided).await;
    let open = [
        open_on(&office, other).await,
        open_on(&office, second).await,
    ];
    assert_eq!(open, [0, 3_000]);
}

/// The first one has left 130 dollars of both charges. Nobody is asked for more than the charge, or for the same twice.
#[tokio::test]
async fn what_a_claim_has_left_is_open_once_when_two_come_after_it() {
    use ClaimStatus::{Paid, Submitted};
    let (office, both) = two_charges().await;
    let first = (Paid, [1_000, 1_000, 13_000]);
    let first = about(&office, first, &both, json!({})).await;
    let waits = (Submitted, [0, 0, 0]);
    let after = || json!({ "secondaryOfId": first });
    let one = about(&office, waits, &both[..1], after()).await;
    let other = about(&office, waits, &both[1..], after()).await;
    let open = [open_on(&office, one).await, open_on(&office, other).await];
    assert_eq!(open, [10_000, 3_000]);
}

/// What the one does not ask for is left for the other, also when its lines come to more.
#[tokio::test]
async fn a_claim_takes_no_more_of_what_is_left_than_it_asks_for() {
    use ClaimStatus::{Paid, Submitted};
    let (office, both) = two_charges().await;
    let first = (Paid, [1_000, 1_000, 13_000]);
    let first = about(&office, first, &both, json!({})).await;
    let waits = (Submitted, [0, 0, 0]);
    let less = json!({ "secondaryOfId": first, "totalChargedCents": 5_000 });
    let one = about(&office, waits, &both[..1], less).await;
    let after = json!({ "secondaryOfId": first });
    let other = about(&office, waits, &both[1..], after).await;
    let open = [open_on(&office, one).await, open_on(&office, other).await];
    assert_eq!(open, [5_000, 5_000]);
}

/// All of them are about the same charge, and the first one has left 40 dollars of it. Whatever the second one asks for and its
/// payer says, those 40 dollars are somewhere, and nowhere twice.
#[tokio::test]
async fn what_a_claim_does_not_ask_for_is_left_for_the_ones_after_it() {
    use ClaimStatus::{Denied, Paid, Partial, Submitted};
    let office = unbilled().await;
    let charge = [(office.charge, 10_000)];
    let first = (Paid, [4_000, 2_000, 4_000]);
    let first = about(&office, first, &charge, json!({})).await;
    let waits = (Submitted, [0, 0, 0]);
    let less = |cents| json!({ "secondaryOfId": first, "totalChargedCents": cents });
    let second = about(&office, waits, &charge, less(3_000)).await;
    let third = about(&office, waits, &charge, less(500)).await;
    let last = about(&office, waits, &charge, less(10_000)).await;
    let open = async || {
        [
            open_on(&office, second).await,
            open_on(&office, third).await,
            open_on(&office, last).await,
        ]
    };
    assert_eq!(open().await, [3_000, 500, 500]);
    for (asks, status, [paid, adjusted, for_patient], expected) in [
        (3_000, Paid, [1_500, 500, 1_000], [0, 500, 1_500]),
        (3_000, Partial, [1_000, 0, 500], [1_500, 500, 1_000]),
        (3_000, Denied, [0, 0, 3_000], [0, 500, 3_500]),
        (0, Submitted, [0, 0, 0], [0, 500, 3_500]),
        (4_000, Submitted, [0, 0, 0], [4_000, 0, 0]),
        (4_000, Paid, [0, 0, 4_000], [0, 500, 3_500]),
    ] {
        let decided = json!({
            "status": status,
            "totalChargedCents": asks,
            "totalPaidCents": paid,
            "totalAdjustedCents": adjusted,
            "patientResponsibilityCents": for_patient,
        });
        office.becomes(second, decided.clone()).await;
        let open = open().await;
        assert_eq!(open, expected, "{decided}");
        let settled = i64::from(paid + adjusted);
        assert_eq!(open.iter().sum::<i64>() + settled, 4_000, "{decided}");
    }
}

/// The first one has paid 10 of 100 dollars, and the second one says what it has done with the other 90. Only when that comes to
/// more does it have in it what the first one has paid.
#[tokio::test]
async fn what_a_second_payer_has_paid_is_not_taken_for_what_the_first_one_has() {
    use ClaimStatus::{Paid, Partial, Submitted};
    let office = unbilled().await;
    let charge = [(office.charge, 10_000)];
    let first = about(&office, (Paid, [1_000, 0, 9_000]), &charge, json!({})).await;
    let after = || json!({ "secondaryOfId": first });
    let waits = (Submitted, [0, 0, 0]);
    let second = about(&office, waits, &charge, after()).await;
    let third = about(&office, waits, &charge, after()).await;
    for (status, [paid, adjusted, for_patient], expected) in [
        (Partial, [8_000, 0, 0], [1_000, 0]),
        (Partial, [8_000, 0, 500], [500, 500]),
        (Partial, [6_000, 1_500, 500], [1_000, 500]),
        (Paid, [7_000, 1_500, 500], [0, 500]),
        // The 10 dollars of the first one are in what it has taken off.
        (Partial, [7_000, 1_000, 1_500], [500, 1_500]),
        (Paid, [8_000, 1_000, 1_000], [0, 1_000]),
    ] {
        let decided = json!({
            "status": status,
            "totalPaidCents": paid,
            "totalAdjustedCents": adjusted,
            "patientResponsibilityCents": for_patient,
        });
        office.becomes(second, decided.clone()).await;
        let open = [
            open_on(&office, second).await,
            open_on(&office, third).await,
        ];
        assert_eq!(open, expected, "{decided}");
    }
}

/// The first one was asked for one charge and has left 40 dollars of it. The second one asks for another charge as well, and for
/// less than its lines come to. What is left of that one is open for whoever asks for it, and not with the first charge.
#[tokio::test]
async fn what_is_left_of_a_new_charge_is_not_asked_for_with_an_older_one() {
    use ClaimStatus::{Paid, Submitted};
    const WAITS: Decided = (Submitted, [0, 0, 0]);
    let (office, both) = two_charges().await;
    let first = (Paid, [4_000, 2_000, 4_000]);
    let first = about(&office, first, &both[..1], json!({})).await;
    let after = || json!({ "secondaryOfId": first });
    let second = about(&office, WAITS, &both, after()).await;
    let older = about(&office, WAITS, &both[..1], after()).await;
    let newer = about(&office, WAITS, &both[1..], after()).await;
    for (asks, (status, [paid, adjusted, for_patient]), expected) in [
        (3_000, WAITS, [3_000, 4_000, 0]),
        (3_000, (Paid, [0, 0, 3_000]), [0, 4_000, 3_000]),
        (7_000, WAITS, [7_000, 2_000, 0]),
        (7_000, (Paid, [0, 0, 7_000]), [0, 4_000, 5_000]),
        (7_000, (Paid, [1_000, 0, 6_000]), [0, 4_000, 4_000]),
        (15_000, (Paid, [0, 0, 9_000]), [0, 4_000, 5_000]),
    ] {
        let decided = json!({
            "status": status,
            "totalChargedCents": asks,
            "totalPaidCents": paid,
            "totalAdjustedCents": adjusted,
            "patientResponsibilityCents": for_patient,
        });
        office.becomes(second, decided.clone()).await;
        let open = [
            open_on(&office, second).await,
            open_on(&office, older).await,
            open_on(&office, newer).await,
        ];
        assert_eq!(open, expected, "{decided}");
    }
}

/// Nobody has said of which charge the 40 dollars are that the first one has left, or the 10 of the second one. They can be
/// about the charge that the third one asks for.
#[tokio::test]
async fn what_can_be_about_a_charge_is_open_for_whoever_asks_for_it() {
    use ClaimStatus::{Paid, Submitted};
    let (office, both) = two_charges().await;
    let first = (Paid, [6_000, 5_000, 4_000]);
    let first = about(&office, first, &both, json!({})).await;
    let after = || json!({ "secondaryOfId": first });
    about(&office, (Paid, [2_000, 1_000, 1_000]), &both, after()).await;
    let waits = (Submitted, [0, 0, 0]);
    let small = about(&office, waits, &both[1..], after()).await;
    let large = about(&office, waits, &both[..1], after()).await;
    let open = [open_on(&office, small).await, open_on(&office, large).await];
    assert_eq!(open, [1_000, 0]);
}

/// The second one asks for the large charge only, so the 40 dollars that it has left are about that one. The third one asks for
/// both and has left them as well, and they are still about that one.
#[tokio::test]
async fn what_one_claim_after_the_other_has_left_stays_about_its_charge() {
    use ClaimStatus::{Paid, Submitted};
    let (office, both) = two_charges().await;
    let first = (Paid, [6_000, 5_000, 4_000]);
    let first = about(&office, first, &both, json!({})).await;
    let after = || json!({ "secondaryOfId": first });
    let leaves_all = (Paid, [0, 0, 4_000]);
    about(&office, leaves_all, &both[..1], after()).await;
    about(&office, leaves_all, &both, after()).await;
    let waits = (Submitted, [0, 0, 0]);
    let small = about(&office, waits, &both[1..], after()).await;
    let large = about(&office, waits, &both[..1], after()).await;
    let open = [open_on(&office, small).await, open_on(&office, large).await];
    assert_eq!(open, [0, 4_000]);
}

/// The first one was asked for 20 dollars of a charge over 50, and nobody has paid anything. No more than those 20 are open for
/// whoever asks for that charge, also when two claims before can have left them.
#[tokio::test]
async fn no_more_of_a_charge_is_open_than_was_asked_for_at_first() {
    use ClaimStatus::{Paid, Submitted};
    let (office, both) = two_charges().await;
    let less = json!({ "totalChargedCents": 2_000 });
    let first = about(&office, (Paid, [0, 0, 2_000]), &both[1..], less).await;
    let after = json!({ "secondaryOfId": first });
    about(&office, (Paid, [0, 0, 12_000]), &both, after.clone()).await;
    let less = json!({ "secondaryOfId": first, "totalChargedCents": 6_000 });
    about(&office, (Paid, [0, 0, 6_000]), &both, less).await;
    let small = about(&office, (Submitted, [0, 0, 0]), &both[1..], after).await;
    assert_eq!(open_on(&office, small).await, 2_000);
}

/// The first one has left everything, and the second one most of it. The third one has paid one of the two charges, and what is
/// left is about the other one.
#[tokio::test]
async fn what_was_paid_of_a_charge_is_not_asked_for_again() {
    use ClaimStatus::{Paid, Submitted};
    let (office, both) = two_charges().await;
    let first = (Paid, [0, 0, 15_000]);
    let first = about(&office, first, &both, json!({})).await;
    let after = || json!({ "secondaryOfId": first });
    let most = json!({ "secondaryOfId": first, "totalChargedCents": 12_000 });
    about(&office, (Paid, [0, 0, 12_000]), &both, most).await;
    about(&office, (Paid, [10_000, 0, 0]), &both[..1], after()).await;
    let waits = (Submitted, [0, 0, 0]);
    let paid = about(&office, waits, &both[..1], after()).await;
    let other = about(&office, waits, &both[1..], after()).await;
    let open = [open_on(&office, paid).await, open_on(&office, other).await];
    assert_eq!(open, [0, 5_000]);
}

/// The one and the other before have left 120 dollars of a charge, and this claim asks for 20 of it. It gets no more of that
/// when there is less than it asks for of another charge.
#[tokio::test]
async fn a_claim_gets_no_more_of_a_charge_than_it_asks_for() {
    use ClaimStatus::{Paid, Submitted};
    let (office, [large, small]) = two_charges().await;
    let first = (Paid, [0, 0, 10_000]);
    let first = about(&office, first, &[large], json!({})).await;
    about(&office, (Paid, [4_000, 0, 1_000]), &[small], json!({})).await;
    let after = json!({ "secondaryOfId": first, "totalChargedCents": 3_000 });
    about(&office, (Paid, [0, 0, 3_000]), &[large], after).await;
    let some = [(large.0, 2_000), small];
    let after = json!({ "secondaryOfId": first });
    let last = about(&office, (Submitted, [0, 0, 0]), &some, after).await;
    assert_eq!(open_on(&office, last).await, 2_000 + 1_000);
}

/// The first claim was denied, and somebody wrote another one without a word about the first. What the payer of that one has left
/// is open for the next, and not what the first one had left as well.
#[tokio::test]
async fn a_second_payer_has_open_what_the_newest_claim_to_a_first_one_has_left() {
    use ClaimStatus::{Denied, Paid, Submitted};
    let office = unbilled().await;
    let charge = [(office.charge, 10_000)];
    about(&office, (Denied, [0, 0, 10_000]), &charge, json!({})).await;
    let newer = (Paid, [6_000, 2_000, 2_000]);
    let newer = about(&office, newer, &charge, json!({})).await;
    let after = json!({ "secondaryOfId": newer });
    let second = about(&office, (Submitted, [0, 0, 0]), &charge, after).await;
    assert_eq!(open_on(&office, second).await, 2_000);

    // The newer one is about another charge as well.
    let (office, both) = two_charges().await;
    about(&office, (Denied, [0, 0, 10_000]), &both[..1], json!({})).await;
    let newer = about(&office, (Paid, [10_000, 3_000, 2_000]), &both, json!({})).await;
    let after = json!({ "secondaryOfId": newer });
    let second = about(&office, (Submitted, [0, 0, 0]), &both, after).await;
    assert_eq!(open_on(&office, second).await, 2_000);
}

/// The second one takes 50 of the 130 dollars that the first one has left. Of the other 80 no more than 50 can be about its own
/// charge, and the rest waits for somebody who asks for the other one.
#[tokio::test]
async fn what_is_left_of_one_charge_is_not_asked_for_with_another() {
    use ClaimStatus::{Paid, Submitted};
    let (office, both) = two_charges().await;
    let first = (Paid, [1_000, 1_000, 13_000]);
    let first = about(&office, first, &both, json!({})).await;
    let waits = (Submitted, [0, 0, 0]);
    let after = |cents| json!({ "secondaryOfId": first, "totalChargedCents": cents });
    let second = about(&office, waits, &both[..1], after(5_000)).await;
    let third = about(&office, waits, &both[..1], after(10_000)).await;
    let other = about(&office, waits, &both[1..], after(5_000)).await;
    let open = async || {
        [
            open_on(&office, second).await,
            open_on(&office, third).await,
            open_on(&office, other).await,
        ]
    };
    assert_eq!(open().await, [5_000, 5_000, 3_000]);
    office
        .becomes(second, json!({ "totalChargedCents": 10_000 }))
        .await;
    assert_eq!(open().await, [10_000, 0, 3_000]);
    // What the second one has left is there for the third, and the 30 dollars of the other charge still are for the other.
    let decided = json!({
        "status": Paid,
        "totalPaidCents": 4_000,
        "patientResponsibilityCents": 6_000,
    });
    office.becomes(second, decided).await;
    assert_eq!(open().await, [0, 6_000, 3_000]);
}

/// Two claims from before there were lines. Nobody can say that they are about the same charge, so both count in full.
#[tokio::test]
async fn what_no_line_of_a_claim_says_is_open_in_full() {
    let office = unbilled().await;
    let waits = (ClaimStatus::Submitted, [0, 0, 0]);
    let asks = json!({ "totalChargedCents": 10_000 });
    let first = about(&office, waits, &[], asks.clone()).await;
    let after = with(asks, json!({ "secondaryOfId": first }));
    let second = about(&office, waits, &[], after).await;
    let open = [
        open_on(&office, first).await,
        open_on(&office, second).await,
    ];
    assert_eq!(open, [10_000, 10_000]);
}

/// Its lines come to more than it asks for. What nobody else was asked for comes first, and then what the first one has left. The
/// rest of that is there for the one after it.
#[tokio::test]
async fn a_charge_that_is_new_counts_in_full_also_when_a_claim_asks_for_less() {
    use ClaimStatus::{Paid, Submitted};
    let (office, both) = two_charges().await;
    let first = (Paid, [4_000, 2_000, 4_000]);
    let first = about(&office, first, &both[..1], json!({})).await;
    let waits = (Submitted, [0, 0, 0]);
    let after = json!({ "secondaryOfId": first });
    let second = about(&office, waits, &both, after.clone()).await;
    let third = about(&office, waits, &both[..1], after).await;
    for (asks, expected) in [
        (15_000, [9_000, 0]),
        (10_000, [9_000, 0]),
        (8_000, [8_000, 1_000]),
        (3_000, [3_000, 4_000]),
        (16_000, [10_000, 0]),
    ] {
        let asks = json!({ "totalChargedCents": asks });
        office.becomes(second, asks.clone()).await;
        let open = [
            open_on(&office, second).await,
            open_on(&office, third).await,
        ];
        assert_eq!(open, expected, "{asks}");
    }
}

/// It comes after two claims that have each left something, and another one comes after the second of those as well.
#[tokio::test]
async fn a_claim_takes_from_each_one_before_what_it_asks_for_of_those_charges() {
    use ClaimStatus::{Paid, Submitted};
    let (office, [large, small]) = two_charges().await;
    let another: ChargeItem = office.demo.insert(&office.new_charge()).await.unwrap();
    let another = (another.id, 4_000);
    let leaves_20 = (Paid, [1_000, 1_000, 2_000]);
    about(&office, leaves_20, &[another], json!({})).await;
    let leaves_130 = (Paid, [1_000, 1_000, 13_000]);
    let before = about(&office, leaves_130, &[large, small], json!({})).await;
    let waits = (Submitted, [0, 0, 0]);
    let after = || json!({ "secondaryOfId": before });
    let one = about(&office, waits, &[large, another], after()).await;
    let other = about(&office, waits, &[small], after()).await;
    let open = async || [open_on(&office, one).await, open_on(&office, other).await];
    assert_eq!(open().await, [10_000 + 2_000, 3_000]);
    // It asks for 105 dollars now, and 20 of those are from the first one.
    let less = json!({ "totalChargedCents": 10_500 });
    office.becomes(one, less).await;
    assert_eq!(open().await, [10_500, 13_000 - 8_500]);
}

/// It depends on the charges, and not on which claim names another one. The fee sheet writes a corrected claim without that.
#[tokio::test]
async fn a_claim_says_whether_what_is_open_on_it_was_worked_out() {
    use ClaimStatus::{Draft, Paid, Rebilled, Submitted};
    const NOTHING: Settled = [0, 0, 0];
    let (office, both) = two_charges().await;
    let first = (Paid, [6_000, 2_000, 2_000]);
    let first = about(&office, first, &both[..1], json!({})).await;
    let after = |claim: Uuid| json!({ "secondaryOfId": claim });
    let alone = about(&office, (Submitted, NOTHING), &both[1..], after(first)).await;
    let second = about(&office, (Rebilled, NOTHING), &both[..1], after(first)).await;
    let corrected = json!({ "priorClaimId": second });
    let corrected = about(&office, (Draft, NOTHING), &both[..1], corrected).await;
    let third = about(&office, (Submitted, NOTHING), &both[..1], after(corrected)).await;
    let biller = office.biller();
    for (claim, open, is_worked_out) in [
        (first, 0, false),
        // No other payer was asked for this charge.
        (alone, 5_000, false),
        (second, 0, false),
        (corrected, 2_000, true),
        // Nothing is left for it yet.
        (third, 0, false),
    ] {
        let says = biller.get(&path::claim(claim)).await;
        let totals = says.json::<Value>().unwrap()["totals"].clone();
        let said = is_worked_out.then_some(json!(true));
        assert_eq!(totals["openCents"], open);
        assert_eq!(totals.get("openIsWorkedOut"), said.as_ref());
    }
}

/// The pages mark a claim before they write another one in its place. A program may not have done so.
#[tokio::test]
async fn a_claim_that_another_one_replaces_has_nothing_open() {
    use ClaimStatus::{Denied, Submitted, Void};
    let office = unbilled().await;
    let claim = |status, settled, except| over_100_dollars(&office, status, settled, except);
    let denied = claim(Denied, [0, 10_000, 0], json!({})).await.id;
    assert_eq!(open_on(&office, denied).await, 10_000);
    let again = json!({ "priorClaimId": denied });
    let again = claim(Submitted, [0, 0, 0], again).await.id;
    let open = [
        open_on(&office, denied).await,
        open_on(&office, again).await,
    ];
    assert_eq!(open, [0, 10_000]);
    office.becomes(again, json!({ "status": Void })).await;
    let open = [
        open_on(&office, denied).await,
        open_on(&office, again).await,
    ];
    assert_eq!(open, [10_000, 0]);
}

/// An API of the version before does not say what is open.
#[test]
fn a_claim_counts_by_itself_when_nobody_says_what_is_open() {
    let mut totals = json!({
        "chargedCents": 10_000,
        "paidCents": 6_000,
        "adjustedCents": 1_500,
        "patientResponsibilityCents": 2_000,
    });
    let open = |totals: &Value| {
        let totals: ClaimTotals = serde_json::from_value(totals.clone()).unwrap();
        totals.open()
    };
    assert_eq!(open(&totals), 500);
    totals["openCents"] = json!(0);
    assert_eq!(open(&totals), 0);
}
