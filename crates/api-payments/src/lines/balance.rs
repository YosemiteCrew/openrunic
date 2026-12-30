//! What a statement asks for, and what is left of that after a payment.
//!
//! The balance is what the patient was told, and it does not change by itself. A payment that settles brings it up to
//! date. It says what they owe for its visits then, without what is still open of what came in later, because nobody
//! told them about that. So a statement keeps what it asked for, for every claim and every charge, and what had been paid by
//! then. The balance depends on that and on how things are now. So it is the same in whatever order they happen, and a
//! payment that is given back leaves it as it was.

use std::{
    collections::{BTreeMap, BTreeSet},
    iter::once,
    mem::take,
};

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

use super::{BY_DAY, Ledger, Moment, OpenPart, Payer, Scope, Share, StatementLineAnswer, stands};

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

/// The same when the balance is the one that it has already, such as with a reminder. There is none when it goes on asking for
/// what it asked for, and says that already.
///
/// It goes on asking for that as long as that explains the balance, whatever has come in since. When it does not any more, but
/// the visits come to the same balance again, the patient is told about what is on them now. A service can have been entered
/// again under another code before the statement goes out.
pub(crate) async fn told_again(
    caller: &mut Caller,
    scope: Scope,
    statement: &Statement,
) -> Result<Option<Asked>, Problem> {
    let before = asked_for(caller, statement).await?;
    let ledger = Ledger::whole(caller, &scope.and(&before)).await?;
    let balance = statement.balance_cents.into();
    if ledger.left(&before) != balance {
        let now = ledger.told(balance);
        let rest = |asked: &Asked| (asked.besides_cents, asked.let_off_cents);
        if rest(&now) == rest(&before) {
            return Ok(Some(now));
        }
    }
    // What an older one asked for has to be kept, because later on less can be known about it.
    Ok(statement.asked_for().is_none().then_some(before))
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
            let asked = asked_for(caller, &statement).await?;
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
            // What an older one asked for has to be kept here as well.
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

/// What a statement asked for, also when it does not say that itself.
pub(super) async fn asked_for(
    caller: &mut Caller,
    statement: &Statement,
) -> Result<Asked, Problem> {
    match statement.asked_for() {
        Some(asked) => Ok(asked.clone()),
        None => asked_before(caller, statement).await,
    }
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

/// A visit that a statement asked for: what the patient was told about it then, and what it is made of by now.
#[derive(Clone, Copy)]
struct Visit<'a> {
    id: Uuid,
    then: &'a AskedForVisit,
    charges: &'a [ChargeItem],
    shares: &'a [Share],
}

impl Visit<'_> {
    /// This charge, and when it was voided also what is in its place: the same service, entered after the patient was told
    /// about the visit. Any other service that came in since is new to them, whatever else was voided.
    fn by_now(&self, charge: Uuid) -> impl Iterator<Item = Uuid> {
        let mut charges = self.charges.iter();
        let voided = charges.find(|one| one.id == charge && !stands(one));
        let anew = self.charges.iter().filter(move |one| {
            let is_the_same = |voided: &ChargeItem| {
                one.code == voided.code && one.code_system == voided.code_system
            };
            voided.is_some_and(is_the_same) && !self.then.charges.contains(&one.id)
        });
        once(charge).chain(anew.map(|one| one.id))
    }
}

/// What has become of a visit since a statement asked for it.
#[derive(Default)]
struct Since {
    /// The claims and charges, in the order of what is asked for now. What the patient was told about
    /// [together](Ledger::together) is all with the first of it.
    places: Vec<Place>,
    /// Which of them that is, for every claim and charge.
    firsts: Vec<usize>,
    /// What is still to be paid of every claim and charge.
    unpaid: Vec<i64>,
    /// All that the patient has paid, and what they had paid by then.
    paid: i64,
    paid_by_then: i64,
    /// What they have paid for something that is gone by now, so it is for the visit as a whole.
    paid_for_none: i64,
    /// What they have paid for any of several claims and charges, by which ones these are and whether it is for a charge that
    /// has come in since.
    paid_for_any: BTreeMap<(bool, Vec<usize>), i64>,
}

impl Since {
    fn place(&mut self, number: usize) -> Option<&mut Place> {
        let first = self.firsts.get(number)?;
        self.places.get_mut(*first)
    }

