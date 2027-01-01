//! What happens when cartons are recalled, set aside, retired, or released again.

use openrunic_api_core::Page;
use openrunic_api_stock::{
    lots::StockLotAnswer,
    path,
    status_changes::{LotChanged, StatusChangeAnswer},
};
use openrunic_database::{
    Filter,
    tables::stock::{StockLot, StockLotStatus, StockLotStatusChange, StockPostingKind},
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{NOBODY, Stockroom, TODAY, done, seen, told};

const BEFORE: &str = "2026-08-09";
const RECALLED_ON: &str = "2026-08-10";

impl Stockroom {
    /// The state that is reported for a carton on a day, or now.
    async fn state(&self, number: &str, day: Option<&str>) -> StockLotStatus {
        let day = day.map(|day| format!("&asOf={day}")).unwrap_or_default();
        let address = format!(
            "{}?facilityId={}&lotNumber={number}{day}",
            path::LOTS,
            self.main
        );
        let lots: Page<StockLotAnswer> = seen(&self.clinician(), &address).await;
        lots.data[0].status
    }

    /// The cartons that are in this state now.
    async fn in_state(&self, status: &str) -> Vec<Uuid> {
        let address = format!("{}?facilityId={}&status={status}", path::LOTS, self.main);
        let lots: Page<StockLotAnswer> = seen(&self.clinician(), &address).await;
        lots.data.iter().map(|lot| lot.id).collect()
    }

    /// Every state a carton was in, from the first to the last.
    async fn history(&self, lot: Uuid) -> Vec<StockLotStatusChange> {
        let mut history: Vec<StockLotStatusChange> = self
            .demo
            .rows(&Filter::default().is("lotId", lot))
            .await
            .unwrap();
        history.sort_by_key(|entry| entry.lot_seq);
        history
    }
}

/// It is there, and nobody can have it. Whoever has to send it back has to find it.
#[tokio::test]
async fn a_recalled_carton_stays_where_it_is_and_nothing_is_taken_from_it() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let one = stock.carton(item, "LOT-R1", 60.0, json!({})).await;
    let other = stock.carton(item, "LOT-R2", 5.0, json!({})).await;
    let clinician = stock.clinician();
    let before = stock.written().await;
    // The second is named first, and they are answered as they were named.
    let notice = stock.recall(&[other, one], json!({ "note": "Both in the cupboard." }));
    let answer: StatusChangeAnswer = done(&clinician, path::STATUS_CHANGES, &notice).await;
    let posting = &answer.posting;
    assert_eq!(
        (posting.kind, posting.movements.len()),
        (StockPostingKind::StatusChange, 0)
    );
    let said = (posting.reference.as_deref(), posting.note.as_deref());
    assert_eq!(said, (Some("NOTICE-114"), Some("Both in the cupboard.")));
    let changed = |lot_id, number: &str| LotChanged {
        lot_id,
        lot_number: number.to_owned(),
        from: StockLotStatus::Available,
        to: StockLotStatus::Recalled,
        effective_on: posting.occurred_on,
    };
    assert_eq!(
        answer.lots,
        [changed(other, "LOT-R2"), changed(one, "LOT-R1")]
    );
    assert_eq!(stock.written().await[4], before[4], "nothing was moved");

    let after = stock.stock(item, TODAY).await;
    assert_eq!((after.on_hand, after.usable), (65.0, 0.0));
    let why = after.unusable[0].unusable_reason.as_deref().unwrap();
    assert!(why.contains("recalled"), "{why}");
    let body = stock.for_testina(item, json!({ "quantity": 1 }));
    assert_eq!(clinician.post(path::DISPENSES, &body).await.status, 409);

    // On the day before it was good, and whoever reconciles that day has to be told so, in every report.
    let then = stock.stock(item, BEFORE).await;
    assert_eq!(
        (then.usable, then.lots[0].status),
        (65.0, StockLotStatus::Available)
    );
    assert_eq!(
        stock.state("LOT-R1", Some(BEFORE)).await,
        StockLotStatus::Available
    );
    assert_eq!(
        stock.state("LOT-R1", Some(RECALLED_ON)).await,
        StockLotStatus::Recalled
    );
    assert_eq!(stock.state("LOT-R1", None).await, StockLotStatus::Recalled);
}

