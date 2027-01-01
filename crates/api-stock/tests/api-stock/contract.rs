//! What holds for every route and every type of this group.

use openrunic_api_core::{
    Method, openapi,
    testing::{Demo, query_there_and_back, there_and_back},
};
use openrunic_api_stock::{
    balances::{BalanceQuery, ExpiringQuery},
    counts::NewCount,
    items::{NewStockItem, StockItemChange, StockItemQuery, UNITS},
    lots::StockLotQuery,
    path,
    receipts::NewReceipt,
    removals::{NewAdministration, NewDispense, NewWastage},
    routes,
    status_changes::NewStatusChange,
};
use openrunic_inventory::StockUnit;
use serde_json::{Value, json};

use crate::{
    access::{ask, everything},
    support::{NOBODY, Stockroom, TODAY, told, with},
};

#[tokio::test]
async fn nobody_gets_past_a_route_who_should_not() {
    let demo = Demo::new(routes()).await.unwrap();
    demo.check_gates().await.unwrap();
}

#[test]
fn every_route_is_published_under_its_name() {
    let document: Value = openapi::document(&routes()).unwrap();
    let paths = document["paths"].as_object().unwrap().values();
    let operations = paths.flat_map(|path| path.as_object().unwrap().values());
    let mut names: Vec<_> = operations
        .map(|operation| {
            let needs = operation["x-openrunic-permission"].as_str().unwrap();
            (operation["operationId"].as_str().unwrap(), needs)
        })
        .collect();
    names.sort_unstable();
    let expected = [
        ("administerStock", "inventory.write"),
        ("changeLotStatus", "inventory.write"),
        ("countStock", "inventory.adjust"),
        ("createStockItem", "inventory.write"),
        ("dispenseStock", "inventory.write"),
        ("listExpiringStock", "inventory.read"),
        ("listReorderStock", "inventory.read"),
        ("listStockItems", "inventory.read"),
        ("listStockLots", "inventory.read"),
        ("readStockItem", "inventory.read"),
        ("readStockItemBalance", "inventory.read"),
        ("receiveStock", "inventory.write"),
        ("updateStockItem", "inventory.write"),
        ("wasteStock", "inventory.write"),
    ];
    assert_eq!(names, expected);

    let answers = |path: &str| {
        let answers = document["paths"][path]["post"]["responses"].as_object();
        answers.unwrap().keys().cloned().collect::<Vec<_>>()
    };
    for refusal in ["400", "404", "409"] {
        assert!(answers(path::DISPENSES).contains(&refusal.to_owned()));
        assert!(answers(path::ADMINISTRATIONS).contains(&refusal.to_owned()));
    }
    assert!(answers(path::WASTAGES).contains(&"409".to_owned()));
}

/// What is answered goes through its type in the tests of the routes, each time that one reads it.
#[test]
fn what_an_app_writes_is_what_the_server_reads() {
    let id = NOBODY;
    let change = json!({
        "name": "N", "rxnormCode": "R", "ndcCode": "D", "cvxCode": "C", "packSize": 0.000001,
        "reorderLevel": 0.5, "controlled": true, "controlledSchedule": "CII", "active": false,
    });
    there_and_back::<StockItemChange>(&change).unwrap();
    let least = json!({ "sku": "S", "name": "N", "unit": "mL" });
    there_and_back::<NewStockItem>(&least).unwrap();
    there_and_back::<NewStockItem>(&with(least, change)).unwrap();

    let act = json!({ "facilityId": id, "occurredOn": TODAY, "note": "N" });
    let carton = json!({ "itemId": id, "lotNumber": "L", "packs": 1.5 });
    let printed = json!({
        "itemId": id, "lotNumber": "L", "quantity": 2.5, "expiresOn": "2027-06-30", "beyondUseDays": 28,
        "manufacturer": "M", "ndcCode": "D", "receivedOn": TODAY,
    });
    let delivery = json!({ "reference": "R", "lines": [carton, printed] });
    there_and_back::<NewReceipt>(&with(act.clone(), delivery)).unwrap();

    let leaving = json!({ "divisible": true, "itemId": id, "patientId": id, "encounterId": id });
    let leaving = with(act.clone(), leaving);
    let course = json!({ "course": { "perDose": 1.5, "dosesPerDay": 2.5, "days": 10.5 } });
    for amount in [course, json!({ "quantity": 2.5 })] {
        let leaving = with(leaving.clone(), amount);
        let dispense = with(leaving.clone(), json!({ "prescriptionId": id }));
        there_and_back::<NewDispense>(&dispense).unwrap();
        let administration = with(leaving, json!({ "immunizationId": id }));
        there_and_back::<NewAdministration>(&administration).unwrap();
    }

    let waste = json!({
        "lotId": id, "quantity": 0.5, "reason": "R", "patientId": id, "witnessedById": id,
    });
    there_and_back::<NewWastage>(&with(act.clone(), waste)).unwrap();
    let count = json!({
        "reference": "R", "reason": "R", "lines": [{ "lotId": id, "counted": 0.5 }],
    });
    there_and_back::<NewCount>(&with(act.clone(), count)).unwrap();
    let notice = json!({
        "reference": "R", "status": "QUARANTINED", "reason": "R", "lotIds": [id],
    });
    there_and_back::<NewStatusChange>(&with(act, notice)).unwrap();

    let page = "page=2&pageSize=5&order=desc";
    let items = format!("{page}&q=ibu&active=true&controlled=false&unit=mL&sort=createdAt");
    query_there_and_back::<StockItemQuery>(&items).unwrap();
    let lots = format!("{page}&facilityId={id}&itemId={id}&status=RECALLED&lotNumber=L");
    let lots = format!("{lots}&expiringBefore={TODAY}&asOf={TODAY}&sort=receivedOn");
    query_there_and_back::<StockLotQuery>(&lots).unwrap();
    let balance = format!("facilityId={id}&asOf={TODAY}");
    query_there_and_back::<BalanceQuery>(&balance).unwrap();
    query_there_and_back::<ExpiringQuery>(&format!("{balance}&itemId={id}&days=365")).unwrap();
}

