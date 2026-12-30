//! The claims about the visits of a statement, and which of them says by now what the patient owes.

use std::{
    collections::{BTreeMap, BTreeSet},
    iter::successors,
};

use openrunic_database::tables::financial::{Claim, ClaimLine, ClaimStatus};
use uuid::Uuid;

/// Claims with their lines.
///
/// What comes after what is worked out once. Every charge, every claim and every payment asks for it, so looking for it each
/// time would take very long for somebody with many visits.
#[derive(Default)]
pub(super) struct Claims {
    pub(super) all: Vec<Claim>,
    pub(super) lines: Vec<ClaimLine>,
    /// The claim that was made in the place of another.
    in_place_of: BTreeMap<Uuid, Uuid>,
    /// The claim to the next insurer, once this one has decided.
    after: BTreeMap<Uuid, Uuid>,
    /// The claim that a charge is on.
    with: BTreeMap<Uuid, Uuid>,
}

impl Claims {
    pub(super) fn new(all: Vec<Claim>, lines: Vec<ClaimLine>) -> Self {
        let mut claims = Self {
            all,
            lines,
            ..Self::default()
        };
        // A void one comes after none.
        let standing = claims.all.iter();
        let standing = standing.filter(|claim| claim.status != ClaimStatus::Void);
        let replaces = standing.filter_map(|claim| Some((claim.prior_claim_id?, claim.id)));
        claims.in_place_of = first_of_each(replaces);

        let counting = claims.all.iter().filter(|claim| claims.counts(claim));
        let follows = |claim: &Claim| Some((claims.now(claim.secondary_of_id?), claim.id));
        let after = first_of_each(counting.clone().filter_map(follows));

        let counting: BTreeSet<Uuid> = counting.map(|claim| claim.id).collect();
        let on_them = claims.lines.iter();
        let on_them = on_them.filter(|line| counting.contains(&line.claim_id));
        let with = first_of_each(on_them.map(|line| (line.charge_item_id, line.claim_id)));

        claims.after = after;
        claims.with = with;
        claims
    }

    /// The same claims if these stood and were decided, although they are void. One whose charges are on another claim by now stays
    /// as it is, or they would count twice.
    pub(super) fn with_standing(self, is_one: impl Fn(&Claim) -> bool) -> Self {
        let is_free = |claim: &Claim| {
            // The one that it was made in the place of, or goes to the next insurer after, is about the same charges.
            let first = claim.secondary_of_id.map(|first| self.now(first));
            let before = [claim.prior_claim_id, first];
            let mut on_others = self.on(Some(claim.id)).filter_map(|it| self.with(it));
            on_others.all(|other| before.contains(&Some(other)))
        };
        let void = self.all.iter().map(|claim| {
            let is_void = claim.status == ClaimStatus::Void;
            is_void && is_one(claim) && is_free(claim)
        });
        let stands_again: Vec<bool> = void.collect();
        let Self { mut all, lines, .. } = self;
        for (claim, stands_again) in all.iter_mut().zip(stands_again) {
            if stands_again {
                claim.status = ClaimStatus::Paid;
            }
        }
        Self::new(all, lines)
    }

    /// Whether a claim still says what is owed. It does until it is void or there is another in its
    /// place, also when it is marked for that already.
    pub(super) fn counts(&self, claim: &Claim) -> bool {
        claim.status != ClaimStatus::Void && self.now(claim.id) == claim.id
    }

    /// The claim to the last insurer, beginning with this one. Of two insurers the second says what is left.
    pub(super) fn last_after(&self, claim: Uuid) -> Uuid {
        self.last(self.now(claim), &self.after)
    }

    /// The claim that a charge is on now.
    pub(super) fn with(&self, charge: Uuid) -> Option<Uuid> {
        self.with.get(&charge).copied()
    }

    /// The charges on a claim, also when it is void.
    pub(super) fn on(&self, claim: Option<Uuid>) -> impl Iterator<Item = Uuid> {
        let lines = self.lines.iter();
        let lines = lines.filter(move |line| Some(line.claim_id) == claim);
        lines.map(|line| line.charge_item_id)
    }

    /// Whether another claim has taken the place of this one.
    pub(super) fn is_replaced(&self, claim: Uuid) -> bool {
        self.now(claim) != claim
    }

    /// The claim that has taken the place of this one, or this one.
    fn now(&self, claim: Uuid) -> Uuid {
        self.last(claim, &self.in_place_of)
    }

    /// The last of several claims, beginning with this one, when each has one that comes next.
    fn last(&self, first: Uuid, next: &BTreeMap<Uuid, Uuid>) -> Uuid {
        // No more than there are claims, also when two wrongly name each other.
        let claims = successors(Some(first), |claim| next.get(claim).copied());
        claims.take(self.all.len()).last().unwrap_or(first)
    }
}

/// For each of these the first that comes with it.
fn first_of_each(pairs: impl Iterator<Item = (Uuid, Uuid)>) -> BTreeMap<Uuid, Uuid> {
    let mut first = BTreeMap::new();
    for (of, one) in pairs {
        first.entry(of).or_insert(one);
    }
    first
}