/// The list of recalled cartons goes by the row, and every report by the history. If only one of the two
/// were written, a recalled carton would be missing from the list that is looked at first.
#[tokio::test]
async fn the_row_and_the_history_of_a_carton_say_the_same() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let lot = stock.carton(item, "LOT-R", 60.0, json!({})).await;
    let keeper = stock.keeper();
    // All on one day, which cannot tell them apart.
    let steps = [
        ("QUARANTINED", StockLotStatus::Available),
        ("RECALLED", StockLotStatus::Quarantined),
        ("RECALLED", StockLotStatus::Recalled),
        ("RETIRED", StockLotStatus::Recalled),
    ];
    for (status, from) in steps {
        let notice = stock.recall(&[lot], json!({ "status": status, "reference": null }));
        let answer: StatusChangeAnswer = done(&keeper, path::STATUS_CHANGES, &notice).await;
        assert_eq!(
            (answer.lots[0].from, answer.posting.reference),
            (from, None)
        );
        assert_eq!(stock.in_state(status).await, [lot]);
        assert!(!stock.in_state("AVAILABLE").await.contains(&lot));
        assert_eq!(json!(stock.state("LOT-R", None).await), json!(status));
    }
    let history = stock.history(lot).await;
    let entries: Vec<_> = history
        .iter()
        .map(|entry| (entry.lot_seq, json!(entry.status)))
        .collect();
    let expected = [
        "AVAILABLE",
        "QUARANTINED",
        "RECALLED",
        "RECALLED",
        "RETIRED",
    ];
    let expected: Vec<_> = (1..).zip(expected.map(Value::from)).collect();
    assert_eq!(entries, expected);
    let last = history.last().unwrap();
    assert_eq!(
        last.reason.as_deref(),
        Some("particulate matter in the fill")
    );
    assert_eq!(
        (last.actor_id, last.effective_on.to_string().as_str()),
        (Some(keeper.user), RECALLED_ON)
    );
}

/// To set something aside keeps back what nobody has shown to be bad. To release it hands out what somebody
/// thought was.
#[tokio::test]
async fn whoever_may_set_a_carton_aside_may_not_release_it() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let lot = stock.carton(item, "LOT-R", 60.0, json!({})).await;
    let hold = stock.recall(&[lot], json!({ "status": "QUARANTINED" }));
    done::<Value>(&stock.clinician(), path::STATUS_CHANGES, &hold).await;
    let release = json!({ "status": "AVAILABLE", "occurredOn": TODAY, "reason": "confirmed good" });
    let release = stock.recall(&[lot], release);
    let answer = stock.clinician().post(path::STATUS_CHANGES, &release).await;
    assert_eq!(answer.status, 403, "{answer}");
    assert_eq!(stock.history(lot).await.len(), 2);
    let refused = stock.entries("authorisation.denied").await;
    assert_eq!(refused.len(), 1, "the refusal is written down");

    done::<Value>(&stock.keeper(), path::STATUS_CHANGES, &release).await;
    assert!(stock.in_state("AVAILABLE").await.contains(&lot));
    // It is good again, and for a week it was not.
    assert_eq!(
        stock.state("LOT-R", Some(RECALLED_ON)).await,
        StockLotStatus::Quarantined
    );
    let shelf = stock.stock(item, TODAY).await;
    assert_eq!(shelf.usable, 60.0);
}

/// The row takes the state of the last entry. An entry behind it would leave a state in the row that the
/// history does not have, and nothing is ever taken out of the history again.
#[tokio::test]
async fn a_change_is_not_dated_ahead_or_before_another() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let fine = stock.carton(item, "LOT-A", 1.0, json!({})).await;
    let lot = stock.carton(item, "LOT-R", 60.0, json!({})).await;
    let clinician = stock.clinician();
    let change = async |lots: &[Uuid], day: &str| {
        let notice = stock.recall(lots, json!({ "occurredOn": day }));
        told(&clinician.post(path::STATUS_CHANGES, &notice).await)
    };
    let answer = change(&[lot], "2099-01-01").await;
    assert_eq!(
        (&answer[0], answer[2].as_object().unwrap().len()),
        (&json!(422), 1)
    );
    assert!(answer[2]["occurredOn"].is_string(), "{answer}");

    let detail = "That lot has a later status change already recorded.";
    // It cannot have been recalled before it came.
    let early = json!({ "lotIds.0": "not before 2026-08-01" });
    assert_eq!(
        change(&[lot], "2026-07-31").await,
        json!([422, detail, early])
    );
    done::<Value>(
        &clinician,
        path::STATUS_CHANGES,
        &stock.recall(&[lot], json!({})),
    )
    .await;
    let before = stock.written().await;
    // One that is wrong keeps the others as they were, also those that came before it.
    let late = json!({ "lotIds.1": "not before 2026-08-10" });
    assert_eq!(
        change(&[fine, lot], BEFORE).await,
        json!([422, detail, late])
    );
    assert_eq!(stock.written().await, before);
    assert_eq!(stock.state("LOT-A", None).await, StockLotStatus::Available);
}

