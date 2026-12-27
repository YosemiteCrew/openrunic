//! What two groups of routes say about a referral that is not finished.
//!
//! Referrals have a group of their own, and the worklist of the practice shows the open ones next to the
//! tasks. Both have to mean the same by "open" and by what one waits for, and no group depends on
//! another, so it is said here.

use openrunic_database::tables::orders::{Referral, ReferralStatus};

/// Where every referral is. One of them is there under its identifier.
pub const PATH: &str = "/bff/v0/referrals";

/// The states in which something is still owed: from when it was sent until the patient has been seen
/// and a report has come back. Of one that was declined or called off nothing more is expected.
pub const OPEN: [ReferralStatus; 4] = [
    ReferralStatus::Sent,
    ReferralStatus::Accepted,
    ReferralStatus::Scheduled,
    ReferralStatus::Seen,
];

/// What a referral waits for, in the words that somebody at the desk would use, or nothing.
///
/// It is worked out for every answer and never stored. A stored one would be wrong as soon as somebody
/// enters a date later than it happened.
#[must_use]
pub const fn awaiting(referral: &Referral) -> Option<&'static str> {
    match referral.status {
        ReferralStatus::Draft => Some("to be sent"),
        ReferralStatus::Declined => Some("a new recipient"),
        ReferralStatus::Cancelled | ReferralStatus::EnteredInError => None,
        _ if referral.report_received_at.is_some() => None,
        _ if referral.seen_at.is_some() => Some("a report"),
        _ if referral.scheduled_for.is_some() => Some("the appointment"),
        _ => Some("an appointment"),
    }
}
