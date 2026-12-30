//! What a statement asks for, and what is left of that after a payment.
//!
//! The balance is what the patient was told, and it does not change by itself. A payment that settles brings it up to
//! date. It says what they owe for its visits then, without what is still open of what came in later, because nobody
//! told them about that. So a statement keeps what it asked for, for every claim and every charge, and what had been paid by
//! then. The balance depends on that and on how things are now. So it is the same in whatever order they happen, and a
//! payment that is given back leaves it as it was.

use std::{collections::BTreeSet, mem::take};

use openrunic_api_core::{Caller, Held, Problem};
use openrunic_database::{
    Filter, Order,
    tables::financial::{
        Asked, AskedForShare, AskedForVisit, ChargeItem, Claim, ClaimLine, ClaimStatus,
        ClaimStatusHistory, PaymentAllocation, Statement, StatementStatus,
    },
};
use openrunic_schema::Instant;
use serde_json::json;
use uuid::Uuid;

use super::{BY_DAY, Ledger, Moment, Payer, Scope, Share};

/// The states in which a statement asks for money, or will once it is generated.
const ASKS: [StatementStatus; 3] = [
    StatementStatus::Draft,
    StatementStatus::Generated,
    StatementStatus::Sent,
];

/// What a statement about this asks for from now on, when somebody says that this is its balance.
pub(crate) async fn told(
    caller: &mut Caller,
    scope: &Scope,
    balance: i32,
) -> Result<Asked, Problem> {
    let ledger = Ledger::whole(caller, scope).await?;
    Ok(ledger.told(balance.into()))
}

/// Statements that ask for money, each with what it asked for. Nobody else can change one of them until this request is
/// over.
pub(crate) struct Owed(Vec<(Held<Statement>, Asked)>);

impl Owed {
    /// Those of these patients' statements for which this holds, or none of them when they are to stay as they are. It has
    /// to be asked for before the payment moves.
    pub(crate) async fn of(
        caller: &mut Caller,
        settles: Option<bool>,
        which: Filter,
        patients: impl Iterator<Item = Uuid>,
    ) -> Result<Self, Problem> {
        let patients = patients.filter(|_| settles == Some(true));
        let theirs = which
            .is_one_of("patientId", patients)
            .is_one_of("status", ASKS);
        let mut statements = Vec::new();
        for statement in caller.hold_all::<Statement>(&theirs).await? {
            let asked = match statement.asked_for() {
                Some(asked) => asked.clone(),
                None => asked_before(caller, &statement).await?,
            };
            statements.push((statement, asked));
        }
        Ok(Self(statements))
    }

    /// Brings those up to date that asked for a visit that these parts of a payment are for.
    ///
    /// One in another currency than the payment is refused: nobody here knows how much of its balance that would be.
    pub(crate) async fn settle(
        self,
        caller: &mut Caller,
        currency: &str,
        parts: &[PaymentAllocation],
    ) -> Result<(), Problem> {
        for (statement, mut asked) in self.0 {
            if !is_for(caller, parts, asked.visits.keys()).await? {
                continue;
            }
            let asks_for = &statement.currency;
            if !asks_for.eq_ignore_ascii_case(currency) {
                return Err(Problem::conflict(format!(
                    "A payment in {currency} cannot settle a statement in {asks_for}."
                )));
            }
            let scope = Scope::from(&*statement).and(&asked);
            let balance = Ledger::whole(caller, &scope).await?.left(&asked);
            // What an older one asked for has to be kept as well, because later on less can be known about it.
            if balance != asked.balance_cents || statement.asked_for().is_none() {
                asked.balance_cents = balance;
                let settled = json!({ "balanceCents": balance, "asked": asked });
                caller.update(statement, &settled).await?;
            }
        }
        Ok(())
    }
}

/// Whether any of this money is for one of these visits, whatever has become of them.
async fn is_for(
    caller: &mut Caller,
    parts: &[PaymentAllocation],
    visits: impl Iterator<Item = &Uuid>,
) -> Result<bool, Problem> {
    let theirs = Filter::default().is_one_of("encounterId", visits);
    let on_their_claims = Filter::default().whose::<Claim>("claimId", theirs.clone());
    let these = Filter::default().is_one_of("id", parts.iter().map(|part| part.id));
    let found: Vec<PaymentAllocation> = caller
        .across_sites(
            &these.either([
                Filter::default().whose::<ChargeItem>("chargeItemId", theirs),
                on_their_claims.clone(),
                Filter::default().whose::<ClaimLine>("claimLineId", on_their_claims),
            ]),
            &[],
        )
        .await?;
    Ok(!found.is_empty())
}

