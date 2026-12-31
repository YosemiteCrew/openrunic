//! What a count of the shelf does.

use openrunic_api_stock::{
    counts::{Agreement, CountAnswer, Variance, VarianceKind},
    path,
    postings::StockPostingAnswer,
};
use openrunic_database::tables::stock::{StockItem, StockMovementKind, StockPostingKind};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{NOBODY, Stockroom, TODAY, done, moved, told, with};

fn sheet(site: Uuid, lines: Value) -> Value {
    json!({ "facilityId": site, "occurredOn": TODAY, "reason": "monthly count", "lines": lines })
}

/// That somebody counted, and that it was right, is worth keeping.
#[tokio::test]
async fn a_count_that_agrees_moves_nothing_and_is_kept() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let lot_id = stock.carton(item, "LOT-A", 40.0, json!({})).await;
    let before = stock.written().await;
    let lines = json!([{ "lotId": lot_id, "counted": 40 }]);
    let count: CountAnswer = done(&stock.keeper(), path::COUNTS, &sheet(stock.main, lines)).await;
    assert_eq!(
        (count.posting.kind, count.posting.movements.len()),
        (StockPostingKind::Count, 0)
    );
    assert_eq!(count.variances, []);
    let (counted, expected) = (40.0, 40.0);
    assert_eq!(
        count.agreed,
        [Agreement {
            lot_id,
            counted,
            expected
        }]
    );
    let after = stock.written().await;
    assert_eq!((after[3], after[4]), (before[3] + 1, before[4]));
}

#[tokio::test]
async fn a_count_that_differs_is_written_down_with_both_figures() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let short = stock.carton(item, "LOT-A", 40.0, json!({})).await;
    let right = stock.carton(item, "LOT-B", 10.0, json!({})).await;
    let over = stock.carton(item, "LOT-C", 40.0, json!({})).await;
    let lines = json!([
        { "lotId": over, "counted": 44.5 },
        { "lotId": right, "counted": 10 },
        // Some tables put a sign in front of nothing.
        { "lotId": short, "counted": -0.0 },
    ]);
    let said = json!({ "reference": "SHEET-3", "note": "Counted twice." });
    let body = with(sheet(stock.main, lines), said);
    let count: CountAnswer = done(&stock.keeper(), path::COUNTS, &body).await;
    let found = |lot_id, counted, expected, kind, quantity| Variance {
        lot_id,
        counted,
        expected,
        kind,
        quantity,
    };
    let variances = [
        found(over, 44.5, 40.0, VarianceKind::CountSurplus, 4.5),
        found(short, 0.0, 40.0, VarianceKind::CountShortfall, 40.0),
    ];
    assert_eq!(count.variances, variances);
    assert_eq!(count.agreed[0].lot_id, right);
    let posting = count.posting;
    let said = (posting.reference.as_deref(), posting.note.as_deref());
    assert_eq!(said, (Some("SHEET-3"), Some("Counted twice.")));
    let lines = posting.movements.iter();
    let lines: Vec<_> = lines
        .map(|line| (line.kind, line.reason.as_deref().unwrap()))
        .collect();
    let expected = [
        (
            StockMovementKind::CountSurplus,
            "monthly count (counted 44.5, expected 40)",
        ),
        (
            StockMovementKind::CountShortfall,
            "monthly count (counted 0, expected 40)",
        ),
    ];
    assert_eq!(lines, expected);
    // Afterwards the ledger says what was found.
    assert_eq!(stock.stock(item, TODAY).await.on_hand, 54.5);
}

#[tokio::test]
async fn every_carton_of_a_long_sheet_is_held_against_its_own_ledger() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let line =
        |n: u32| json!({ "itemId": item, "lotNumber": format!("LOT-{n}"), "quantity": n * 10 });
    let lines: Vec<_> = (1..=12).map(line).collect();
    let delivery = stock.delivery(json!(lines));
    let posting: StockPostingAnswer = done(&stock.keeper(), path::RECEIPTS, &delivery).await;
    let held = moved(&posting);
    // Each has one less in it than it should. Held against another ledger it would be off by ten.
    let lines = held
        .iter()
        .map(|(lot, held)| json!({ "lotId": lot, "counted": held - 1.0 }));
    let lines = json!(lines.collect::<Vec<_>>());
    let count: CountAnswer = done(&stock.keeper(), path::COUNTS, &sheet(stock.main, lines)).await;
    let found = count.variances.iter();
    let found: Vec<_> = found
        .map(|found| (found.lot_id, found.expected, found.quantity))
        .collect();
    let expected: Vec<_> = held.iter().map(|&(lot, held)| (lot, held, 1.0)).collect();
    assert_eq!(found, expected);
}

#[tokio::test]
async fn a_sheet_with_a_line_that_is_wrong_changes_nothing() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let lot = stock.carton(item, "LOT-A", 40.0, json!({})).await;
    let elsewhere = stock
        .carton_at(stock.annex, item, "LOT-B", 40.0, json!({}))
        .await;
    let before = stock.written().await;
    let keeper = stock.keeper();
    let line = |lot: Uuid, counted: f64| json!({ "lotId": lot, "counted": counted });
    let count =
        async |lines: Value| told(&keeper.post(path::COUNTS, &sheet(stock.main, lines)).await);
    let nothing = json!([404, "No such stock lot.", {}]);
    assert_eq!(
        count(json!([line(lot, 1.0), line(elsewhere, 1.0)])).await,
        nothing
    );
    // It is the first that is wrong which is reported.
    assert_eq!(
        count(json!([line(NOBODY, 1.0), line(lot, 1e308)])).await,
        nothing
    );
    let answer = count(json!([line(lot, 1e308), line(NOBODY, 1.0)])).await;
    let detail = "That count cannot be compared with the ledger.";
    assert_eq!((&answer[0], &answer[1]), (&json!(422), &json!(detail)));
    assert!(answer[2]["lines.0.counted"].is_string(), "{answer}");
    // Counted twice, the same gap would be closed twice.
    let answer = count(json!([line(lot, 37.0), line(lot, 37.0)])).await;
    assert_eq!(
        (&answer[0], &answer[2]),
        (
            &json!(422),
            &json!({ "lines": "each lot may be counted once" })
        )
    );
    assert_eq!(count(json!([line(lot, -1.0)])).await[0], 422);
    assert_eq!(count(json!([])).await[0], 422);
    assert_eq!(stock.written().await, before);
}

/// More of it was handed out than ever came, and somebody counts as much as can be counted. What lies
/// between the two is more than any balance could take in.
#[tokio::test]
async fn a_gap_that_no_line_can_hold_is_refused() {
    let stock = Stockroom::open().await;
    let lorazepam = stock.demo.id_of::<StockItem>("sku", "LORA-1").await;
    let shelf = stock.stock(lorazepam.unwrap(), TODAY).await;
    let mut lots = shelf.lots.iter().chain(&shelf.unusable);
    let short = lots.find(|lot| lot.on_hand < 0.0).unwrap().lot_id;
    let before = stock.written().await;
    let lines = json!([{ "lotId": short, "counted": 9_007_199_254_u64 }]);
    let keeper = stock.keeper();
    let answer = keeper.post(path::COUNTS, &sheet(stock.main, lines)).await;
    let detail = "One of the stock movements in this posting is not valid.";
    let why =
        "A movement quantity is too large to carry as a stock quantity at six decimal places.";
    assert_eq!(told(&answer), json!([422, detail, { "lines.0": why }]));
    assert_eq!(stock.written().await, before);
}
