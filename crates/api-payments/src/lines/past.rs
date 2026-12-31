//! How things were at an earlier moment.
//!
//! A row says when somebody has changed it last, and not what they have changed. A charge that was voided long ago can get
//! another name today. So what status something had comes from the audit trail, in which every release has written down each
//! move from one status to another. What some other program has changed in the database by itself is not in there. It counts
//! as it is now, and what a balance says besides that stays in the balance.

use std::collections::BTreeMap;

use openrunic_api_core::{AccountMoves, Moved};
use openrunic_database::tables::{
    clinical::EncounterStatus,
    financial::{ChargeItem, ChargeItemStatus},
};
use openrunic_schema::Instant;
use uuid::Uuid;

/// The status that each of these had then. Its first move after that says which it was until that move.
fn by_then<S: Copy>(moves: &[Moved<S>], then: Instant) -> BTreeMap<Uuid, S> {
    let since = moves.iter().rev().filter(|moved| moved.at > then);
    since.map(|moved| (moved.id, moved.from)).collect()
}

/// An earlier moment, and the status then of everything that has moved since.
pub(super) struct Past {
    pub(super) then: Instant,
    /// The payments that have moved since. Those among them that had been posted by then were taken back after it.
    pub(super) payments: Vec<Uuid>,
    charges: BTreeMap<Uuid, ChargeItemStatus>,
    visits: BTreeMap<Uuid, EncounterStatus>,
}

impl Past {
    /// How an account was then, from what has become of it since that moment or an earlier one.
    pub(super) fn at(then: Instant, moves: &AccountMoves) -> Self {
        Self {
            then,
            payments: by_then(&moves.payments, then).into_keys().collect(),
            charges: by_then(&moves.charges, then),
            visits: by_then(&moves.visits, then),
        }
    }

    /// The visits that could be billed then, of those that have moved since.
    pub(super) fn billable(&self) -> impl Iterator<Item = &Uuid> {
        let visits = self.visits.iter();
        let billable = visits.filter(|(_, status)| EncounterStatus::BILLABLE.contains(status));
        billable.map(|(visit, _)| visit)
    }

    /// These charges as they were then. Those that came in later are not among them.
    pub(super) fn charges(&self, mut charges: Vec<ChargeItem>) -> Vec<ChargeItem> {
        charges.retain(|charge| charge.created_at <= self.then);
        for charge in &mut charges {
            let status = self.charges.get(&charge.id);
            charge.status = status.copied().unwrap_or(charge.status);
        }
        charges
    }
}
