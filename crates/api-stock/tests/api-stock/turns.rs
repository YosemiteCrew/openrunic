use std::{collections::HashMap, time::Duration};

use openrunic_api_core::testing::Answered;
use openrunic_api_stock::path;
use openrunic_database::{
    Filter,
    tables::stock::{
        StockLot, StockLotStatusChange, StockMovement, StockMovementKind, StockPosting,
    },
};
use serde_json::{Value, json};

use crate::support::{Stockroom, TODAY, cartons, told};

/// Somebody has fifteen of the twenty in every carton in their hand, and has not written it down to the
/// end when others come for the same cartons. Whoever did not wait would find twenty.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_comes_second_finds_what_the_first_has_left() {
    let stock = Stockroom::open().await;
    let mut items = Vec::new();
    let mut lots = Vec::new();
    for sku in [
        "TAKEN", "GIVEN", "WASTED", "COUNTED", "ADDED", "RECALLED", "WANTED",
    ] {
        let item = stock.item(json!({ "sku": sku })).await;
        lots.push(stock.carton(item, sku, 20.0, json!({})).await);
        items.push(item);
    }

    let (clinician, keeper) = (stock.clinician(), stock.keeper());
    let first = stock.demo.open().await.unwrap();
    let act = json!({
        "kind": "DISPENSE", "facilityId": stock.main, "patientId": stock.testina, "occurredOn": TODAY,
        "postedById": keeper.user,
    });
    let act: StockPosting = first.insert(&act).await.unwrap();
    for (item, lot) in items.iter().zip(&lots) {
        let this = Filter::default().is("id", lot);
        assert!(first.hold::<StockLot>(&this).await.unwrap().is_some());
        let line = json!({
            "postingId": act.id, "lotId": lot, "itemId": item, "facilityId": stock.main, "lotSeq": 2,
            "kind": "DISPENSE", "quantity": 15, "occurredOn": TODAY, "actorId": keeper.user,
        });
        first.insert::<StockMovement>(&line).await.unwrap();
    }
    for (lot, status) in [(lots[5], "QUARANTINED"), (lots[6], "RECALLED")] {
        let change = json!({
            "lotId": lot, "status": status, "effectiveOn": "2026-08-10", "lotSeq": 2,
            "actorId": keeper.user,
        });
        first.insert::<StockLotStatusChange>(&change).await.unwrap();
    }

    let ten = json!({ "quantity": 10 });
    let taken = stock.for_testina(items[0], ten.clone());
    let given = stock.for_testina(items[1], ten);
    // There are as many left, but nobody may have them any more.
    let wanted = stock.for_testina(items[6], json!({ "quantity": 5 }));
    let wasted = json!({
        "facilityId": stock.main, "occurredOn": TODAY, "lotId": lots[2], "quantity": 10,
        "reason": "Dropped on the floor",
    });
    let counted = json!({
        "facilityId": stock.main, "occurredOn": TODAY, "reason": "The count of the month",
        "lines": [{ "lotId": lots[3], "counted": 5 }],
    });
    let added = json!([{ "itemId": items[4], "lotNumber": "ADDED", "quantity": 20 }]);
    let added = stock.delivery(added);
    let recalled = stock.recall(&[lots[5]], json!({}));
    let (taken, given, wasted, counted, added, recalled, wanted, ()) = tokio::join!(
        clinician.post(path::DISPENSES, &taken),
        clinician.post(path::ADMINISTRATIONS, &given),
        clinician.post(path::WASTAGES, &wasted),
        keeper.post(path::COUNTS, &counted),
        clinician.post(path::RECEIPTS, &added),
        clinician.post(path::STATUS_CHANGES, &recalled),
        clinician.post(path::DISPENSES, &wanted),
        async {
            // By then they are as far as the cartons. One that comes later finds the same.
            tokio::time::sleep(Duration::from_millis(500)).await;
            first.commit().await.unwrap();
        },
    );

    let of = |answer: &Answered| serde_json::from_slice::<Value>(&answer.body).unwrap();
    let found = json!([
        told(&taken),
        told(&given),
        told(&wasted),
        of(&counted)["agreed"][0]["expected"],
        of(&added)["movements"][0]["lotSeq"],
        of(&recalled)["lots"][0]["from"],
        told(&wanted),
    ]);
    let too_few = "Only 5 of 10 could be allocated from the lots on the shelf.";
    let not_in_it = "Lot WASTED held 5 on 2026-08-17, so 10 cannot be wasted from it.";
    let expected = json!([
        [409, too_few, {}],
        [409, too_few, {}],
        [409, not_in_it, {}],
        5,
        3,
        "QUARANTINED",
        [
            409,
            "Only 0 of 5 could be allocated from the lots on the shelf.",
            {}
        ],
    ]);
    assert_eq!(found, expected, "{added} {recalled}");
}

