//! What the shelves are said to hold.

use openrunic_api_core::{Page, testing::Person};
use openrunic_api_stock::{
    balances::{ExpiringStock, ItemStock, ItemToOrder, ReorderList},
    lots::StockLotAnswer,
    path,
    postings::{StockMovementAnswer, StockPostingAnswer},
};
use openrunic_database::tables::{
    practice::Facility,
    stock::{StockLot, StockLotStatus, StockMovement},
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{NOBODY, Stockroom, TODAY, cartons, done, seen, told, with};

#[tokio::test]
async fn the_cartons_of_a_site_are_listed_by_when_they_go_off() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let other = stock.item(json!({ "sku": "OTHER" })).await;
    let printed = |expires: &str, received: &str| json!({ "expiresOn": expires, "receivedOn": received, "manufacturer": "Testicorp" });
    stock
        .carton(item, "NEVER", 1.0, json!({ "receivedOn": "2026-05-01" }))
        .await;
    let long = stock
        .carton(item, "LONG", 1.0, printed("2027-12-01", "2026-07-01"))
        .await;
    let short = stock
        .carton(item, "SHORT", 1.0, printed("2026-09-01", "2026-06-01"))
        .await;
    stock
        .carton(other, "SHORT", 1.0, printed("2026-10-01", "2026-06-01"))
        .await;
    stock
        .carton_at(stock.annex, item, "ANNEX", 1.0, json!({}))
        .await;
    let recall = stock.recall(&[long], json!({}));
    done::<Value>(&stock.keeper(), path::STATUS_CHANGES, &recall).await;

    let list = async |query: &str| {
        let address = format!("{}?facilityId={}&{query}", path::LOTS, stock.main);
        seen::<Page<StockLotAnswer>>(&stock.clinician(), &address).await
    };
    let numbers = async |query: &str| {
        let page = list(query).await;
        assert_eq!(usize::try_from(page.page.total).unwrap(), page.data.len());
        let numbers = page.data.into_iter().map(|lot| lot.lot_number);
        numbers.collect::<Vec<_>>().join(" ")
    };
    let of_it = format!("itemId={item}");
    // One that never goes off can wait the longest.
    assert_eq!(numbers(&of_it).await, "SHORT LONG NEVER");
    assert_eq!(
        numbers(&format!("{of_it}&order=desc")).await,
        "NEVER LONG SHORT"
    );
    assert_eq!(
        numbers(&format!("{of_it}&sort=receivedOn")).await,
        "NEVER SHORT LONG"
    );
    assert_eq!(
        numbers(&format!("{of_it}&sort=lotNumber")).await,
        "LONG NEVER SHORT"
    );
    assert_eq!(
        numbers(&format!("{of_it}&sort=createdAt")).await,
        "NEVER LONG SHORT"
    );
    assert_eq!(
        numbers(&format!("{of_it}&status=AVAILABLE")).await,
        "SHORT NEVER"
    );
    assert_eq!(numbers("status=RECALLED").await, "LONG");
    assert_eq!(numbers("lotNumber=%20SHORT%20").await, "SHORT SHORT");
    assert_eq!(numbers("lotNumber=SHOR").await, "");
    // The day itself is not before it, and one that never goes off is not either.
    assert_eq!(
        numbers(&format!("{of_it}&expiringBefore=2027-12-01")).await,
        "SHORT"
    );
    assert_eq!(
        numbers(&format!("{of_it}&expiringBefore=2027-12-02")).await,
        "SHORT LONG"
    );

    let page = list("pageSize=1&lotNumber=SHORT").await;
    assert_eq!((page.data.len(), page.page.total), (1, 2));
    let lot = &page.data[0];
    assert_eq!(
        (lot.id, lot.item_id, lot.facility_id),
        (short, item, stock.main)
    );
    assert_eq!(
        (lot.status, lot.opened_on, lot.beyond_use_days),
        (StockLotStatus::Available, None, None)
    );
    assert_eq!(lot.received_on.to_string(), "2026-06-01");
    assert_eq!(
        (lot.manufacturer.as_deref(), lot.ndc_code.as_deref()),
        (Some("Testicorp"), None)
    );
}

/// They would agree for every carton that was never recalled, so nobody would notice when they do not.
#[tokio::test]
async fn a_state_and_a_day_are_not_asked_for_at_once() {
    let stock = Stockroom::open().await;
    let address = format!(
        "{}?facilityId={}&status=AVAILABLE&asOf={TODAY}",
        path::LOTS,
        stock.main
    );
    let answer = told(&stock.clinician().get(&address).await);
    let detail = "Ask for a status filter or an as-of date, not both.";
    let why = json!({ "asOf": "cannot be combined with status" });
    assert_eq!(answer, json!([422, detail, why]));
}

