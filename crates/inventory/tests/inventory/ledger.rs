use openrunic_inventory::{
    Balance, CountVariance, Ledger, Lot, LotStatus, Movement, MovementKind, Postable, Quantity,
    QuantityError, StockUnit, count_variance, packs_to_units,
};

use crate::support::{ITEM, TODAY, day, expiring, id, ledger, lot, moved, received, shelf, units};

fn on_hand(figure: f64) -> Balance {
    Balance::from(units(figure))
}

#[test]
fn a_movement_goes_the_way_its_kind_says() {
    for (kind, name, inbound) in [
        (MovementKind::Receipt, "RECEIPT", true),
        (MovementKind::Return, "RETURN", true),
        (MovementKind::TransferIn, "TRANSFER_IN", true),
        (MovementKind::CountSurplus, "COUNT_SURPLUS", true),
        (MovementKind::Dispense, "DISPENSE", false),
        (MovementKind::Administer, "ADMINISTER", false),
        (MovementKind::Waste, "WASTE", false),
        (MovementKind::TransferOut, "TRANSFER_OUT", false),
        (MovementKind::CountShortfall, "COUNT_SHORTFALL", false),
    ] {
        assert_eq!(kind.is_inbound(), inbound, "{name}");
        let balance = if inbound {
            on_hand(5.0)
        } else {
            Balance::default().minus(units(5.0))
        };
        let ledger = ledger(&[moved("m", "a", kind, 5.0)]);
        assert_eq!(ledger.lot_balance(id("a"), day(TODAY)), balance, "{name}");

        assert_eq!(kind.to_string(), name);
        assert_eq!(serde_json::to_value(kind).unwrap(), name);
        assert_eq!(
            serde_json::from_value::<MovementKind>(name.into()).unwrap(),
            kind
        );
    }
    // Read as outbound, this would take stock away as it arrived.
    assert!(serde_json::from_value::<MovementKind>("RECIEPT".into()).is_err());
}

/// Movements entered later for earlier days belong in the answer to "what should have been here on
/// the day we counted", and movements for later days do not.
#[test]
fn adds_up_to_a_date() {
    let ledger = ledger(&[
        received("m1", "a", 100.0),
        Movement {
            occurred_on: day("2026-06-01"),
            ..moved("m2", "a", MovementKind::Dispense, 30.0)
        },
        Movement {
            occurred_on: day("2026-07-01"),
            ..moved("m3", "a", MovementKind::Waste, 2.0)
        },
    ]);
    for (on, left) in [
        ("2025-12-31", 0.0),
        ("2026-05-31", 100.0),
        ("2026-06-01", 70.0),
        (TODAY, 68.0),
    ] {
        assert_eq!(ledger.lot_balance(id("a"), day(on)), on_hand(left), "{on}");
        assert_eq!(ledger.item_balance(ITEM, day(on)), on_hand(left), "{on}");
    }
}

#[test]
fn keeps_lots_and_items_apart() {
    let elsewhere = Movement {
        item_id: id("other"),
        ..received("m4", "z", 500.0)
    };
    let ledger = ledger(&[
        received("m1", "a", 100.0),
        received("m2", "b", 40.0),
        moved("m3", "b", MovementKind::Dispense, 10.0),
        elsewhere,
    ]);
    let balances = ledger.balances_by_lot(ITEM, day(TODAY));
    assert_eq!(
        balances.into_iter().collect::<Vec<_>>(),
        [(id("a"), on_hand(100.0)), (id("b"), on_hand(30.0))]
    );
    assert_eq!(ledger.item_balance(ITEM, day(TODAY)), on_hand(130.0));
    assert_eq!(ledger.lot_balance(id("z"), day(TODAY)), on_hand(500.0));
}

#[test]
fn a_lot_that_ran_out_still_has_a_balance() {
    let ledger = ledger(&[
        received("m1", "a", 5.0),
        moved("m2", "a", MovementKind::Dispense, 5.0),
        // A movement of nothing cannot be posted. One that is there all the same changes nothing.
        received("m3", "b", 0.0),
    ]);
    let balances = ledger.balances_by_lot(ITEM, day(TODAY));
    assert_eq!(balances.get(&id("a")), Some(&Balance::default()));
    assert_eq!(balances.get(&id("b")), Some(&Balance::default()));
    assert_eq!(balances.get(&id("c")), None);
}

/// Stock that left before it arrived. No single posting was wrong, and somebody has to look into it.
#[test]
fn reports_a_lot_a_back_dated_entry_took_below_zero() {
    let ledger = ledger(&[
        Movement {
            occurred_on: day("2026-06-01"),
            ..received("m1", "a", 10.0)
        },
        moved("m2", "a", MovementKind::Dispense, 4.0),
        received("m3", "b", 1.0),
    ]);
    let negative = ledger.negative_balances(ITEM, day("2026-05-01"));
    let owed = Balance::default().minus(units(4.0));
    assert_eq!(negative.into_iter().collect::<Vec<_>>(), [(id("a"), owed)]);
    assert!(ledger.negative_balances(ITEM, day(TODAY)).is_empty());
}

