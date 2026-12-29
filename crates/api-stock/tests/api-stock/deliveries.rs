//! What a delivery does.

use openrunic_api_stock::{path, postings::StockPostingAnswer};
use openrunic_database::{
    Filter,
    tables::stock::{
        StockLot, StockLotStatus, StockLotStatusChange, StockMovementKind, StockPostingKind,
    },
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{NOBODY, Stockroom, TODAY, cartons, done, told, with};

#[tokio::test]
async fn packs_are_counted_out_once() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let line =
        json!({ "itemId": item, "lotNumber": "LOT-A", "packs": 4, "expiresOn": "2027-06-30" });
    let delivery = json!({ "reference": "PS-99213", "note": "Dented, and nothing broken." });
    let delivery = with(stock.delivery(json!([line])), delivery);
    let posting: StockPostingAnswer = done(&stock.keeper(), path::RECEIPTS, &delivery).await;
    assert_eq!(posting.kind, StockPostingKind::Receipt);
    assert_eq!(posting.reference.as_deref(), Some("PS-99213"));
    assert_eq!(posting.note.as_deref(), Some("Dented, and nothing broken."));
    let [movement] = posting.movements.as_slice() else {
        panic!("{posting:?}");
    };
    // Neither four nor sixteen hundred.
    assert_eq!(
        (movement.kind, movement.quantity),
        (StockMovementKind::Receipt, 80.0)
    );
    assert_eq!(
        (movement.posting_id, movement.facility_id),
        (posting.id, stock.main)
    );
    let shelf = stock.stock(item, TODAY).await;
    assert_eq!((shelf.on_hand, shelf.usable), (80.0, 80.0));
}

#[tokio::test]
async fn a_pack_of_something_that_comes_in_none_is_not_guessed_at() {
    let stock = Stockroom::open().await;
    let loose = stock
        .item(json!({ "sku": "LIDO-1", "unit": "mL", "packSize": null }))
        .await;
    let before = stock.written().await;
    let delivery = stock.delivery(json!([{ "itemId": loose, "lotNumber": "A", "packs": 3 }]));
    let answer = stock.keeper().post(path::RECEIPTS, &delivery).await;
    let why = "LIDO-1 has no packSize; send the quantity in mL instead";
    let detail = "A delivery in packs needs the item to have a pack size.";
    assert_eq!(
        told(&answer),
        json!([422, detail, { "lines.0.packs": why }])
    );

    let huge = stock
        .item(json!({ "sku": "HUGE", "packSize": 9_007_199_254_i64 }))
        .await;
    let delivery = stock.delivery(json!([{ "itemId": huge, "lotNumber": "A", "packs": 2 }]));
    let answer = told(&stock.keeper().post(path::RECEIPTS, &delivery).await);
    assert_eq!(
        (&answer[0], answer[2].as_object().unwrap().len()),
        (&json!(422), 1)
    );
    assert!(answer[2]["lines.0.packs"].is_string(), "{answer}");
    let after = stock.written().await;
    assert_eq!(after[1..], before[1..]);
}

#[tokio::test]
async fn a_line_says_how_much_in_one_way() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let line = json!({ "itemId": item, "lotNumber": "LOT-A" });
    for amount in [json!({ "packs": 2, "quantity": 40 }), json!({})] {
        let delivery = stock.delivery(json!([with(line.clone(), amount)]));
        let answer = told(&stock.keeper().post(path::RECEIPTS, &delivery).await);
        assert_eq!(answer[0], 422, "{answer}");
        let fields = answer[2].as_object().unwrap();
        assert!(
            fields.keys().all(|field| field.starts_with("lines.0")),
            "{answer}"
        );
    }
}

/// A second carton for the second delivery would split its history in two, and a recall of that number
/// would find one half of it.
#[tokio::test]
async fn a_known_carton_takes_a_second_delivery() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let first = stock
        .carton(item, "LOT-A", 40.0, json!({ "expiresOn": "2027-06-30" }))
        .await;
    let line = json!({
        "itemId": item, "lotNumber": " LOT-A ", "quantity": 25, "expiresOn": "2028-01-31",
    });
    let delivery = stock.delivery(json!([line]));
    let second: StockPostingAnswer = done(&stock.keeper(), path::RECEIPTS, &delivery).await;
    assert_eq!(
        (second.movements[0].lot_id, second.movements[0].lot_seq),
        (first, 2)
    );
    let lots = stock.stock(item, TODAY).await.lots;
    assert_eq!(cartons(&lots), [("LOT-A", 65.0)]);
    // What the second delivery says about the carton changes nothing.
    assert_eq!(json!(lots[0])["expiresOn"], "2027-06-30");

    // The same number on something else, or at another site, is another carton.
    let other = stock.item(json!({ "sku": "OTHER" })).await;
    assert_ne!(stock.carton(other, "LOT-A", 1.0, json!({})).await, first);
    assert_ne!(
        stock
            .carton_at(stock.annex, item, "LOT-A", 1.0, json!({}))
            .await,
        first
    );
    assert_ne!(stock.carton(item, "lot-a", 1.0, json!({})).await, first);
}

#[tokio::test]
async fn two_lines_about_one_new_carton_are_one_carton() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let other = stock.item(json!({ "sku": "OTHER" })).await;
    let line = |item: Uuid, quantity: u32| json!({ "itemId": item, "lotNumber": "LOT-A", "quantity": quantity });
    // The same number on something else is another carton, also within one delivery.
    let delivery = stock.delivery(json!([line(item, 10), line(other, 1), line(item, 5)]));
    let posting: StockPostingAnswer = done(&stock.keeper(), path::RECEIPTS, &delivery).await;
    let places: Vec<_> = posting.movements.iter().map(|line| line.lot_seq).collect();
    assert_eq!(places, [1, 1, 2]);
    assert_eq!(
        cartons(&stock.stock(item, TODAY).await.lots),
        [("LOT-A", 15.0)]
    );
}

