use chrono::Days;
use openrunic_inventory::{Lot, LotStatus, LotStatusChange, Shelf};
use uuid::Uuid;

use crate::support::{TODAY, day, expiring, id, lot, shelf};

fn opened(name: &str, on: &str, beyond_use_days: u32) -> Lot {
    Lot {
        opened_on: Some(day(on)),
        beyond_use_days: Some(beyond_use_days),
        ..lot(name)
    }
}

fn ids(lots: Vec<&Lot>) -> Vec<Uuid> {
    lots.into_iter().map(|lot| lot.id).collect()
}

/// Off by one in the safe direction throws away a day of every lot in the building. Off by one in
/// the other administers expired product. Only the exact day tells them apart.
#[test]
fn a_lot_is_good_through_its_printed_expiry_date() {
    let lot = expiring("a", TODAY);
    assert!(!lot.is_expired(day("2026-08-16")));
    assert!(!lot.is_expired(day(TODAY)));
    assert!(lot.is_expired(day("2026-08-18")));
}

#[test]
fn a_lot_with_no_expiry_that_was_never_opened_has_no_last_day() {
    let never_opened = Lot {
        beyond_use_days: Some(28),
        ..lot("a")
    };
    for lot in [lot("a"), never_opened] {
        assert_eq!(lot.last_usable_day(day(TODAY)), None);
        assert!(!lot.is_expired(day("2099-01-01")));
    }
}

/// A vial opened in August with a December expiry stops being usable in August. Reading only the
/// printed date would keep drawing from it for four months.
#[test]
fn whichever_clock_runs_out_first_governs_an_opened_vial() {
    for (expires_on, last) in [("2026-12-31", "2026-08-29"), ("2026-08-20", "2026-08-20")] {
        let vial = Lot {
            expires_on: Some(day(expires_on)),
            ..opened("a", "2026-08-01", 28)
        };
        assert_eq!(vial.last_usable_day(day(TODAY)), Some(day(last)));
        assert!(!vial.is_expired(day(last)));
        assert!(vial.is_expired(day(last) + Days::new(1)));
    }
}

#[test]
fn a_window_is_counted_in_days_over_the_end_of_a_month_and_of_february() {
    for (opened_on, days, last) in [
        ("2026-01-31", 1, "2026-02-01"),
        ("2024-02-28", 1, "2024-02-29"),
        ("2026-02-28", 1, "2026-03-01"),
        ("2024-02-01", 28, "2024-02-29"),
        ("2026-02-01", 28, "2026-03-01"),
    ] {
        let vial = opened("a", opened_on, days);
        assert_eq!(vial.last_usable_day(day(TODAY)), Some(day(last)));
    }
}

/// The beyond-use clock starts when the vial is pierced, so on any day before that it does not
/// exist.
#[test]
fn a_vial_has_no_beyond_use_date_before_it_is_opened() {
    let vial = opened("a", "2026-09-10", 28);
    assert_eq!(vial.last_usable_day(day("2026-09-01")), None);
    assert_eq!(
        vial.last_usable_day(day("2026-09-10")),
        Some(day("2026-10-08"))
    );
    let shelf = shelf(&[vial]);
    assert!(shelf.expiring_within(day("2026-09-01"), 365).is_empty());
    assert_eq!(shelf.expiring_within(day("2026-09-10"), 365).len(), 1);
}

#[test]
fn a_window_past_the_end_of_the_calendar_never_closes() {
    assert_eq!(
        opened("a", TODAY, u32::MAX).last_usable_day(day(TODAY)),
        None
    );
}