#[tokio::test]
async fn what_is_there_and_what_can_be_used_are_two_figures() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    stock
        .carton(item, "GOOD", 50.0, json!({ "expiresOn": TODAY }))
        .await;
    stock
        .carton(item, "OLD", 30.0, json!({ "expiresOn": "2026-08-16" }))
        .await;
    stock
        .carton(item, "LATER", 7.0, json!({ "receivedOn": "2026-08-18" }))
        .await;
    let held = stock
        .carton(item, "HELD", 20.0, json!({ "receivedOn": "2026-07-01" }))
        .await;
    let notice = stock.recall(&[held], json!({ "status": "QUARANTINED" }));
    done::<Value>(&stock.keeper(), path::STATUS_CHANGES, &notice).await;
    let never = json!({
        "itemId": item, "facilityId": stock.main, "lotNumber": "EMPTY", "receivedOn": "2026-08-01",
    });
    stock.add::<StockLot>(never).await;

    let shelf = stock.stock(item, TODAY).await;
    assert_eq!((shelf.item_id, shelf.facility_id), (item, stock.main));
    assert_eq!(shelf.as_of.to_string(), TODAY);
    // The last day that is printed on a carton is one on which it can be used. One that was never filled
    // is listed all the same, or nobody would notice that it is empty.
    assert_eq!(cartons(&shelf.lots), [("GOOD", 50.0), ("EMPTY", 0.0)]);
    assert_eq!(
        cartons(&shelf.unusable),
        [("HELD", 20.0), ("OLD", 30.0), ("LATER", 7.0)]
    );
    assert_eq!((shelf.on_hand, shelf.usable), (107.0, 50.0));
    // It is time to order when that much is left, and not only afterwards.
    assert!(shelf.needs_reorder);
    let good = &shelf.lots[0];
    assert_eq!(
        (good.last_usable_day, good.unusable_reason.as_deref()),
        (Some(shelf.as_of), None)
    );
    let held = &shelf.unusable[0];
    assert_eq!(
        (held.lot_id == shelf.lots[0].lot_id, held.status),
        (false, StockLotStatus::Quarantined)
    );
    assert!(
        held.unusable_reason
            .as_deref()
            .unwrap()
            .contains("quarantined")
    );

    // The day before, the one had not gone off yet, and before the notice the other was good.
    let earlier = stock.stock(item, "2026-08-09").await;
    let mut lots = cartons(&earlier.lots);
    lots.sort_unstable_by_key(|lot| lot.0);
    assert_eq!(
        lots,
        [
            ("EMPTY", 0.0),
            ("GOOD", 50.0),
            ("HELD", 20.0),
            ("OLD", 30.0)
        ]
    );
    assert!(!earlier.needs_reorder);
    let statuses = earlier.lots.iter().map(|lot| lot.status);
    assert!(statuses.eq([StockLotStatus::Available; 4]));
}

/// A line behind the back of the API, at this place in the ledger of a carton. It is like the first one
/// but for what is changed.
fn line(first: &StockMovementAnswer, place: i32, changes: Value) -> Value {
    let same = json!({
        "postingId": first.posting_id, "lotId": first.lot_id, "itemId": first.item_id,
        "facilityId": first.facility_id, "kind": first.kind, "quantity": first.quantity,
        "occurredOn": first.occurred_on, "actorId": first.actor_id, "lotSeq": place,
    });
    with(same, changes)
}

/// The balance of a part of the ledger is a wrong number that looks like any other.
#[tokio::test]
async fn a_long_ledger_is_added_up_to_its_last_line() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({ "reorderLevel": null })).await;
    let carton = json!([{ "itemId": item, "lotNumber": "LOT-A", "quantity": 0.1 }]);
    let delivery = stock.delivery(carton);
    let first: StockPostingAnswer = done(&stock.keeper(), path::RECEIPTS, &delivery).await;
    // More than any list has on one page.
    let practice = stock.demo.open().await.unwrap();
    for place in 2..=300 {
        let line = line(&first.movements[0], place, json!({}));
        practice.insert::<StockMovement>(&line).await.unwrap();
    }
    practice.commit().await.unwrap();
    let shelf = stock.stock(item, TODAY).await;
    // Three hundred tenths are thirty exactly, and not a little less.
    assert_eq!((shelf.on_hand, shelf.usable), (30.0, 30.0));
    // Without a level nobody wants to be told.
    assert!(!shelf.needs_reorder);
}

