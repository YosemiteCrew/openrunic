//! A stockroom, and the people who work in it.

use openrunic_api_core::{
    Principal,
    testing::{Answered, Demo, Person},
};
use openrunic_api_stock::{
    balances::{ItemStock, LotBalance},
    path,
    postings::StockPostingAnswer,
    routes,
};
use openrunic_database::{
    Filter,
    tables::{
        Table,
        clinical::PrescriptionFill,
        practice::Facility,
        records::AuditEvent,
        registration::Patient,
        stock::{StockItem, StockLot, StockLotStatusChange, StockMovement, StockPosting},
    },
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use uuid::Uuid;

/// The day on which most of it happens.
pub const TODAY: &str = "2026-08-17";

/// Nobody and nothing has this identifier.
pub const NOBODY: Uuid = Uuid::from_u128(0x019f_7285_ffff_7000_8b30_557a_9fc4_e90e);

/// Somebody in the demo practice who can watch.
pub const NURSE: &str = "p.nurseman@demo.invalid";

/// The demo practice, with a few identifiers that nearly every test needs.
pub struct Stockroom {
    pub demo: Demo,
    /// The main clinic, where most of it happens.
    pub main: Uuid,
    /// The other site.
    pub annex: Uuid,
    /// Somebody who has been to the main clinic.
    pub testina: Uuid,
}

impl Stockroom {
    pub async fn open() -> Self {
        let demo = Demo::new(routes()).await.unwrap();
        Self {
            main: demo.id_of::<Facility>("code", "SPR").await.unwrap(),
            annex: demo.id_of::<Facility>("code", "RIV").await.unwrap(),
            testina: demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap(),
            demo,
        }
    }

    /// Somebody who may hand things out, and not count them.
    pub fn clinician(&self) -> Person<'_> {
        self.demo.signed_in_as("clinician")
    }

    /// Somebody who may do everything here.
    pub fn keeper(&self) -> Person<'_> {
        self.demo.signed_in_as("stock-keeper")
    }

    /// The same person, who works at these sites only.
    pub fn keeper_at(&self, sites: &[Uuid]) -> Person<'_> {
        self.demo.signed_in(Principal {
            facilities: sites.to_vec(),
            ..self.demo.principal("stock-keeper")
        })
    }

    /// Something new in the catalogue, with some of its columns changed: a tablet, twenty to a pack. There
    /// is nothing of it on any shelf.
    pub async fn item(&self, changes: Value) -> Uuid {
        let item = json!({
            "sku": "IBU-200", "name": "Ibuprofen 200 mg tablet", "unit": "tablet",
            "packSize": 20, "reorderLevel": 50,
        });
        self.add::<StockItem>(with(item, changes)).await.id
    }

    /// A row behind the back of the API.
    pub async fn add<T: Table>(&self, row: Value) -> T {
        self.demo.insert(&row).await.unwrap()
    }

    /// A delivery on the first of August, with these cartons in it.
    pub fn delivery(&self, lines: Value) -> Value {
        json!({ "facilityId": self.main, "occurredOn": "2026-08-01", "lines": lines })
    }

    /// Books in one carton and says which it is. What stands on it can be changed.
    pub async fn carton(&self, item: Uuid, number: &str, quantity: f64, line: Value) -> Uuid {
        self.carton_at(self.main, item, number, quantity, line)
            .await
    }

    /// The same at another site.
    pub async fn carton_at(
        &self,
        site: Uuid,
        item: Uuid,
        number: &str,
        quantity: f64,
        line: Value,
    ) -> Uuid {
        let carton = json!({ "itemId": item, "lotNumber": number, "quantity": quantity });
        let delivery = with(
            self.delivery(json!([with(carton, line)])),
            json!({ "facilityId": site }),
        );
        let keeper = self.keeper_at(&[site]);
        let posting: StockPostingAnswer = done(&keeper, path::RECEIPTS, &delivery).await;
        posting.movements[0].lot_id
    }

    /// Twenty of this for Testina, out of as many cartons as it takes, with some fields changed.
    pub fn for_testina(&self, item: Uuid, changes: Value) -> Value {
        let twenty = json!({
            "facilityId": self.main, "occurredOn": TODAY, "itemId": item, "patientId": self.testina,
            "divisible": true, "quantity": 20,
        });
        with(twenty, changes)
    }

    /// A notice about these cartons, with some fields changed.
    pub fn recall(&self, lots: &[Uuid], changes: Value) -> Value {
        let notice = json!({
            "facilityId": self.main, "occurredOn": "2026-08-10", "status": "RECALLED",
            "reason": "particulate matter in the fill", "reference": "NOTICE-114", "lotIds": lots,
        });
        with(notice, changes)
    }

    /// What the main clinic had of an item on a day.
    pub async fn stock(&self, item: Uuid, day: &str) -> ItemStock {
        let site = self.main;
        let address = format!("{}?facilityId={site}&asOf={day}", path::stock_of(item));
        seen(&self.clinician(), &address).await
    }

    /// The first that this patient has of something.
    pub async fn charted<T: Table>(&self, patient: Uuid) -> T {
        let theirs = Filter::default().is("patientId", patient);
        self.demo.rows(&theirs).await.unwrap().remove(0)
    }

    /// How much there is of everything that is written here. What is refused leaves it as it was.
    pub async fn written(&self) -> [u64; 6] {
        let practice = self.demo.open().await.unwrap();
        let all = Filter::default();
        [
            practice.count::<StockItem>(&all).await.unwrap(),
            practice.count::<StockLot>(&all).await.unwrap(),
            practice.count::<StockLotStatusChange>(&all).await.unwrap(),
            practice.count::<StockPosting>(&all).await.unwrap(),
            practice.count::<StockMovement>(&all).await.unwrap(),
            practice.count::<PrescriptionFill>(&all).await.unwrap(),
        ]
    }

    /// What the trail has under this name, from the first to the last.
    pub async fn entries(&self, action: &str) -> Vec<AuditEvent> {
        let mut trail = self.demo.trail().await.unwrap();
        trail.retain(|entry| entry.action == action);
        trail
    }
}