/// There is one box, and two people reach for it.
#[tokio::test(flavor = "multi_thread")]
async fn the_last_box_is_handed_out_once() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    stock.carton(item, "LOT-A", 30.0, json!({})).await;
    let wish = stock.for_testina(item, json!({ "quantity": 30 }));
    let (one, other) = (stock.clinician(), stock.keeper());
    let (first, second) = tokio::join!(
        one.post(path::DISPENSES, &wish),
        other.post(path::DISPENSES, &wish),
    );
    let (given, refused) = if first.status == 201 {
        (first, second)
    } else {
        (second, first)
    };
    assert_eq!(given.status, 201, "{given}");
    let gone = "Only 0 of 30 could be allocated from the lots on the shelf.";
    assert_eq!(told(&refused), json!([409, gone, {}]));
    assert_eq!(stock.stock(item, TODAY).await.on_hand, 0.0);
}

/// Three people want fifteen each, and there are forty. Meanwhile one counts the shelf and one books
/// something in. Whoever comes first, it happens one after another: the ledger of each carton can be read
/// from its first line to its last, nothing leaves that was not there, and what the count expected is what
/// was there at that moment.
#[tokio::test(flavor = "multi_thread")]
async fn what_happens_at_once_happens_one_after_another() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let one = stock.carton(item, "LOT-A", 20.0, json!({})).await;
    let two = stock.carton(item, "LOT-B", 20.0, json!({})).await;
    let wish = stock.for_testina(item, json!({ "quantity": 15 }));
    let sheet = json!({
        "facilityId": stock.main, "occurredOn": TODAY, "reason": "The count of the month",
        "lines": [{ "lotId": two, "counted": 7 }, { "lotId": one, "counted": 9 }],
    });
    let more = stock.delivery(json!([{ "itemId": item, "lotNumber": "LOT-A", "quantity": 4 }]));
    let (clinician, keeper) = (stock.clinician(), stock.keeper());
    let answers: [Answered; 5] = tokio::join!(
        clinician.post(path::DISPENSES, &wish),
        keeper.post(path::COUNTS, &sheet),
        keeper.post(path::ADMINISTRATIONS, &wish),
        clinician.post(path::RECEIPTS, &more),
        keeper.post(path::DISPENSES, &wish),
    )
    .into();
    for answer in &answers {
        // Whoever is given nothing is told how much there was, or that it took too long to find out.
        let refusal = told(answer)[1].as_str().unwrap_or_default().to_owned();
        let refused = refusal.starts_with("Only ") || refusal.starts_with("Somebody is busy with");
        assert!(answer.status == 201 || refused, "{answer}");
    }

    let lines = Filter::default().is("itemId", item);
    let mut lines: Vec<StockMovement> = stock.demo.rows(&lines).await.unwrap();
    lines.sort_by_key(|line| line.lot_seq);
    let mut held = HashMap::from([(one, (0, 0.0)), (two, (0, 0.0))]);
    for line in &lines {
        let (place, balance) = held.get_mut(&line.lot_id).unwrap();
        *place += 1;
        assert_eq!(line.lot_seq, *place, "{lines:?}");
        // Only a count gives a reason.
        if let Some(reason) = &line.reason {
            let expected = format!(", expected {balance})");
            assert!(reason.ends_with(&expected), "{lines:?}");
        }
        let arrives = [StockMovementKind::Receipt, StockMovementKind::CountSurplus];
        *balance += if arrives.contains(&line.kind) {
            line.quantity
        } else {
            -line.quantity
        };
        assert!(*balance >= 0.0, "{lines:?}");
    }
    let left: f64 = held.values().map(|(_, balance)| balance).sum();
    assert_eq!(stock.stock(item, TODAY).await.on_hand, left);
}

/// Neither carton is there when the deliveries begin, so there is no row yet for which the second one
/// could wait.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_carton_that_comes_in_two_deliveries_at_once_is_one() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let line = |number: &str| json!({ "itemId": item, "lotNumber": number, "quantity": 5 });
    let there = stock.delivery(json!([line("NEW-1"), line("NEW-2")]));
    let back = stock.delivery(json!([line("NEW-2"), line("NEW-1")]));
    let (one, other) = (stock.clinician(), stock.keeper());
    let (first, second) = tokio::join!(
        one.post(path::RECEIPTS, &there),
        other.post(path::RECEIPTS, &back),
    );
    let statuses = (first.status, second.status);
    assert_eq!(statuses, (201, 201), "{first} {second}");
    let shelf = stock.stock(item, TODAY).await;
    let mut held = cartons(&shelf.lots);
    held.sort_unstable_by_key(|lot| lot.0);
    assert_eq!(held, [("NEW-1", 10.0), ("NEW-2", 10.0)]);
}
