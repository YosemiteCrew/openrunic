//! What is still open on a claim.

use openrunic_api_core::{Caller, Problem};
use openrunic_database::{
    Filter, Order,
    tables::financial::{Claim, ClaimStatus},
};
use uuid::Uuid;

/// All the claims about the visits of those that go to a second payer. What is open on one of these depends on the others.
pub(crate) struct Others(Vec<Claim>);

impl Others {
    pub(crate) async fn of(caller: &mut Caller, claims: &[Claim]) -> Result<Self, Problem> {
        let second = claims
            .iter()
            .filter(|claim| claim.secondary_of_id.is_some());
        let visits: Vec<Uuid> = second.map(|claim| claim.encounter_id).collect();
        if visits.is_empty() {
            return Ok(Self(Vec::new()));
        }
        let about = Filter::default().is_one_of("encounterId", visits);
        let others = caller.unseen().all(&about, &[Order::Rising("id")]).await?;
        Ok(Self(others))
    }

    /// How much the payer of this claim has still to pay or to decide about.
    pub(crate) fn open(&self, claim: &Claim) -> i64 {
        let paid = i64::from(claim.total_paid_cents);
        let adjusted = i64::from(claim.total_adjusted_cents);
        let for_patient = i64::from(claim.patient_responsibility_cents);
        let settled = match claim.status {
            ClaimStatus::Paid | ClaimStatus::Rebilled | ClaimStatus::Void => return 0,
            // The payer has taken off what it does not want to pay. That settles nothing while the claim stands.
            ClaimStatus::Denied => paid + for_patient,
            _ => paid + adjusted + for_patient,
        };
        let others = self.0.iter();
        let others = others.filter(|other| other.encounter_id == claim.encounter_id);
        rest(claim, settled, &others.collect::<Vec<_>>())
    }
}

/// What is left of a claim once this much of it is settled. One to a second payer asks for no more than the first has left.
fn rest(claim: &Claim, settled: i64, others: &[&Claim]) -> i64 {
    let whole = i64::from(claim.total_charged_cents) - settled;
    // Without this one, so that it comes to an end also when two claims wrongly name each other.
    let others: Vec<_> = others
        .iter()
        .copied()
        .filter(|other| other.id != claim.id)
        .collect();
    let first = claim.secondary_of_id;
    let Some(first) = first.and_then(|first| standing(first, &others)) else {
        return whole;
    };
    let left = match first.status {
        ClaimStatus::Paid => {
            let settled = [first.total_paid_cents, first.total_adjusted_cents];
            rest(first, settled.into_iter().map(i64::from).sum(), &others)
        }
        // What the patient does not have to pay is still open there.
        ClaimStatus::Partial | ClaimStatus::Denied | ClaimStatus::Rebilled => {
            first.patient_responsibility_cents.into()
        }
        _ => 0,
    };
    // A second payer can say once more what the first one has paid and taken off, and then it is settled here as well.
    if whole <= left {
        whole
    } else {
        (left - settled).max(0)
    }
}

/// The claim that stands in the place of this one by now, or this one. There is none when it is void.
fn standing<'a>(claim: Uuid, others: &[&'a Claim]) -> Option<&'a Claim> {
    let is_void = |claim: &Claim| claim.status == ClaimStatus::Void;
    let mut now = *others.iter().find(|other| other.id == claim)?;
    // No more often than there are claims, also when two wrongly replace each other.
    for _ in others {
        let replaces = |other: &&&Claim| other.prior_claim_id == Some(now.id) && !is_void(other);
        let Some(next) = others.iter().find(replaces) else {
            break;
        };
        now = next;
    }
    Some(now).filter(|now| !is_void(now))
}