/// What a statement asked for that does not say it, such as one from before 0.6.0.
///
/// This goes by what had been entered at the time: the charges and claims, the state that each claim had, and what had been
/// paid. Nobody can tell any more what was voided or got another price since, so whatever the balance says besides that
/// stays in it.
///
/// The balance may be from the moment when it was generated, or still from the one when it was drafted. Somebody may have
/// said it with a reminder, or corrected it. No release before 0.6.0 took a payment off it, but another program may have
/// done that, with everything that was paid until now. What counts is the first of these that explains most of the balance.
async fn asked_before(caller: &mut Caller, statement: &Statement) -> Result<Asked, Problem> {
    let scope = Scope::from(statement);
    let drafted = statement.created_at;
    let generated = statement.generated_at;
    let said = [Some(generated), Some(drafted), statement.last_notice_at];
    let said = said.into_iter().flatten().chain([statement.updated_at]);
    // One that came from another program can be older than anything that was entered here.
    let said = said.map(|then| then.max(drafted));
    let said = said.map(|then| (then, Moment::Then(then)));

    let unexplained = |asked: &Asked| asked.besides_cents.abs() + asked.let_off_cents;
    let mut found: Option<Asked> = None;
    for (then, paid) in said.chain([(generated.max(drafted), Moment::Now)]) {
        let ledger = Ledger::before(caller, &scope, then, paid).await?;
        let asked = ledger.told(statement.balance_cents.into());
        if unexplained(&asked) == 0 {
            return Ok(asked);
        }
        let best = found.as_ref().map(unexplained);
        if best.is_none_or(|best| unexplained(&asked) < best) {
            found = Some(asked);
        }
    }
    Ok(found.unwrap_or_default())
}

/// What has become of a visit since a statement asked for it.
#[derive(Default)]
struct Since {
    /// The claims and charges, in the order of what is asked for now. What was on one claim that was voided is all with the
    /// first of it.
    places: Vec<Place>,
    /// What the patient was told about something that is gone, and what they have paid for it.
    gone: i64,
    paid_for_gone: i64,
    /// All that they have paid, and what they had paid by then.
    paid: i64,
    paid_by_then: i64,
}

/// The same for a claim or a charge, or for all that was on one claim that was voided. Nothing was told about one that the
/// statement did not ask for.
#[derive(Clone, Copy, Default)]
struct Place {
    /// Whether an insurer still has to decide about any of it, and what is asked for the rest.
    waits: bool,
    asked: i64,
    /// What the patient was told about it, and what had been taken off it by then.
    told: i64,
    /// What is taken off that by now.
    less: i64,
    /// What they have paid for it, and what they had paid for it by then.
    paid: i64,
    paid_by_then: i64,
    /// What they have paid for something that is on it by now, and that the statement did not ask for.
    paid_for_new: i64,
}

impl Ledger {
    /// The ledger with what was charged at every site. Somebody at another one can take a payment for it, and the patient
    /// owes that much less then.
    async fn whole(caller: &mut Caller, scope: &Scope) -> Result<Self, Problem> {
        let charges = caller.across_sites(&scope.charges(), &BY_DAY).await?;
        Self::of(caller, scope, charges, Moment::Now).await
    }

    /// The same as it was at this moment, as far as anything still says that.
    async fn before(
        caller: &mut Caller,
        scope: &Scope,
        then: Instant,
        paid: Moment,
    ) -> Result<Self, Problem> {
        let charges = caller.across_sites(&scope.charges(), &BY_DAY).await?;
        let there = charges
            .into_iter()
            .filter(|charge: &ChargeItem| charge.created_at <= then);
        let mut ledger = Self::of(caller, scope, there.collect(), paid).await?;
        let oldest = [Order::Rising("createdAt")];
        let history = caller.parts(&ledger.claims, &oldest).await?;
        ledger.go_back(then, &history);
        Ok(ledger)
    }

    /// Forgets the claims that were made after this moment, and what has become of the others since. What was entered counts
    /// from when it was entered. The day on which an insurer has decided can be long before that.
    fn go_back(&mut self, then: Instant, history: &[ClaimStatusHistory]) {
        self.claims.retain(|claim| claim.created_at <= then);
        for claim in &mut self.claims {
            let mut states = history.iter().filter(|entry| entry.claim_id == claim.id);
            let last = states.clone().rfind(|entry| entry.created_at <= then);
            claim.status = match (last, states.next()) {
                (Some(last), _) => last.status,
                // It is entered when a claim leaves its first state, and not that it was a draft before.
                (None, Some(_)) => ClaimStatus::Draft,
                (None, None) => claim.status,
            };
        }
        for (payer, mut allocation) in take(&mut self.applied).into_values().flatten() {
            let its_claim = |claim: &Claim| Some(claim.id) == allocation.claim_id;
            if !self.claims.iter().any(its_claim) {
                // The claim was not there yet, so this was for what is on it.
                let charge = self.charge_on(allocation.claim_id);
                allocation.charge_item_id = charge.or(allocation.charge_item_id);
            }
            self.book(payer, allocation);
        }
    }

