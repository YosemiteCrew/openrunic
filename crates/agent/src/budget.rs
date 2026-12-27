//! What the assistant may cost and how often it may be asked, decided before the model is.
//!
//! Whoever has an account can have a script ask the assistant a few hundred times, and that is a small
//! practice's month. What a provider charges is only known with its prices, so nothing runs on a model of
//! somebody else without them.
//!
//! What runs out here is the assistant and nothing else. This is on no path a clinician needs.

use std::{
    collections::{HashMap, HashSet},
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use jiff::civil::Date;
use openrunic_agent_tools::{Principal, Surface};
use openrunic_schema::Instant;
use uuid::Uuid;

use crate::{Limits, Usage};

/// What a model costs, in cents for a million tokens. A model of the practice's own costs nothing, unless
/// an operator names a price for it because the budgets are to count there as well.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Rate {
    /// For what it reads.
    pub input: u64,
    /// For what it writes.
    pub output: u64,
}

impl Rate {
    /// What an answer costs. It is rounded up, so that many small ones cannot add up to more than was
    /// counted.
    pub(crate) fn cost(self, usage: Usage) -> u64 {
        let input = u128::from(usage.input_tokens) * u128::from(self.input);
        let output = u128::from(usage.output_tokens) * u128::from(self.output);
        let cents = input.saturating_add(output).div_ceil(1_000_000);
        cents.try_into().unwrap_or(u64::MAX)
    }
}

/// What was spent, and who is waiting for an answer.
#[derive(Default)]
pub(crate) struct Budget(Arc<Mutex<Counted>>);

#[derive(Default)]
struct Counted {
    accounts: HashMap<Uuid, Account>,
    waiting: HashSet<(Uuid, Uuid)>,
}

/// What a practice has spent up to a day, and how much of that its patients have.
#[derive(Default)]
struct Account {
    day: Date,
    all: Spent,
    patients: Spent,
}

/// What was spent on a day and in its month, in cents.
#[derive(Default)]
struct Spent {
    daily: u64,
    monthly: u64,
}

impl Budget {
    /// Lets a turn begin, or says why not. Nobody is kept waiting without knowing it.
    ///
    /// A person has one turn at a time. Many at once is how one person turns a limit on turns into a
    /// bill. The patients of a practice share one half of each budget, so that they cannot use up what the
    /// staff needs.
    pub fn admit(
        &self,
        principal: &Principal,
        message: &str,
        turn: u32,
        limits: &Limits,
        now: Instant,
    ) -> Result<Waiting, Refusal> {
        if message.encode_utf16().count() > limits.input_characters {
            return Err(Refusal::MessageTooLong(limits.input_characters));
        }
        if turn >= limits.turns {
            return Err(Refusal::ConversationTooLong(limits.turns));
        }
        let who = (principal.practice, principal.user);
        let mut counted = lock(&self.0);
        if counted.waiting.contains(&who) {
            return Err(Refusal::TurnAlreadyInFlight);
        }
        let account = counted.account(principal.practice, now);
        let is_spent = |spent: fn(&Spent) -> u64, most: u64| {
            let is_patient = principal.surface == Surface::Patient;
            spent(&account.all) >= most
                || is_patient && spent(&account.patients) >= most.div_ceil(2)
        };
        if is_spent(|spent| spent.daily, limits.daily_cents) {
            return Err(Refusal::DailyBudgetExhausted);
        }
        if is_spent(|spent| spent.monthly, limits.monthly_cents) {
            return Err(Refusal::MonthlyBudgetExhausted);
        }
        counted.waiting.insert(who);
        Ok(Waiting {
            counted: Arc::clone(&self.0),
            who,
        })
    }

    /// Counts what a turn of somebody has cost.
    pub fn charge(&self, principal: &Principal, cents: u64, now: Instant) {
        let mut counted = lock(&self.0);
        let account = counted.account(principal.practice, now);
        account.all.add(cents);
        if principal.surface == Surface::Patient {
            account.patients.add(cents);
        }
    }
}

impl Spent {
    fn add(&mut self, cents: u64) {
        self.daily = self.daily.saturating_add(cents);
        self.monthly = self.monthly.saturating_add(cents);
    }
}

impl Counted {
    /// What a practice has spent, as of now. Days and months begin at midnight UTC.
    fn account(&mut self, practice: Uuid, now: Instant) -> &mut Account {
        let account = self.accounts.entry(practice).or_default();
        let (before, today) = (account.day, *now.day());
        for spent in [&mut account.all, &mut account.patients] {
            if before != today {
                spent.daily = 0;
            }
            if (before.year(), before.month()) != (today.year(), today.month()) {
                spent.monthly = 0;
            }
        }
        account.day = today;
        account
    }
}

/// Somebody whose turn is running. When this goes, however the turn ended, they can ask again.
pub(crate) struct Waiting {
    counted: Arc<Mutex<Counted>>,
    who: (Uuid, Uuid),
}

impl Drop for Waiting {
    fn drop(&mut self) {
        lock(&self.counted).waiting.remove(&self.who);
    }
}

fn lock(counted: &Mutex<Counted>) -> MutexGuard<'_, Counted> {
    counted.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Why a turn may not begin.
#[derive(Clone, Copy)]
pub(crate) enum Refusal {
    MessageTooLong(usize),
    ConversationTooLong(u32),
    TurnAlreadyInFlight,
    DailyBudgetExhausted,
    MonthlyBudgetExhausted,
}

impl Refusal {
    /// What the audit trail calls it.
    pub const fn rule(self) -> &'static str {
        match self {
            Self::MessageTooLong(_) => "message-too-long",
            Self::ConversationTooLong(_) => "conversation-too-long",
            Self::TurnAlreadyInFlight => "turn-already-in-flight",
            Self::DailyBudgetExhausted => "daily-budget-exhausted",
            Self::MonthlyBudgetExhausted => "monthly-budget-exhausted",
        }
    }

    /// The code a program looks at.
    pub const fn code(self) -> &'static str {
        match self {
            Self::DailyBudgetExhausted | Self::MonthlyBudgetExhausted => "AGENT_QUOTA_EXCEEDED",
            _ => "AGENT_TURN_LIMIT",
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MessageTooLong(most) => write!(
                f,
                "A message may be at most {most} characters. Nothing was sent."
            ),
            Self::ConversationTooLong(most) => {
                write!(f, "A conversation may run to {most} turns. Start a new one.")
            }
            Self::TurnAlreadyInFlight => {
                f.write_str("One turn at a time. The previous one is still running.")
            }
            Self::DailyBudgetExhausted => f.write_str(
                "This server's assistant budget for today is used up. Nothing else is affected.",
            ),
            Self::MonthlyBudgetExhausted => f.write_str(
                "This server's assistant budget for the month is used up. Nothing else is affected.",
            ),
        }
    }
}
