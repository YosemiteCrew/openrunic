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
pub(crate) struct Others(BTreeMap<Uuid, Asked>);

/// What a payer is asked for.
struct Asked {
    cents: i64,
    /// Whether another payer was asked for some of it before, so that it depends on what that one leaves.
    is_worked_out: bool,
}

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

    /// How much the payer of this claim has still to pay or to decide about, and whether that was worked out from what the
    /// payers before have left. Nothing is nothing, however it came about.
    pub(crate) fn open(&self, claim: &Claim) -> (i64, bool) {
        self.0.get(&claim.id).map_or((0, false), |asked| {
            let cents = open(claim, asked.cents);
            (cents, asked.is_worked_out && cents != 0)
        })
    }
}

/// How much of what it is asked for the payer of this claim has still to pay or to decide about.
fn open(claim: &Claim, asked: i64) -> i64 {
    if is_over(claim) {
        return 0;
    }
    let settled = settled(claim);
    // Less than nothing is open when it has paid too much, and not when it says too much about the patient.
    let least = rest(claim, asked, settled).min(0);
    let for_patient = i64::from(claim.patient_responsibility_cents);
    rest(claim, asked, settled + for_patient).max(least)
}

/// What the payer of this claim has settled itself. What it takes off because it does not want to pay settles nothing while the
/// claim stands.
fn settled(claim: &Claim) -> i64 {
    let paid = i64::from(claim.total_paid_cents);
    match claim.status {
        ClaimStatus::Denied => paid,
        _ => paid + i64::from(claim.total_adjusted_cents),
    }
}

/// Whether nobody waits for the payer of this claim any more.
const fn is_over(claim: &Claim) -> bool {
    matches!(
        claim.status,
        ClaimStatus::Paid | ClaimStatus::Rebilled | ClaimStatus::Void
    )
}

/// A charge of a visit.
type Charge = (Uuid, Uuid);

/// How much is asked for each charge.
type Charges = BTreeMap<Charge, i64>;

/// What each of these claims asks its payer for.
///
/// A charge that no claim before asks for is asked for in full. For the other charges there is what the claims before have
/// left. The claims after them get it, each up to what it asks for of those charges, until nothing is left. A payer decides
/// about a whole claim, so nobody can say which of its charges something is left of. It is never more than the charge. A claim
/// can ask for less than its lines come to. It takes no more than that, and the rest is there for the next one.
///
/// The charges say which claim comes before another, and not `secondaryOfId`. That can name a claim that is void by now, or
/// one about another visit.
fn asked(claims: &[Claim], lines: &[ClaimLine]) -> BTreeMap<Uuid, Asked> {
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
    // What each claim has left, and how much of that can be about a charge.
    let mut left: BTreeMap<Uuid, i64> = BTreeMap::new();
    let mut about: BTreeMap<(Uuid, Charge), i64> = BTreeMap::new();
    let mut known: BTreeSet<Charge> = BTreeSet::new();
    for ((is_second, ..), claim) in in_order {
        let mut own = Charges::new();
        for line in lines.iter().filter(|line| line.claim_id == claim.id) {
            let charge = (claim.encounter_id, line.charge_item_id);
            *own.entry(charge).or_default() += i64::from(line.charged_cents);
        }
        // Another claim to a first payer begins anew. What the one before it has left is not asked for as well.
        about.retain(|(_, charge), _| is_second || !own.contains_key(charge));
        let (mut shared, new): (Charges, Charges) = own
            .iter()
            .partition(|(charge, _)| is_second && known.contains(charge));
        let is_worked_out = !shared.is_empty();
        let total = i64::from(claim.total_charged_cents);
        let of_new = new.values().sum::<i64>().min(total);
        let mut cents = of_new.max(total - shared.values().sum::<i64>());
        for ((before, charge), most) in &mut about {
            if let Some(wants) = shared.get_mut(charge) {
                let left = left.entry(*before).or_default();
                let gets = (*wants).min(*most).min(*left).min(total - cents);
                cents += gets;
                for amount in [wants, most, left] {
                    *amount -= gets;
                }
            }
        }
        left.insert(claim.id, leaves(claim, cents));
        let asks = Asked {
            cents,
            is_worked_out,
        };
        asked.insert(claim.id, asks);
        known.extend(own.keys());
        about.extend(
            own.into_iter()
                .map(|(charge, cents)| ((claim.id, charge), cents)),
        );
    }
    asked
}

/// What the payer of this claim has left for the claims after it. Nobody knows that before it has decided.
///
/// A second payer can go by the whole charge, and then what it says that the patient has to pay has in it what was settled
/// before. No more is left than it was asked for, without what it has paid and what is still open there.
fn leaves(claim: &Claim, asked: i64) -> i64 {
    let settled = settled(claim);
    let most = asked - i64::from(claim.total_paid_cents) - open(claim, asked).max(0);
    let for_patient = i64::from(claim.patient_responsibility_cents)
        .min(most)
        .min(i64::from(claim.total_charged_cents) - settled);
    let left = match claim.status {
        // Nothing is open there any more, also when nobody has said whose the rest is.
        ClaimStatus::Paid => rest(claim, asked, settled).max(for_patient),
        ClaimStatus::Partial | ClaimStatus::Denied | ClaimStatus::Rebilled => for_patient,
        _ => 0,
    };
    left.max(0)
}

/// What is left of what a payer is asked for, once this much of the claim is settled.
fn rest(claim: &Claim, asked: i64, settled: i64) -> i64 {
    let whole = i64::from(claim.total_charged_cents) - settled;
    // A second payer can say once more what the first one has paid and taken off, and then it is settled here as well. Its
    // amounts come to more than it was asked for then.
    let says = self::settled(claim) + i64::from(claim.patient_responsibility_cents);
    if says > asked && whole <= asked {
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
