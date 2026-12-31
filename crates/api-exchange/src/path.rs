//! Where everything is.
//!
//! An app asks at `path::referral(id)`, and the route itself is described with `path::referral("{id}")`.
//! So neither can move without the other.

use std::fmt::Display;

/// Every referral.
pub const REFERRALS: &str = openrunic_api_core::referral::PATH;

/// Every video visit.
pub const VISITS: &str = "/bff/v0/telehealth";

/// Where a chart summary is read that another practice has sent.
pub const READ_SUMMARY: &str = "/bff/v0/ccd/import";

/// What the decision support of this server has to offer. The address is part of the CDS Hooks standard.
pub const SERVICES: &str = "/cds-services";

/// The chart of a patient as a document for another practice.
#[must_use]
pub fn chart_summary(patient: impl Display) -> String {
    format!("/bff/v0/patients/{patient}/ccd")
}

/// One referral.
#[must_use]
pub fn referral(id: impl Display) -> String {
    format!("{REFERRALS}/{id}")
}

/// Where it is recorded that a referral was sent.
#[must_use]
pub fn send_referral(id: impl Display) -> String {
    format!("{REFERRALS}/{id}/send")
}

/// Where it is recorded that the other practice takes a referral.
#[must_use]
pub fn accept_referral(id: impl Display) -> String {
    format!("{REFERRALS}/{id}/accept")
}

/// Where it is recorded that the other practice does not take a referral.
#[must_use]
pub fn decline_referral(id: impl Display) -> String {
    format!("{REFERRALS}/{id}/decline")
}

/// Where the appointment is recorded that the other practice gave.
#[must_use]
pub fn schedule_referral(id: impl Display) -> String {
    format!("{REFERRALS}/{id}/schedule")
}

/// Where it is recorded that the patient was seen.
#[must_use]
pub fn see_referral(id: impl Display) -> String {
    format!("{REFERRALS}/{id}/seen")
}

/// Where it is recorded that a report came back.
#[must_use]
pub fn report_referral(id: impl Display) -> String {
    format!("{REFERRALS}/{id}/report")
}

/// Where a referral is called off.
#[must_use]
pub fn cancel_referral(id: impl Display) -> String {
    format!("{REFERRALS}/{id}/cancel")
}

/// Where a video room is opened for an appointment.
#[must_use]
pub fn open_visit(appointment: impl Display) -> String {
    format!("/bff/v0/appointments/{appointment}/telehealth")
}

/// One video visit.
#[must_use]
pub fn visit(id: impl Display) -> String {
    format!("{VISITS}/{id}")
}

/// Where one person gets their way into a video visit.
#[must_use]
pub fn join_visit(id: impl Display) -> String {
    format!("{VISITS}/{id}/join")
}

/// Where a video visit is ended.
#[must_use]
pub fn end_visit(id: impl Display) -> String {
    format!("{VISITS}/{id}/end")
}

/// One service of the decision support.
#[must_use]
pub fn service(id: impl Display) -> String {
    format!("{SERVICES}/{id}")
}
