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
    tables::{
        financial::{
            Asked, AskedForShare, AskedForVisit, ChargeItem, ChargeItemStatus, Claim, ClaimLine,
            ClaimStatus, ClaimStatusHistory, PaymentAllocation, Statement, StatementStatus,
        },
        registration::Coverage,
    },
};
use openrunic_schema::Instant;
use serde_json::json;
use uuid::Uuid;

use super::{
    BY_DAY, Claims, Ledger, OpenPart, Payer, Scope, Share, StatementLineAnswer, StillOpen,
    lines_on, past::Past, stands,
};

/// The states in which a statement asks for money, or will once it is generated.
const ASKS: [StatementStatus; 3] = [
    StatementStatus::Draft,
    StatementStatus::Generated,
    StatementStatus::Sent,
];

/// What a statement about this asks for from now on, when somebody says that this is its balance.
///
/// Its period says which visits that is about, so that no two statements ask for the same. But the balance can be all that
/// the patient owes. When it is just what its visits come to together with what was still open from before, it is about both.
pub(crate) async fn told(
    caller: &mut Caller,
    scope: &Scope,
    balance: i32,
) -> Result<Asked, Problem> {
    let caller = &mut caller.unseen();
    let balance = balance.into();
    let ledger = Ledger::whole(caller, scope).await?;
    let asked = ledger.told(caller, balance).await?;
    if asked.besides_cents > 0
        && let Some(always) = scope.always()
    {
        let mut with_earlier = Ledger::whole(caller, &always).await?;
        with_earlier.leaves_out_settled(scope);
        let with_earlier = with_earlier.told(caller, balance).await?;
        if unexplained(&with_earlier) == 0 {
            return Ok(with_earlier);
        }
    }
    Ok(asked)
}

/// How much of a balance is for nothing that is known here.
const fn unexplained(asked: &Asked) -> i64 {
    asked.besides_cents.abs() + asked.let_off_cents
}

/// The same when the balance is the one that it has already, such as with a reminder. There is none when it goes on asking for
/// what it asked for, and says that already. An older one does not say it, and later on less can be known about it.
///
/// It goes on asking for what is still there of that, as long as that explains the balance, whatever has come in since. When it
/// does not, but the visits come to the same balance again, the patient is told about what is on them now. A service can have
/// been entered again under another code before the statement goes out. When neither explains it, the balance can have
/// everything in it that has come off since, because no payment has brought it up to date. So the patient is told about all of
/// that once more. Otherwise something costs less by now or was paid without a word to the statement, and what is still there
/// comes to the same as all that was asked for before.
pub(crate) async fn told_again(
    caller: &mut Caller,
    scope: Scope,
    statement: &Statement,
) -> Result<Option<Asked>, Problem> {
    let caller = &mut caller.unseen();
    let before = asked_for(caller, statement).await?;
    let scope = scope.and(&before);
    let ledger = Ledger::whole(caller, &scope).await?;
    let balance = statement.balance_cents.into();
    let still = ledger.still(&before);
    // Only the balance says whether what they had paid too much for something that is gone was taken off the rest.
    let otherwise = Asked {
        takes_off_credits: !still.takes_off_credits,
        ..still.clone()
    };
    let still = [still, otherwise].map(|asked| (ledger.left(&asked), asked));
    let that_leaves = |cents| {
        let mut still = still.iter();
        still.find_map(|(left, asked)| (*left == cents).then(|| asked.clone()))
    };
    let asked = if let Some(still) = that_leaves(balance) {
        still
    } else {
        let now = ledger.told(caller, balance).await?;
        let rest = |asked: &Asked| (asked.besides_cents, asked.let_off_cents);
        if rest(&now) == rest(&before) {
            now
        } else {
            let still = that_leaves(ledger.left(&before));
            let all_told = Ledger::with_all_told(caller, &scope, &before).await?;
            let has_it_all = balance >= all_told.left(&before);
            still.filter(|_| !has_it_all).unwrap_or(before)
        }
    };
    Ok((statement.asked_for() != Some(&asked)).then_some(asked))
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
        let caller = &mut caller.unseen();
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

    /// Refuses when something else is open by now on one of the statements that somebody has looked at, also when it comes to
    /// as much as before.
    ///
    /// Nobody else can take a payment for these, so this stays true until the one that is being recorded is there. One that is
    /// not among them asks for nothing any more.
    pub(crate) async fn are_still(
        &self,
        caller: &mut Caller,
        open: &[StillOpen],
    ) -> Result<(), Problem> {
        let caller = &mut caller.unseen();
        for then in open {
            let mut is_still = false;
            for (statement, asked) in &self.0 {
                if statement.id == then.statement_id {
                    let lines = lines_on(caller, statement, asked).await?;
                    is_still = StillOpen::on(statement.id, &lines) == *then;
                }
            }
            if !is_still {
                return Err(Problem::conflict(
                    "Something else is open on a statement by now. Read its lines again.",
                ));
            }
        }
        Ok(())
    }

    /// Brings those up to date that asked for a visit that these parts of a payment are for.
    ///
    /// One in another currency than the payment is refused: nobody here knows how much of its balance that would be. What an
    /// older one asked for is kept as soon as it explains the balance, also when the payment is not for that. Finding it out
    /// means reading the account several times, and less can be known about it with every change. As long as it does not
    /// explain the balance, something can be missing that comes back, such as a price that is too low by mistake.
    pub(crate) async fn settle(
        self,
        caller: &mut Caller,
        currency: &str,
        parts: &[PaymentAllocation],
    ) -> Result<(), Problem> {
        let caller = &mut caller.unseen();
        for (statement, asked) in self.0 {
            let mut balance = asked.balance_cents;
            let is_for_it = is_for(caller, parts, asked.visits.keys()).await?;
            if is_for_it {
                let asks_for = &statement.currency;
                if !asks_for.eq_ignore_ascii_case(currency) {
                    return Err(Problem::conflict(format!(
                        "A payment in {currency} cannot settle a statement in {asks_for}."
                    )));
                }
                balance = left(caller, &statement, &asked).await?;
            }
            let is_known = is_for_it || unexplained(&asked) == 0;
            let is_older = statement.asked_for().is_none();
            if balance != asked.balance_cents || (is_older && is_known) {
                says(caller, statement, asked, balance).await?;
            }
        }
        Ok(())
    }
}