#[test]
fn every_unit_is_offered_once() {
    // A unit that is added does not compile here until somebody has thought of the list as well.
    let name = |unit| match unit {
        StockUnit::Each => "each",
        StockUnit::Tablet => "tablet",
        StockUnit::Capsule => "capsule",
        StockUnit::Millilitre => "mL",
        StockUnit::Milligram => "mg",
        StockUnit::Dose => "dose",
        StockUnit::Vial => "vial",
        StockUnit::Gram => "gram",
        StockUnit::Patch => "patch",
    };
    let units = serde_json::to_value(UNITS).unwrap();
    assert_eq!(units, json!(UNITS.map(name)));
    let mut names = UNITS.map(name).to_vec();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), 9);

    let item = |unit: &str| json!({ "sku": "S", "name": "N", "unit": unit });
    for unit in UNITS.map(name) {
        there_and_back::<NewStockItem>(&item(unit)).unwrap();
    }
    // Two of them are written as a scale writes them, and in capitals they would be something else.
    for other in ["box", "TABLET", "ml", "MG", ""] {
        there_and_back::<NewStockItem>(&item(other)).unwrap_err();
    }
}

/// Every kind of body, with a figure and a text wherever one can be.
fn bodies(text: &str, figure: f64) -> [(&'static str, Value); 8] {
    let id = NOBODY;
    let act = json!({ "facilityId": id, "occurredOn": TODAY, "note": text });
    let leaving = json!({ "divisible": true, "itemId": id, "patientId": id });
    let leaving = with(act.clone(), leaving);
    let course = json!({ "perDose": figure, "dosesPerDay": figure, "days": figure });
    let carton = json!({
        "itemId": id, "lotNumber": text, "manufacturer": text, "ndcCode": text, "packs": figure,
    });
    let units = json!({ "itemId": id, "lotNumber": text, "quantity": figure });
    let said = json!({ "reference": text, "reason": text });
    let waste = json!({ "lotId": id, "quantity": figure, "reason": text });
    let count = json!({ "lines": [{ "lotId": id, "counted": 1 }] });
    let notice = json!({ "status": "RECALLED", "lotIds": [id] });
    let delivery = json!({ "reference": text, "lines": [carton, units] });
    let item = json!({
        "sku": text, "name": text, "unit": "mL", "rxnormCode": text, "ndcCode": text, "cvxCode": text,
        "packSize": figure, "controlledSchedule": text,
    });
    [
        (path::ITEMS, item),
        (path::RECEIPTS, with(act.clone(), delivery)),
        (
            path::DISPENSES,
            with(leaving.clone(), json!({ "course": course })),
        ),
        (
            path::DISPENSES,
            with(leaving.clone(), json!({ "quantity": figure })),
        ),
        (
            path::ADMINISTRATIONS,
            with(leaving, json!({ "quantity": figure })),
        ),
        (path::WASTAGES, with(act.clone(), waste)),
        (path::COUNTS, with(with(act.clone(), said.clone()), count)),
        (path::STATUS_CHANGES, with(with(act, said), notice)),
    ]
}

#[tokio::test]
async fn a_text_that_is_only_space_is_refused() {
    let stock = Stockroom::open().await;
    let keeper = stock.keeper();
    let blank = "Too small: expected string to have >=1 characters";
    let refused = |fields: &[&str]| {
        let fields = fields
            .iter()
            .map(|field| ((*field).to_owned(), json!(blank)));
        Value::Object(fields.collect())
    };
    let expected: [&[&str]; 8] = [
        &[
            "sku",
            "name",
            "rxnormCode",
            "ndcCode",
            "cvxCode",
            "controlledSchedule",
        ],
        &[
            "note",
            "reference",
            "lines.0.lotNumber",
            "lines.0.manufacturer",
            "lines.0.ndcCode",
            "lines.1.lotNumber",
        ],
        &["note"],
        &["note"],
        &["note"],
        &["note", "reason"],
        &["note", "reference", "reason"],
        &["note", "reference", "reason"],
    ];
    // What is invisible is no text either, whichever kind of it somebody has pasted, and nothing at all is none.
    for text in ["", " ", "\t\n", "\u{a0}\u{feff}"] {
        for ((address, body), fields) in bodies(text, 1.0).iter().zip(expected) {
            let answer = told(&keeper.post(address, body).await);
            let fields = refused(fields);
            assert_eq!(
                (&answer[0], &answer[2]),
                (&json!(422), &fields),
                "{address}"
            );
        }
    }

    let change = json!({
        "name": " ", "rxnormCode": " ", "ndcCode": " ", "cvxCode": " ", "controlledSchedule": " ",
    });
    let answer = told(&keeper.patch(&path::item(NOBODY), &change).await);
    let fields = [
        "name",
        "rxnormCode",
        "ndcCode",
        "cvxCode",
        "controlledSchedule",
    ];
    assert_eq!(answer[2], refused(&fields));
    let lots = format!("{}?facilityId={}&lotNumber=%20", path::LOTS, stock.main);
    for (address, field) in [(format!("{}?q=%20", path::ITEMS), "q"), (lots, "lotNumber")] {
        let answer = told(&keeper.get(&address).await);
        assert_eq!(
            (&answer[0], &answer[2]),
            (&json!(400), &json!({ field: blank }))
        );
    }
}

#[tokio::test]
async fn a_figure_the_ledger_would_have_to_round_is_refused() {
    let stock = Stockroom::open().await;
    let keeper = stock.keeper();
    let expected: [&[&str]; 6] = [
        &["packSize"],
        &["lines.0.packs", "lines.1.quantity"],
        &["course.perDose", "course.dosesPerDay", "course.days"],
        &["quantity"],
        &["quantity"],
        &["quantity"],
    ];
    let too_fine = "must be a whole number of six-decimal stock units";
    for (figure, message) in [
        (1.000_000_1, Some(too_fine)),
        (0.0, None),
        (9_007_199_255.0, None),
    ] {
        for ((address, body), fields) in bodies("text", figure).iter().zip(expected) {
            let answer = told(&keeper.post(address, body).await);
            assert_eq!(answer[0], 422, "{address} takes {figure}");
            let told = answer[2].as_object().unwrap();
            assert_eq!(told.len(), fields.len(), "{answer}");
            for field in fields {
                let said = told
                    .get(*field)
                    .unwrap_or_else(|| panic!("{field}: {answer}"));
                assert!(message.is_none_or(|message| said == message), "{answer}");
            }
        }
    }
    let change = async |change: Value| keeper.patch(&path::item(NOBODY), &change).await;
    let answer = told(&change(json!({ "packSize": 1.000_000_1 })).await);
    assert_eq!(answer[2], json!({ "packSize": too_fine }));
    // The highest level that fits the column, and the first that does not.
    for (level, status) in [(999_999_999_999_i64, 404), (1_000_000_000_000, 422)] {
        let answer = change(json!({ "reorderLevel": level })).await;
        assert_eq!(answer.status, status, "{level}: {answer}");
    }
}

/// Postgres has no year 0, and after the last day there is no other.
#[tokio::test]
async fn a_day_at_the_edge_of_the_calendar_is_no_mistake_of_ours() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let printed = json!({ "expiresOn": "9999-12-31", "beyondUseDays": 3650 });
    let lot = stock.carton(item, "LOT-A", 9.0, printed).await;
    let keeper = stock.keeper();
    let line = json!({
        "itemId": item, "lotNumber": "LOT-B", "quantity": 1, "expiresOn": TODAY, "receivedOn": TODAY,
    });
    let before = format!(
        "{}?facilityId={}&expiringBefore={TODAY}",
        path::LOTS,
        stock.main
    );
    let mut wishes = everything(stock.main, item, lot, stock.testina);
    wishes.push((Method::GET, before, Value::Null));
    wishes.push((
        Method::POST,
        path::RECEIPTS.to_owned(),
        stock.delivery(json!([line])),
    ));
    for day in ["0000-01-01", "9999-12-31"] {
        for (method, address, body) in &wishes {
            let body = body.to_string().replace(TODAY, day).parse().unwrap();
            let wish = (method.clone(), address.replace(TODAY, day), body);
            let answer = ask(&keeper, &wish).await;
            assert!(answer.status < 500, "{} on {day}: {answer}", wish.1);
        }
    }
}
