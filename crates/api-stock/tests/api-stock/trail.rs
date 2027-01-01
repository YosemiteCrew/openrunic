//! What whoever looks into missing stock finds in the audit trail.

use openrunic_api_stock::{path, postings::StockPostingAnswer};
use openrunic_database::tables::records::AuditEvent;
use serde_json::{Value, json};

use crate::support::{Stockroom, TODAY, done};

#[tokio::test]
async fn everything_that_happens_says_which_cartons_and_how_much() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    stock
        .carton(item, "LOT-A", 12.0, json!({ "expiresOn": "2027-01-01" }))
        .await;
    let lot = stock
        .carton(item, "LOT-B", 30.0, json!({ "expiresOn": "2027-02-01" }))
        .await;
    let clinician = stock.clinician();
    let body = stock.for_testina(item, json!({}));
    let posting: StockPostingAnswer = done(&clinician, path::DISPENSES, &body).await;
    let entries = stock.entries("stock.posted").await;
    let [_, _, entry] = entries.as_slice() else {
        panic!("one for each thing that happened: {entries:?}");
    };
    assert_eq!(entry.target_type, "StockPosting");
    assert_eq!(
        entry.target_id.as_deref(),
        Some(posting.id.to_string().as_str())
    );
    assert_eq!(
        (entry.actor_id.clone(), entry.patient_id),
        (clinician.user.to_string(), Some(stock.testina))
    );
    assert_eq!(entry.facility_id, Some(stock.main));
    let lines = posting.movements.iter().map(|line| {
        json!({ "id": line.id, "lotId": line.lot_id, "kind": "DISPENSE", "quantity": line.quantity })
    });
    let lines: Vec<Value> = lines.collect();
    assert_eq!(lines.len(), 2);
    let metadata = entry.metadata.as_ref().unwrap();
    assert_eq!(
        (&metadata["kind"], &metadata["movements"]),
        (&json!("DISPENSE"), &json!(lines))
    );
    assert!(metadata.get("statusChanges").is_none(), "{metadata}");
    assert_eq!(stock.entries("stock.posting.created").await.len(), 3);

    // A recall moves nothing, so the cartons and their new state are said instead.
    let recall = stock.recall(&[lot], json!({}));
    done::<Value>(&clinician, path::STATUS_CHANGES, &recall).await;
    let entries = stock.entries("stock.posted").await;
    let entry = entries.last().unwrap().metadata.as_ref().unwrap();
    assert_eq!(
        (&entry["kind"], &entry["movements"]),
        (&json!("STATUS_CHANGE"), &json!([]))
    );
    let [change] = entry["statusChanges"].as_array().unwrap().as_slice() else {
        panic!("{entry}");
    };
    assert_eq!(
        (&change["lotId"], &change["status"]),
        (&json!(lot), &json!("RECALLED"))
    );
    assert!(change["id"].is_string());
    // Whoever looks for the carton itself finds that it came, and what became of it.
    let of_it = |entries: Vec<AuditEvent>| {
        let entries = entries.into_iter();
        let of_it = entries.filter(|entry| entry.target_id == Some(lot.to_string()));
        let states = of_it.map(|entry| entry.metadata.unwrap()["status"].clone());
        states.collect::<Vec<_>>()
    };
    assert_eq!(
        of_it(stock.entries("stock.lot.created").await),
        ["AVAILABLE"]
    );
    assert_eq!(
        of_it(stock.entries("stock.lot.updated").await),
        ["RECALLED"]
    );
}

/// Who looked at the shelves is worth knowing when something is gone from them.
#[tokio::test]
async fn whoever_asks_how_much_there_is_is_written_down() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    stock.stock(item, TODAY).await;
    let clinician = stock.clinician();
    for report in [path::EXPIRING, path::REORDER] {
        let address = format!("{report}?facilityId={}&asOf={TODAY}", stock.main);
        assert_eq!(clinician.get(&address).await.status, 200);
    }
    let entries = stock.entries("stock.balance.read").await;
    let entries: Vec<_> = entries
        .iter()
        .map(|entry| {
            assert_eq!(
                (entry.actor_id.clone(), entry.facility_id),
                (clinician.user.to_string(), Some(stock.main))
            );
            assert_eq!(entry.metadata.as_ref().unwrap()["asOf"], TODAY);
            (entry.target_type.clone(), entry.target_id.clone().unwrap())
        })
        .collect();
    let site = ("Facility".to_owned(), stock.main.to_string());
    assert_eq!(
        entries,
        [
            ("StockItem".to_owned(), item.to_string()),
            site.clone(),
            site
        ]
    );
}