/// "No stock available" in front of a fridge with four visible cartons in it is what makes people
/// stop trusting the system, so the reason names the lot and says what is wrong with it.
#[test]
fn says_why_a_lot_cannot_be_used() {
    let held = |status| Lot {
        status,
        ..expiring("a", "2027-01-01")
    };
    for (lot, reason) in [
        (
            held(LotStatus::Recalled),
            "Lot LOT-a was recalled and must not be used.",
        ),
        (
            held(LotStatus::Quarantined),
            "Lot LOT-a is quarantined pending inspection.",
        ),
        (
            held(LotStatus::Retired),
            "Lot LOT-a has been retired from stock.",
        ),
        (
            expiring("a", "2026-01-01"),
            "Lot LOT-a expired on 2026-01-01.",
        ),
        (
            Lot {
                received_on: day("2026-10-01"),
                ..lot("a")
            },
            "Lot LOT-a was not received until 2026-10-01.",
        ),
        (
            Lot {
                expires_on: Some(day("2026-12-31")),
                ..opened("a", "2026-01-01", 28)
            },
            "Lot LOT-a passed its beyond-use date on 2026-01-29, 28 days after it was opened.",
        ),
        (
            Lot {
                expires_on: Some(day("2026-01-29")),
                ..opened("a", "2026-01-01", 28)
            },
            "Lot LOT-a expired on 2026-01-29.",
        ),
    ] {
        assert_eq!(lot.unusable_reason(day(TODAY)).as_deref(), Some(reason));
        assert!(!lot.is_usable(day(TODAY)));
        assert!(shelf(&[lot]).fefo(day(TODAY)).is_empty());
    }
    // Good through the last day on the box, and through the last day after it was opened.
    for fine in [
        held(LotStatus::Available),
        expiring("a", TODAY),
        opened("a", "2026-07-20", 28),
    ] {
        assert_eq!(fine.unusable_reason(day(TODAY)), None);
        assert!(fine.is_usable(day(TODAY)));
    }
}

/// The two orders agree only when stock arrives in the order it expires. Here the short-dated lot
/// arrived second, and first-in-first-out would hold it until it expired on the shelf.
#[test]
fn spends_the_soonest_to_expire_first() {
    let long = expiring("long", "2027-06-01");
    let short = Lot {
        received_on: day("2026-06-01"),
        ..expiring("short", "2026-09-01")
    };
    let shelf = shelf(&[lot("never"), long, short]);
    assert_eq!(
        ids(shelf.fefo(day(TODAY))),
        [id("short"), id("long"), id("never")]
    );
    assert_eq!(
        shelf.lots()[0].id,
        id("never"),
        "the shelf keeps the order it was given"
    );
}

/// A second run of the same numbers has to reconcile against the first, so nothing is left to the
/// order the rows arrived in.
#[test]
fn breaks_a_tie_on_receipt_and_then_on_id() {
    let arrived = |name, received_on| Lot {
        received_on: day(received_on),
        ..expiring(name, "2027-01-01")
    };
    let mut lots = [
        arrived("b", "2026-01-01"),
        arrived("early", "2025-12-31"),
        arrived("a", "2026-01-01"),
    ];
    for _ in 0..2 {
        let order = ids(shelf(&lots).fefo(day(TODAY)));
        assert_eq!(order, [id("early"), id("a"), id("b")]);
        lots.reverse();
    }
}

#[test]
fn lists_what_runs_out_inside_the_horizon() {
    let shelf = shelf(&[
        lot("never"),
        expiring("later", "2026-09-17"),
        expiring("edge", "2026-09-16"),
        expiring("soon", "2026-08-27"),
        expiring("gone", "2026-08-16"),
    ]);
    assert_eq!(
        ids(shelf.expiring_within(day(TODAY), 30)),
        [id("soon"), id("edge")]
    );
    assert_eq!(ids(shelf.expiring_within(day(TODAY), u32::MAX)).len(), 3);
}

/// A report on September listing what arrived in October describes a shelf nobody had.
#[test]
fn leaves_out_a_lot_that_had_not_arrived() {
    let future = Lot {
        received_on: day("2026-10-01"),
        ..expiring("future", "2027-01-01")
    };
    let shelf = shelf(&[future, expiring("here", "2027-01-01")]);
    assert_eq!(ids(shelf.fefo(day("2026-09-30"))), [id("here")]);
    assert_eq!(
        ids(shelf.fefo(day("2026-10-01"))),
        [id("here"), id("future")]
    );
}