    /// Whether the statement asked for this claim or charge, or for something in the place of which it is.
    fn was_told(&self, number: usize) -> bool {
        let first = self.firsts.get(number);
        let place = first.and_then(|first| self.places.get(*first));
        place.is_some_and(|place| place.told > 0)
    }

    /// Counts what the patient has paid for any of these places. A charge is new when the statement did not ask for it.
    fn counts(
        &mut self,
        then: &AskedForVisit,
        allocation: &PaymentAllocation,
        mut places: Vec<usize>,
        is_new: bool,
    ) {
        let amount = i64::from(allocation.amount_cents);
        self.paid += amount;
        let was_paid = then.paid.contains(&allocation.id);
        let was_for_others = then.paid_for_others.contains(&allocation.id);
        if was_paid || was_for_others {
            self.paid_by_then += amount;
        }
        if was_for_others {
            // This was off the balance from the beginning, whatever it turns out to be for.
            places.clear();
        }

        let Some(one) = places.first().copied() else {
            self.paid_for_none += amount;
            return;
        };
        // When they were not told about all of these together nobody can tell which one it is for.
        let first = self.firsts.get(one);
        let is_another = |number: &usize| self.firsts.get(*number) != first;
        if places.iter().any(is_another) {
            *self.paid_for_any.entry((is_new, places)).or_default() += amount;
            return;
        }
        self.is_paid(one, amount, is_new);
        // What goes back is of what they had paid by then, unless it is for a charge that has come in since.
        let charge = allocation.charge_item_id;
        let was_there = charge.is_none_or(|charge| then.charges.contains(&charge));
        let goes_back = amount < 0 && was_there;
        if let Some(place) = self.place(one).filter(|_| was_paid || goes_back) {
            place.paid_by_then += amount;
        }
    }

    /// The same for this claim or charge.
    fn is_paid(&mut self, number: usize, amount: i64, is_new: bool) {
        let is_new = is_new || !self.was_told(number);
        if let Some(unpaid) = self.unpaid.get_mut(number) {
            *unpaid -= amount;
        }
        if let Some(place) = self.place(number) {
            let paid = if is_new {
                &mut place.paid_for_new
            } else {
                &mut place.paid
            };
            *paid += amount;
        }
    }

    /// Divides what is for any of several things, once everything else is counted.
    fn divide(&mut self) {
        let shared = take(&mut self.paid_for_any);
        // Nobody gets back more for something than they have paid for it. What is more than that had been paid for something
        // else, so it is owed again for the first thing that the statement asked for.
        let of_any: i64 = shared.values().map(|amount| amount.min(&0)).sum();
        let mut back = self.paid_for_none + of_any;
        for place in &mut self.places {
            back += place.paid_for_new.min(0);
            place.paid_for_new = place.paid_for_new.max(0);
        }
        let back = back.min(0);
        let mut numbers = 0..self.firsts.len();
        let first = numbers.find(|number| self.was_told(*number));
        let first = first.unwrap_or_default();
        self.is_paid(first, back, false);
        if let Some(place) = self.place(first) {
            place.paid_by_then += back;
        }

        // The rest is first for what the statement asked for, and for nothing is it more than is open on it.
        for ((is_new, any), amount) in shared {
            let mut left = amount.max(0);
            let (told, new): (Vec<_>, Vec<_>) =
                any.into_iter().partition(|number| self.was_told(*number));
            for number in told.into_iter().chain(new) {
                let open = self.place(number).map_or(0, |place| place.open(is_new));
                let part = open.clamp(0, left);
                self.is_paid(number, part, is_new);
                left -= part;
            }
        }
    }
}

/// The same for a claim or a charge, or for several that belong [together](Ledger::together). Nothing was told about one that
/// the statement did not ask for.
#[derive(Clone, Copy, Default)]
struct Place {
    /// Whether an insurer still has to decide about any of it, and what is asked for the rest.
    waits: bool,
    asked: i64,
    /// What the patient was told about it, and what had been taken off it by then.
    told: i64,
    /// What is taken off that by now, and what was taken off something that is gone.
    less: i64,
    less_for_gone: i64,
    /// What they have paid for what they were told, and what they had paid for it by then.
    paid: i64,
    paid_by_then: i64,
    /// What they have paid for anything here that the statement did not ask for.
    paid_for_new: i64,
}

