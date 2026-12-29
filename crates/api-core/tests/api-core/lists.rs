//! Lists and their pages, and the few answers that several groups of routes share.

use openrunic_api_core::{
    AdjustmentGroup, Direction, Flag, Page, Pages, Paging, PaymentAnswer, referral, testing::Demo,
    with_query,
};
use openrunic_database::{
    Filter, Order,
    tables::{
        financial::Payment,
        orders::{Referral, ReferralStatus},
        practice::User,
        records::TerminologyCode,
        registration::Patient,
    },
};
use openrunic_schema::Instant;
use serde_json::{Value, json};

use crate::tables::{all, over, rows, with};

#[tokio::test]
async fn a_list_comes_in_pages_that_can_be_counted() {
    let demo = Demo::new(over::<TerminologyCode>()).await.unwrap();
    let everything = demo
        .rows::<TerminologyCode>(&Filter::default())
        .await
        .unwrap();
    assert_eq!(everything.len(), 18);
    let person = demo.signed_in_as("clinician");
    let mut found = Vec::new();
    for (page, length) in [(1, 5), (2, 5), (3, 5), (4, 3), (5, 0), (u64::MAX, 0)] {
        let paging = Paging {
            page,
            page_size: 5,
            ..Paging::default()
        };
        let path = with_query(&all::<TerminologyCode>(), &paging).unwrap();
        let answer = rows::<TerminologyCode>(&person.get(&path).await);
        assert_eq!(
            answer.page,
            Pages {
                page,
                page_size: 5,
                total: 18,
                total_pages: 4
            }
        );
        assert_eq!(answer.len(), length, "page {page}");
        found.extend(answer.data);
    }
    // Nobody is on two pages and nobody on none.
    assert_eq!(found, everything);
    let usual = rows::<TerminologyCode>(&person.get(&all::<TerminologyCode>()).await);
    assert_eq!(
        usual.page,
        Pages {
            page: 1,
            page_size: 25,
            total: 18,
            total_pages: 1
        }
    );
    assert_eq!(usual.data, everything);
}

#[test]
fn a_short_list_can_be_one_page_and_never_loses_a_row() {
    let page = Page::whole(vec!["a", "b", "c"], 10);
    assert_eq!(
        page.page,
        Pages {
            page: 1,
            page_size: 10,
            total: 3,
            total_pages: 1
        }
    );
    let more = Page::whole(vec![1, 2, 3], 2).map(|number| number * 2);
    assert_eq!(
        (more.data, more.page.page_size, more.page.total_pages),
        (vec![2, 4, 6], 3, 1)
    );
    let none = Page::<u8>::whole(Vec::new(), 0);
    assert!(none.is_empty());
    let expected = json!({
        "data": [], "page": { "page": 1, "pageSize": 0, "total": 0, "totalPages": 1 },
    });
    assert_eq!(serde_json::to_value(none).unwrap(), expected);
}

#[test]
fn what_is_written_in_an_address_is_a_word() {
    assert_eq!(Direction::default(), Direction::Asc);
    assert!(matches!(Direction::Asc.of("name"), Order::Rising("name")));
    assert!(matches!(Direction::Desc.of("name"), Order::Falling("name")));
    let words = json!([Direction::Asc, Direction::Desc, Flag::True, Flag::False]);
    assert_eq!(words, json!(["asc", "desc", "true", "false"]));
    assert!(bool::from(Flag::True) && !bool::from(Flag::False));
    assert_eq!(
        (Flag::from(true), Flag::from(false)),
        (Flag::True, Flag::False)
    );
}

#[tokio::test]
async fn a_payment_is_answered_with_all_it_has_but_the_practice() {
    let demo = Demo::new(Vec::new()).await.unwrap();
    let payments = demo.rows::<Payment>(&Filter::default()).await.unwrap();
    assert!(!payments.is_empty());
    for payment in payments {
        let mut row = serde_json::to_value(&payment).unwrap();
        row.as_object_mut().unwrap().remove("tenantId").unwrap();
        assert_eq!(
            serde_json::to_value(PaymentAnswer::from(payment)).unwrap(),
            row
        );
    }
}

#[test]
fn a_group_of_adjustments_is_one_that_x12_has() {
    for (name, group) in [
        ("CO", AdjustmentGroup::Co),
        ("CR", AdjustmentGroup::Cr),
        ("OA", AdjustmentGroup::Oa),
        ("PI", AdjustmentGroup::Pi),
        ("PR", AdjustmentGroup::Pr),
    ] {
        assert_eq!(AdjustmentGroup::named(Some(name)), Some(group));
        assert_eq!(json!(group), name);
    }
    for name in [None, Some(""), Some("co"), Some("XX")] {
        assert_eq!(AdjustmentGroup::named(name), None);
    }
}

#[tokio::test]
async fn a_referral_says_what_it_waits_for() {
    let demo = Demo::new(Vec::new()).await.unwrap();
    let patient = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
    let from = demo
        .id_of::<User>("email", "a.okafor@demo.invalid")
        .await
        .unwrap();
    let row = json!({
        "patientId": patient,
        "referredById": from,
        "specialtyCode": "394579002",
        "specialtyDisplay": "Cardiology",
        "receivingPractice": "Testville Heart Clinic",
    });
    let sent = demo
        .insert::<Referral>(&with(row, json!({ "status": "SENT" })))
        .await
        .unwrap();
    let at: Instant = "2026-08-20T09:00:00Z".parse().unwrap();
    let nothing_yet = Referral {
        scheduled_for: None,
        seen_at: None,
        report_received_at: None,
        ..sent
    };
    let scheduled = Referral {
        scheduled_for: Some(at),
        ..nothing_yet.clone()
    };
    // Whoever enters it afterwards may have forgotten the day of the appointment.
    let seen = Referral {
        seen_at: Some(at),
        ..nothing_yet.clone()
    };
    let back = Referral {
        report_received_at: Some(at),
        ..scheduled.clone()
    };
    use ReferralStatus as S;
    for status in referral::OPEN {
        let waits = |row: &Referral| {
            referral::awaiting(&Referral {
                status,
                ..row.clone()
            })
        };
        assert_eq!(waits(&nothing_yet), Some("an appointment"), "{status:?}");
        assert_eq!(waits(&scheduled), Some("the appointment"), "{status:?}");
        assert_eq!(waits(&seen), Some("a report"), "{status:?}");
        assert_eq!(waits(&back), None, "{status:?}");
    }
    for (status, waits) in [
        (S::Draft, Some("to be sent")),
        (S::Declined, Some("a new recipient")),
        (S::Cancelled, None),
        (S::EnteredInError, None),
    ] {
        for row in [&nothing_yet, &scheduled, &seen, &back] {
            let row = Referral {
                status,
                ..row.clone()
            };
            assert_eq!(referral::awaiting(&row), waits, "{status:?}");
        }
        assert!(!referral::OPEN.contains(&status));
    }
}

#[test]
fn a_page_is_read_as_it_was_written() {
    let page = Page::whole(vec![json!({ "id": 1 })], 25);
    let text = serde_json::to_string(&page).unwrap();
    assert_eq!(serde_json::from_str::<Page<Value>>(&text).unwrap(), page);
}
