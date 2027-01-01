//! What was handed to a patient, and out of which lots.

use openrunic_api_core::{Principal, testing::Demo};
use openrunic_database::{
    Filter,
    tables::{
        registration::Patient,
        stock::{StockItem, StockLot, StockMovement, StockPosting},
    },
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{complaints, copy, demo, found, get, ids, is_for_its_site, newcomer, sites};

/// A medicine that the demo practice handed to somebody, to make others from.
struct Handed {
    posting: StockPosting,
    line: StockMovement,
    item: StockItem,
    lot: StockLot,
}

impl Handed {
    async fn known(demo: &Demo) -> Self {
        let theirs = Filter::default()
            .is("kind", "DISPENSE")
            .is_set("patientId", true);
        let posting: StockPosting = demo.rows(&theirs).await.unwrap().remove(0);
        let lines = Filter::default().is("postingId", posting.id);
        let line: StockMovement = demo.rows(&lines).await.unwrap().remove(0);
        let item = Filter::default().is("id", line.item_id);
        let lot = Filter::default().is("id", line.lot_id);
        Self {
            item: demo.rows(&item).await.unwrap().remove(0),
            lot: demo.rows(&lot).await.unwrap().remove(0),
            posting,
            line,
        }
    }

    /// A posting like it without any line.
    async fn posting(&self, demo: &Demo, changes: Value) -> StockPosting {
        copy(demo, &self.posting, changes).await
    }

    /// Takes so much of a product for a posting, out of a lot of its own.
    async fn take(
        &self,
        demo: &Demo,
        posting: &StockPosting,
        item: Uuid,
        number: &str,
        quantity: f64,
    ) {
        let site = posting.facility_id;
        let changes = json!({ "lotNumber": number, "itemId": item, "facilityId": site });
        let lot = copy(demo, &self.lot, changes).await;
        let changes = json!({
            "postingId": posting.id,
            "facilityId": site,
            "itemId": item,
            "lotId": lot.id,
            "lotSeq": 1,
            "quantity": quantity,
        });
        copy(demo, &self.line, changes).await;
    }
}

fn address(posting: Uuid) -> String {
    format!("/fhir/MedicationDispense/{posting}")
}

/// The numbers of the lots that a dispense names.
fn lots(dispense: &Value) -> Vec<&str> {
    let extensions = dispense["extension"].as_array().into_iter().flatten();
    let mut lots: Vec<_> = extensions
        .map(|extension| extension["valueString"].as_str().unwrap())
        .collect();
    lots.sort_unstable();
    lots
}

/// Whoever receives it takes the amount for what the patient was given. In binary these two are a little more
/// than 0.3.
#[tokio::test]
async fn what_came_out_of_two_lots_is_added_up() {
    let demo = demo().await;
    let handed = Handed::known(&demo).await;
    let posting = handed.posting(&demo, json!({})).await;
    let item = handed.item.id;
    handed.take(&demo, &posting, item, "LOT-A", 0.1).await;
    handed.take(&demo, &posting, item, "LOT-B", 0.2).await;
    let person = demo.signed_in_as("clinician");
    let read = get(&person, &address(posting.id)).await;
    assert_eq!(read["quantity"]["value"], 0.3);
    assert_eq!(read["medicationCodeableConcept"]["text"], handed.item.name);
    assert_eq!(lots(&read), ["LOT-A", "LOT-B"]);

    // On a page with others each has its own.
    let list = format!(
        "/fhir/MedicationDispense?_count=100&patient={}",
        handed.posting.patient_id.unwrap()
    );
    let page = found(&get(&person, &list).await);
    assert!(page.len() > 1 && page.contains(&read), "{page:#?}");
    let known = get(&person, &address(handed.posting.id)).await;
    assert_eq!(lots(&known), [&handed.lot.lot_number]);
    assert!(page.contains(&known), "{page:#?}");
}

/// An amount that is one lot short looks like a smaller dose, and the lot that is missing cannot be recalled.
#[tokio::test]
async fn no_lot_is_missing_however_many_there_are() {
    let demo = demo().await;
    let handed = Handed::known(&demo).await;
    let posting = handed.posting(&demo, json!({})).await;
    for number in 0..60 {
        let lot = format!("LOT-{number}");
        handed
            .take(&demo, &posting, handed.item.id, &lot, 1.5)
            .await;
    }
    let person = demo.signed_in_as("clinician");
    let read = get(&person, &address(posting.id)).await;
    assert_eq!(read["quantity"]["value"], 90);
    assert_eq!(lots(&read).len(), 60);
}

/// One record that nobody can make sense of must neither look like a smaller dose nor keep a patient from the
/// rest of their medicines.
#[tokio::test]
async fn a_dispense_that_is_no_single_amount_is_named_in_its_place() {
    let demo = demo().await;
    let [here, _] = sites(&demo).await;
    let handed = Handed::known(&demo).await;
    let patient = handed.posting.patient_id.unwrap();
    let list = format!("/fhir/MedicationDispense?_count=100&patient={patient}");
    let person = demo.signed_in_as("clinician");
    let before = get(&person, &list).await;
    assert_eq!(
        found(&before).len(),
        before["entry"].as_array().unwrap().len()
    );

    let of_nothing = handed
        .posting(&demo, json!({ "facilityId": here }))
        .await
        .id;
    let of_two = handed.posting(&demo, json!({ "facilityId": here })).await;
    let others = Filter::default().is_none_of("id", [handed.item.id]);
    let other: StockItem = demo.rows(&others).await.unwrap().remove(0);
    for (item, lot) in [(handed.item.id, "LOT-A"), (other.id, "LOT-B")] {
        handed.take(&demo, &of_two, item, lot, 1.0).await;
    }
    let of_two = of_two.id;
    let reasons = [
        (
            of_nothing,
            format!(
                "The stock ledger names no product for MedicationDispense/{of_nothing}, so nobody can \
                 say what was handed over."
            ),
        ),
        (
            of_two,
            format!(
                "MedicationDispense/{of_two} is of more than one product, which this server cannot \
                 summarise as a single quantity. Read the stock ledger for the individual movements."
            ),
        ),
    ];

    let page = get(&person, &list).await;
    assert_eq!(ids(&page), ids(&before));
    assert_eq!(page["total"], before["total"].as_u64().unwrap() + 2);
    let entries = page["entry"].as_array().unwrap().iter();
    let outcomes: Vec<_> = entries
        .filter(|entry| entry["search"]["mode"] == "outcome")
        .map(|entry| entry["resource"]["issue"].as_array().unwrap())
        .collect();
    assert_eq!(outcomes.len(), 1);
    let said = |reason: &String| {
        let mut issues = outcomes.iter().copied().flatten();
        issues.any(|issue| issue["diagnostics"] == *reason)
    };
    for (id, reason) in &reasons {
        assert!(said(reason), "{outcomes:#?}");
        let answer = person.get(&address(*id)).await;
        assert_eq!(answer.status, 501);
        assert_eq!(complaints(&answer), [format!("not-supported: {reason}")]);
    }
}

/// The reason names a record, and that there is one is already more than somebody without a part in the care
/// of the patient may know.
#[tokio::test]
async fn nobody_hears_the_reason_who_does_not_look_after_the_patient() {
    let demo = demo().await;
    let [here, _] = sites(&demo).await;
    let handed = Handed::known(&demo).await;
    let patient = newcomer(&demo, here).await;
    let changes = json!({
        "patientId": patient.id,
        "facilityId": here,
        "encounterId": null,
        "prescriptionId": null,
    });
    let posting = handed.posting(&demo, changes).await.id;
    let person = demo.signed_in_as("clinician");
    let answer = person.get(&address(posting)).await;
    assert_eq!(answer.status, 404);
    let expected = "not-found: No such MedicationDispense.";
    assert_eq!(complaints(&answer), [expected]);
    let list = format!("/fhir/MedicationDispense?patient={}", patient.id);
    let answer = person.get(&list).await;
    assert_eq!(answer.status, 404);
    assert!(!answer.text().contains(&posting.to_string()), "{answer}");
}

#[tokio::test]
async fn a_dispense_is_there_for_those_who_work_where_it_was_handed_over() {
    let demo = demo().await;
    let handed = Handed::known(&demo).await;
    let mut there = Vec::new();
    for site in sites(&demo).await {
        let changes = json!({ "facilityId": site, "encounterId": null, "prescriptionId": null });
        let posting = handed.posting(&demo, changes).await;
        handed
            .take(&demo, &posting, handed.item.id, "LOT-A", 1.0)
            .await;
        there.push(posting.id);
    }
    let patient = handed.posting.patient_id.unwrap();
    is_for_its_site(&demo, "MedicationDispense", patient, [there[0], there[1]]).await;
}

/// They find it wherever it was handed to them, with the product and the lot. What the practice keeps on its
/// shelves is not theirs to see, but a recall is about a lot, and here is the only place that has it.
#[tokio::test]
async fn a_patient_reads_what_they_were_handed_and_nothing_else() {
    let demo = demo().await;
    let [here, elsewhere] = sites(&demo).await;
    let handed = Handed::known(&demo).await;
    let portal = Principal {
        facilities: vec![here],
        ..demo.principal("patient-portal")
    };
    let me = portal.own_chart.unwrap();
    let nobody_else = Filter::default().is_none_of("id", [me]);
    let other: Patient = demo.rows(&nobody_else).await.unwrap().remove(0);
    let hand = async |patient: Uuid, site: Uuid, lot: &str| {
        let changes = json!({
            "patientId": patient,
            "facilityId": site,
            "encounterId": null,
            "prescriptionId": null,
        });
        let posting = handed.posting(&demo, changes).await;
        handed.take(&demo, &posting, handed.item.id, lot, 2.0).await;
        posting.id
    };
    let mine = hand(me, here, "LOT-MINE").await;
    let mine_elsewhere = hand(me, elsewhere, "LOT-ELSEWHERE").await;
    let theirs = hand(other.id, here, "LOT-THEIRS").await;

    let person = demo.signed_in(portal);
    for (posting, lot) in [(mine, "LOT-MINE"), (mine_elsewhere, "LOT-ELSEWHERE")] {
        let read = get(&person, &address(posting)).await;
        assert_eq!(read["medicationCodeableConcept"]["text"], handed.item.name);
        assert_eq!(read["quantity"]["value"], 2);
        assert_eq!(read["quantity"]["unit"], handed.item.unit);
        assert_eq!(lots(&read), [lot]);
    }
    assert_eq!(person.get(&address(theirs)).await.status, 404);

    // Whoever does not say whose they want means the same.
    let all = Filter::default().is("kind", "DISPENSE").is("patientId", me);
    let mut all: Vec<_> = demo.rows::<StockPosting>(&all).await.unwrap();
    all.sort_unstable_by_key(|posting| posting.id);
    let all: Vec<_> = all.iter().map(|posting| posting.id.to_string()).collect();
    for asked in [String::new(), format!("&patient={me}")] {
        let list = format!("/fhir/MedicationDispense?_count=100{asked}");
        let mut found = ids(&get(&person, &list).await);
        found.sort_unstable();
        assert_eq!(found, all, "{list}");
    }
    let of_another = format!("/fhir/MedicationDispense?patient={}", other.id);
    let of_another = person.get(&of_another).await;
    assert_eq!(of_another.status, 404);
    assert_eq!(complaints(&of_another), ["not-found: No such patient."]);
}

/// What came in, what was thrown away and what was taken for the ward stand in the same ledger. They say what
/// a practice stocks, and are in nobody's chart.
#[tokio::test]
async fn what_was_handed_to_nobody_is_neither_found_nor_read() {
    let demo = demo().await;
    let [here, _] = sites(&demo).await;
    let handed = Handed::known(&demo).await;
    let mut nobodys = Vec::new();
    for (kind, patient) in [
        ("RECEIPT", None),
        ("WASTAGE", None),
        ("WASTAGE", handed.posting.patient_id),
        ("DISPENSE", None),
    ] {
        let changes = json!({
            "kind": kind,
            "patientId": patient,
            "facilityId": here,
            "encounterId": null,
            "prescriptionId": null,
        });
        let posting = handed.posting(&demo, changes).await;
        let lot = format!("LOT-{}", nobodys.len());
        handed
            .take(&demo, &posting, handed.item.id, &lot, 1.0)
            .await;
        nobodys.push(posting.id);
    }
    for role in ["admin", "clinician", "patient-portal"] {
        let person = demo.signed_in_as(role);
        for id in &nobodys {
            let answer = person.get(&address(*id)).await;
            assert_eq!(answer.status, 404, "{role}");
        }
        let page = get(&person, "/fhir/MedicationDispense?_count=100").await;
        assert_eq!(page["total"], ids(&page).len(), "{role}");
        assert!(!ids(&page).is_empty(), "{role}");
        for id in &nobodys {
            assert!(!ids(&page).contains(&id.to_string()), "{role}");
        }
    }
}