/// Nothing here writes that something came back or went to another site. The ledger knows both, and a
/// line that counted the wrong way round would make the difference twice as large.
#[tokio::test]
async fn every_kind_of_line_counts_in_its_own_direction() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let carton = json!([{ "itemId": item, "lotNumber": "LOT-A", "quantity": 1000 }]);
    let delivery = stock.delivery(carton);
    let first: StockPostingAnswer = done(&stock.keeper(), path::RECEIPTS, &delivery).await;
    // No two sets of these add up to the same.
    let lines = [
        ("RETURN", 1),
        ("TRANSFER_IN", 2),
        ("COUNT_SURPLUS", 4),
        ("DISPENSE", 8),
        ("ADMINISTER", 16),
        ("WASTE", 32),
        ("TRANSFER_OUT", 64),
        ("COUNT_SHORTFALL", 128),
    ];
    for (place, (kind, quantity)) in (2..).zip(lines) {
        let change = json!({ "kind": kind, "quantity": quantity, "reason": "Told by hand" });
        let line = line(&first.movements[0], place, change);
        stock.add::<StockMovement>(line).await;
    }
    let shelf = stock.stock(item, TODAY).await;
    assert_eq!(
        shelf.on_hand,
        f64::from(1000 + 1 + 2 + 4 - 8 - 16 - 32 - 64 - 128)
    );
}

#[tokio::test]
async fn what_goes_off_soon_is_listed_unless_it_is_empty_or_gone_already() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let other = stock.item(json!({ "sku": "OTHER" })).await;
    stock
        .carton(item, "THIRTY", 10.0, json!({ "expiresOn": "2026-09-16" }))
        .await;
    stock
        .carton(
            item,
            "THIRTY-ONE",
            10.0,
            json!({ "expiresOn": "2026-09-17" }),
        )
        .await;
    stock
        .carton(item, "SOON", 10.0, json!({ "expiresOn": "2026-08-25" }))
        .await;
    stock
        .carton(item, "GONE", 10.0, json!({ "expiresOn": "2026-08-16" }))
        .await;
    let empty = stock
        .carton(item, "EMPTY", 10.0, json!({ "expiresOn": "2026-08-26" }))
        .await;
    stock
        .carton(other, "OTHER", 10.0, json!({ "expiresOn": "2026-08-20" }))
        .await;
    let waste = json!({
        "facilityId": stock.main, "occurredOn": TODAY, "lotId": empty, "quantity": 10, "reason": "warm",
    });
    done::<Value>(&stock.clinician(), path::WASTAGES, &waste).await;

    let expiring = async |query: &str| {
        let site = stock.main;
        let address = format!("{}?facilityId={site}&asOf={TODAY}{query}", path::EXPIRING);
        let tray: ExpiringStock = seen(&stock.clinician(), &address).await;
        assert_eq!(tray.as_of.to_string(), TODAY);
        let numbers = tray.data.into_iter().map(|lot| lot.lot.lot_number);
        (
            tray.through.to_string(),
            numbers.collect::<Vec<_>>().join(" "),
        )
    };
    let of_it = format!("&itemId={item}");
    let expected = ("2026-09-16".to_owned(), "SOON THIRTY".to_owned());
    assert_eq!(expiring(&of_it).await, expected);
    let expected = ("2026-09-17".to_owned(), "SOON THIRTY THIRTY-ONE".to_owned());
    assert_eq!(expiring(&format!("{of_it}&days=31")).await, expected);
    assert_eq!(expiring("&days=0").await, (TODAY.to_owned(), String::new()));
    // The amoxicillin of the demo practice goes off on the seventh of September.
    assert_eq!(expiring("&days=21").await.1, "OTHER SOON AMOX-500-L1");

    let person = stock.clinician();
    let address = format!("{}?facilityId={}", path::EXPIRING, stock.main);
    for days in ["366", "-1", "1.5", "", "many"] {
        let answer = person.get(&format!("{address}&days={days}")).await;
        assert_eq!(answer.status, 400, "days={days}: {answer}");
    }
}

/// A hundred that have gone off are a full shelf from which nobody can be given anything.
#[tokio::test]
async fn what_has_to_be_ordered_is_judged_by_what_can_be_used() {
    let stock = Stockroom::open().await;
    let expired = stock.item(json!({ "sku": "B", "name": "Bandage" })).await;
    stock
        .carton(
            expired,
            "LOT-A",
            100.0,
            json!({ "expiresOn": "2026-08-02" }),
        )
        .await;
    let level = stock
        .item(json!({ "sku": "C", "name": "Compress", "reorderLevel": 5 }))
        .await;
    stock.carton(level, "LOT-A", 5.0, json!({})).await;
    let enough = stock
        .item(json!({ "sku": "D", "name": "Dressing", "reorderLevel": 5 }))
        .await;
    stock.carton(enough, "LOT-A", 5.000_001, json!({})).await;
    stock
        .item(json!({ "sku": "E", "name": "Elastic", "reorderLevel": null }))
        .await;
    stock
        .item(json!({ "sku": "F", "name": "Foil", "active": false }))
        .await;
    // Nobody can count as much as this, so there is always too little of it.
    let level = json!({ "sku": "A", "name": "All of it", "reorderLevel": 999_999_999_999_i64 });
    stock.item(level).await;

    let address = format!("{}?facilityId={}&asOf={TODAY}", path::REORDER, stock.main);
    let list: ReorderList = seen(&stock.clinician(), &address).await;
    assert_eq!(list.as_of.to_string(), TODAY);
    let codes: Vec<_> = list.data.iter().map(|item| item.sku.as_str()).collect();
    // More lorazepam was handed out in the demo practice than had come.
    assert_eq!(codes, ["A", "B", "C", "LORA-1"]);
    let expected = ItemToOrder {
        item_id: expired,
        sku: "B".to_owned(),
        name: "Bandage".to_owned(),
        unit: "tablet".to_owned(),
        reorder_level: 50.0,
        on_hand: 100.0,
        usable: 0.0,
    };
    assert_eq!(list.data[1], expected);
    let lorazepam = &list.data[3];
    assert_eq!((lorazepam.on_hand, lorazepam.usable), (-20.0, 0.0));
}

