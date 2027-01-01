//! Statements that ask for the same visit. A patient can have several of those, and pays for the visit once.

use std::{
    collections::{BTreeMap, btree_map::Entry},
    mem::take,
};

use openrunic_api_core::{Caller, Problem};
use openrunic_database::tables::financial::{Statement, StatementStatus};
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

/// What is left to pay by now on a statement.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Left {
    /// How much. Below zero, they have paid too much.
    pub cents: i64,
    /// How much of that is left on a statement before it as well. They pay it once.
    pub known: i64,
}

impl Left {
    /// What it adds to those before it. All of them together come to what is owed.
    #[must_use]
    pub const fn adds(self) -> i64 {
        self.cents - self.known
    }
}

/// What is left on each of these statements, which are of one patient or of a few. One that has not gone out to them does not
/// count. Neither does one that was paid and keeps what it came to, or that asks for nothing. They are not among the answers.
///
/// The account of each patient is read for this, and several times for a statement from before 0.6.0.
///
/// # Errors
///
/// 404 when whoever is asking may not open one of these accounts.
pub async fn left_on(
    caller: &mut Caller,
    statements: &[Statement],
) -> Result<BTreeMap<Uuid, Left>, Problem> {
    let caller = &mut caller.unseen();
    let counts = |statement: &&Statement| match statement.status {
        StatementStatus::Sent => true,
        StatementStatus::Paid => statement.balance_cents < 0,
        _ => false,
    };
    let mut left = BTreeMap::new();
    for theirs in by_account(statements.iter().filter(counts)) {
        left.extend(left_of(caller, &theirs, false).await?);
    }
    Ok(left)
}

/// What each of these balances adds to those before it. It is there for everybody of whom two ask for the same visit, and the
/// balances of anybody else are not on each other.
///
/// One account after the other is read for this. That takes little as long as there are hundreds of people with several open
/// statements. For a practice with many thousands, this would be one question for all of them.
pub(crate) async fn together<'a>(
    caller: &mut Caller,
    statements: impl Iterator<Item = &'a Statement>,
) -> Result<BTreeMap<Uuid, i64>, Problem> {
    let caller = &mut caller.unseen();
    let mut adds = BTreeMap::new();
    for theirs in by_account(statements) {
        let left = left_of(caller, &theirs, true).await?;
        adds.extend(left.into_iter().map(|(id, left)| (id, left.adds())));
    }
    Ok(adds)
}

/// Those that ask for anything, for each patient and each currency.
fn by_account<'a>(
    statements: impl Iterator<Item = &'a Statement>,
) -> impl Iterator<Item = Vec<&'a Statement>> {
    let mut everybody: BTreeMap<_, Vec<&Statement>> = BTreeMap::new();
    for statement in statements.filter(|statement| statement.balance_cents != 0) {
        let currency = statement.currency.to_ascii_uppercase();
        let whose = (statement.patient_id, currency);
        everybody.entry(whose).or_default().push(statement);
    }
    everybody.into_values()
}

/// The same for the statements of one patient in one currency. Whoever only adds up what they say does not have to know it
/// unless two of them ask for the same visit, and nothing is answered then.
///
/// Two statements can ask for the same on a visit, for different things, or the one for more than the other. What they have paid
/// too much for a visit is there once as well. What is in a balance besides the visits is in no other. All of it is worked out
/// from how things are now, as it is when a payment brings a balance up to date. So what was paid without that is not owed any
/// more, although the balance still says it. Nothing is left that no balance says, such as after a payment that was given
/// back, because nobody has told them about that.
async fn left_of(
    caller: &mut Caller,
    theirs: &[&Statement],
    only_in_common: bool,
) -> Result<Vec<(Uuid, Left)>, Problem> {
    let [first, others @ ..] = theirs else {
        return Ok(Vec::new());
    };
    if only_in_common && others.is_empty() {
        return Ok(Vec::new());
    }
    let mut scope = Scope::from(*first);
    let mut asked = Vec::new();
    for statement in theirs {
        let asks = asked_for(caller, statement).await?;
        scope = scope.and(&asks);
        asked.push((statement, asks));
    }
    // Nothing is asked for twice when every visit is on one of them, and then nothing more has to be read.
    let on_each = asked.iter().map(|(_, asks)| asks.visits.len());
    if only_in_common && on_each.sum::<usize>() == scope.asked_for.len() {
        return Ok(Vec::new());
    }
    let ledger = Ledger::whole(caller, &scope).await?;
    let mut visits: BTreeMap<Uuid, OpenVisit> = BTreeMap::new();
    let mut too_much: BTreeMap<Uuid, i64> = BTreeMap::new();
    let mut left = Vec::new();
    for (statement, asks) in &asked {
        let says = i64::from(statement.balance_cents);
        let cents = ledger.left(asks).min(says.max(0));
        let mut known = 0;
        // A credit for one of the visits does not change what is open on another.
        let mut open = cents;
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
        left.push((statement.id, Left { cents, known }));
    }
    Ok(left)
}
