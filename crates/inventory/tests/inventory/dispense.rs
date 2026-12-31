use openrunic_inventory::{
    Allocation, Balance, Course, Dispensed, Ledger, Lot, Movement, MovementKind, Quantity,
    QuantityError, Removal, RemovalKind, Request, Shelf, count_variance,
};
use uuid::Uuid;

use crate::support::{ITEM, TODAY, day, expiring, id, ledger, lot, moved, received, shelf, units};

fn course(per_dose: f64, doses_per_day: f64, days: f64) -> Result<Dispensed, QuantityError> {
    Course {
        per_dose: units(per_dose),
        doses_per_day: units(doses_per_day),
        days: units(days),
    }
    .total()
}

/// Two lots, the smaller of which expires first.
fn stock() -> (Shelf, Ledger) {
    (
        shelf(&[
            expiring("long", "2027-09-01"),
            expiring("short", "2026-09-01"),
        ]),
        ledger(&[received("m1", "short", 20.0), received("m2", "long", 50.0)]),
    )
}

fn draw((shelf, ledger): &(Shelf, Ledger), quantity: Dispensed, divisible: bool) -> Allocation {
    let request = Request {
        item_id: ITEM,
        quantity,
        as_of: day(TODAY),
        divisible,
    };
    shelf.allocate(ledger, &request)
}

fn exactly(figure: f64) -> Dispensed {
    Dispensed::exactly_this_many_stock_units(units(figure))
}

fn lines(allocation: &Allocation) -> Vec<(Uuid, Quantity)> {
    let lines = allocation.lines().iter();
    lines.map(|line| (line.lot_id, line.quantity)).collect()
}

/// "One tablet twice daily for ten days" shows three numbers, and what leaves the shelf is none of
/// them.
#[test]
fn a_course_is_multiplied_out() {
    for (dose, a_day, days, total) in [
        (1.0, 2.0, 10.0, 20.0),
        (2.0, 3.0, 5.0, 30.0),
        (0.1, 3.0, 1.0, 0.3),
        (0.5, 0.0, 10.0, 0.0),
        (0.01, 0.01, 0.005, 0.000001),
        (0.01, 0.01, 0.004999, 0.0),
    ] {
        assert_eq!(course(dose, a_day, days).unwrap().quantity(), units(total));
    }
    assert_eq!(exactly(0.5).quantity(), units(0.5));
}

#[test]
fn a_course_no_shelf_could_hold_is_refused() {
    let most = Course {
        per_dose: Quantity::MAX,
        doses_per_day: Quantity::units(1),
        days: Quantity::units(1),
    };
    assert_eq!(most.total().unwrap().quantity(), Quantity::MAX);
    for days in [Quantity::units(2), Quantity::MAX] {
        let more = Course { days, ..most };
        assert_eq!(more.total(), Err(QuantityError::TooLarge));
    }
    let absurd = Course {
        doses_per_day: Quantity::MAX,
        days: Quantity::MAX,
        ..most
    };
    assert_eq!(absurd.total(), Err(QuantityError::TooLarge));
}

#[test]
fn draws_from_the_soonest_to_expire_and_then_the_next() {
    let first = draw(&stock(), exactly(15.0), true);
    assert_eq!(lines(&first), [(id("short"), units(15.0))]);
    assert_eq!(first.lines()[0].lot_number, "LOT-short");
    assert_eq!(first.shortfall(), Quantity::ZERO);

    let both = draw(&stock(), course(1.0, 2.0, 15.0).unwrap(), true);
    assert_eq!(
        lines(&both),
        [(id("short"), units(20.0)), (id("long"), units(10.0))]
    );
    assert_eq!(both.allocated(), units(30.0));

    let all_of_one = draw(&stock(), exactly(20.0), true);
    assert_eq!(lines(&all_of_one), [(id("short"), units(20.0))]);
}

