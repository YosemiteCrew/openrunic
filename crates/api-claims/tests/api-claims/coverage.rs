//! Who insures whom, and what follows from it for a day.

use openrunic_api_claims::{
    coverage::{CoverageAnswer, Determination, EligibilityAnswer},
    path,
};
use openrunic_api_core::Page;
use openrunic_database::tables::registration::{Coverage, CoverageRank, CoverageStatus, Patient};
use openrunic_schema::Instant;
use serde_json::{Value, json};

use crate::support::{Office, changes_only, just, listed, refused, says, told, with, wrong};

/// Everything there is to say about a policy.
fn everything() -> Value {
    json!({
        "rank": "SECONDARY",
        "status": "DRAFT",
        "memberId": "MEM-2",
        "groupNumber": "GRP-89",
        "planName": "Placeholder Basic",
        "subscriberRelationshipCode": "spouse",
        "subscriberGivenName": "Testar",
        "subscriberFamilyName": "Patientsson",
        "subscriberBirthDate": "1994-03-02",
        "effectiveFrom": "2026-02-01",
        "effectiveTo": "2026-11-30",
        "copayCents": 3_000,
        "deductibleCents": 100_000,
        "acceptAssignment": false,
    })
}

#[tokio::test]
async fn a_policy_gets_the_usual_where_nothing_is_said() {
    let office = Office::open().await;
    let answer = office
        .biller()
        .post(path::COVERAGE, &office.new_coverage())
        .await;
    let recorded: CoverageAnswer = told(&answer, 201);
    assert_eq!(answer.header("location"), path::coverage(recorded.id));
    assert_eq!(recorded.rank, CoverageRank::Primary);
    assert_eq!(recorded.status, CoverageStatus::Active);
    assert_eq!(recorded.subscriber.relationship_code, "self");
    assert!(recorded.accept_assignment);
    assert_eq!(recorded.group_number, None);
    assert_eq!(recorded.effective_from, None);
    assert_eq!(recorded.copay_cents, None);

    let read = office.biller().get(&path::coverage(recorded.id)).await;
    assert_eq!(told::<CoverageAnswer>(&read, 200), recorded);
}

#[tokio::test]
async fn everything_that_is_said_about_a_policy_is_kept() {
    let office = Office::open().await;
    let biller = office.biller();
    let recorded = biller
        .post(path::COVERAGE, &with(office.new_coverage(), everything()))
        .await;
    let changed = biller
        .patch(&path::coverage(office.coverage), &everything())
        .await;
    let mut kept = everything();
    let fields = kept.as_object_mut().unwrap();
    let subscriber = json!({
        "relationshipCode": fields.remove("subscriberRelationshipCode"),
        "givenName": fields.remove("subscriberGivenName"),
        "familyName": fields.remove("subscriberFamilyName"),
        "birthDate": fields.remove("subscriberBirthDate"),
    });
    let kept = with(
        kept,
        json!({ "subscriber": subscriber, "patientId": office.patient }),
    );
    says(&recorded, 201, &kept);
    says(&changed, 200, &kept);
}

#[tokio::test]
async fn a_policy_stays_as_it_is_where_a_change_says_nothing() {
    let office = Office::open().await;
    let policy = path::coverage(office.coverage);
    changes_only(
        &office.biller(),
        &policy,
        json!({ "planName": "Placeholder Plus" }),
    )
    .await;
    changes_only(
        &office.biller(),
        &policy,
        json!({ "groupNumber": "GRP-90" }),
    )
    .await;
}

#[tokio::test]
async fn whose_policy_it_is_does_not_change() {
    let office = Office::open().await;
    for change in [
        json!({ "patientId": office.patient }),
        json!({ "payerId": office.payer }),
    ] {
        let answer = office
            .biller()
            .patch(&path::coverage(office.coverage), &change)
            .await;
        let [issue] = &wrong(&answer)[..] else {
            panic!("{answer}")
        };
        assert!(issue.contains("Unrecognized key"), "{issue}");
    }
}

