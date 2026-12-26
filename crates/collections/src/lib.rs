//! When to ask again, and when to stop.
//!
//! A practice that has sent a bill and not been paid has a small number of honest options: wait,
//! ask again, or stop asking. This crate decides which, and it is deliberately the only place that
//! decides, because the alternative is that the answer differs between the screen a biller reads,
//! the job that sends notices and the report the practice manager trusts.
//!
//! Everything here is pure. It takes the state of one balance and the practice's own policy, and
//! returns what should happen to it. It reads nothing, writes nothing, and knows no dates except
//! the one it is given.
//!
//! # Why a practice configures this rather than inheriting it
//!
//! How hard to chase a patient for money is not a technical question. Statutes of limitation, state
//! rules on medical debt, and what a practice is willing to do to the people it treats all vary, and
//! none of them belong hard-coded in an EMR. What the software owes is that the configured policy is
//! applied evenly, that nobody is dunned faster than the practice said, and that the decision is
//! explainable afterwards.

use chrono::{DateTime, TimeDelta, Utc};
use serde::Serialize;

const MS_PER_DAY: i64 = 24 * 60 * 60 * 1000;

/// Days past due, bucketed the way every ageing report in this industry buckets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AgingBucket {
    /// Not overdue.
    #[serde(rename = "current")]
    Current,
    /// One to thirty days.
    #[serde(rename = "1-30")]
    To30,
    /// Thirty-one to sixty days.
    #[serde(rename = "31-60")]
    To60,
    /// Sixty-one to ninety days.
    #[serde(rename = "61-90")]
    To90,
    /// More than ninety days.
    #[serde(rename = "90+")]
    Over90,
}

/// How a practice has decided to chase what it is owed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DunningPolicy {
    /// Days to wait after each notice before the next one is due, in order.
    ///
    /// The length of this list is the number of notices the practice sends: a three-entry list means
    /// notice 1, 2 and 3, and then the balance has run out of notices and needs a decision. There is
    /// no implicit fourth.
    pub interval_days: Vec<u32>,
    /// A balance at or below this is not worth pursuing and is written off once the notices are
    /// exhausted.
    ///
    /// Zero disables it, which is a real choice and not a missing value: a practice may want every
    /// balance to reach a human.
    pub small_balance_cents: i64,
    /// The soonest a second notice may follow a first, whatever `interval_days` says.
    ///
    /// A floor rather than a duplicate of the interval, because the interval is a schedule and this
    /// is a protection. Backfilling old statements, replaying a job, or an operator clicking twice
    /// all produce a second notice far sooner than the schedule intended, and the patient
    /// experiences that as being chased twice in a day for the same money.
    pub minimum_notice_gap_days: u32,
}

impl Default for DunningPolicy {
    fn default() -> Self {
        Self {
            interval_days: vec![30, 30, 30],
            small_balance_cents: 500,
            minimum_notice_gap_days: 7,
        }
    }
}

/// What a balance looks like to this crate. Deliberately smaller than a statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BalanceState {
    /// What is still owed. Zero or less is settled.
    pub balance_cents: i64,
    /// Which notice has already gone out. 0 means none has.
    pub notices_sent: u32,
    /// When the last notice went out, if one has.
    pub last_notice_at: Option<DateTime<Utc>>,
    /// When the balance first became the patient's to pay.
    pub due_since: DateTime<Utc>,
    /// Set while the practice has agreed not to chase: a dispute, or hardship.
    pub held_until: Option<DateTime<Utc>>,
}

/// What should happen to a balance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Nothing to do: the schedule says the next notice is not due until then.
    Wait(DateTime<Utc>),
    /// Send the next notice, which will be this one, counting from 1.
    Notice(u32),
    /// Small enough that chasing it costs more than it recovers.
    WriteOff,
    /// Every notice has been sent and the balance is still owed. A human decides.
    Escalate,
    /// The practice agreed not to chase this until then.
    Held(DateTime<Utc>),
    /// There is nothing owed.
    Settled,
}

impl Action {
    /// The name a worklist shows and filters on.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Wait(_) => "wait",
            Self::Notice(_) => "notice",
            Self::WriteOff => "write-off",
            Self::Escalate => "escalate",
            Self::Held(_) => "held",
            Self::Settled => "settled",
        }
    }
}