/// Floating point has 2.78e-17 of the unit left to find after the third lot, and looks for it in the
/// fourth.
#[test]
fn stops_at_the_lot_that_completes_it() {
    let names = ["a", "b", "c", "d"];
    let held = [0.7, 0.1, 0.2, 5.0];
    let deliveries: Vec<_> = names
        .into_iter()
        .zip(held)
        .map(|(name, figure)| received(name, name, figure))
        .collect();
    let filled = draw(
        &(shelf(&names.map(lot)), ledger(&deliveries)),
        exactly(1.0),
        true,
    );
    assert_eq!(
        lines(&filled),
        [
            (id("a"), units(0.7)),
            (id("b"), units(0.1)),
            (id("c"), units(0.2))
        ]
    );
    assert_eq!(filled.shortfall(), Quantity::ZERO);
}

/// Twenty now and ten owed is a thing pharmacies do every day, so it is an answer and not an error.
#[test]
fn says_what_it_could_not_supply() {
    let partial = draw(&stock(), exactly(100.0), true);
    assert_eq!(
        lines(&partial),
        [(id("short"), units(20.0)), (id("long"), units(50.0))]
    );
    assert_eq!(partial.requested(), units(100.0));
    assert_eq!(partial.allocated(), units(70.0));
    assert_eq!(partial.shortfall(), units(30.0));
    assert!(!partial.blocked_by_indivisibility());
}

#[test]
fn passes_over_every_lot_there_is_nothing_to_take_from() {
    let lots = [
        expiring("long", "2027-09-01"),
        expiring("gone", "2026-01-01"),
        expiring("drained", "2026-08-20"),
        expiring("unposted", "2026-08-21"),
        expiring("owed", "2026-08-21"),
        Lot {
            item_id: id("other"),
            ..expiring("another", "2026-08-22")
        },
    ];
    let movements = [
        received("m1", "long", 50.0),
        received("m2", "gone", 500.0),
        received("m3", "drained", 20.0),
        moved("m4", "drained", MovementKind::Dispense, 20.0),
        moved("m6", "owed", MovementKind::Dispense, 5.0),
        Movement {
            item_id: id("other"),
            ..received("m5", "another", 9.0)
        },
    ];
    let allocation = draw(&(shelf(&lots), ledger(&movements)), exactly(10.0), true);
    assert_eq!(lines(&allocation), [(id("long"), units(10.0))]);
}

/// A dose given on the 3rd and entered a week later came out of what was there on the 3rd.
#[test]
fn draws_on_what_was_there_on_the_day_it_left() {
    let moved_on = |on, movement| Movement {
        occurred_on: day(on),
        ..movement
    };
    let ledger = ledger(&[
        received("m1", "a", 10.0),
        moved_on("2026-06-10", moved("m2", "a", MovementKind::Dispense, 6.0)),
        moved_on("2026-06-20", received("m3", "a", 30.0)),
    ]);
    let shelf = shelf(&[lot("a")]);
    for (on, there) in [("2026-06-03", 10.0), ("2026-06-10", 4.0), (TODAY, 34.0)] {
        let request = Request {
            item_id: ITEM,
            quantity: exactly(100.0),
            as_of: day(on),
            divisible: true,
        };
        let allocation = shelf.allocate(&ledger, &request);
        assert_eq!(lines(&allocation), [(id("a"), units(there))], "{on}");
        assert_eq!(shelf.usable_balance(&ledger, ITEM, day(on)), units(there));
    }
}

/// Posting both lines of a lot that was counted twice would take it to minus ten.
#[test]
fn a_repeated_row_is_not_more_stock() {
    let shelf = shelf(&[lot("a"), lot("a")]);
    let ledger = ledger(&[received("m1", "a", 10.0), received("m1", "a", 10.0)]);
    let allocation = draw(&(shelf, ledger), exactly(20.0), true);
    assert_eq!(lines(&allocation), [(id("a"), units(10.0))]);
    assert_eq!(allocation.shortfall(), units(10.0));
}

#[test]
fn a_request_for_nothing_takes_nothing() {
    for divisible in [true, false] {
        let nothing = draw(&stock(), exactly(0.0), divisible);
        assert_eq!(lines(&nothing), []);
        assert_eq!(nothing.shortfall(), Quantity::ZERO);
        assert!(!nothing.blocked_by_indivisibility());
    }
}

mod when_it_cannot_be_split {
    use super::*;