/// What is left by now of what this statement asked for.
async fn left(caller: &mut Caller, statement: &Statement, asked: &Asked) -> Result<i64, Problem> {
    let scope = Scope::from(statement).and(asked);
    Ok(Ledger::whole(caller, &scope).await?.left(asked))
}

/// Has it say this balance about the same.
async fn says(
    caller: &mut Caller,
    statement: Held<Statement>,
    mut asked: Asked,
    balance: i64,
) -> Result<(), Problem> {
    asked.balance_cents = balance;
    let settled = json!({ "balanceCents": balance, "asked": asked });
    caller.update(statement, &settled).await?;
    Ok(())
}

/// What was left of what each statement asked for, before a charge changes that it can be about.
///
/// When a payment comes in while a charge is voided, or costs less, the balance goes on without that. If it was a mistake and
/// is taken back, the statement has to ask for it again. The next payment would see to that. But none may come, because
/// nobody is reminded of a statement on which nothing is left to pay.
pub struct LeftBefore(Vec<(Held<Statement>, Asked, i64)>);

impl LeftBefore {
    /// A charge that is about to change, and the statements that asked for its visit.
    ///
    /// Nobody else can change any of them meanwhile. The statements are held first, as they are for a payment, which is
    /// applied to the charge after that. Otherwise somebody who takes one could wait for this request, and this for them.
    ///
    /// # Errors
    ///
    /// Like [`Caller::hold`].
    pub async fn of(
        caller: &mut Caller,
        charge: Uuid,
    ) -> Result<(Self, Held<ChargeItem>), Problem> {
        let theirs = caller.unseen().read::<ChargeItem>(charge).await?.patient_id;
        let theirs = Filter::default()
            .is("patientId", theirs)
            .is_one_of("status", ASKS);
        let statements = caller.unseen().hold_all::<Statement>(&theirs).await?;
        let charge = caller.hold::<ChargeItem>(charge).await?;
        let caller = &mut caller.unseen();
        let mut before = Vec::new();
        for statement in statements {
            // No payment has changed the balance of one that does not say what it asked for.
            let asked = statement.asked_for().cloned();
            let is_about_it = |asked: &Asked| asked.visits.contains_key(&charge.encounter_id);
            let Some(asked) = asked.filter(is_about_it) else {
                continue;
            };
            let left = left(caller, &statement, &asked).await?;
            before.push((statement, asked, left));
        }
        Ok((Self(before), charge))
    }

