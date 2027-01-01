//! The catalogue.

use openrunic_api_core::Page;
use openrunic_api_stock::{items::StockItemAnswer, path};
use serde_json::{Value, json};

use crate::support::{Stockroom, done, seen, told};

#[tokio::test]
async fn an_item_is_added_changed_and_read_again() {
    let stock = Stockroom::open().await;
    let clinician = stock.clinician();
    let new = json!({
        "sku": " VAR-1 ", "name": "Varicella vaccine", "unit": "vial", "rxnormCode": "1", "ndcCode": "2",
        "cvxCode": "21", "packSize": 10, "reorderLevel": 2.5, "controlled": true,
        "controlledSchedule": "4", "active": false,
    });
    let answer = clinician.post(path::ITEMS, &new).await;
    assert_eq!(answer.status, 201, "{answer}");
    let item: StockItemAnswer = answer.json().unwrap();
    assert_eq!(answer.header("location"), path::item(item.id));
    // The space came with the code when it was copied. Nobody finds an item that is filed under it.
    let texts = [&item.sku, &item.name, &item.unit];
    assert_eq!(texts, ["VAR-1", "Varicella vaccine", "vial"]);
    let codes = [
        &item.rxnorm_code,
        &item.ndc_code,
        &item.cvx_code,
        &item.controlled_schedule,
    ];
    assert_eq!(
        codes.map(Option::as_deref),
        [Some("1"), Some("2"), Some("21"), Some("4")]
    );
    let figures = (item.pack_size, item.reorder_level);
    assert_eq!(figures, (Some(10.0), Some(2.5)));
    assert_eq!((item.controlled, item.active), (true, false));

    let address = path::item(item.id);
    let change = json!({ "reorderLevel": 0, "active": true, "name": "Varicella" });
    let answer = clinician.patch(&address, &change).await;
    assert_eq!(answer.status, 200, "{answer}");
    let changed: StockItemAnswer = answer.json().unwrap();
    let expected = StockItemAnswer {
        reorder_level: Some(0.0),
        active: true,
        name: "Varicella".to_owned(),
        updated_at: changed.updated_at,
        ..item
    };
    assert_eq!(changed, expected);
    assert_eq!(
        seen::<StockItemAnswer>(&clinician, &address).await,
        expected
    );

    // What is not said is what an item usually is.
    let least = json!({ "sku": "S", "name": "N", "unit": "mL" });
    let item: StockItemAnswer = done(&clinician, path::ITEMS, &least).await;
    assert_eq!((item.controlled, item.active), (false, true));
    assert_eq!((item.pack_size, item.reorder_level), (None, None));
}

#[tokio::test]
async fn two_items_cannot_have_one_code() {
    let stock = Stockroom::open().await;
    let again = json!({ "sku": "AMOX-500", "name": "Another", "unit": "tablet" });
    let answer = stock.clinician().post(path::ITEMS, &again).await;
    let taken = "A stock item with sku AMOX-500 already exists.";
    assert_eq!(told(&answer), json!([409, taken, {}]));
}

/// Called boxes instead of tablets, everything that was ever counted would be a different amount.
#[tokio::test]
async fn the_code_and_the_unit_of_an_item_stay_what_they_are() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    for (field, value) in [("unit", "tablet"), ("sku", "IBU-201")] {
        let answer = stock
            .clinician()
            .patch(&path::item(item), &json!({ field: value }))
            .await;
        assert_eq!(answer.status, 422, "{answer}");
        assert!(told(&answer)[2].to_string().contains(field), "{answer}");
    }
}

#[tokio::test]
async fn the_catalogue_is_searched_by_code_and_by_name() {
    let stock = Stockroom::open().await;
    stock
        .item(json!({ "sku": "ZZ-100%", "name": "Aspirin_1" }))
        .await;
    let gone = json!({
        "sku": "OLD-1", "name": "Codeine", "active": false, "controlled": true, "unit": "mL",
        "createdAt": "2020-01-01T00:00:00.000Z",
    });
    stock.item(gone).await;
    let codes = async |query: &str| {
        let address = format!("{}?{query}", path::ITEMS);
        let page: Page<StockItemAnswer> = seen(&stock.clinician(), &address).await;
        assert_eq!(usize::try_from(page.page.total).unwrap(), page.data.len());
        let codes = page.data.into_iter().map(|item| item.sku);
        codes.collect::<Vec<_>>().join(" ")
    };
    let everything = "AMOX-500 ZZ-100% OLD-1 LISI-10 LORA-1 METF-500 NACL-0-9";
    assert_eq!(codes("").await, everything);
    // One is found by its code, another by its name, in capitals or not and without the space around it.
    assert_eq!(codes("q=amox").await, "AMOX-500");
    assert_eq!(codes("q=%20ASPIRIN%20").await, "ZZ-100%");
    assert_eq!(
        codes("q=1&sort=sku").await,
        "LISI-10 LORA-1 NACL-0-9 OLD-1 ZZ-100%"
    );
    // What means something to the database means itself.
    assert_eq!(codes("q=0%25").await, "ZZ-100%");
    assert_eq!(codes("q=n_1").await, "ZZ-100%");
    assert_eq!(codes("active=false").await, "OLD-1");
    assert_eq!(codes("controlled=true").await, "OLD-1 LORA-1");
    assert_eq!(codes("controlled=true&active=true").await, "LORA-1");
    assert_eq!(codes("unit=mL&sort=sku&order=desc").await, "OLD-1 NACL-0-9");
    assert!(codes("sort=createdAt").await.starts_with("OLD-1 "));
    let one: Value = seen(
        &stock.clinician(),
        &format!("{}?pageSize=1&page=2", path::ITEMS),
    )
    .await;
    assert_eq!(
        (&one["data"][0]["sku"], &one["page"]["total"]),
        (&json!("ZZ-100%"), &json!(7))
    );
}