#[tokio::test]
async fn a_new_carton_keeps_what_is_printed_on_it_and_begins_its_history() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let printed = json!({
        "expiresOn": "2027-06-30", "receivedOn": "2026-07-30", "beyondUseDays": 28,
        "manufacturer": "Testicorp", "ndcCode": "00000-0000-00",
    });
    let id = stock.carton(item, "LOT-A", 10.0, printed).await;
    let plain = stock.carton(item, "LOT-B", 10.0, json!({})).await;
    let day = |day: &str| serde_json::from_value(json!(day)).unwrap();
    let lot: StockLot = stock
        .demo
        .rows(&Filter::default().is("id", id))
        .await
        .unwrap()
        .remove(0);
    assert_eq!((lot.item_id, lot.facility_id), (item, stock.main));
    assert_eq!(
        (lot.expires_on, lot.received_on),
        (Some(day("2027-06-30")), day("2026-07-30"))
    );
    assert_eq!((lot.beyond_use_days, lot.opened_on), (Some(28), None));
    let codes = (lot.manufacturer.as_deref(), lot.ndc_code.as_deref());
    assert_eq!(codes, (Some("Testicorp"), Some("00000-0000-00")));

    let both = Filter::default().is_one_of("lotId", [id, plain]);
    let history: Vec<StockLotStatusChange> = stock.demo.rows(&both).await.unwrap();
    let keeper = stock.keeper().user;
    let first = |entry: &StockLotStatusChange| {
        assert_eq!(
            (entry.status, entry.lot_seq),
            (StockLotStatus::Available, 1)
        );
        assert_eq!(
            (entry.actor_id, entry.reason.as_deref()),
            (Some(keeper), None)
        );
        (entry.lot_id, entry.effective_on)
    };
    let history: Vec<_> = history.iter().map(first).collect();
    // A day that is not said is the day of the delivery.
    assert_eq!(
        history,
        [(id, day("2026-07-30")), (plain, day("2026-08-01"))]
    );
}

#[tokio::test]
async fn every_carton_goes_on_in_its_own_order() {
    let stock = Stockroom::open().await;
    let tablet = stock.item(json!({})).await;
    let vial = stock.item(json!({ "sku": "LIDO-1", "unit": "mL" })).await;
    stock.carton(tablet, "LOT-A", 40.0, json!({})).await;
    stock.carton(vial, "LOT-V", 6.0, json!({})).await;
    stock.carton(tablet, "LOT-A", 1.0, json!({})).await;
    let line = |item, number: &str, quantity: u32| json!({ "itemId": item, "lotNumber": number, "quantity": quantity });
    let delivery = stock.delivery(json!([
        line(tablet, "LOT-A", 5),
        line(vial, "LOT-V", 3),
        line(tablet, "LOT-A", 2),
        line(vial, "LOT-V", 1),
        line(vial, "LOT-W", 4),
    ]));
    let posting: StockPostingAnswer = done(&stock.keeper(), path::RECEIPTS, &delivery).await;
    let lines = posting.movements.iter();
    let lines: Vec<_> = lines
        .map(|line| (line.item_id, line.lot_seq, line.quantity))
        .collect();
    let expected = [
        (tablet, 3, 5.0),
        (vial, 2, 3.0),
        (tablet, 4, 2.0),
        (vial, 3, 1.0),
        (vial, 1, 4.0),
    ];
    assert_eq!(lines, expected);
    let held = (
        stock.stock(tablet, TODAY).await.on_hand,
        stock.stock(vial, TODAY).await.on_hand,
    );
    assert_eq!(held, (48.0, 14.0));
}

/// The places in the ledger of a carton go by when a line was written, and not by its day. After a line
/// that was written late, the next delivery still takes a place that is free.
#[tokio::test]
async fn a_delivery_that_is_booked_in_late_does_not_take_a_place_twice() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    stock.carton(item, "LOT-A", 40.0, json!({})).await;
    let taken = stock.for_testina(item, json!({}));
    done::<Value>(&stock.clinician(), path::DISPENSES, &taken).await;
    // Both are dated before what has left already.
    let late = json!([{ "itemId": item, "lotNumber": "LOT-A", "quantity": 10 }]);
    let late = stock.delivery(late);
    for place in [3, 4] {
        let posting: StockPostingAnswer = done(&stock.keeper(), path::RECEIPTS, &late).await;
        assert_eq!(posting.movements[0].lot_seq, place);
    }
}

/// A carton that was added for the first line is gone again when the second is refused.
#[tokio::test]
async fn a_delivery_with_a_line_that_is_wrong_is_not_booked_in_at_all() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let loose = stock
        .item(json!({ "sku": "LIDO-1", "packSize": null }))
        .await;
    let before = stock.written().await;
    let good = json!({ "itemId": item, "lotNumber": "LOT-A", "quantity": 1 });
    let packs = json!({ "itemId": loose, "lotNumber": "LOT-V", "packs": 3 });
    let missing = json!({ "itemId": NOBODY, "lotNumber": "LOT-X", "quantity": 1 });
    let keeper = stock.keeper();
    let book =
        async |lines: Value| told(&keeper.post(path::RECEIPTS, &stock.delivery(lines)).await);
    // It is the first that is wrong which is reported.
    let answer = book(json!([good, packs, missing])).await;
    assert_eq!(answer[0], 422);
    assert!(answer[2]["lines.1.packs"].is_string(), "{answer}");
    let answer = book(json!([good, missing, packs])).await;
    assert_eq!(answer, json!([404, "No such stock item.", {}]));
    assert_eq!(stock.written().await, before);
}