impl Place {
    /// What is asked for it, and how much of that the patient was told. Until its insurer has decided it stays what they were
    /// told.
    fn asks(&self) -> (i64, i64) {
        // When the same is taken off again for what is in the place of something that is gone, that is once.
        let less = self.less.max(self.less_for_gone);
        let told = (self.told - less).max(0);
        let asks = if self.waits {
            self.asked.max(told)
        } else {
            self.asked
        };
        (asks, told.min(asks))
    }

    /// How much of that is still to be paid, or only of what is new.
    fn open(&self, is_new: bool) -> i64 {
        let (asks, told) = self.asks();
        let for_told = if is_new { told } else { self.paid };
        asks - for_told - self.paid_for_new
    }

    /// How much more they have paid for it than they were told. It is less than nothing when some of that is still open. What
    /// they had paid by then was for what they were told, also when it was too much, as long as they have not got it back.
    fn paid_beyond(&self) -> i64 {
        self.paid - self.asks().1.max(self.paid_by_then)
    }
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
            let told = self.told_about(*visit, charges, &shares);
            asked.visits.insert(*visit, told);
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
    fn told_about(&self, visit: Uuid, charges: &[ChargeItem], shares: &[Share]) -> AskedForVisit {
        let mut told = AskedForVisit {
            charges: charges.iter().map(|charge| charge.id).collect(),
            ..AskedForVisit::default()
        };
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
        let visits = self.visits.iter().filter_map(|((day, id), charges)| {
            let then = asked.visits.get(id)?;
            let (_, shares) = self.line(*day, *id, charges);
            let visit = Visit {
                id: *id,
                then,
                charges,
                shares: &shares,
            };
            Some(self.left_of(visit, asked.takes_off_credits))
        });
        let visits: i64 = visits.sum();
        // Whoever was let off a part and pays all of it nevertheless has paid nothing too much.
        let less = asked.let_off_cents.min(visits.max(0));
        visits - less + asked.besides_cents
    }

    /// The same for one visit: what the patient owes for it now, without what is still open of what came in later.
    fn left_of(&self, visit: Visit<'_>, takes_off_credits: bool) -> i64 {
        let since = self.since(visit);
        let (mut asked, mut new_and_open) = (0, 0);
        for place in &since.places {
            let (asks, known) = place.asks();
            let new = asks - known;
            asked += asks;
            new_and_open += new - (place.paid_for_new + place.paid_beyond().max(0)).min(new);
        }

        let left = asked - since.paid - new_and_open;
        // What they have paid too much since is there for what is new. What they had paid too much by then is not: when it was
        // taken off the balance it is spent, and when it was not, the balance goes on without it.
        let told: i64 = visit.then.shares.values().map(|share| share.cents).sum();
        let too_much = (-left).max(0);
        let by_then = (since.paid_by_then - told).clamp(0, too_much);
        let spent = if takes_off_credits { by_then } else { 0 };
        left.max(0) - spent - (too_much - by_then - new_and_open).max(0)
    }

    /// Says in the line of a visit how much of what is open the statement asks for, and what is open, in the order in which it is
    /// paid. What the statement asks for comes first, so a payment of what it says settles it, whatever has come in since.
    pub(super) fn open(
        &self,
        asked: &Asked,
        line: &mut StatementLineAnswer,
        charges: &[ChargeItem],
        shares: &[Share],
    ) {
        let nothing = AskedForVisit::default();
        let visit = Visit {
            id: line.encounter_id,
            then: asked.visits.get(&line.encounter_id).unwrap_or(&nothing),
            charges,
            shares,
        };
        let since = self.since(visit);
        let told = since.places.iter().map(|place| -place.paid_beyond());
        let mut told: Vec<i64> = told.map(|open| open.max(0)).collect();
        let (mut first, mut later) = (Vec::new(), Vec::new());
        let mut asks = 0;
        for ((share, unpaid), place) in shares.iter().zip(since.unpaid).zip(since.firsts) {
            let names = share.of.names();
            let mut asked_for = 0;
            if let Some(told) = told.get_mut(place) {
                asked_for = unpaid.clamp(0, *told);
                *told -= asked_for;
                asks += asked_for;
            }
            first.push((names, asked_for));
            later.push((names, unpaid - asked_for));
        }

        // Less is left to ask for when they have paid for something that is gone by now.
        let asks = asks.min(self.left_of(visit, asked.takes_off_credits));
        let mut open = line.outstanding_cents.max(0);
        line.asked_for_cents = asks.clamp(0, open);
        // Too much for one thing is there for the others, so nobody is asked for more than they owe.
        for (names, cents) in first.into_iter().chain(later) {
            let cents = cents.min(open);
            if cents <= 0 {
                continue;
            }
            open -= cents;
            match line.open.last_mut() {
                Some(last) if (last.claim_id, last.charge_item_id) == names => {
                    last.outstanding_cents += cents;
                }
                _ => line.open.push(OpenPart {
                    claim_id: names.0,
                    charge_item_id: names.1,
                    outstanding_cents: cents,
                }),
            }
        }
    }

