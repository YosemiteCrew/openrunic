//! The medicines that were handed to a patient.

use openrunic_api_core::{Permission, Problem};
use openrunic_database::{
    Filter, Order,
    tables::stock::{StockItem, StockLot, StockMovement, StockPosting, StockPostingKind},
};
use openrunic_fhir::medication_dispense;
use serde_json::Value;

use crate::{
    parameter::Parameter,
    resource::{Parts, Records, Resource},
};

/// The prescription says what somebody was meant to have, and only the stock ledger what they were given.
impl Resource for StockPosting {
    const KIND: &'static str = "MedicationDispense";
    const PROFILE: Option<&'static str> = Some("us-core-medicationdispense");
    /// What the prescription needs as well. Whoever may read what they were prescribed, a patient in the
    /// portal among them, may read what they collected.
    const NEEDS: Permission = Permission::EncounterRead;
    const PARAMETERS: &'static [Parameter] = &[Parameter::patient()];
    const ORDER: &'static [Order] = &[Order::Falling("occurredOn")];
    type Parts = Taken;

    /// Deliveries, counts and waste stand in the same ledger and are nobody's medicine. Neither is what was
    /// taken for the ward and not for a patient.
    fn only() -> Filter {
        Filter::default()
            .is("kind", StockPostingKind::Dispense)
            .is_set("patientId", true)
    }

    /// How much somebody was given is added up from all lots it came from. An amount that is about a part of
    /// it, or about two medicines at once, would be taken for the dose, so there is a reason instead.
    fn write(&self, taken: &Taken) -> Result<Value, String> {
        let movements = taken.movements.iter();
        let movements = movements.filter(|movement| movement.posting_id == self.id);
        let movements: Vec<StockMovement> = movements.cloned().collect();
        let is_of =
            |item: &&StockItem| movements.iter().any(|movement| movement.item_id == item.id);
        let items: Vec<&StockItem> = taken.items.iter().filter(is_of).collect();
        let [item] = items.as_slice() else {
            let id = self.id;
            return Err(match items.as_slice() {
                [] => format!(
                    "The stock ledger names no product for MedicationDispense/{id}, so nobody can say what \
                     was handed over."
                ),
                _ => format!(
                    "MedicationDispense/{id} is of more than one product, which this server cannot \
                     summarise as a single quantity. Read the stock ledger for the individual movements."
                ),
            });
        };
        let is_from = |lot: &&StockLot| movements.iter().any(|movement| movement.lot_id == lot.id);
        let lots: Vec<StockLot> = taken.lots.iter().filter(is_from).cloned().collect();
        Ok(medication_dispense(self, item, &movements, &lots))
    }
}

/// What the medicines on a page were taken from.
pub struct Taken {
    /// Every line of the ledger that is about one of them.
    movements: Vec<StockMovement>,
    /// The products.
    items: Vec<StockItem>,
    /// The lots, which a recall is about.
    lots: Vec<StockLot>,
}

impl Parts<StockPosting> for Taken {
    async fn of(postings: &[StockPosting], records: &mut Records<'_>) -> Result<Self, Problem> {
        let movements: Vec<StockMovement> = records
            .parts(postings, &[Order::Rising("occurredOn")])
            .await?;
        Ok(Self {
            items: records.named_by(&movements).await?,
            lots: records.named_by(&movements).await?,
            movements,
        })
    }
}