#[tokio::test]
async fn the_policies_of_a_patient_come_in_the_order_they_are_billed() {
    let office = Office::open().await;
    let another = |rank: &str, from: Option<&str>| {
        with(
            office.new_coverage(),
            json!({ "rank": rank, "effectiveFrom": from }),
        )
    };
    let third: Coverage = office
        .demo
        .insert(&another("TERTIARY", None))
        .await
        .unwrap();
    let second: Coverage = office
        .demo
        .insert(&another("SECONDARY", Some("2025-01-01")))
        .await
        .unwrap();
    let first = office.coverage;

    let biller = office.biller();
    let hers = async |more: &str| {
        let address = format!("{}?patientId={}{more}", path::COVERAGE, office.patient);
        biller.get(&address).await
    };
    assert_eq!(listed(&hers("").await), [first, second.id, third.id]);
    assert_eq!(
        listed(&hers("&order=desc").await),
        [third.id, second.id, first]
    );
    // The one that does not say when it began comes last.
    assert_eq!(
        listed(&hers("&sort=effectiveFrom").await),
        [second.id, first, third.id]
    );
    assert_eq!(
        listed(&hers("&sort=createdAt").await),
        [first, third.id, second.id]
    );

    let page: Page<CoverageAnswer> = told(&hers("&pageSize=2&page=2").await, 200);
    assert_eq!(
        page.data.iter().map(|policy| policy.id).collect::<Vec<_>>(),
        [third.id]
    );
    assert_eq!((page.page.page, page.page.page_size), (2, 2));
    assert_eq!((page.page.total, page.page.total_pages), (3, 2));
}

#[tokio::test]
async fn policies_are_found_by_patient_payer_rank_and_state() {
    let office = Office::open().await;
    let other = office
        .demo
        .id_of::<Patient>("mrn", "OR-100483")
        .await
        .unwrap();
    let odd = json!({
        "patientId": other,
        "payerId": office.payer,
        "rank": "SECONDARY",
        "status": "CANCELLED",
        "memberId": "MEM-3",
    });
    let odd: Coverage = office.demo.insert(&odd).await.unwrap();
    let biller = office.biller();
    let found =
        async |query: String| listed(&biller.get(&format!("{}?{query}", path::COVERAGE)).await);
    assert_eq!(
        found(format!("patientId={}", office.patient)).await,
        [office.coverage]
    );
    assert_eq!(found("rank=SECONDARY".to_owned()).await, [odd.id]);
    assert_eq!(found("status=CANCELLED".to_owned()).await, [odd.id]);
    assert_eq!(
        found(format!("patientId={other}&payerId={}", office.payer)).await,
        [odd.id]
    );
    let nobody = found(format!("status=CANCELLED&payerId={}", office.other_payer)).await;
    assert!(nobody.is_empty(), "{nobody:?}");
}

#[tokio::test]
async fn a_policy_does_not_end_before_it_begins() {
    let office = Office::open().await;
    let biller = office.biller();
    let policy = path::coverage(office.coverage);
    let backwards = json!({ "effectiveFrom": "2026-06-01", "effectiveTo": "2026-05-31" });
    let refusal = ["effectiveTo: effectiveTo must not precede effectiveFrom"];
    let new = with(office.new_coverage(), backwards.clone());
    assert_eq!(wrong(&biller.post(path::COVERAGE, &new).await), refusal);
    assert_eq!(wrong(&biller.patch(&policy, &backwards).await), refusal);

    // It began on the first of January, and each end can also be moved alone.
    let ends = async |change: Value| biller.patch(&policy, &change).await;
    assert_eq!(
        wrong(&ends(json!({ "effectiveTo": "2025-12-31" })).await),
        refusal
    );
    says(
        &ends(json!({ "effectiveTo": "2026-01-01" })).await,
        200,
        &json!({ "effectiveFrom": "2026-01-01", "effectiveTo": "2026-01-01" }),
    );
    assert_eq!(
        wrong(&ends(json!({ "effectiveFrom": "2026-01-02" })).await),
        refusal
    );
    says(
        &ends(json!({ "effectiveFrom": "2025-06-01" })).await,
        200,
        &json!({ "effectiveFrom": "2025-06-01", "effectiveTo": "2026-01-01" }),
    );
}

#[tokio::test]
async fn a_policy_with_impossible_dates_can_still_be_marked_as_a_mistake() {
    let office = Office::open().await;
    let mistake = json!({ "effectiveFrom": "2026-06-01", "effectiveTo": "2026-01-01" });
    let mistake = with(office.new_coverage(), mistake);
    let mistake: Coverage = office.demo.insert(&mistake).await.unwrap();
    let marked = json!({ "status": "ENTERED_IN_ERROR" });
    let answer = office
        .biller()
        .patch(&path::coverage(mistake.id), &marked)
        .await;
    says(&answer, 200, &marked);
}