    #[test]
    fn takes_all_of_it_from_the_first_lot_that_can_cover_it() {
        for (wanted, from) in [(15.0, "short"), (20.0, "short"), (30.0, "long")] {
            let whole = draw(&stock(), exactly(wanted), false);
            assert_eq!(lines(&whole), [(id(from), units(wanted))]);
            assert_eq!(whole.shortfall(), Quantity::ZERO);
        }
    }

    /// The screen says there is no stock, the fridge visibly has some, and both are true. Two lots of
    /// 0.7 and 0.1 hold exactly 0.8, which floating point makes 0.7999999999999999.
    #[test]
    fn says_so_when_there_is_enough_and_it_is_scattered() {
        let scattered = |first, second| {
            let ledger = ledger(&[
                received("m1", "short", first),
                received("m2", "long", second),
            ]);
            (stock().0, ledger)
        };
        for (first, second, wanted) in [(20.0, 20.0, 30.0), (0.7, 0.1, 0.8)] {
            let blocked = draw(&scattered(first, second), exactly(wanted), false);
            assert!(blocked.blocked_by_indivisibility());
            assert_eq!(blocked.shortfall(), units(wanted));
            assert_eq!(lines(&blocked), []);
        }
    }

    #[test]
    fn does_not_blame_splitting_for_a_plain_shortage() {
        let short = draw(&stock(), exactly(70.000001), false);
        assert!(!short.blocked_by_indivisibility());
        assert_eq!(short.shortfall(), units(70.000001));
        assert!(draw(&stock(), exactly(70.0), false).blocked_by_indivisibility());
    }
}

mod recording_it {
    use super::*;

    fn removal(kind: RemovalKind) -> Removal {
        Removal {
            kind,
            occurred_on: day(TODAY),
            actor_id: id("user"),
            reason: None,
        }
    }

    fn numbered(allocation: &Allocation, removal: &Removal) -> Vec<Movement> {
        let mut names = ["n1", "n2", "n3"].map(id).into_iter();
        allocation.movements(removal, || names.next().unwrap())
    }

    #[test]
    fn is_one_movement_for_each_lot_against_the_item_that_was_allocated() {
        let posted = numbered(
            &draw(&stock(), exactly(30.0), true),
            &removal(RemovalKind::Dispense),
        );
        let expected = |name, lot, figure| Movement {
            occurred_on: day(TODAY),
            ..moved(name, lot, MovementKind::Dispense, figure)
        };
        assert_eq!(
            posted,
            [expected("n1", "short", 20.0), expected("n2", "long", 10.0)]
        );
    }

    #[test]
    fn keeps_the_kind_and_the_reason() {
        let allocation = draw(&stock(), exactly(2.0), true);
        for (kind, posted_as) in [
            (RemovalKind::Dispense, MovementKind::Dispense),
            (RemovalKind::Administer, MovementKind::Administer),
            (RemovalKind::Waste, MovementKind::Waste),
            (RemovalKind::TransferOut, MovementKind::TransferOut),
        ] {
            assert_eq!(numbered(&allocation, &removal(kind))[0].kind, posted_as);
        }

        // Coming through here does not excuse a movement from the rules.
        let unexplained = numbered(&allocation, &removal(RemovalKind::Waste));
        assert_eq!(
            unexplained[0].problems(),
            ["A WASTE movement must say why."]
        );
        let explained = Removal {
            reason: Some("Drawn and not used".to_owned()),
            ..removal(RemovalKind::Waste)
        };
        let posted = numbered(&allocation, &explained);
        assert_eq!(posted[0].reason, explained.reason);
        assert!(posted[0].problems().is_empty());
    }

    /// Receive, dispense a course, count the shelf, and the numbers agree. A system that took the
    /// dose off instead of the course would count 99 here.
    #[test]
    fn leaves_the_shelf_agreeing_with_the_ledger() {
        let delivery = received("m0", "a", 100.0);
        let stock = (shelf(&[lot("a")]), ledger(std::slice::from_ref(&delivery)));
        let allocation = draw(&stock, course(1.0, 2.0, 10.0).unwrap(), true);
        let mut movements = numbered(&allocation, &removal(RemovalKind::Dispense));
        movements.push(delivery);

        let left = ledger(&movements).item_balance(ITEM, day(TODAY));
        assert_eq!(left, Balance::from(units(80.0)));
        assert_eq!(count_variance(units(80.0), left), None);
    }
}