/// In floating point the first is -2.78e-17, and the second depends on which row came first.
#[test]
fn small_quantities_add_up_exactly_in_any_order() {
    let emptied = ledger(&[
        received("m1", "a", 0.3),
        moved("m2", "a", MovementKind::Dispense, 0.1),
        moved("m3", "a", MovementKind::Dispense, 0.2),
    ]);
    assert_eq!(emptied.item_balance(ITEM, day(TODAY)), Balance::default());
    assert!(emptied.negative_balances(ITEM, day(TODAY)).is_empty());

    let names = ["s0", "s1", "s2", "s3", "s4", "s5", "s6", "s7", "s8", "s9"];
    let mut rows: Vec<_> = names.map(|name| received(name, "a", 0.000001)).into();
    rows.push(received("big", "a", 1_000_000.0));
    for _ in 0..2 {
        let ledger = ledger(&rows);
        let total = ledger.lot_balance(id("a"), day(TODAY));
        assert_eq!(total.to_string(), "1000000.00001");
        assert_eq!(ledger.item_balance(ITEM, day(TODAY)), total);
        assert_eq!(ledger.balances_by_lot(ITEM, day(TODAY))[&id("a")], total);
        rows.reverse();
    }
}

#[test]
fn counts_a_repeated_row_once_and_refuses_two_answers() {
    let receipt = received("m1", "a", 10.0);
    let once = Ledger::new([receipt.clone(), receipt.clone()]).unwrap();
    assert_eq!(once.lot_balance(id("a"), day(TODAY)), on_hand(10.0));

    let conflict = Ledger::new([receipt, received("m1", "a", 40.0)]).unwrap_err();
    assert_eq!(
        conflict.to_string(),
        format!(
            "Movement {} was supplied twice with different contents, so there is no one answer for its effect on the balance.",
            id("m1")
        )
    );
}

mod before_posting {
    use super::*;

    fn because(reason: &str, movement: Movement) -> Movement {
        Movement {
            reason: Some(reason.to_owned()),
            ..movement
        }
    }

    #[test]
    fn accepts_a_movement_with_nothing_wrong_with_it() {
        let receipt = received("m", "a", 1.0);
        assert_eq!(Postable::new(receipt.clone()).unwrap().movement(), &receipt);
        let most = Movement {
            quantity: Quantity::MAX,
            ..receipt
        };
        assert!(most.problems().is_empty());
    }

    #[test]
    fn refuses_a_movement_of_nothing() {
        let nothing = received("m", "a", 0.0);
        assert_eq!(
            Postable::new(nothing),
            Err(vec![
                "A movement quantity must be greater than zero.".to_owned()
            ])
        );
    }

    /// The entry would stay for good, and every question about the item would stop at reading it.
    #[test]
    fn refuses_more_than_could_be_read_back() {
        let twice = ledger(&["m1", "m2"].map(|name| Movement {
            quantity: Quantity::MAX,
            ..received(name, "a", 1.0)
        }));
        let expected = twice.lot_balance(id("a"), day(TODAY));
        let gap = count_variance(Quantity::ZERO, expected).unwrap();
        assert!(Quantity::from_millionths(gap.quantity.millionths()).is_err());

        let shortfall = Movement {
            quantity: gap.quantity,
            ..because("Counted none", moved("m3", "a", gap.kind, 1.0))
        };
        assert_eq!(
            shortfall.problems(),
            [
                "A movement quantity is too large to carry as a stock quantity at six decimal places."
            ]
        );
    }

    /// A reason of three spaces tells an auditor nothing.
    #[test]
    fn wants_a_reason_where_the_number_does_not_say() {
        for kind in [
            MovementKind::Waste,
            MovementKind::CountSurplus,
            MovementKind::CountShortfall,
        ] {
            let bare = moved("m", "a", kind, 1.0);
            let problem = [format!("A {kind} movement must say why.")];
            assert_eq!(bare.problems(), problem);
            for blank in [" \t\n", "\u{feff}"] {
                assert_eq!(because(blank, bare.clone()).problems(), problem);
            }
            assert!(because("Counted short", bare).problems().is_empty());
        }
    }

    #[test]
    fn a_correction_says_why_and_corrects_something_else() {
        let correcting = |name| Movement {
            corrects_movement_id: Some(id(name)),
            ..moved("m2", "a", MovementKind::Return, 10.0)
        };
        assert_eq!(correcting("m1").problems(), ["A correction must say why."]);
        assert!(because("Typo", correcting("m1")).problems().is_empty());
        assert_eq!(
            because("Typo", correcting("m2")).problems(),
            ["A movement cannot correct itself."]
        );
    }

