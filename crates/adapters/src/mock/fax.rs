//! A fax vendor in memory.
//!
//! With faxes a failure is nothing special, so it can be had here without setting anything: one
//! with more than fifty pages fails when somebody first asks about it, with the code for a busy
//! line. That is what a queue that tries again, and a task for whoever has to look into it, are
//! tested with.

use std::collections::HashMap;

use super::{Answers, Simulation, World, at_most, unknown_reference};
use crate::{
    Failure,
    fax::{
        Fax, FaxReceipt, FaxStatus as Status, FaxStatusReport, FetchInboundFaxes, GetFaxStatus,
        InboundFax, InboundFaxBatch, SendFax,
    },
};

/// Every fax that was sent, and those that have arrived.
#[derive(Default)]
pub struct Machine {
    sent: HashMap<String, SentFax>,
    arrived: Option<Vec<InboundFax>>,
}

struct SentFax {
    page_count: i32,
    status: Status,
    attempts: i32,
}

impl Machine {
    /// The faxes that are wanted of those that have arrived.
    ///
    /// Two arrive when somebody first looks and none after that. A queue that is asked again and
    /// again does not grow without end like this, and whoever shows the product finds the same two.
    fn arrived(&mut self, operation: &FetchInboundFaxes, world: &mut World) -> Vec<InboundFax> {
        let arrive = |_| InboundFax {
            fax_ref: world.reference("infax"),
            from_number: world.telephone_number(),
            received_at: world.now(),
            page_count: world.number(4) + 1,
            document_ref: world.reference("doc"),
            content_type: "application/pdf".to_owned(),
        };
        let faxes = self
            .arrived
            .get_or_insert_with(|| (0..2).map(arrive).collect());
        let wanted = faxes
            .iter()
            .filter(|fax| fax.received_at >= operation.since);
        wanted.take(at_most(operation.limit)).cloned().collect()
    }
}

impl Simulation for Machine {
    type Seam = dyn Fax;
}

impl Answers<SendFax> for Machine {
    fn items(&mut self, operation: &SendFax, _: &mut World) -> Vec<String> {
        vec![operation.idempotency_key.clone()]
    }

    fn answer(&mut self, operation: SendFax, world: &mut World) -> Result<FaxReceipt, Failure> {
        let fax_ref = world.reference("fax");
        let fax = SentFax {
            page_count: operation.page_count,
            status: Status::Queued,
            attempts: 0,
        };
        self.sent.insert(fax_ref.clone(), fax);
        Ok(FaxReceipt {
            fax_ref,
            status: Status::Queued,
            page_count: operation.page_count,
            queued_at: world.now(),
        })
    }
}

impl Answers<GetFaxStatus> for Machine {
    fn items(&mut self, operation: &GetFaxStatus, _: &mut World) -> Vec<String> {
        vec![operation.fax_ref.clone()]
    }

    fn answer(
        &mut self,
        operation: GetFaxStatus,
        world: &mut World,
    ) -> Result<FaxStatusReport, Failure> {
        let fax = self.sent.get_mut(&operation.fax_ref);
        let fax = fax.ok_or_else(unknown_reference)?;
        fax.status = match fax.status {
            Status::Queued if fax.page_count > 50 => Status::Failed,
            Status::Queued => Status::Sending,
            Status::Sending => Status::Delivered,
            last => last,
        };
        fax.attempts += 1;
        Ok(FaxStatusReport {
            fax_ref: operation.fax_ref,
            status: fax.status,
            attempts: fax.attempts,
            updated_at: world.now(),
            failure_code: (fax.status == Status::Failed).then(|| "line_busy".to_owned()),
        })
    }
}

impl Answers<FetchInboundFaxes> for Machine {
    fn items(&mut self, operation: &FetchInboundFaxes, world: &mut World) -> Vec<String> {
        let faxes = self.arrived(operation, world);
        faxes.into_iter().map(|fax| fax.fax_ref).collect()
    }

    fn answer(
        &mut self,
        operation: FetchInboundFaxes,
        world: &mut World,
    ) -> Result<InboundFaxBatch, Failure> {
        let faxes = self.arrived(&operation, world);
        Ok(InboundFaxBatch { faxes })
    }
}