/// A value with some of its fields changed. One that becomes null is taken away.
pub fn with(mut value: Value, changes: Value) -> Value {
    let (Value::Object(fields), Value::Object(changes)) = (&mut value, changes) else {
        panic!("only the fields of an object can be changed");
    };
    for (name, change) in changes {
        if change.is_null() {
            fields.remove(&name);
        } else {
            fields.insert(name, change);
        }
    }
    value
}

/// What came of something that was done.
pub async fn done<T: DeserializeOwned + Serialize>(
    person: &Person<'_>,
    address: &str,
    body: &Value,
) -> T {
    let answer = person.post(address, body).await;
    assert_eq!(answer.status, 201, "{address}: {answer}");
    answer.json().unwrap()
}

/// What is there.
pub async fn seen<T: DeserializeOwned + Serialize>(person: &Person<'_>, address: &str) -> T {
    let answer = person.get(address).await;
    assert_eq!(answer.status, 200, "{address}: {answer}");
    answer.json().unwrap()
}

/// Why something was refused: the status, the sentence, and what is said about which field. Nothing is said twice about one.
pub fn told(answer: &Answered) -> Value {
    let problem: Value = serde_json::from_slice(&answer.body).unwrap();
    let mut fields = json!({});
    for issue in problem["errors"].as_array().into_iter().flatten() {
        let path = issue["path"].as_str().unwrap();
        assert!(fields[path].is_null(), "{path} is there twice: {problem}");
        fields[path] = issue["message"].clone();
    }
    json!([answer.status, problem["detail"], fields])
}

/// The numbers on some cartons, with how much is in each.
pub fn cartons(lots: &[LotBalance]) -> Vec<(&str, f64)> {
    lots.iter()
        .map(|lot| (lot.lot_number.as_str(), lot.on_hand))
        .collect()
}

/// What moved, carton by carton.
pub fn moved(posting: &StockPostingAnswer) -> Vec<(Uuid, f64)> {
    let lines = posting.movements.iter();
    lines.map(|line| (line.lot_id, line.quantity)).collect()
}
