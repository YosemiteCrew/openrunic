//! A laboratory in memory.
//!
//! Whenever somebody asks about an order it gets one step further, from received over the taking of
//! the sample to its result, because a real one does not come back in the same call either. Whoever
//! fetches results gets those of all orders that are open, however far they are. That is enough to
//! show the inbox with the abnormal results on top, the flowsheet and the report on orders that are
//! still open, without a connection to a laboratory.

use openrunic_schema::Instant;

use super::{Answers, Simulation, World, at_most, unknown_reference};
use crate::{
    Failure,
    labs::{
        AbnormalFlag, CancelOrder, CancelOrderResult, FetchResults, GetOrderStatus, LabObservation,
        LabOrderStatus as Status, LabResult, LabResultStatus, Labs, OrderReceipt,
        OrderStatusReport, PlaceOrder, ResultBatch,
    },
};

/// Every order that was placed, in the order in which they came.
#[derive(Default)]
pub struct Orders(Vec<Order>);

struct Order {
    order_ref: String,
    placed_at: Instant,
    status: Status,
    collected_at: Option<Instant>,
    /// Whether somebody has fetched its result.
    released: bool,
}

impl Orders {
    fn find(&mut self, reference: &str) -> Result<&mut Order, Failure> {
        let mut orders = self.0.iter_mut();
        let order = orders.find(|order| order.order_ref == reference);
        order.ok_or_else(unknown_reference)
    }

    /// The orders whose results nobody has fetched.
    fn open(&mut self, operation: &FetchResults) -> impl Iterator<Item = &mut Order> {
        let since = operation.since;
        let wanted = move |order: &&mut Order| {
            !order.released && order.status != Status::Cancelled && order.placed_at >= since
        };
        let orders = self.0.iter_mut().filter(wanted);
        orders.take(at_most(operation.limit))
    }
}

/// One value, some way above where it can start.
fn observation(
    (code, display, unit, floor): (&str, &str, &str, i32),
    range: &str,
    flag: AbnormalFlag,
    world: &mut World,
) -> LabObservation {
    LabObservation {
        code: code.to_owned(),
        code_system: "http://loinc.org".to_owned(),
        display: display.to_owned(),
        value_number: Some(f64::from(floor) + f64::from(world.number(20)) / 10.0),
        value_text: None,
        unit: Some(unit.to_owned()),
        reference_range: Some(range.to_owned()),
        flag,
    }
}

impl Simulation for Orders {
    type Seam = dyn Labs;
}

impl Answers<PlaceOrder> for Orders {
    fn items(&mut self, operation: &PlaceOrder, _: &mut World) -> Vec<String> {
        vec![operation.order_id.clone()]
    }

    fn answer(&mut self, _: PlaceOrder, world: &mut World) -> Result<OrderReceipt, Failure> {
        let order = Order {
            order_ref: world.reference("ord"),
            placed_at: world.now(),
            status: Status::Received,
            collected_at: None,
            released: false,
        };
        let receipt = OrderReceipt {
            order_ref: order.order_ref.clone(),
            requisition_number: format!("REQ-{}", world.number(900_000) + 100_000),
            status: order.status,
            accepted_at: order.placed_at,
        };
        self.0.push(order);
        Ok(receipt)
    }
}

impl Answers<CancelOrder> for Orders {
    fn items(&mut self, operation: &CancelOrder, _: &mut World) -> Vec<String> {
        vec![operation.order_ref.clone()]
    }

    fn answer(
        &mut self,
        operation: CancelOrder,
        world: &mut World,
    ) -> Result<CancelOrderResult, Failure> {
        let order = self.find(&operation.order_ref)?;
        if order.status == Status::Resulted {
            // The sample has been tested and billed. To cancel now would leave a result in the
            // chart with no order behind it.
            return Err(Failure::rejected("already_resulted"));
        }
        order.status = Status::Cancelled;
        Ok(CancelOrderResult {
            order_ref: operation.order_ref,
            status: order.status,
            cancelled_at: world.now(),
        })
    }
}

impl Answers<FetchResults> for Orders {
    fn items(&mut self, operation: &FetchResults, _: &mut World) -> Vec<String> {
        let orders = self.open(operation);
        orders.map(|order| order.order_ref.clone()).collect()
    }

    fn answer(
        &mut self,
        operation: FetchResults,
        world: &mut World,
    ) -> Result<ResultBatch, Failure> {
        let release = |order: &mut Order| {
            order.released = true;
            order.status = Status::Resulted;
            // One value is always as it should be and one is always too high, so whoever looks at a
            // result sees both, and an abnormal one is never missing.
            let haemoglobin = ("718-7", "Hemoglobin", "g/dL", 12);
            let glucose = ("2345-7", "Glucose", "mg/dL", 130);
            LabResult {
                observations: vec![
                    observation(haemoglobin, "12.0-17.0", AbnormalFlag::Normal, world),
                    observation(glucose, "70-110", AbnormalFlag::High, world),
                ],
                result_ref: world.reference("res"),
                order_ref: order.order_ref.clone(),
                status: LabResultStatus::Final,
                reported_at: world.now(),
                abnormal: true,
            }
        };
        let results = self.open(&operation).map(release).collect();
        Ok(ResultBatch { results })
    }
}

impl Answers<GetOrderStatus> for Orders {
    fn items(&mut self, operation: &GetOrderStatus, _: &mut World) -> Vec<String> {
        vec![operation.order_ref.clone()]
    }

    fn answer(
        &mut self,
        operation: GetOrderStatus,
        world: &mut World,
    ) -> Result<OrderStatusReport, Failure> {
        let order = self.find(&operation.order_ref)?;
        let updated_at = world.now();
        order.status = match order.status {
            Status::Received => {
                order.collected_at = Some(updated_at);
                Status::InTransit
            }
            Status::InTransit => Status::InProgress,
            Status::InProgress => Status::Resulted,
            last => last,
        };
        Ok(OrderStatusReport {
            order_ref: operation.order_ref,
            status: order.status,
            updated_at,
            collected_at: order.collected_at,
        })
    }
}