mod status_as_of_a_date {
    use super::*;

    fn with_history(changes: &[(LotStatus, &str)]) -> Lot {
        Lot {
            status: LotStatus::Retired,
            status_history: changes
                .iter()
                .map(|(status, on)| LotStatusChange {
                    status: *status,
                    effective_on: day(on),
                })
                .collect(),
            ..lot("a")
        }
    }

    /// Answering a question about the 1st with today's status would leave a lot retired on the 10th
    /// out of it, and the count of the 1st would come up short against a shelf that was right.
    #[test]
    fn is_the_one_in_force_that_day() {
        let changes = [
            (LotStatus::Available, "2026-08-01"),
            (LotStatus::Quarantined, "2026-09-05"),
            (LotStatus::Retired, "2026-09-10"),
        ];
        let reversed: Vec<_> = changes.iter().rev().copied().collect();
        for lot in [with_history(&changes), with_history(&reversed)] {
            for (on, status) in [
                // The record says nothing about the time before its first entry except that entry.
                ("2026-07-01", LotStatus::Available),
                ("2026-08-01", LotStatus::Available),
                ("2026-09-04", LotStatus::Available),
                ("2026-09-05", LotStatus::Quarantined),
                ("2026-09-09", LotStatus::Quarantined),
                ("2026-09-10", LotStatus::Retired),
                ("2027-01-01", LotStatus::Retired),
            ] {
                assert_eq!(lot.status_at(day(on)), status, "{on}");
            }
            assert_eq!(
                lot.unusable_reason(day("2026-09-06")).unwrap(),
                "Lot LOT-a is quarantined pending inspection."
            );
            let shelf = shelf(&[lot]);
            assert_eq!(shelf.fefo(day("2026-09-01")).len(), 1);
            assert!(shelf.fefo(day("2026-09-20")).is_empty());
        }
    }

    #[test]
    fn is_the_last_recorded_when_two_took_effect_together() {
        let recalled = with_history(&[
            (LotStatus::Quarantined, "2026-08-01"),
            (LotStatus::Recalled, "2026-08-01"),
        ]);
        assert_eq!(recalled.status_at(day(TODAY)), LotStatus::Recalled);
        assert_eq!(
            recalled.status_at(day("2026-07-01")),
            LotStatus::Quarantined
        );
    }

    #[test]
    fn is_the_current_one_when_no_change_was_recorded() {
        assert_eq!(
            with_history(&[]).status_at(day("2026-01-01")),
            LotStatus::Retired
        );
    }
}

#[test]
fn counts_a_repeated_row_once_and_refuses_two_answers() {
    let one = expiring("a", "2027-01-01");
    let shelf = Shelf::new([one.clone(), lot("b"), one.clone()]).unwrap();
    assert_eq!(shelf.lots(), [one.clone(), lot("b")]);

    let conflict = Shelf::new([one, expiring("a", "2026-09-01")]).unwrap_err();
    assert_eq!(
        conflict.to_string(),
        format!(
            "Lot {} was supplied twice with different contents, so there is no one answer for its expiry or status.",
            id("a")
        )
    );
}

/// A value the column gained and this did not must fail to be read, not be read as available.
#[test]
fn reads_only_the_statuses_it_knows() {
    for (status, name) in [
        (LotStatus::Available, "AVAILABLE"),
        (LotStatus::Quarantined, "QUARANTINED"),
        (LotStatus::Recalled, "RECALLED"),
        (LotStatus::Retired, "RETIRED"),
    ] {
        assert_eq!(serde_json::to_value(status).unwrap(), name);
        assert_eq!(
            serde_json::from_value::<LotStatus>(name.into()).unwrap(),
            status
        );
    }
    assert!(serde_json::from_value::<LotStatus>("RECALED".into()).is_err());
}