    fn since(&self, visit: Visit<'_>) -> Since {
        let then = visit.then;
        let mut since = Since {
            places: vec![Place::default(); visit.shares.len()],
            firsts: self.together(visit),
            unpaid: visit.shares.iter().map(|share| share.asked).collect(),
            ..Since::default()
        };
        for (number, share) in visit.shares.iter().enumerate() {
            if let Some(place) = since.place(number) {
                place.waits |= share.waits;
                place.asked += share.asked;
            }
        }
        for (id, told) in &then.shares {
            // What is gone is not asked for any more.
            let places = self.places(visit, Some(*id), Some(*id));
            if let Some(place) = places.first().and_then(|first| since.place(*first)) {
                place.told += told.cents + told.taken_off_cents;
            }
        }

        for (payer, allocation) in self.applied_to(visit.id) {
            let places = self.places(visit, allocation.claim_id, allocation.charge_item_id);
            let is_new = self.is_new(visit, allocation.charge_item_id);
            match payer {
                Payer::Patient => since.counts(then, allocation, places, is_new),
                // What an insurer has paid for a claim is in the share that it leaves to the patient.
                Payer::Insurer if allocation.claim_id.is_some() => {}
                Payer::Insurer | Payer::Practice => {
                    let told = places.into_iter().find(|place| since.was_told(*place));
                    let told = told.filter(|_| !is_new);
                    if let Some(place) = told.and_then(|told| since.place(told)) {
                        let (claim, charge) = (allocation.claim_id, allocation.charge_item_id);
                        let less = match self.place(claim, charge, visit.shares) {
                            Some(_) => &mut place.less,
                            None => &mut place.less_for_gone,
                        };
                        *less += i64::from(allocation.amount_cents);
                    }
                }
            }
        }
        since.divide();
        since
    }

    /// Whether this is about a charge that a statement did not ask for: neither by itself nor on a claim, and it is not in the
    /// place of one either.
    fn is_new(&self, visit: Visit<'_>, charge: Option<Uuid>) -> bool {
        charge.is_some_and(|charge| {
            let asked_for = visit.then.shares.keys();
            let mut told = asked_for.flat_map(|id| self.on(Some(*id)).chain([*id]));
            !told.any(|told| visit.by_now(told).any(|by_now| by_now == charge))
        })
    }

    /// Where something is by now that was for this claim or this charge. When a claim is voided and there is no other in its
    /// place, that is wherever its charges are: by themselves, or on other claims that say nothing about the first.
    fn places(&self, visit: Visit<'_>, claim: Option<Uuid>, charge: Option<Uuid>) -> Vec<usize> {
        self.place(claim, charge, visit.shares).map_or_else(
            || {
                let these = self.on(claim).chain(charge);
                let by_now = these.flat_map(|charge| visit.by_now(charge));
                let places = by_now.filter_map(|one| self.place(None, Some(one), visit.shares));
                places.collect()
            },
            |place| vec![place],
        )
    }

    /// For every claim and charge the first of those that the patient was told about together with it.
    ///
    /// Nobody can tell which part of what they were told about a claim was for which of its charges, so those stay together
    /// when it is voided. The same service can also be entered more than once in the place of one charge, such as for the left
    /// and the right side. Nothing that is new to them belongs to any other thing, whatever claim it was on.
    fn together(&self, visit: Visit<'_>) -> Vec<usize> {
        let mut firsts: Vec<usize> = (0..visit.shares.len()).collect();
        for told in visit.then.shares.keys() {
            let places = self.places(visit, Some(*told), Some(*told));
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
