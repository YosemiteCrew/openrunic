use super::{Step, in_order, place, verdict};
use openrunic_api_claims::coverage::{CoverageAnswer, EligibilityAnswer};
use openrunic_database::tables::registration::CoverageRank;
use openrunic_i18n::Language;
use serde_json::json;
use uuid::Uuid;

#[test]
fn an_answer_is_a_word_with_its_colour() {
    let coverage = json!({
        "id": Uuid::from_u128(1), "patientId": Uuid::from_u128(2), "payerId": Uuid::from_u128(3),
        "rank": "PRIMARY", "status": "ACTIVE", "memberId": "M-1", "acceptAssignment": true,
        "subscriber": { "relationshipCode": "self" },
        "createdAt": "2026-01-02T03:04:05.000Z", "updatedAt": "2026-01-02T03:04:05.000Z",
    });
    let ended = json!({ "effectiveTo": "2026-08-11" });
    let answer = |eligible: bool| {
        let answer = json!({
            "coverageId": Uuid::from_u128(1), "patientId": Uuid::from_u128(2),
            "payerId": Uuid::from_u128(3), "serviceDate": "2026-08-12", "eligible": eligible,
            "rank": "PRIMARY", "status": "ACTIVE", "memberId": "M-1", "reasons": [],
            "determination": "local", "determinedAt": "2026-08-12T10:20:00.000Z",
        });
        Some(Ok(
            serde_json::from_value::<EligibilityAnswer>(answer).unwrap()
        ))
    };
    for (is_over, answer, word, colour) in [
        (false, None, "Not verified", "neutral"),
        (false, answer(true), "Coverage active", "success"),
        (false, answer(false), "Not covered today", "danger"),
        (true, answer(false), "Coverage terminated", "danger"),
    ] {
        let mut coverage = coverage.clone();
        if is_over {
            coverage["effectiveTo"] = ended["effectiveTo"].clone();
        }
        let coverage: CoverageAnswer = serde_json::from_value(coverage).unwrap();
        let mut policies = in_order(vec![coverage], "2026-08-12".parse().unwrap());
        policies[0].asked = answer;
        let badge = verdict(Language::En, &policies[0]).into_string();
        assert!(badge.contains(word), "{badge}");
        assert!(badge.contains(colour), "{badge}");
    }
}

#[test]
fn payers_are_asked_in_the_order_of_their_ranks() {
    let mut ranks = [
        CoverageRank::Tertiary,
        CoverageRank::Primary,
        CoverageRank::Secondary,
    ];
    ranks.sort_by_key(|rank| place(*rank));
    assert_eq!(
        ranks,
        [
            CoverageRank::Primary,
            CoverageRank::Secondary,
            CoverageRank::Tertiary
        ]
    );
}

#[test]
fn a_step_names_its_policy_and_nothing_else_is_one() {
    let id = Uuid::from_u128(7);
    let read = |text: String| Step::try_from(text).ok();
    assert_eq!(read(format!("verify {id}")), Some(Step::Verify(id)));
    assert_eq!(read(format!("up {id}")), Some(Step::Up(id)));
    assert_eq!(read(format!("down {id}")), Some(Step::Down(id)));
    assert_eq!(read("verify-all".to_owned()), Some(Step::VerifyAll));
    for wrong in ["verify", "up 7", "delete", ""] {
        assert_eq!(read(wrong.to_owned()), None, "{wrong}");
    }
}