#[tokio::test]
async fn a_carton_that_is_not_there_is_named() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let lot = stock.carton(item, "LOT-A", 1.0, json!({})).await;
    let elsewhere = stock
        .carton_at(stock.annex, item, "LOT-B", 1.0, json!({}))
        .await;
    let before = stock.written().await;
    let keeper = stock.keeper();
    let change = async |lots: &[Uuid]| {
        told(
            &keeper
                .post(path::STATUS_CHANGES, &stock.recall(lots, json!({})))
                .await,
        )
    };
    let detail = "That lot is held at another site.";
    let why = json!({ "lotIds.1": "not at this facility" });
    assert_eq!(change(&[lot, elsewhere]).await, json!([422, detail, why]));
    let nothing = json!([404, "No such stock lot.", {}]);
    assert_eq!(change(&[lot, NOBODY]).await, nothing);
    // To somebody who does not work there it is not said where it is.
    let here = stock.keeper_at(&[stock.main]);
    let notice = stock.recall(&[lot, elsewhere], json!({}));
    assert_eq!(
        told(&here.post(path::STATUS_CHANGES, &notice).await),
        nothing
    );
    let twice = json!({ "lotIds": "each lot may be named once" });
    assert_eq!(change(&[lot, lot]).await[2], twice);
    assert_eq!(change(&[]).await[0], 422);
    assert_eq!(stock.written().await, before);
}

/// It is older than the histories, or came from somewhere else.
#[tokio::test]
async fn a_carton_without_a_history_begins_one() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let lot = json!({
        "itemId": item, "facilityId": stock.main, "lotNumber": "LOT-OLD", "receivedOn": "2026-01-01",
        "status": "QUARANTINED",
    });
    let lot: StockLot = stock.add(lot).await;
    assert_eq!(
        stock.state("LOT-OLD", Some(BEFORE)).await,
        StockLotStatus::Quarantined
    );
    let notice = stock.recall(&[lot.id], json!({}));
    let answer: StatusChangeAnswer = done(&stock.keeper(), path::STATUS_CHANGES, &notice).await;
    assert_eq!(answer.lots[0].from, StockLotStatus::Quarantined);
    let history = stock.history(lot.id).await;
    assert_eq!((history.len(), history[0].lot_seq), (1, 1));
    assert_eq!(stock.in_state("RECALLED").await, [lot.id]);
}

/// Both would take the same place in the history, and one of them would be lost.
#[tokio::test(flavor = "multi_thread")]
async fn two_changes_of_one_carton_take_turns() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let lot = stock.carton(item, "LOT-R", 60.0, json!({})).await;
    let hold = stock.recall(&[lot], json!({ "status": "QUARANTINED" }));
    let recall = stock.recall(&[lot], json!({}));
    let (one, other) = (stock.clinician(), stock.keeper());
    let (first, second) = tokio::join!(
        one.post(path::STATUS_CHANGES, &hold),
        other.post(path::STATUS_CHANGES, &recall),
    );
    assert_eq!(
        (first.status, second.status),
        (201, 201),
        "{first} {second}"
    );
    let history = stock.history(lot).await;
    let places: Vec<_> = history.iter().map(|entry| entry.lot_seq).collect();
    assert_eq!(places, [1, 2, 3]);
    let row = Filter::default().is("id", lot);
    let row: StockLot = stock.demo.rows(&row).await.unwrap().remove(0);
    assert_eq!(row.status, history[2].status);
}
