//! What a statement asks for, and what is left of that after a payment.
//!
//! The balance is what the patient was told, and it does not change by itself. A payment that settles brings it up to
//! date. It says what they owe for its visits then, without what is still open of what came in later, because nobody
//! told them about that. So a statement keeps what it asked for, for every claim and every charge. The balance depends on
//! nothing else, so it is the same in whatever order things happen, and a payment that is given back leaves it as it was.

use std::{collections::BTreeMap, mem::take};

use openrunic_api_core::{Caller, Held, Problem};
use openrunic_database::{
    Filter, Order,
    tables::financial::{
        Asked, AskedForShare, AskedForVisit, ChargeItem, Claim, ClaimLine, ClaimStatusHistory,
        PaymentAllocation, Statement, StatementStatus,
    },
};
use openrunic_schema::Instant;
use serde_json::json;
use uuid::Uuid;

use super::{BY_DAY, Ledger, Scope, Share, stands};

/// The states in which a statement asks for money, or will once it is generated.
const ASKS: [StatementStatus; 3] = [
    StatementStatus::Draft,
    StatementStatus::Generated,
    StatementStatus::Sent,
];

/// What a statement about this asks for from now on, when this is its balance.
pub(crate) async fn asked(
    caller: &mut Caller,
    scope: &Scope,
    balance: i32,
) -> Result<Asked, Problem> {
    let ledger = Ledger::whole(caller, scope, None).await?;
    Ok(ledger.asked(balance.into()))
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
        // Everybody takes them in the same order. So of two payments for one patient one waits, and never both.
        let found: Vec<Statement> = caller.all(&theirs, &[Order::Rising("id")]).await?;
        let mut statements = Vec::new();
        for statement in found {
            let statement = caller.hold::<Statement>(statement.id).await?;
            if !ASKS.contains(&statement.status) {
                continue;
            }
            let asked = match &statement.asked {
                Some(asked) => asked.clone(),
                None => asked_before(caller, &statement).await?,
            };
            statements.push((statement, asked));
        }
        Ok(Self(statements))
    }

    /// Brings those up to date that these parts of a payment are about.
    ///
    /// One in another currency than the payment is refused: nobody here knows how much of its balance that would be.
    pub(crate) async fn settle(
        self,
        caller: &mut Caller,
        currency: &str,
        parts: &[PaymentAllocation],
    ) -> Result<(), Problem> {
        for (statement, asked) in self.0 {
            let ledger = Ledger::whole(caller, &Scope::from(&*statement), None).await?;
            if !is_for(caller, parts, asked.visits.keys()).await? {
                continue;
            }
            let asks_for = &statement.currency;
            if !asks_for.eq_ignore_ascii_case(currency) {
                return Err(Problem::conflict(format!(
                    "A payment in {currency} cannot settle a statement in {asks_for}."
                )));
            }
            let balance = ledger.left(&asked);
            if balance != i64::from(statement.balance_cents) {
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

/// What a statement from before 0.6.0 asked for. It does not say, so this goes by what was there at the time: the charges
/// and claims that had been entered, in the state that each claim had, and what had been paid. Nobody can tell any more
/// what was voided or got another price since, so whatever the balance says besides that stays in it.
///
/// The balance may be from the moment when it was generated, or still from the one when it was drafted. No release before
/// 0.6.0 took a payment off it. Another program may have done that, with everything that was paid until now. What counts is
/// the one of these that explains most of the balance.
async fn asked_before(caller: &mut Caller, statement: &Statement) -> Result<Asked, Problem> {
    let scope = Scope::from(statement);
    let balance = i64::from(statement.balance_cents);
    let drafted = statement.created_at;
    let generated = drafted.max(statement.generated_at);
    let unexplained = |asked: &Asked| asked.besides_cents.abs() + asked.less_cents;
    let mut found = Vec::new();
    for (then, paid_until) in [
        (generated, Some(generated)),
        (drafted, Some(drafted)),
        (generated, None),
    ] {
        let mut ledger = Ledger::whole(caller, &scope, paid_until).await?;
        let oldest = [Order::Rising("occurredAt")];
        let history: Vec<ClaimStatusHistory> = caller.parts(&ledger.claims, &oldest).await?;
        ledger.forget_after(then, &history);
        let asked = ledger.asked(balance);
        if unexplained(&asked) == 0 {
            return Ok(asked);
        }
        found.push(asked);
    }
    Ok(found
        .into_iter()
        .min_by_key(unexplained)
        .unwrap_or_default())
}

impl Ledger {
    /// The ledger with what was charged at every site. Somebody at another one can take a payment for it, and the patient
    /// owes that much less then.
    async fn whole(
        caller: &mut Caller,
        scope: &Scope,
        until: Option<Instant>,
    ) -> Result<Self, Problem> {
        let charges = caller.across_sites(&scope.charges(), &BY_DAY).await?;
        Self::of(caller, scope, charges, until).await
    }

    /// Forgets the charges and claims that came in after this moment, what was paid for them, and what has become of the
    /// other claims since.
    fn forget_after(&mut self, then: Instant, history: &[ClaimStatusHistory]) {
        for charges in self.visits.values_mut() {
            charges.retain(|charge| charge.created_at <= then);
        }
        self.visits.retain(|_, charges| charges.iter().any(stands));
        self.claims.retain(|claim| claim.created_at <= then);
        for claim in &mut self.claims {
            let mut states = history.iter().filter(|entry| entry.claim_id == claim.id);
            if let Some(last) = states.rfind(|entry| entry.occurred_at <= then) {
                claim.status = last.status;
            }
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
        let lines = self.claim_lines.iter();
        let lines = lines.filter(|line| Some(line.claim_id) == claim);
        let on_it: Vec<_> = lines.map(|line| line.charge_item_id).collect();
        let mut charges = self.visits.values().flatten();
        let charge = charges.find(|charge| on_it.contains(&charge.id));
        charge.map(|charge| charge.id)
    }

    /// What a statement asks for that says this balance now.
    fn asked(&self, balance: i64) -> Asked {
        let mut asked = Asked::default();
        let mut open = 0;
        for ((day, visit), charges) in &self.visits {
            let (line, shares) = self.line(*day, *visit, charges);
            let mut told = AskedForVisit {
                shares: BTreeMap::new(),
                paid_for_others_cents: line.patient_paid_cents,
                credit_cents: (-line.outstanding_cents).max(0),
            };
            for share in shares {
                if share.asked > 0 || share.less > 0 {
                    let asks = AskedForShare {
                        cents: share.asked,
                        less_cents: share.less,
                    };
                    told.shares.insert(share.of.id(), asks);
                    told.paid_for_others_cents -= share.named;
                }
            }
            asked.visits.insert(*visit, told);
            open += line.outstanding_cents.max(0);
        }
        // Only the balance says whether what was paid too much for one visit was taken off the others.
        if balance < open {
            for visit in asked.visits.values_mut() {
                visit.credit_cents = 0;
            }
        }
        // Whoever is told that the practice owes them money has something to come from elsewhere. Everybody else who is asked
        // for less than the visits come to was let off the rest.
        if balance >= 0 {
            asked.less_cents = (self.left(&asked) - balance).max(0);
        }
        asked.besides_cents = balance - self.left(&asked);
        asked
    }

    /// What is left by now of what a statement asked for.
    fn left(&self, asked: &Asked) -> i64 {
        let visits = self.visits.iter().filter_map(|((day, visit), charges)| {
            let told = asked.visits.get(visit)?;
            Some(self.left_of(told, &self.line(*day, *visit, charges).1))
        });
        let visits: i64 = visits.sum();
        // Whoever was let off a part and pays all of it nevertheless has paid nothing too much.
        let less = asked.less_cents.min(visits.max(0));
        visits - less + asked.besides_cents
    }

    /// The same for one visit: what the patient owes for it now, without what is still open of what came in later.
    fn left_of(&self, then: &AskedForVisit, shares: &[Share]) -> i64 {
        let mut told_about: BTreeMap<usize, i64> = BTreeMap::new();
        let mut gone = 0;
        for (id, asked) in &then.shares {
            match self.place(Some(*id), Some(*id), shares) {
                Some(place) => {
                    *told_about.entry(place).or_default() += asked.cents + asked.less_cents;
                }
                None => gone += asked.cents,
            }
        }
        let (mut asked, mut known, mut paid) = (0, 0, 0);
        let mut paid_for_others = -then.paid_for_others_cents;
        for (place, share) in shares.iter().enumerate() {
            // What was taken off it since is not asked for any more, and what was taken off it then may be back.
            let told = told_about.get(&place);
            let told = told.map(|cents| (cents - share.less).max(0));
            // Until its insurer has decided it stays what they were told.
            let asks = if share.waits {
                told.unwrap_or(0)
            } else {
                share.asked
            };
            asked += asks;
            known += told.unwrap_or(0).min(asks);
            paid += share.paid;
            paid_for_others += share.paid - if told.is_some() { share.named } else { 0 };
        }
        // Something new may have come in the place of something that is gone. Up to what that was they were told about it,
        // and up to there what they paid for it is off the balance.
        let new = (asked - known - gone).max(0);
        let new_and_open = new - (paid_for_others - gone).clamp(0, new);
        let owed = asked - paid;
        let left = owed - new_and_open + then.credit_cents;
        owed.clamp(left.min(0), left.max(0))
    }
}
