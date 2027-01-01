//! What is still open on a claim.

use std::collections::{BTreeMap, BTreeSet};

use openrunic_api_core::{Caller, Problem};
use openrunic_database::{
    Filter, Order,
    tables::financial::{Claim, ClaimLine, ClaimStatus},
};
use uuid::Uuid;

/// A claim, and the charges it asks for.
struct Asked {
    claim: Claim,
    charges: BTreeSet<Uuid>,
}

/// All the claims about the visits of those that can come after another. What is open on one of these depends on the others.
pub(crate) struct Others(BTreeMap<Uuid, Vec<Asked>>);

impl Others {
    pub(crate) async fn of(caller: &mut Caller, claims: &[Claim]) -> Result<Self, Problem> {
        // A corrected claim to a second payer may say what it replaces, and not that it goes to the second one.
        let after = |claim: &&Claim| claim.secondary_of_id.or(claim.prior_claim_id).is_some();
        let visits: BTreeSet<Uuid> = claims
            .iter()
            .filter(after)
            .map(|claim| claim.encounter_id)
            .collect();
        let mut others = BTreeMap::new();
        if visits.is_empty() {
            return Ok(Self(others));
        }
        let about = Filter::default().is_one_of("encounterId", visits);
        let caller = &mut caller.unseen();
        let claims: Vec<Claim> = caller.all(&about, &[Order::Rising("id")]).await?;
        let lines: Vec<ClaimLine> = caller.parts(&claims, &[]).await?;
        let mut charges: BTreeMap<Uuid, BTreeSet<Uuid>> = BTreeMap::new();
        for line in lines {
            let on_claim = charges.entry(line.claim_id).or_default();
            on_claim.insert(line.charge_item_id);
        }
        for claim in claims {
            let charges = charges.remove(&claim.id).unwrap_or_default();
            let visit: &mut Vec<_> = others.entry(claim.encounter_id).or_default();
            visit.push(Asked { claim, charges });
        }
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
        let visit = self.0.get(&claim.encounter_id);
        rest(claim, settled, visit.map_or(&[], Vec::as_slice))
    }
}

/// What is left of a claim once this much of it is settled. One that comes after another asks for no more than that has left.
fn rest(claim: &Claim, settled: i64, visit: &[Asked]) -> i64 {
    let whole = i64::from(claim.total_charged_cents) - settled;
    let Some(before) = before(claim, visit) else {
        return whole;
    };
    let left = match before.status {
        ClaimStatus::Paid => {
            let settled = [before.total_paid_cents, before.total_adjusted_cents];
            rest(before, settled.into_iter().map(i64::from).sum(), visit)
        }
        // What the patient does not have to pay is still open there.
        ClaimStatus::Partial | ClaimStatus::Denied | ClaimStatus::Rebilled => {
            before.patient_responsibility_cents.into()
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

/// The claim that is asked for one of the same charges right before this one, when there is any.
///
/// The charges say which one it is, and not `secondaryOfId`. That can name a claim that is void by now, one about another
/// visit, or one that is named twice, and then the same charge would be open on two claims.
fn before<'a>(claim: &Claim, visit: &'a [Asked]) -> Option<&'a Claim> {
    let own = visit.iter().find(|asked| asked.claim.id == claim.id)?;
    let place = place(claim, visit);
    let is_first = !place.0;
    if is_first {
        return None;
    }
    let same = visit
        .iter()
        .filter(|asked| !asked.charges.is_disjoint(&own.charges) && stands(&asked.claim, visit));
    let places = same.map(|asked| (self::place(&asked.claim, visit), &asked.claim));
    let earlier = places.filter(|(other, _)| *other < place);
    earlier
        .max_by_key(|(other, _)| *other)
        .map(|(_, claim)| claim)
}

/// In which order claims are asked: those to a first payer, and then the others, each as they were recorded. One that replaces
/// another has the place of that one, also when it does not say that it goes to a second payer.
fn place(claim: &Claim, visit: &[Asked]) -> (bool, Uuid, Uuid) {
    let mut first = claim;
    let mut is_second = first.secondary_of_id.is_some();
    while let Some(replaced) = visit
        .iter()
        .map(|asked| &asked.claim)
        .find(|other| replaces(first, other))
    {
        first = replaced;
        is_second |= first.secondary_of_id.is_some();
    }
    // An identifier begins with the moment at which it was made.
    (is_second, first.id, claim.id)
}

/// Whether a payer is still asked for this claim, or was until it has decided: it is not void, and there is none in its place.
fn stands(claim: &Claim, visit: &[Asked]) -> bool {
    let is_void = |claim: &Claim| claim.status == ClaimStatus::Void;
    let mut others = visit.iter().map(|asked| &asked.claim);
    !is_void(claim) && !others.any(|other| replaces(other, claim) && !is_void(other))
}

/// Whether the one claim was made in the place of the other. It has to be recorded after that one, so that this comes to an end also
/// when two wrongly name each other.
fn replaces(claim: &Claim, other: &Claim) -> bool {
    claim.prior_claim_id == Some(other.id) && other.id < claim.id
}
