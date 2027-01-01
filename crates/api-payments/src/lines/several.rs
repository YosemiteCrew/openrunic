//! Statements that ask for the same visit. A patient can have several of those, and pays for the visit once.

use std::{
    collections::{BTreeMap, btree_map::Entry},
    mem::take,
};

use openrunic_api_core::{Caller, Problem};
use openrunic_database::tables::financial::Statement;
use openrunic_schema::Day;
use uuid::Uuid;

use super::{Ledger, OpenPart, Scope, StatementLineAnswer, balance::asked_for};

/// A visit that is on one statement or on several, with everything that is open on it counted once.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenVisit {
    /// The visit.
    pub id: Uuid,
    /// The day of it.
    pub day: Day,
    /// What was done, in the words of each charge.
    pub services: Vec<String>,
    /// How much is open.
    pub outstanding: i64,
    /// What the patient has been told on a statement, in the order in which it is paid.
    told: Vec<OpenPart>,
    /// The rest, which is paid after that. Something can be in both.
    since: Vec<OpenPart>,
}

/// What a statement asks for on a visit, and the rest. Its line has the one after the other.
fn told_and_since(line: StatementLineAnswer) -> (Vec<OpenPart>, Vec<OpenPart>) {
    let mut asked_for = line.asked_for_cents;
    let (mut told, mut since) = (Vec::new(), line.open);
    for part in &mut since {
        let cents = asked_for.min(part.outstanding_cents);
        asked_for -= cents;
        part.outstanding_cents -= cents;
        told.push(OpenPart {
            outstanding_cents: cents,
            ..part.clone()
        });
    }
    (told, since)
}

impl From<StatementLineAnswer> for OpenVisit {
    fn from(mut line: StatementLineAnswer) -> Self {
        let (id, day) = (line.encounter_id, line.service_date);
        let (services, outstanding) = (take(&mut line.services), line.outstanding_cents);
        let (told, since) = told_and_since(line);
        Self {
            id,
            day,
            services,
            outstanding,
            told,
            since,
        }
    }
}

impl OpenVisit {
    /// Another statement is about this visit as well. It can ask for something else on it, or for more of the same.
    pub fn is_also_on(&mut self, line: StatementLineAnswer) {
        // Everything else is as open on the one as on the other. Of a claim that waits for its insurer only what a statement
        // asks for ahead is open on it.
        for ahead in line.open.iter().filter(|part| part.awaits_insurer) {
            let known = self.told.iter().chain(&self.since);
            let known = known.filter(|part| part.is_for_the_same_as(ahead));
            let known: i64 = known.map(|part| part.outstanding_cents).sum();
            let more = (ahead.outstanding_cents - known).max(0);
            self.outstanding += more;
            self.since.push(OpenPart {
                outstanding_cents: more,
                ..ahead.clone()
            });
        }
        for also in told_and_since(line).0 {
            let is_it = |part: &&mut OpenPart| part.is_for_the_same_as(&also);
            let known = self.told.iter_mut().find(is_it);
            let told = known.as_ref().map_or(0, |known| known.outstanding_cents);
            let mut more = (also.outstanding_cents - told).max(0);
            for part in self.since.iter_mut().filter(is_it) {
                let cents = more.min(part.outstanding_cents);
                part.outstanding_cents -= cents;
                more -= cents;
            }
            match known {
                Some(known) => known.outstanding_cents = told.max(also.outstanding_cents),
                None => self.told.push(also),
            }
        }
    }

    /// How much of what is open the patient has been told on a statement.
    #[must_use]
    pub fn asked_for(&self) -> i64 {
        let told = self.told.iter().map(|part| part.outstanding_cents);
        // What they have paid too much for one thing is there for any of the others, and every statement takes it off its own.
        told.sum::<i64>().min(self.outstanding)
    }

    /// What a payment for the visit is applied to, one after the other. Something of which a statement asks for a part is there
    /// twice.
    pub fn parts(&self) -> impl Iterator<Item = &OpenPart> {
        self.told.iter().chain(&self.since)
    }
}

/// What each of these balances adds to those before it. It is there for everybody of whom two ask for the same visit, and the
/// balances of anybody else are not on each other.
///
/// Two statements can ask for the same on a visit, for different things, or the one for more than the other. What they have paid
/// too much for a visit is there once as well. What is in a balance besides the visits is in no other. All of it is worked out
/// from how things are now, as it is when a payment brings a balance up to date. So what was paid without that is not owed any
/// more, although the balance still says it.
///
/// One account after the other is read for this. That takes little as long as there are hundreds of people with several open
/// statements. For a practice with many thousands, this would be one question for all of them.
pub(crate) async fn together<'a>(
    caller: &mut Caller,
    statements: impl Iterator<Item = &'a Statement>,
) -> Result<BTreeMap<Uuid, i64>, Problem> {
    let caller = &mut caller.unseen();
    let mut everybody: BTreeMap<_, Vec<&Statement>> = BTreeMap::new();
    for statement in statements.filter(|statement| statement.balance_cents != 0) {
        let currency = statement.currency.to_ascii_uppercase();
        let whose = (statement.patient_id, currency);
        everybody.entry(whose).or_default().push(statement);
    }
    let mut adds = BTreeMap::new();
    for theirs in everybody.into_values() {
        let [first, _, ..] = theirs.as_slice() else {
            continue;
        };
        let mut scope = Scope::from(*first);
        let mut asked = Vec::new();
        for statement in &theirs {
            let asks = asked_for(caller, statement).await?;
            scope = scope.and(&asks);
            asked.push((*statement, asks));
        }
        // Nothing is asked for twice when every visit is on one of them, and then nothing more has to be read.
        let on_each = asked.iter().map(|(_, asks)| asks.visits.len());
        if on_each.sum::<usize>() == scope.asked_for.len() {
            continue;
        }
        let ledger = Ledger::whole(caller, &scope).await?;
        let mut visits: BTreeMap<Uuid, OpenVisit> = BTreeMap::new();
        let mut too_much: BTreeMap<Uuid, i64> = BTreeMap::new();
        for (statement, asks) in &asked {
            let left = ledger.left(asks);
            let mut known = 0;
            // A credit for one of the visits does not change what is open on another.
            let mut open = left;
            for (visit, cents) in ledger.left_on(asks).filter(|(_, cents)| *cents < 0) {
                open -= cents;
                let before = too_much.entry(visit).or_default();
                known += cents.max(*before);
                *before = cents.min(*before);
            }
            for line in ledger.lines(asks, open) {
                let asks = line.asked_for_cents;
                match visits.entry(line.encounter_id) {
                    Entry::Vacant(new) => {
                        new.insert(line.into());
                    }
                    Entry::Occupied(visit) => {
                        let visit = visit.into_mut();
                        let before = visit.asked_for();
                        visit.is_also_on(line);
                        known += (asks - (visit.asked_for() - before)).max(0);
                    }
                }
            }
            adds.insert(statement.id, left - known);
        }
    }
    Ok(adds)
}