#[tokio::test]
async fn an_item_or_a_site_that_is_not_there_is_no_empty_shelf() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let admin = stock.demo.signed_in_as("admin");
    let ask = async |address: String, site: Uuid| {
        told(&admin.get(&format!("{address}?facilityId={site}")).await)
    };
    let no_item = json!([404, "No such stock item.", {}]);
    assert_eq!(ask(path::stock_of(NOBODY), stock.main).await, no_item);
    let no_site = json!([404, "No such facility.", {}]);
    for address in [
        &path::stock_of(item),
        path::LOTS,
        path::EXPIRING,
        path::REORDER,
    ] {
        assert_eq!(ask(address.to_owned(), NOBODY).await, no_site, "{address}");
        // And nobody is told about all sites at once.
        assert_eq!(admin.get(address).await.status, 400, "{address}");
    }
}

/// Today at a site, as a report about it says.
async fn today_at(person: &Person<'_>, site: Uuid) -> String {
    let address = format!("{}?facilityId={site}", path::EXPIRING);
    seen::<ExpiringStock>(person, &address)
        .await
        .as_of
        .to_string()
}

/// One of these sites is twenty-five hours ahead of the other, so it is never the same day at both. By the
/// clock of the server it would be.
#[tokio::test]
async fn today_is_the_day_where_the_shelf_is() {
    let stock = Stockroom::open().await;
    let site = async |code: &str, zone: &str| {
        let site = json!({ "code": code, "name": code, "timezone": zone, "posCode": "11" });
        stock.add::<Facility>(site).await.id
    };
    let ahead = site("KIR", "Pacific/Kiritimati").await;
    let behind = site("PAG", "Pacific/Pago_Pago").await;
    let admin = stock.demo.signed_in_as("admin");
    let (later, earlier) = (
        today_at(&admin, ahead).await,
        today_at(&admin, behind).await,
    );
    assert!(later > earlier, "{later} and {earlier}");

    let item = stock.item(json!({})).await;
    let shelf = format!("{}?facilityId={behind}", path::stock_of(item));
    assert_eq!(
        seen::<ItemStock>(&admin, &shelf).await.as_of.to_string(),
        earlier
    );
    let there = stock.carton_at(ahead, item, "LOT-A", 1.0, json!({})).await;
    let here = stock.carton_at(behind, item, "LOT-A", 1.0, json!({})).await;
    // What is recorded for today at the one site is about tomorrow at the other.
    let recall = |site: Uuid, lot: Uuid| {
        stock.recall(&[lot], json!({ "facilityId": site, "occurredOn": later }))
    };
    let answer = told(
        &admin
            .post(path::STATUS_CHANGES, &recall(behind, here))
            .await,
    );
    let why = json!({ "occurredOn": format!("later than {earlier} at that site") });
    let detail = "A status change cannot be dated in the future.";
    assert_eq!(answer, json!([422, detail, why]));
    done::<Value>(&admin, path::STATUS_CHANGES, &recall(ahead, there)).await;
    let lots = format!("{}?facilityId={ahead}", path::LOTS);
    let lots: Page<StockLotAnswer> = seen(&admin, &lots).await;
    assert_eq!(lots.data[0].status, StockLotStatus::Recalled);
}

/// A table can hold what no request could have put there.
#[tokio::test]
async fn a_row_that_makes_no_sense_is_not_added_up() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let lot = json!({
        "itemId": item, "facilityId": stock.main, "lotNumber": "LOT-A", "receivedOn": "2026-08-01",
        "openedOn": "2026-08-01", "beyondUseDays": -1,
    });
    stock.add::<StockLot>(with(lot, json!({}))).await;
    let address = format!("{}?facilityId={}", path::stock_of(item), stock.main);
    let answer = stock.clinician().get(&address).await;
    assert_eq!(answer.status, 500, "{answer}");
    assert!(!answer.text().contains("out of range"), "{answer}");
}