    /// One of these charges that is on this claim.
    fn charge_on(&self, claim: Option<Uuid>) -> Option<Uuid> {
        let on_it: BTreeSet<_> = self.on(claim).collect();
        let mut charges = self.visits.values().flatten();
        let charge = charges.find(|charge| on_it.contains(&charge.id));
        charge.map(|charge| charge.id)
    }

    /// The charges on a claim.
    fn on(&self, claim: Option<Uuid>) -> impl Iterator<Item = Uuid> {
        let lines = self.claim_lines.iter();
        let lines = lines.filter(move |line| Some(line.claim_id) == claim);
        lines.map(|line| line.charge_item_id)
    }

    /// What a statement asks for that says this balance now.
    fn told(&self, balance: i64) -> Asked {
        let mut asked = Asked {
            balance_cents: balance,
            ..Asked::default()
        };
        let mut open = 0;
        for ((day, visit), charges) in &self.visits {
            let (line, shares) = self.line(*day, *visit, charges);
            open += line.outstanding_cents.max(0);
            asked
                .visits
                .insert(*visit, self.told_about(*visit, &shares));
        }
        // Only the balance says whether what was paid too much for one visit was taken off the others.
        asked.takes_off_credits = balance < open;
        // Whoever is told that the practice owes them money has something to come from elsewhere. Everybody else who is asked
        // for less than the visits come to was let off the rest.
        if balance >= 0 {
            asked.let_off_cents = (self.left(&asked) - balance).max(0);
        }
        asked.besides_cents = balance - self.left(&asked);
        asked
    }

    /// The same for one visit: what is for the patient by now, and what they have paid.
    fn told_about(&self, visit: Uuid, shares: &[Share]) -> AskedForVisit {
        let mut told = AskedForVisit::default();
        // Nobody is told about a claim that nobody has decided yet, or that leaves nothing to them.
        for share in shares.iter().filter(|share| share.price > 0) {
            let asks = AskedForShare {
                cents: share.asked,
                taken_off_cents: share.price - share.asked,
            };
            told.shares.insert(share.of.id(), asks);
        }
        for (payer, allocation) in self.applied_to(visit) {
            let place = self.place(allocation.claim_id, allocation.charge_item_id, shares);
            let share = place.and_then(|place| shares.get(place));
            let was_told = share.is_some_and(|share| told.shares.contains_key(&share.of.id()));
            match payer {
                Payer::Patient if was_told => told.paid.insert(allocation.id),
                Payer::Patient => told.paid_for_others.insert(allocation.id),
                Payer::Insurer | Payer::Practice => continue,
            };
        }
        told
    }

    /// What is left by now of what a statement asked for.
    fn left(&self, asked: &Asked) -> i64 {
        let visits = self.visits.iter().filter_map(|((day, visit), charges)| {
            let told = asked.visits.get(visit)?;
            let (_, shares) = self.line(*day, *visit, charges);
            Some(self.left_of(*visit, told, &shares, asked.takes_off_credits))
        });
        let visits: i64 = visits.sum();
        // Whoever was let off a part and pays all of it nevertheless has paid nothing too much.
        let less = asked.let_off_cents.min(visits.max(0));
        visits - less + asked.besides_cents
    }

    /// The same for one visit: what the patient owes for it now, without what is still open of what came in later.
    fn left_of(
        &self,
        visit: Uuid,
        then: &AskedForVisit,
        shares: &[Share],
        takes_off_credits: bool,
    ) -> i64 {
        let since = self.since(visit, then, shares);
        let (mut asked, mut new, mut paid_for_new) = (0, 0, 0);
        for place in &since.places {
            let told = (place.told - place.less).max(0);
            // Until its insurer has decided it stays what they were told.
            let asks = if place.waits {
                place.asked.max(told)
            } else {
                place.asked
            };
            let known = told.min(asks);
            let more = asks - known;
            asked += asks;
            new += more;
            // What they had paid by then was for what they were told, also when it was too much.
            let paid_since = (place.paid - known.max(place.paid_by_then)).max(0);
            paid_for_new += (place.paid_for_new + paid_since).clamp(0, more);
        }
        // Something new may have come in the place of something that is gone. Up to what that was they were told about it. What
        // they had paid for that has paid for it, and what they pay for something new pays for the rest of it first.
        let instead = since.gone.min(new);
        let new = new - instead;
        let paid_for_new = paid_for_new - (instead - since.paid_for_gone).max(0);
        let new_and_open = new - paid_for_new.clamp(0, new);

        let left = asked - since.paid - new_and_open;
        // What they have paid too much since is there for what is new. What they had paid too much by then is not: when it was
        // taken off the balance it is spent, and when it was not, the balance goes on without it.
        let told: i64 = then.shares.values().map(|share| share.cents).sum();
        let too_much = (-left).max(0);
        let by_then = (since.paid_by_then - told).clamp(0, too_much);
        let spent = if takes_off_credits { by_then } else { 0 };
        left.max(0) - spent - (too_much - by_then - new_and_open).max(0)
    }