#[tokio::test]
async fn whether_a_day_is_covered_follows_from_what_is_known_of_the_policy() {
    let office = Office::open().await;
    let biller = office.biller();
    let year = json!({ "effectiveFrom": "2026-01-01", "effectiveTo": "2026-12-31" });
    let state = |status: &str| with(year.clone(), json!({ "status": status }));
    let cancelled = "The coverage is cancelled.";
    let unverified = "The coverage has not been verified.";
    let too_early = "The service date precedes the policy effective date.";
    let too_late = "The service date falls after the policy end date.";
    for (policy, day, against) in [
        (json!({}), "2019-01-01", vec![]),
        (year.clone(), "2026-01-01", vec![]),
        (year.clone(), "2026-12-31", vec![]),
        (year.clone(), "2025-12-31", vec![too_early]),
        (year.clone(), "2027-01-01", vec![too_late]),
        (state("CANCELLED"), "2026-06-15", vec![cancelled]),
        (state("DRAFT"), "2026-06-15", vec![unverified]),
        (state("CANCELLED"), "2027-06-15", vec![cancelled, too_late]),
        (state("DRAFT"), "2025-06-15", vec![unverified, too_early]),
    ] {
        let row: Coverage = office
            .demo
            .insert(&with(office.new_coverage(), policy.clone()))
            .await
            .unwrap();
        let question = json!({ "serviceDate": day });
        let answer = biller.post(&path::eligibility(row.id), &question).await;
        let answer: EligibilityAnswer = told(&answer, 200);
        assert_eq!(answer.reasons, against, "{policy} on {day}");
        assert_eq!(answer.eligible, against.is_empty(), "{policy} on {day}");
    }
}

#[tokio::test]
async fn an_answer_about_a_day_says_that_nobody_asked_the_payer() {
    let office = Office::open().await;
    let policy: Coverage = office.row(office.coverage).await;
    let before = Instant::now();
    let question = json!({ "serviceDate": "2026-06-15" });
    let answer = office
        .biller()
        .post(&path::eligibility(policy.id), &question)
        .await;
    let answer: EligibilityAnswer = told(&answer, 200);
    assert_eq!(answer.determination, Determination::Local);
    assert!(
        (before..=Instant::now()).contains(&answer.determined_at),
        "{answer:?}"
    );
    let expected = EligibilityAnswer {
        coverage_id: policy.id,
        patient_id: office.patient,
        payer_id: office.payer,
        service_date: "2026-06-15".parse().unwrap(),
        eligible: true,
        rank: policy.rank,
        status: policy.status,
        plan_name: policy.plan_name,
        member_id: policy.member_id,
        copay_cents: Some(2_500),
        deductible_cents: policy.deductible_cents,
        reasons: Vec::new(),
        determination: Determination::Local,
        determined_at: answer.determined_at,
    };
    assert_eq!(answer, expected);
}

#[tokio::test]
async fn a_policy_that_never_was_is_not_answered_about() {
    let office = Office::open().await;
    let mistake = with(
        office.new_coverage(),
        json!({ "status": "ENTERED_IN_ERROR" }),
    );
    let mistake: Coverage = office.demo.insert(&mistake).await.unwrap();
    let question = json!({ "serviceDate": "2026-06-15" });
    let answer = office
        .biller()
        .post(&path::eligibility(mistake.id), &question)
        .await;
    let problem = refused(&answer, 409);
    assert!(
        answer
            .text()
            .contains("https://openrunic.org/problems/invalid-transition")
    );
    assert_eq!(
        problem.detail,
        "A coverage record in ENTERED_IN_ERROR cannot move to DETERMINED. It can move to: nothing."
    );
}

#[tokio::test]
async fn whoever_asks_about_no_day_is_told_that_it_is_missing() {
    let office = Office::open().await;
    let policy = path::eligibility(office.coverage);
    for answer in [
        just(&office.biller(), &policy).await,
        office.biller().post(&policy, &json!({})).await,
    ] {
        let [issue] = &wrong(&answer)[..] else {
            panic!("{answer}")
        };
        assert!(issue.starts_with("serviceDate: "), "{issue}");
    }
}