    /// Asks for what has come back since, and for nothing else. The balance can say it already, when no payment has come in
    /// meanwhile. It can also say less than was left before, when somebody has given money back and has not said so yet. That
    /// is for them to say. What the patient owes less by now waits for a payment, as it always does.
    ///
    /// # Errors
    ///
    /// When the database does not answer.
    pub async fn ask_again(self, caller: &mut Caller) -> Result<(), Problem> {
        let caller = &mut caller.unseen();
        for (statement, asked, before) in self.0 {
            let now = left(caller, &statement, &asked).await?;
            let has_come_back = now - before.max(asked.balance_cents);
            if has_come_back > 0 {
                let balance = asked.balance_cents + has_come_back;
                says(caller, statement, asked, balance).await?;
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
/// This goes by [how things were](Past) at the time: the charges and claims that had been entered, the state that each had,
/// and what had been paid. A charge that was voided since is among them, and so is a visit that was cancelled. Nobody can tell
/// any more what had another price then, so whatever the balance says besides that stays in it.
///
/// The balance may be from the moment when it was generated, or still from the one when it was drafted. Somebody may have
/// said it with a reminder, or corrected it. No release before 0.6.0 took a payment off it, but another program may have
/// done that, with everything that was paid until now. What counts is the first of these that explains the balance, if need
/// be with what was still open from before its period. When none does it is the one that explains most of it.
async fn asked_before(caller: &mut Caller, statement: &Statement) -> Result<Asked, Problem> {
    let scope = Scope::from(statement);
    let drafted = statement.created_at;
    let generated = statement.generated_at;
    let said = [Some(generated), Some(drafted), statement.last_notice_at];
    let said = said.into_iter().flatten().chain([statement.updated_at]);
    let said = said.map(|then| (then, false)).chain([(generated, true)]);
    // One that came from another program can be older than anything that was entered here.
    let moves = caller.account_moves(statement.patient_id, drafted).await?;
    let said = said.map(|(then, paid_since)| (Past::at(then.max(drafted), &moves), paid_since));
    let said: Vec<_> = said.collect();
    let balance = statement.balance_cents.into();

    let mut found: Option<Asked> = None;
    for (past, paid_since) in &said {
        let ledger = Ledger::before(caller, &scope, past, *paid_since).await?;
        let asked = ledger.told(caller, balance).await?;
        if unexplained(&asked) == 0 {
            return Ok(asked);
        }
        let best = found.as_ref().map(unexplained);
        if best.is_none_or(|best| unexplained(&asked) < best) {
            found = Some(asked);
        }
    }
    if let Some(always) = scope.always() {
        for (past, paid_since) in &said {
            let mut ledger = Ledger::before(caller, &always, past, *paid_since).await?;
            ledger.leaves_out_settled(&scope);
            let asked = ledger.told(caller, balance).await?;
            if unexplained(&asked) == 0 {
                return Ok(asked);
            }
        }
    }
    Ok(found.unwrap_or_default())
}

/// A visit that a statement asked for: what the patient was told about it then, and what it is made of by now.
#[derive(Clone, Copy)]
struct Visit<'a> {
    id: Uuid,
    then: &'a AskedForVisit,
    shares: &'a [Share],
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
    /// What they have paid for something that is gone by now, or had paid by then for something that they were not told about.
    /// It is for the visit as a whole.
    paid_for_none: i64,
    /// What they have paid for any of several claims and charges, by which ones these are and whether it is for a charge that
    /// has come in since.
    paid_for_any: BTreeMap<(bool, Vec<usize>), i64>,
    /// What the practice has given up for something that is gone by now, by the places in which the rest of it is.
    given_up: BTreeMap<BTreeSet<usize>, i64>,
}

impl Since {
    fn place(&mut self, number: usize) -> Option<&mut Place> {
        let first = self.firsts.get(number)?;
        self.places.get_mut(*first)
    }

    /// What is counted for this claim or charge.
    fn at(&self, number: usize) -> Place {
        let first = self.firsts.get(number);
        let place = first.and_then(|first| self.places.get(*first));
        place.copied().unwrap_or_default()
    }

    /// Whether the statement asked for it, or for something in the place of which it is.
    fn was_told(&self, number: usize) -> bool {
        self.at(number).was_told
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
        let was_for_others = then.for_others.contains(&allocation.id);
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
        // What goes back is of what they had paid by then, unless it is for a charge that they were not told about.
        let goes_back = amount < 0 && !is_new;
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

    /// Asks for what the patient was told about a claim that waits for its insurer, such as the copay, and says how much that
    /// is altogether.
    fn asks_ahead(&mut self, shares: &[Share]) -> i64 {
        let mut ahead = 0;
        for (number, _) in shares.iter().enumerate().filter(|(_, share)| share.waits) {
            let place = self.at(number);
            let more = place.asks().0 - place.asked;
            if let Some(place) = self.place(number) {
                place.asked += more;
            }
            if let Some(unpaid) = self.unpaid.get_mut(number) {
                *unpaid += more;
            }
            ahead += more;
        }
        ahead
    }

    /// Counts what the practice has given up for something that was in these places and is gone.
    fn gives_up(&mut self, places: &[usize], cents: i64) {
        let told = places.iter().filter(|number| self.was_told(**number));
        let told = told.filter_map(|number| self.firsts.get(*number).copied());
        *self.given_up.entry(told.collect()).or_default() += cents;
    }

    /// Divides that over these places, for none more than the patient was told.
    fn share_out(&mut self) {
        // When it is given up again for what is in one of these places, that is once. What had been taken off by then was for
        // something else.
        let again = self
            .places
            .iter()
            .map(|place| place.less - place.less_by_then);
        let mut again: Vec<i64> = again.collect();
        for (places, mut left) in take(&mut self.given_up) {
            for number in &places {
                if let Some(again) = again.get_mut(*number) {
                    let same = left.clamp(0, (*again).max(0));
                    *again -= same;
                    left -= same;
                }
            }
            // First it is for what is still to be paid. Otherwise whoever has paid for one of these is asked for it with another.
            for is_paid_too in [false, true] {
                for number in &places {
                    if let Some(place) = self.places.get_mut(*number) {
                        let mut rest = place.told - place.taken_off();
                        if !is_paid_too {
                            rest = rest.min(place.open_of_told());
                        }
                        let part = left.clamp(0, rest.max(0));
                        place.less_for_gone += part;
                        left -= part;
                    }
                }
            }
        }
    }

    /// Divides what is for any of several things, once everything else is counted.
    fn divide(&mut self) {
        let shared = take(&mut self.paid_for_any);
        // Nobody gets back more for something that the statement did not ask for than they have paid for it. What is more than
        // that had been paid for something else, so it is owed again for the first thing that the statement asked for.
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

        // The rest is first for what the statement asked for, then for what the same costs more by now, and then for what has
        // come in since. For nothing is it more than is open on it.
        for ((is_new, any), amount) in shared {
            let mut left = amount.max(0);
            let (told, new): (Vec<_>, Vec<_>) =
                any.into_iter().partition(|number| self.was_told(*number));
            let asked_for = told.iter().filter(|_| !is_new);
            let asked_for = asked_for.map(|number| (*number, true));
            let all = told.iter().chain(&new).map(|number| (*number, false));
            for (number, only_told) in asked_for.chain(all) {
                let place = self.at(number);
                let open = if only_told {
                    place.open_of_told()
                } else {
                    place.open(is_new)
                };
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
    /// Whether the patient was told about it, and what: also what had been taken off it by then. They can have been told that
    /// nothing is asked for it.
    was_told: bool,
    told: i64,
    /// What is taken off that by now, how much of it was off by then, and what was given up for something that is gone.
    less: i64,
    less_by_then: i64,
    less_for_gone: i64,
    /// What they have paid for what they were told, and what they had paid for it by then.
    paid: i64,
    paid_by_then: i64,
    /// What they have paid for anything here that the statement did not ask for.
    paid_for_new: i64,
}

impl Place {
    /// What is asked for it, and how much of that the patient was told. Until its insurer has decided it stays what they were
    /// told. What they have paid for it ahead is asked for as well then: it is there for this, and for nothing else.
    fn asks(&self) -> (i64, i64) {
        let told = (self.told - self.taken_off()).max(0);
        if !self.waits {
            return (self.asked, told.min(self.asked));
        }
        let beyond = self.paid - told.max(self.paid_by_then);
        let ahead = self.paid_for_new + beyond.max(0);
        let new = (self.asked - told).max(ahead);
        (told + new, told)
    }

    /// What is off what they were told. What is put on top has come in since.
    fn taken_off(&self) -> i64 {
        self.less.max(0) + self.less_for_gone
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

    /// How much of what they were told is still to be paid.
    fn open_of_told(&self) -> i64 {
        (-self.paid_beyond()).max(0)
    }

    /// Whether they were told about it and nothing is asked for it besides, now that every insurer has decided.
    fn is_all_told(&self) -> bool {
        let (asks, told) = self.asks();
        self.was_told && !self.waits && asks == told
    }
}

impl Ledger {
    /// The ledger with what was charged at every site. Somebody at another one can take a payment for it, and the patient
    /// owes that much less then.
    pub(super) async fn whole(caller: &mut Caller, scope: &Scope) -> Result<Self, Problem> {
        let charges = caller.across_sites(&scope.charges(None), &BY_DAY).await?;
        Self::of(caller, scope, charges, None).await
    }

    /// The same as it was at this moment, as far as anything still says that. It can be with everything that was paid since.
    async fn before(
        caller: &mut Caller,
        scope: &Scope,
        past: &Past,
        paid_since: bool,
    ) -> Result<Self, Problem> {
        let charges = scope.charges(Some(past));
        let charges = past.charges(caller.across_sites(&charges, &BY_DAY).await?);
        let paid_by_then = (!paid_since).then_some(past);
        let mut ledger = Self::of(caller, scope, charges, paid_by_then).await?;
        let oldest = [Order::Rising("createdAt")];
        let history = caller.parts(&ledger.claims.all, &oldest).await?;
        ledger.go_back(past.then, &history);
        Ok(ledger)
    }

    /// The ledger if everything that a statement asked for were there, and for no less than the patient was told. A visit of
    /// which every charge was voided is there as well, and so is a claim that is void.
    async fn with_all_told(
        caller: &mut Caller,
        scope: &Scope,
        asked: &Asked,
    ) -> Result<Self, Problem> {
        let mut charges: Vec<ChargeItem> =
            caller.across_sites(&scope.charges(None), &BY_DAY).await?;
        let mut voided = BTreeSet::new();
        for charge in charges.iter_mut().filter(|charge| !stands(charge)) {
            voided.insert(charge.id);
            charge.status = ChargeItemStatus::Open;
        }
        let mut ledger = Self::of(caller, scope, charges, None).await?;

        let no_less = |cents: &mut i32, told: &AskedForShare| {
            let told = i32::try_from(told.cents + told.taken_off_cents);
            *cents = told.unwrap_or_default().max(*cents);
        };
        let mut visits = take(&mut ledger.visits);
        for ((_, visit), charges) in &mut visits {
            let Some(then) = asked.visits.get(visit) else {
                continue;
            };
            for charge in charges {
                if voided.contains(&charge.id) && ledger.is_new(then, Some(charge.id)) {
                    charge.status = ChargeItemStatus::Voided;
                }
                if let Some(told) = then.shares.get(&charge.id) {
                    no_less(&mut charge.total_price_cents, told);
                }
            }
        }
        ledger.visits = visits;
        let told = |claim: &Claim| {
            let then = asked.visits.get(&claim.encounter_id)?;
            then.shares.get(&claim.id)
        };
        ledger.claims = take(&mut ledger.claims).with_standing(|claim| told(claim).is_some());
        for claim in &mut ledger.claims.all {
            if let Some(told) = told(claim) {
                no_less(&mut claim.patient_responsibility_cents, told);
            }
        }
        Ok(ledger)
    }

    /// Forgets the claims that were made after this moment, and what has become of the others since. What was entered counts
    /// from when it was entered. The day on which an insurer has decided can be long before that.
    fn go_back(&mut self, then: Instant, history: &[ClaimStatusHistory]) {
        let Claims { mut all, lines, .. } = take(&mut self.claims);
        all.retain(|claim| claim.created_at <= then);
        for claim in &mut all {
            let mut states = history.iter().filter(|entry| entry.claim_id == claim.id);
            let last = states.clone().rfind(|entry| entry.created_at <= then);
            claim.status = match (last, states.next()) {
                (Some(last), _) => last.status,
                // It is entered when a claim leaves its first state, and not that it was a draft before.
                (None, Some(_)) => ClaimStatus::Draft,
                (None, None) => claim.status,
            };
        }
        self.claims = Claims::new(all, lines);
        for (payer, mut allocation) in take(&mut self.applied).into_values().flatten() {
            let its_claim = |claim: &Claim| Some(claim.id) == allocation.claim_id;
            if !self.claims.all.iter().any(its_claim) {
                // The claim was not there yet, so this was for what is on it.
                let charge = self.charge_on(allocation.claim_id);
                allocation.charge_item_id = allocation.charge_item_id.or(charge);
            }
            self.book(payer, allocation);
        }
    }

    /// Forgets the visits from before the first day of a statement on which nothing is open. What is still open on the others
    /// can be in its balance, as what the patient owed already.
    fn leaves_out_settled(&mut self, scope: &Scope) {
        let mut visits = take(&mut self.visits);
        visits.retain(|(day, visit), charges| {
            let is_open = || self.line(*day, *visit, charges).0.outstanding_cents > 0;
            scope.covers(*day, *visit) || is_open()
        });
        self.visits = visits;
    }

    /// One of these charges that is on this claim.
    fn charge_on(&self, claim: Option<Uuid>) -> Option<Uuid> {
        let on_it: BTreeSet<_> = self.claims.on(claim).collect();
        let mut charges = self.visits.values().flatten();
        let charge = charges.find(|charge| on_it.contains(&charge.id));
        charge.map(|charge| charge.id)
    }

    /// What a statement asks for that says this balance now.
    async fn told(&self, caller: &mut Caller, balance: i64) -> Result<Asked, Problem> {
        let asked = self.told_what_is_open(balance, false);
        if unexplained(&asked) > 0 {
            let without_ahead = self.told_what_is_open(balance, true);
            if unexplained(&without_ahead) == 0 {
                return Ok(without_ahead);
            }
        }
        if asked.besides_cents > 0 {
            self.told_copays(caller, asked).await
        } else {
            Ok(asked)
        }
    }

    /// The same as far as it is about what is open on its visits. Whoever says the balance can have taken off what the patient
    /// paid ahead for claims that wait.
    fn told_what_is_open(&self, balance: i64, ahead_is_off: bool) -> Asked {
        let mut asked = Asked {
            balance_cents: balance,
            ..Asked::default()
        };
        for ((day, visit), charges) in &self.visits {
            let (line, shares) = self.line(*day, *visit, charges);
            let told = self.told_about(&line, &shares, ahead_is_off);
            asked.visits.insert(*visit, told);
        }
        // Only the balance says whether what was paid too much for one visit was taken off the others. It is not what they
        // have paid ahead that makes it less.
        asked.takes_off_credits = balance < self.left(&asked);
        // Whoever is told that the practice owes them money has something to come from elsewhere. Everybody else who is asked
        // for less than the visits come to was let off the rest.
        if balance >= 0 {
            asked.let_off_cents = (self.left(&asked) - balance).max(0);
        }
        asked.besides_cents = balance - self.left(&asked);
        asked
    }

    /// The same when the balance says more than that. While an insurer has still to decide about a claim, the practice can ask for
    /// the copay ahead. It does when that is just what the balance says besides: for all the claims that wait, or for one of them.
    async fn told_copays(&self, caller: &mut Caller, asked: Asked) -> Result<Asked, Problem> {
        let visits = self.visits.iter();
        let shares = visits.flat_map(|((day, visit), charges)| self.line(*day, *visit, charges).1);
        let waiting = shares.filter(|share| share.waits);
        let waiting: BTreeSet<Uuid> = waiting.map(|share| share.of.id()).collect();
        let claims = self.claims.all.iter();
        let waiting: Vec<&Claim> = claims.filter(|claim| waiting.contains(&claim.id)).collect();

        let plans = waiting.iter().map(|claim| claim.coverage_id);
        let plans = Filter::default().is_one_of("id", plans);
        let plans: Vec<Coverage> = caller.across_sites(&plans, &[]).await?;
        let copays = waiting.into_iter().filter_map(|claim| {
            let plan = plans.iter().find(|plan| plan.id == claim.coverage_id)?;
            let cents = plan.copay_cents.filter(|cents| *cents > 0)?;
            Some((claim, i64::from(cents)))
        });
        let copays: Vec<_> = copays.collect();

        for these in once(copays.as_slice()).chain(copays.chunks(1)) {
            let mut with_these = asked.clone();
            with_these.besides_cents = 0;
            for (claim, cents) in these {
                if let Some(then) = with_these.visits.get_mut(&claim.encounter_id) {
                    let copay = AskedForShare {
                        cents: *cents,
                        taken_off_cents: 0,
                    };
                    then.shares.entry(claim.id).or_insert(copay);
                }
            }
            // What they have paid ahead is off it already. What was paid too much for another visit can be off it as well, which
            // only shows together with the copay.
            for takes_off_credits in [asked.takes_off_credits, !asked.takes_off_credits] {
                with_these.takes_off_credits = takes_off_credits;
                if self.left(&with_these) == asked.balance_cents {
                    return Ok(with_these);
                }
            }
        }
        Ok(asked)
    }

    /// The same for one visit: what is for the patient by now, and what they have paid.
    fn told_about(
        &self,
        line: &StatementLineAnswer,
        shares: &[Share],
        ahead_is_off: bool,
    ) -> AskedForVisit {
        let mut told = AskedForVisit::default();
        // Nobody is told about a claim that nobody has decided yet, or that leaves nothing to them. But when there is nothing
        // else and they had got back more than they had paid, they are asked for that, and it has to be for something.
        let asks = |share: &Share| share.price > 0 || share.asked > 0;
        let owes_what_went_back = line.patient_paid_cents < 0 && !shares.iter().any(asks);
        for share in shares {
            if owes_what_went_back || asks(share) {
                let asks = AskedForShare {
                    cents: share.asked,
                    taken_off_cents: (share.price - share.asked).max(0),
                };
                told.shares.insert(share.of.id(), asks);
            }
        }
        for (payer, allocation) in self.applied_to(line.encounter_id) {
            let place = self.place(allocation.claim_id, allocation.charge_item_id, shares);
            let share = place.and_then(|place| shares.get(place));
            let was_told = share.is_some_and(|share| told.shares.contains_key(&share.of.id()));
            match payer {
                Payer::Patient if was_told => told.paid.insert(allocation.id),
                Payer::Practice if was_told => continue,
                // This is off no balance before the insurer has decided what it is for.
                Payer::Patient if !ahead_is_off && share.is_some_and(|share| share.waits) => {
                    continue;
                }
                Payer::Patient | Payer::Practice => told.for_others.insert(allocation.id),
                Payer::Insurer => continue,
            };
        }
        told
    }

    /// What a statement asked for, as far as that is still there. Whatever came in since is as new to the patient as before.
    ///
    /// What is gone is left out, and so is what costs nothing by now. What was paid for either has paid for the rest of the visit.
    /// So when it is restored after they were told this, or costs something again, it is new to them. What has become less, such
    /// as with the decision of an insurer, is asked for as it is now. So when it costs more again that is new to them as well.
    fn still(&self, before: &Asked) -> Asked {
        let visits = self.visits.iter().filter_map(|((day, id), charges)| {
            let mut then = before.visits.get(id)?.clone();
            let (line, shares) = self.line(*day, *id, charges);
            let place = |id: &Uuid| self.told_places(*id, &shares).first().copied();
            then.shares.retain(|id, _| place(id).is_some());
            self.leaves_out(*id, &mut then, &shares, <[usize]>::is_empty);

            let since = self.since(Visit {
                id: *id,
                then: &then,
                shares: &shares,
            });
            let is_all_told = |number: usize| since.at(number).is_all_told();
            // What was given up by now for something that is gone is off what they are told now.
            let mut off_already = Vec::new();
            for (payer, allocation) in self.applied_to(*id) {
                let gone = self.gone_places(&then, allocation, &shares);
                let place = gone.and_then(|places| places.first().copied());
                if *payer == Payer::Practice && place.is_some_and(is_all_told) {
                    off_already.push(allocation.id);
                }
            }
            then.for_others.extend(off_already);
            let by_now = self.told_about(&line, &shares, false).shares;
            let mut asked = then.shares.clone();
            asked.retain(|id, _| !place(id).is_some_and(is_all_told));
            for (number, share) in shares.iter().enumerate() {
                let id = share.of.id();
                if let Some(asks) = by_now.get(&id).filter(|_| is_all_told(number)) {
                    asked.insert(id, *asks);
                }
            }
            then.shares = asked;
            let told = then.shares.keys();
            let told = told.flat_map(|id| self.told_places(*id, &shares));
            let told: BTreeSet<usize> = told.collect();
            self.leaves_out(*id, &mut then, &shares, |places| {
                let was_told = places.iter().any(|place| since.was_told(*place));
                was_told && !places.iter().any(|place| told.contains(place))
            });
            Some((*id, then))
        });
        let mut still = Asked {
            visits: visits.collect(),
            ..before.clone()
        };
        // What came off before that is no part of what they are told now, and neither is what they were let off for it.
        let let_off = (before.let_off_cents - self.came_off(before)).max(0);
        still.let_off_cents = before.let_off_cents.min(let_off + self.came_off(&still));
        still
    }

    /// Counts for the rest of a visit what the patient has paid for anything on it that a statement leaves out from now on. Where
    /// such a thing is by now says whether it does.
    fn leaves_out(
        &self,
        visit: Uuid,
        then: &mut AskedForVisit,
        shares: &[Share],
        is_left_out: impl Fn(&[usize]) -> bool,
    ) {
        for (payer, allocation) in self.applied_to(visit) {
            let (claim, charge) = (allocation.claim_id, allocation.charge_item_id);
            if *payer == Payer::Patient && is_left_out(&self.places(claim, charge, shares)) {
                then.paid.remove(&allocation.id);
                then.for_others.insert(allocation.id);
            }
        }
    }

    /// What is left by now of what a statement asked for on each visit. It is less than nothing when they have paid too much.
    pub(super) fn left_on(&self, asked: &Asked) -> impl Iterator<Item = (Uuid, i64)> {
        self.visits.iter().filter_map(|((day, id), charges)| {
            let then = asked.visits.get(id)?;
            let (_, shares) = self.line(*day, *id, charges);
            let visit = Visit {
                id: *id,
                then,
                shares: &shares,
            };
            Some((*id, self.left_of(visit, asked.takes_off_credits)))
        })
    }

    /// What is left by now of what a statement asked for.
    pub(super) fn left(&self, asked: &Asked) -> i64 {
        let visits: i64 = self.left_on(asked).map(|(_, cents)| cents).sum();
        // What has come off since is what they were let off already, as far as it goes. Whoever pays all of it nevertheless has
        // paid nothing too much.
        let let_off = asked.let_off_cents - self.came_off(asked);
        visits - let_off.clamp(0, visits.max(0)) + asked.besides_cents
    }

    /// How much less is asked for by now for what the patient was told about, whoever has paid.
    fn came_off(&self, asked: &Asked) -> i64 {
        let told = asked.visits.values().flat_map(|then| then.shares.values());
        let told: i64 = told.map(|share| share.cents).sum();
        let still = self.visits.iter().filter_map(|((day, id), charges)| {
            let then = asked.visits.get(id)?;
            let (_, shares) = self.line(*day, *id, charges);
            let visit = Visit {
                id: *id,
                then,
                shares: &shares,
            };
            let places = self.since(visit).places;
            Some(places.iter().map(|place| place.asks().1).sum::<i64>())
        });
        (told - still.sum::<i64>()).max(0)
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
    pub(super) fn open(&self, asked: &Asked, line: &mut StatementLineAnswer, shares: &[Share]) {
        let nothing = AskedForVisit::default();
        let visit = Visit {
            id: line.encounter_id,
            then: asked.visits.get(&line.encounter_id).unwrap_or(&nothing),
            shares,
        };
        let mut since = self.since(visit);
        let ahead = since.asks_ahead(shares);
        line.patient_share_cents += ahead;
        line.outstanding_cents += ahead;
        let mut told: Vec<i64> = since.places.iter().map(Place::open_of_told).collect();
        let (mut first, mut later) = (Vec::new(), Vec::new());
        let mut asks = 0;
        for ((share, unpaid), place) in shares.iter().zip(since.unpaid).zip(since.firsts) {
            let (claim_id, charge_item_id) = share.of.names();
            let part = |outstanding_cents| OpenPart {
                claim_id,
                charge_item_id,
                awaits_insurer: share.waits,
                outstanding_cents,
            };
            let mut asked_for = 0;
            if let Some(told) = told.get_mut(place) {
                asked_for = unpaid.clamp(0, *told);
                *told -= asked_for;
                asks += asked_for;
            }
            first.push(part(asked_for));
            later.push(part(unpaid - asked_for));
        }

        // Less is left to ask for when they have paid for something that is gone by now.
        let asks = asks.min(self.left_of(visit, asked.takes_off_credits));
        let mut open = line.outstanding_cents.max(0);
        line.asked_for_cents = asks.clamp(0, open);
        // Too much for one thing is there for the others, so nobody is asked for more than they owe.
        for mut part in first.into_iter().chain(later) {
            part.outstanding_cents = part.outstanding_cents.min(open);
            if part.outstanding_cents <= 0 {
                continue;
            }
            open -= part.outstanding_cents;
            match line.open.last_mut() {
                Some(last) if last.is_for_the_same_as(&part) => {
                    last.outstanding_cents += part.outstanding_cents;
                }
                _ => line.open.push(part),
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
            let places = self.told_places(*id, visit.shares);
            if let Some(place) = places.first().and_then(|first| since.place(*first)) {
                place.was_told = true;
                place.told += told.cents + told.taken_off_cents;
                place.less_by_then += told.taken_off_cents;
            }
        }

        for (payer, allocation) in self.applied_to(visit.id) {
            let (claim, charge) = (allocation.claim_id, allocation.charge_item_id);
            let is_new = self.is_new(then, charge);
            match payer {
                Payer::Patient => {
                    let places = self.places(claim, charge, visit.shares);
                    since.counts(then, allocation, places, is_new);
                }
                // What an insurer has paid for a claim is in the share that it leaves to the patient. So it is when it only
                // names a charge on that claim, unless they were told about this charge by itself.
                Payer::Insurer if !charge.is_some_and(|one| then.shares.contains_key(&one)) => {}
                _ if is_new || then.for_others.contains(&allocation.id) => {}
                Payer::Insurer | Payer::Practice => {
                    let cents = i64::from(allocation.amount_cents);
                    if let Some(gone) = self.gone_places(then, allocation, visit.shares) {
                        since.gives_up(&gone, cents);
                    } else if let Some(number) = self.place(claim, charge, visit.shares)
                        && since.was_told(number)
                        && let Some(place) = since.place(number)
                    {
                        place.less += cents;
                    }
                }
            }
        }
        since.share_out();
        since.divide();
        since
    }

    /// Whether this is about a charge that a statement did not ask for, neither by itself nor on a claim.
    fn is_new(&self, then: &AskedForVisit, charge: Option<Uuid>) -> bool {
        charge.is_some_and(|charge| {
            let mut told = then.shares.keys();
            !told.any(|id| *id == charge || self.claims.on(Some(*id)).any(|one| one == charge))
        })
    }

    /// Where something is by now that was for this claim or this charge. What was on a claim that is void, or that another has
    /// taken the place of, can be in several places: by itself, or on other claims that say nothing about the first.
    fn places(&self, claim: Option<Uuid>, charge: Option<Uuid>, shares: &[Share]) -> Vec<usize> {
        let place = self.place(claim, charge, shares);
        let is_replaced = claim.is_some_and(|claim| self.claims.is_replaced(claim));
        let mut places: Vec<usize> = place.into_iter().collect();
        if place.is_none() || charge.is_none() && is_replaced {
            let on_it = self.claims.on(claim);
            for place in on_it.filter_map(|one| self.place(None, Some(one), shares)) {
                if !places.contains(&place) {
                    places.push(place);
                }
            }
        }
        places
    }

    /// The same for a claim or a charge that the patient was told about.
    fn told_places(&self, told: Uuid, shares: &[Share]) -> Vec<usize> {
        let is_claim = self.claims.all.iter().any(|claim| claim.id == told);
        let (claim, charge) = if is_claim {
            (Some(told), None)
        } else {
            (None, Some(told))
        };
        self.places(claim, charge, shares)
    }

    /// The same for something that was given up and that is gone by now. When a charge is gone altogether, what was given up
    /// for it is off the claim that it was on, as far as they were told about that. There is none when it still stands.
    fn gone_places(
        &self,
        then: &AskedForVisit,
        allocation: &PaymentAllocation,
        shares: &[Share],
    ) -> Option<Vec<usize>> {
        let (claim, charge) = (allocation.claim_id, allocation.charge_item_id);
        if self.place(claim, charge, shares).is_some() {
            return None;
        }
        let places = self.places(claim, charge, shares);
        if !places.is_empty() {
            return Some(places);
        }
        let had_it = then.shares.keys().filter(|told| {
            let mut on_it = self.claims.on(Some(**told));
            on_it.any(|one| Some(one) == charge)
        });
        let places = had_it.flat_map(|told| self.told_places(*told, shares));
        Some(places.collect())
    }

    /// For every claim and charge the first of those that the patient was told about together with it.
    ///
    /// Nobody can tell which part of what they were told about a claim was for which of its charges, so those stay together
    /// when it is voided. Nothing that is new to them belongs to any other thing, whatever claim it was on.
    fn together(&self, visit: Visit<'_>) -> Vec<usize> {
        let mut firsts: Vec<usize> = (0..visit.shares.len()).collect();
        for told in visit.then.shares.keys() {
            let places = self.told_places(*told, visit.shares);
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