    fn since(&self, visit: Uuid, then: &AskedForVisit, shares: &[Share]) -> Since {
        let mut since = Since {
            places: vec![Place::default(); shares.len()],
            ..Since::default()
        };
        let firsts = self.together(shares);
        for (share, first) in shares.iter().zip(&firsts) {
            if let Some(place) = since.places.get_mut(*first) {
                place.waits |= share.waits;
                place.asked += share.asked;
            }
        }
        let first_of = |claim, charge| {
            let places = self.places(claim, charge, shares);
            places.first().and_then(|place| firsts.get(*place).copied())
        };
        for (id, told) in &then.shares {
            let place = first_of(Some(*id), Some(*id));
            match place.and_then(|place| since.places.get_mut(place)) {
                Some(place) => place.told += told.cents + told.taken_off_cents,
                None => since.gone += told.cents,
            }
        }
        for (payer, allocation) in self.applied_to(visit) {
            let amount = i64::from(allocation.amount_cents);
            let place = first_of(allocation.claim_id, allocation.charge_item_id);
            let place = place.and_then(|place| since.places.get_mut(place));
            let is_new = self.is_new(allocation, then);
            match payer {
                Payer::Patient => {
                    since.paid += amount;
                    let was_for_others = then.paid_for_others.contains(&allocation.id);
                    let was_paid = then.paid.contains(&allocation.id);
                    if was_for_others || was_paid {
                        since.paid_by_then += amount;
                    }
                    match place {
                        // It was off the balance from the beginning, whatever it turns out to be for.
                        _ if was_for_others => {}
                        None => since.paid_for_gone += amount,
                        Some(place) if is_new => place.paid_for_new += amount,
                        Some(place) => {
                            place.paid += amount;
                            // Money can also go back as a payment of less than nothing.
                            if was_paid || amount < 0 {
                                place.paid_by_then += amount;
                            }
                        }
                    }
                }
                // What an insurer has paid for a claim is in the share that it leaves to the patient.
                Payer::Insurer if allocation.claim_id.is_some() => {}
                Payer::Insurer | Payer::Practice => {
                    if let Some(place) = place.filter(|_| !is_new) {
                        place.less += amount;
                    }
                }
            }
        }
        since
    }

    /// Whether this is about a charge that a statement did not ask for, by itself or on a claim.
    fn is_new(&self, allocation: &PaymentAllocation, then: &AskedForVisit) -> bool {
        allocation.charge_item_id.is_some_and(|charge| {
            let was_told = |claim: &Uuid| {
                then.shares.contains_key(claim) && self.on(Some(*claim)).any(|on| on == charge)
            };
            !then.shares.contains_key(&charge) && !then.shares.keys().any(was_told)
        })
    }

    /// Where something is by now that was for this claim or this charge. When a claim is voided and there is no other in its
    /// place, that is wherever its charges are: by themselves, or on other claims that say nothing about the first.
    fn places(&self, claim: Option<Uuid>, charge: Option<Uuid>, shares: &[Share]) -> Vec<usize> {
        self.place(claim, charge, shares).map_or_else(
            || {
                let were_on_it = self.on(claim);
                let places = were_on_it.filter_map(|charge| self.place(None, Some(charge), shares));
                places.collect()
            },
            |place| vec![place],
        )
    }

    /// For every claim and charge the first of those that it belongs together with. The patient was told about a claim, and
    /// paid for it, and nobody can tell which part of that was for which of its charges. So they stay together when it is
    /// voided.
    fn together(&self, shares: &[Share]) -> Vec<usize> {
        let mut firsts: Vec<usize> = (0..shares.len()).collect();
        for claim in &self.claims {
            let places = self.places(Some(claim.id), None, shares);
            let these = places.iter().filter_map(|place| firsts.get(*place));
            let these: BTreeSet<usize> = these.copied().collect();
            if let Some(one) = these.first() {
                let all = firsts.iter_mut().filter(|first| these.contains(first));
                all.for_each(|first| *first = *one);
            }
        }
        firsts
    }
}
