//! Text messages: reminders, recalls and links to a balance go out, and whatever patients reply
//! comes in.
//!
//! Whether somebody agreed to get messages and at what hour they may be sent is not decided here,
//! and that is on purpose. It is the practice's policy, the law has a say in it, and it takes the
//! patient's record to answer. If the seam decided it, another vendor would change who can be
//! texted at seven in the morning. The service that sends decides, and the seam carries the
//! reference to the consent that it went by.

#![expect(missing_docs, reason = "most fields are their own name")]

use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    Feature,
    config::config,
    seam::{fetch, seam},
};

seam! {
    /// What a vendor of text messages does.
    pub trait Sms: SmsConfig, "1.0.0";
    features: Inbound, DeliveryReceipts, Unicode, Shortcode;
    "sendMessage": SendMessage => MessageReceipt;
    "getMessageStatus": GetMessageStatus => MessageStatusReport;
    "fetchInboundMessages": FetchInboundMessages => InboundMessageBatch,
        needs |_| Some(Feature::Inbound);
}

config! {
    /// Sets up a vendor of text messages.
    pub struct SmsConfig {
        /// The registered name or number that messages come from.
        #[schemars(length(min = 1, max = 32))]
        pub sender_id: String,
        /// Where replies arrive, when that is not the sender.
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schemars(length(min = 4, max = 20))]
        pub inbound_number: Option<String>,
    }
}

/// How far a message has got.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageStatus {
    Queued,
    Sent,
    Delivered,
    Failed,
    /// The carrier will not deliver to this number at all.
    Undeliverable,
}

/// Sends a message.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SendMessage {
    /// The same for every attempt at the same thing, so that the second one does nothing twice.
    #[schemars(length(min = 8, max = 128))]
    pub idempotency_key: String,
    /// In the form of E.164.
    #[schemars(length(min = 4, max = 20))]
    pub to_number: String,
    #[schemars(length(min = 1, max = 1600))]
    pub body: String,
    /// The consent that whoever calls has checked.
    #[schemars(length(min = 1, max = 128))]
    pub consent_ref: String,
    /// The template that the message was made from. Reports need it, and carriers have it
    /// registered.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub template_code: Option<String>,
}

/// The vendor has the message.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MessageReceipt {
    #[schemars(length(min = 1, max = 128))]
    pub message_ref: String,
    pub status: MessageStatus,
    /// How many messages the vendor charges for. A template that grows by a word can make it two,
    /// and a recall then costs twice as much.
    #[schemars(range(min = 1))]
    pub segments: i32,
    pub queued_at: Instant,
}

/// Asks how far a message has got.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GetMessageStatus {
    #[schemars(length(min = 1, max = 128))]
    pub message_ref: String,
}

/// How far a message has got.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MessageStatusReport {
    #[schemars(length(min = 1, max = 128))]
    pub message_ref: String,
    pub status: MessageStatus,
    pub updated_at: Instant,
    /// Why it did not arrive. It is a code, so that somebody who opted out is not taken for a wrong
    /// number.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub failure_code: Option<String>,
}

fetch! {
    /// Fetches the messages that have arrived.
    pub struct FetchInboundMessages, 500
}

/// Messages that have arrived.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InboundMessageBatch {
    pub messages: Vec<InboundMessage>,
}

/// A message that has arrived.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InboundMessage {
    #[schemars(length(min = 1, max = 128))]
    pub message_ref: String,
    #[schemars(length(min = 1, max = 20))]
    pub from_number: String,
    pub received_at: Instant,
    #[schemars(length(max = 1600))]
    pub body: String,
    /// A word that has a meaning, such as `stop`. The vendor picks it out, so nobody's opt-out is
    /// missed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub keyword: Option<String>,
}