    /// Both rows stay: this happened, and then it was found to be wrong.
    #[test]
    fn a_correction_moves_the_balance_and_not_the_history() {
        let ledger = ledger(&[
            received("m0", "a", 100.0),
            moved("m1", "a", MovementKind::Dispense, 30.0),
            Movement {
                corrects_movement_id: Some(id("m1")),
                reason: Some("Entered 30, handed over 20".to_owned()),
                ..moved("m2", "a", MovementKind::Return, 10.0)
            },
        ]);
        assert_eq!(ledger.lot_balance(id("a"), day(TODAY)), on_hand(80.0));
    }
}

/// The shelf is right and the ledger has to explain itself.
#[test]
fn says_what_a_count_leaves_to_post() {
    let variance = |kind, figure| {
        Some(CountVariance {
            kind,
            quantity: units(figure),
        })
    };
    let owed = Balance::default().minus(units(4.0));
    for (counted, expected, found) in [
        (68.0, on_hand(68.0), None),
        (
            60.0,
            on_hand(68.0),
            variance(MovementKind::CountShortfall, 8.0),
        ),
        (
            70.0,
            on_hand(68.0),
            variance(MovementKind::CountSurplus, 2.0),
        ),
        (
            0.0,
            on_hand(10.0),
            variance(MovementKind::CountShortfall, 10.0),
        ),
        (
            0.3,
            on_hand(0.5),
            variance(MovementKind::CountShortfall, 0.2),
        ),
        (0.0, owed, variance(MovementKind::CountSurplus, 4.0)),
        (1.0, owed, variance(MovementKind::CountSurplus, 5.0)),
    ] {
        assert_eq!(count_variance(units(counted), expected), found);
    }
}

#[test]
fn turns_packs_into_the_unit_the_shelf_is_counted_in() {
    assert_eq!(packs_to_units(units(4.0), units(100.0)), Ok(units(400.0)));
    // A tenth of a box of three. Floating point makes it 0.30000000000000004.
    assert_eq!(packs_to_units(units(0.1), units(3.0)), Ok(units(0.3)));
    assert_eq!(
        packs_to_units(units(0.001), units(0.0001)),
        Err(QuantityError::TooFine)
    );
}

mod reordering {
    use super::*;

    /// A hundred units in an expired lot read as a hundred on a stock report and supply nobody.
    #[test]
    fn counts_only_what_could_be_dispensed() {
        let shelf = shelf(&[
            expiring("gone", "2026-01-01"),
            Lot {
                status: LotStatus::Quarantined,
                ..lot("held")
            },
            lot("fine"),
            lot("empty"),
            Lot {
                item_id: id("other"),
                ..lot("another")
            },
        ]);
        let ledger = ledger(&[
            received("m1", "gone", 100.0),
            received("m2", "held", 100.0),
            received("m3", "fine", 40.0),
            received("m4", "another", 100.0),
        ]);
        assert_eq!(ledger.item_balance(ITEM, day(TODAY)), on_hand(340.0));
        assert_eq!(shelf.usable_balance(&ledger, ITEM, day(TODAY)), units(40.0));
        assert!(shelf.needs_reorder(&ledger, ITEM, Some(units(50.0)), day(TODAY)));
    }

    /// A lot below zero is something to look into. It is not stock owed back.
    #[test]
    fn a_lot_below_zero_takes_nothing_from_the_others() {
        let shelf = shelf(&[lot("a"), lot("b")]);
        let ledger = ledger(&[
            moved("m1", "a", MovementKind::Dispense, 10.0),
            received("m2", "b", 20.0),
        ]);
        assert_eq!(shelf.usable_balance(&ledger, ITEM, day(TODAY)), units(20.0));
    }

    #[test]
    fn is_due_at_the_level_and_not_one_above_it() {
        let shelf = shelf(&[lot("a")]);
        let due = |left, level| {
            let ledger = ledger(&[received("m1", "a", left)]);
            shelf.needs_reorder(&ledger, ITEM, level, day(TODAY))
        };
        assert!(due(49.0, Some(units(50.0))));
        assert!(due(50.0, Some(units(50.0))));
        assert!(!due(50.000001, Some(units(50.0))));
        assert!(!due(0.0, None), "an item with no level is never due");
    }
}

/// These are the spellings in the database, and three of them are not the plain lower-case word.
#[test]
fn spells_every_unit_the_way_it_is_stored() {
    for (unit, name) in [
        (StockUnit::Each, "each"),
        (StockUnit::Tablet, "tablet"),
        (StockUnit::Capsule, "capsule"),
        (StockUnit::Millilitre, "mL"),
        (StockUnit::Milligram, "mg"),
        (StockUnit::Dose, "dose"),
        (StockUnit::Vial, "vial"),
        (StockUnit::Gram, "gram"),
        (StockUnit::Patch, "patch"),
    ] {
        assert_eq!(serde_json::to_value(unit).unwrap(), name);
        assert_eq!(
            serde_json::from_value::<StockUnit>(name.into()).unwrap(),
            unit
        );
    }
    assert!(serde_json::from_value::<StockUnit>("ml".into()).is_err());
}