/// The ageing line and the decision for one balance, which is what a worklist row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgedBalance {
    /// Whole days since the balance fell due, negative before it does.
    pub days_overdue: i64,
    /// The report column those days fall in.
    pub bucket: AgingBucket,
    /// What should happen today.
    pub action: Action,
}

/// Whole days from `from` to `to`, negative when `to` is earlier.
#[must_use]
pub fn days_between(from: DateTime<Utc>, to: DateTime<Utc>) -> i64 {
    (to - from).num_milliseconds().div_euclid(MS_PER_DAY)
}

/// The report column a number of days overdue falls in.
#[must_use]
pub const fn aging_bucket(days_overdue: i64) -> AgingBucket {
    match days_overdue {
        ..=0 => AgingBucket::Current,
        1..=30 => AgingBucket::To30,
        31..=60 => AgingBucket::To60,
        61..=90 => AgingBucket::To90,
        _ => AgingBucket::Over90,
    }
}

/// When the next notice becomes due, given how many have gone out.
///
/// `None` means no further notice is scheduled, either because the practice has sent all of them or
/// because none has gone out yet and the first is due now.
fn next_notice_due_at(state: &BalanceState, policy: &DunningPolicy) -> Option<DateTime<Utc>> {
    let sent = usize::try_from(state.notices_sent).ok()?;
    let interval = *policy.interval_days.get(sent.checked_sub(1)?)?;
    // The gap floor can only ever push a notice later, never earlier. Taking the maximum rather than
    // replacing the schedule is what keeps it a protection instead of a second, competing schedule.
    let days = interval.max(policy.minimum_notice_gap_days);
    // A notice too far off to have a date is one that never falls due.
    Some(
        state
            .last_notice_at?
            .checked_add_signed(TimeDelta::days(days.into()))
            .unwrap_or(DateTime::<Utc>::MAX_UTC),
    )
}

/// What should happen to this balance today.
///
/// The order of the checks is the policy. Settled beats everything, because a paid balance must
/// never produce a notice whatever else is true of it. A hold beats the schedule, because a hold is
/// the practice's own promise. Only then does the money matter, and only then the calendar.
#[must_use]
pub fn next_action(state: &BalanceState, policy: &DunningPolicy, today: DateTime<Utc>) -> Action {
    if state.balance_cents <= 0 {
        return Action::Settled;
    }
    if let Some(until) = state.held_until.filter(|until| *until > today) {
        return Action::Held(until);
    }
    if usize::try_from(state.notices_sent).is_ok_and(|sent| sent >= policy.interval_days.len()) {
        // Write-off is checked only here, not before the first notice. A small balance is still
        // worth one bill; it is the chasing that costs more than it recovers, and a practice that
        // never asked has not chased. A balance is above zero by now, so a threshold of zero never
        // matches.
        return if state.balance_cents <= policy.small_balance_cents {
            Action::WriteOff
        } else {
            Action::Escalate
        };
    }
    match next_notice_due_at(state, policy) {
        Some(due) if due > today => Action::Wait(due),
        _ => Action::Notice(state.notices_sent + 1),
    }
}

/// Ages one balance and decides what should happen to it.
#[must_use]
pub fn age_balance(
    state: &BalanceState,
    policy: &DunningPolicy,
    today: DateTime<Utc>,
) -> AgedBalance {
    let days_overdue = days_between(state.due_since, today);
    AgedBalance {
        days_overdue,
        bucket: aging_bucket(days_overdue),
        action: next_action(state, policy, today),
    }
}

/// Checks a practice-configured policy before it is saved, and reports every problem at once.
///
/// Every rule here describes a policy that would misbehave silently. An empty schedule sends no
/// notice ever while looking configured; with neither an interval nor a gap a patient is dunned every
/// time a job runs; a negative threshold looks like a limit and writes nothing off.
#[must_use]
pub fn validate_dunning_policy(policy: &DunningPolicy) -> Vec<&'static str> {
    [
        (
            policy.interval_days.is_empty(),
            "intervalDays must contain at least one interval, or no notice is ever sent.",
        ),
        (
            policy.interval_days.contains(&0),
            "Every interval must be a whole number of days, one or more.",
        ),
        (
            policy.minimum_notice_gap_days == 0,
            "minimumNoticeGapDays must be a whole number of days, one or more.",
        ),
        (
            policy.small_balance_cents < 0,
            "smallBalanceCents must be a whole number of cents, zero or more.",
        ),
    ]
    .into_iter()
    .filter_map(|(wrong, problem)| wrong.then_some(problem))
    .collect()
}
