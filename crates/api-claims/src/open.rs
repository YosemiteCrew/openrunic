//! What is still open on a claim.

use std::{
    collections::{BTreeMap, BTreeSet},
    iter::successors,
};

use openrunic_api_core::{Caller, Problem};
use openrunic_database::{
    Filter,
    tables::financial::{Claim, ClaimLine, ClaimStatus},
};
use uuid::Uuid;

/// What the payer of each claim is asked for. That depends on the other claims about the same visit.
///
/// A claim that is not in here asks for nothing any more: it is void, or another one has its place.
pub(crate) struct Others(BTreeMap<Uuid, i64>);

impl Others {
    /// What the claims about the same visits say about these.
    pub(crate) async fn of(caller: &mut Caller, claims: &[Claim]) -> Result<Self, Problem> {
        let waiting = || claims.iter().filter(|claim| !is_over(claim));
        let visits: BTreeSet<Uuid> = waiting().map(|claim| claim.encounter_id).collect();
        if visits.is_empty() {
            return Ok(Self(BTreeMap::new()));
        }
        // The visits alone would be enough, but the index is by patient.
        let patients: BTreeSet<Uuid> = waiting().map(|claim| claim.patient_id).collect();
        let about = Filter::default()
            .is_one_of("patientId", patients)
            .is_one_of("encounterId", visits);
        let caller = &mut caller.unseen();
        let claims: Vec<Claim> = caller.all(&about, &[]).await?;
        let lines: Vec<ClaimLine> = caller.parts(&claims, &[]).await?;
        Ok(Self(asked(&claims, &lines)))
    }

    /// How much the payer of this claim has still to pay or to decide about.
    pub(crate) fn open(&self, claim: &Claim) -> i64 {
        let mut settled = vec![claim.total_paid_cents, claim.patient_responsibility_cents];
        // What a payer takes off because it does not want to pay settles nothing while the claim stands.
        if claim.status != ClaimStatus::Denied {
            settled.push(claim.total_adjusted_cents);
        }
        let asked = self.0.get(&claim.id).filter(|_| !is_over(claim));
        asked.map_or(0, |asked| rest(claim, *asked, &settled))
    }
}

/// Whether nobody waits for the payer of this claim any more.
const fn is_over(claim: &Claim) -> bool {
    matches!(
        claim.status,
        ClaimStatus::Paid | ClaimStatus::Rebilled | ClaimStatus::Void
    )
}

/// What each of these claims asks its payer for.
///
/// A charge that no claim before asks for is asked for in full. For the other charges there is what the last claim before has
/// left. The claims after that one get it, each up to what it asks for of those charges, until nothing is left. A payer
/// decides about a whole claim, so nobody can say which of its charges something is left of.
///
/// The charges say which claim comes before another, and not `secondaryOfId`. That can name a claim that is void by now, or
/// one about another visit.
fn asked(claims: &[Claim], lines: &[ClaimLine]) -> BTreeMap<Uuid, i64> {
    let valid = || {
        let claims = claims.iter();
        claims.filter(|claim| claim.status != ClaimStatus::Void)
    };
    let replaced: BTreeSet<Uuid> = valid()
        .filter_map(|claim| replaced_by(claim, claims))
        .map(|claim| claim.id)
        .collect();
    let mut in_order: Vec<_> = valid()
        .filter(|claim| !replaced.contains(&claim.id))
        .map(|claim| (place(claim, claims), claim))
        .collect();
    in_order.sort_unstable_by_key(|(place, _)| *place);

    let mut asked = BTreeMap::new();
    // Which claim has asked for a charge last, and what each has left.
    let mut last = BTreeMap::new();
    let mut left = BTreeMap::new();
    for ((is_second, ..), claim) in in_order {
        let own = || {
            let own = lines.iter().filter(|line| line.claim_id == claim.id);
            own.map(|line| ((claim.encounter_id, line.charge_item_id), line))
        };
        let mut shared: BTreeMap<Uuid, i64> = BTreeMap::new();
        for (charge, line) in own().filter(|_| is_second) {
            if let Some(before) = last.get(&charge) {
                *shared.entry(*before).or_default() += i64::from(line.charged_cents);
            }
        }
        let alone = i64::from(claim.total_charged_cents) - shared.values().sum::<i64>();
        let mut asks = alone.max(0);
        for (before, most) in shared {
            let left: &mut i64 = left.entry(before).or_default();
            let gets = most.min(*left);
            *left -= gets;
            asks += gets;
        }
        asked.insert(claim.id, asks);
        left.insert(claim.id, leaves(claim, asks));
        last.extend(own().map(|(charge, _)| (charge, claim.id)));
    }
    asked
}

/// What the payer of this claim has left for the claims after it. Nobody knows that before it has decided.
fn leaves(claim: &Claim, asked: i64) -> i64 {
    match claim.status {
        ClaimStatus::Paid => {
            let settled = [claim.total_paid_cents, claim.total_adjusted_cents];
            rest(claim, asked, &settled).max(0)
        }
        // What the patient does not have to pay is still open there.
        ClaimStatus::Partial | ClaimStatus::Denied | ClaimStatus::Rebilled => {
            claim.patient_responsibility_cents.into()
        }
        _ => 0,
    }
}

/// What is left of what a payer is asked for, once this much of the claim is settled.
fn rest(claim: &Claim, asked: i64, settled: &[i32]) -> i64 {
    let settled: i64 = settled.iter().copied().map(i64::from).sum();
    let whole = i64::from(claim.total_charged_cents) - settled;
    // A second payer can say once more what the first one has paid and taken off, and then it is settled here as well.
    if whole <= asked {
        whole
    } else {
        (asked - settled).max(0)
    }
}

/// In which order payers are asked: the first ones, and then the others, each as their claims were recorded. A claim that
/// replaces another has the place of that one, also when it does not say that it goes to a second payer.
fn place(claim: &Claim, claims: &[Claim]) -> (bool, Uuid, Uuid) {
    let replaced = successors(Some(claim), |claim| replaced_by(claim, claims));
    let (is_second, first) = replaced.fold((false, claim), |(is_second, _), claim| {
        (is_second || claim.secondary_of_id.is_some(), claim)
    });
    // An identifier begins with the moment at which it was made.
    (is_second, first.id, claim.id)
}

/// The claim that this one was made in the place of. That one was recorded before, so there is an end also when two wrongly
/// name each other.
fn replaced_by<'a>(claim: &Claim, claims: &'a [Claim]) -> Option<&'a Claim> {
    let mut before = claims.iter().filter(|other| other.id < claim.id);
    before.find(|other| {
        claim.prior_claim_id == Some(other.id) && claim.encounter_id == other.encounter_id
    })
}
