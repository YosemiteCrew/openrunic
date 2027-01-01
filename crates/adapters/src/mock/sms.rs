//! A vendor of text messages in memory.
//!
//! Reminders and recalls go out by the hundred, so what goes wrong is about one patient and not
//! about the call: a wrong number among a thousand, or somebody who replied STOP last week. Both
//! are here. A number that ends in four zeros is never reached, and one of the messages that have
//! arrived is always an opt-out, so whatever sends messages can be tested on those that it must not
//! send.

use std::collections::HashMap;

use super::{Answers, Simulation, World, at_most, unknown_reference};
use crate::{
    Failure,
    sms::{
        FetchInboundMessages, GetMessageStatus, InboundMessage, InboundMessageBatch,
        MessageReceipt, MessageStatus as Status, MessageStatusReport, SendMessage, Sms,
    },
};

/// Every message that was sent, and those that have arrived.
#[derive(Default)]
pub struct Carrier {
    sent: HashMap<String, SentMessage>,
    arrived: Option<Vec<InboundMessage>>,
}

struct SentMessage {
    to_number: String,
    status: Status,
}

impl Carrier {
    /// The messages that are wanted of those that have arrived.
    ///
    /// Two arrive when somebody first looks and none after that. One is an opt-out. The other has
    /// no word in it that means anything to a machine, and has to get to a person all the same.
    fn arrived(
        &mut self,
        operation: &FetchInboundMessages,
        world: &mut World,
    ) -> Vec<InboundMessage> {
        let arrive = || {
            let from_number = world.telephone_number();
            let mut message = |body: &str, keyword: Option<&str>| InboundMessage {
                message_ref: world.reference("inmsg"),
                from_number: from_number.clone(),
                received_at: world.now(),
                body: body.to_owned(),
                keyword: keyword.map(str::to_owned),
            };
            vec![
                message("STOP", Some("stop")),
                message("Can I move my appointment to Thursday?", None),
            ]
        };
        let messages = self.arrived.get_or_insert_with(arrive).iter();
        let wanted = messages.filter(|message| message.received_at >= operation.since);
        wanted.take(at_most(operation.limit)).cloned().collect()
    }
}

impl Simulation for Carrier {
    type Seam = dyn Sms;
}

impl Answers<SendMessage> for Carrier {
    fn items(&mut self, operation: &SendMessage, _: &mut World) -> Vec<String> {
        vec![operation.idempotency_key.clone()]
    }

    fn answer(
        &mut self,
        operation: SendMessage,
        world: &mut World,
    ) -> Result<MessageReceipt, Failure> {
        let message_ref = world.reference("msg");
        let message = SentMessage {
            to_number: operation.to_number,
            status: Status::Queued,
        };
        self.sent.insert(message_ref.clone(), message);
        // A message has room for 160 characters. A longer text is cut, and what holds the pieces
        // together leaves 153 in each. The network counts an emoji as two. It has less room for a
        // text with letters that are not in its alphabet, which this carrier does not go into.
        let length = operation.body.encode_utf16().count();
        let segments = if length > 160 {
            length.div_ceil(153)
        } else {
            1
        };
        Ok(MessageReceipt {
            message_ref,
            status: Status::Queued,
            segments: i32::try_from(segments).unwrap_or(i32::MAX),
            queued_at: world.now(),
        })
    }
}

impl Answers<GetMessageStatus> for Carrier {
    fn items(&mut self, operation: &GetMessageStatus, _: &mut World) -> Vec<String> {
        vec![operation.message_ref.clone()]
    }

    fn answer(
        &mut self,
        operation: GetMessageStatus,
        world: &mut World,
    ) -> Result<MessageStatusReport, Failure> {
        let message = self.sent.get_mut(&operation.message_ref);
        let message = message.ok_or_else(unknown_reference)?;
        message.status = match message.status {
            Status::Queued if message.to_number.ends_with("0000") => Status::Undeliverable,
            Status::Queued => Status::Sent,
            Status::Sent => Status::Delivered,
            last => last,
        };
        let unreachable = message.status == Status::Undeliverable;
        Ok(MessageStatusReport {
            message_ref: operation.message_ref,
            status: message.status,
            updated_at: world.now(),
            failure_code: unreachable.then(|| "unreachable_destination".to_owned()),
        })
    }
}

impl Answers<FetchInboundMessages> for Carrier {
    fn items(&mut self, operation: &FetchInboundMessages, world: &mut World) -> Vec<String> {
        let messages = self.arrived(operation, world);
        messages
            .into_iter()
            .map(|message| message.message_ref)
            .collect()
    }

    fn answer(
        &mut self,
        operation: FetchInboundMessages,
        world: &mut World,
    ) -> Result<InboundMessageBatch, Failure> {
        let messages = self.arrived(&operation, world);
        Ok(InboundMessageBatch { messages })
    }
}
