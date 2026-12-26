//! Most of what follows is about not chasing somebody: too soon, twice, or for nothing.

use jiff::{SignedDuration, Timestamp};
use openrunic_collections::{
    Action, AgedBalance, AgingBucket, BalanceState, DunningPolicy, age_balance, aging_bucket,
    days_between, next_action, validate_dunning_policy,
};

/// 20 August 2026, midnight UTC.
const TODAY: Timestamp = Timestamp::constant(1_787_184_000, 0);

fn ago(days: i64) -> Timestamp {
    TODAY - SignedDuration::from_hours(24 * days)
}

fn from_now(days: i64) -> Timestamp {
    ago(-days)
}

fn balance() -> BalanceState {
    BalanceState {
        balance_cents: 12_500,
        notices_sent: 0,
        last_notice_at: None,
        due_since: ago(10),
        held_until: None,
    }
}

/// A balance that has had this many notices, the last of them this many days ago.
fn chased(notices_sent: u32, days: i64) -> BalanceState {
    BalanceState {
        notices_sent,
        last_notice_at: Some(ago(days)),
        ..balance()
    }
}

fn act(state: BalanceState) -> Action {
    next_action(&state, &DunningPolicy::default(), TODAY)
}

#[test]
fn today_is_the_day_the_comments_say() {
    assert_eq!(TODAY.to_string(), "2026-08-20T00:00:00Z");
}

#[test]
fn buckets_days_overdue_the_way_an_ageing_report_does() {
    for (overdue, bucket, name) in [
        (0, AgingBucket::Current, "current"),
        (-5, AgingBucket::Current, "current"),
        (1, AgingBucket::To30, "1-30"),
        (30, AgingBucket::To30, "1-30"),
        (31, AgingBucket::To60, "31-60"),
        (60, AgingBucket::To60, "31-60"),
        (61, AgingBucket::To90, "61-90"),
        (90, AgingBucket::To90, "61-90"),
        (91, AgingBucket::Over90, "90+"),
        (400, AgingBucket::Over90, "90+"),
    ] {
        assert_eq!(aging_bucket(overdue), bucket, "{overdue}");
        assert_eq!(serde_json::json!(bucket), name, "{overdue}");
    }
}

/// A balance due tomorrow is not overdue by minus one day in any report a biller reads; it is simply
/// current.
#[test]
fn reads_a_balance_not_yet_due_as_current() {
    assert_eq!(days_between(from_now(1), TODAY), -1);
    let tomorrow = BalanceState {
        due_since: from_now(1),
        ..balance()
    };
    let aged = age_balance(&tomorrow, &DunningPolicy::default(), TODAY);
    assert_eq!(aged.bucket, AgingBucket::Current);
}

/// 30 days and 23 hours is still the 1-30 bucket. Rounding here would move balances a day early into
/// a bucket a practice may act on. Before the due date the same rule counts back a whole day.
#[test]
fn counts_only_whole_days() {
    let almost = TODAY - SignedDuration::from_hours(30 * 24 + 23);
    assert_eq!(days_between(almost, TODAY), 30);
    assert_eq!(aging_bucket(days_between(almost, TODAY)), AgingBucket::To30);
    assert_eq!(
        days_between(TODAY + SignedDuration::from_hours(1), TODAY),
        -1
    );
}

#[test]
fn sends_the_first_notice_as_soon_as_there_is_one_owed() {
    assert_eq!(act(balance()), Action::Notice(1));
}

/// The date is reported too, so a worklist can say when.
#[test]
fn waits_until_the_interval_has_passed_then_sends_the_next() {
    assert_eq!(act(chased(1, 10)), Action::Wait(from_now(20)));
    assert_eq!(act(chased(1, 29)), Action::Wait(from_now(1)));
    assert_eq!(act(chased(1, 30)), Action::Notice(2));
    assert_eq!(act(chased(2, 31)), Action::Notice(3));
}

/// Each notice has its own interval.
#[test]
fn waits_the_interval_that_belongs_to_the_last_notice() {
    let slowing = DunningPolicy {
        interval_days: vec![10, 20, 30],
        ..DunningPolicy::default()
    };
    let due = |sent| next_action(&chased(sent, 0), &slowing, TODAY);
    assert_eq!(due(1), Action::Wait(from_now(10)));
    assert_eq!(due(2), Action::Wait(from_now(20)));
}

/// A schedule of one day with a seven-day floor. The floor wins, which is the case that matters:
/// replaying a job or a double click must not chase the same patient twice in a week.
#[test]
fn never_sends_two_notices_closer_together_than_the_practice_allows() {
    let impatient = DunningPolicy {
        interval_days: vec![1, 1, 1],
        small_balance_cents: 0,
        minimum_notice_gap_days: 7,
    };
    assert_eq!(
        next_action(&chased(1, 1), &impatient, TODAY),
        Action::Wait(from_now(6))
    );
}

#[test]
fn leaves_the_schedule_alone_when_it_is_already_slower_than_the_floor() {
    let patient = DunningPolicy {
        minimum_notice_gap_days: 2,
        ..DunningPolicy::default()
    };
    assert_eq!(
        next_action(&chased(1, 5), &patient, TODAY),
        Action::Wait(from_now(25))
    );
}

/// The longest interval there is ends about twelve million years from now, which no date can say.
/// It is a very long wait and not a reason to fail.
#[test]
fn an_interval_longer_than_the_calendar_is_a_notice_that_never_falls_due() {
    let never = DunningPolicy {
        interval_days: vec![u32::MAX],
        ..DunningPolicy::default()
    };
    let forever = DunningPolicy {
        interval_days: vec![u32::MAX, 1],
        ..never
    };
    assert_eq!(
        next_action(&chased(1, 1), &forever, TODAY),
        Action::Wait(Timestamp::MAX)
    );
}

#[test]
fn escalates_to_a_human_once_every_notice_has_been_sent() {
    assert_eq!(act(chased(3, 60)), Action::Escalate);
    assert_eq!(act(chased(4, 60)), Action::Escalate);
}

/// One bill is still worth sending. It is the chasing that costs more than it recovers, and a
/// practice that never asked has not chased.
#[test]
fn writes_off_a_small_balance_once_the_notices_are_exhausted_not_before() {
    let owing = |balance_cents, state| BalanceState {
        balance_cents,
        ..state
    };
    assert_eq!(act(owing(300, balance())), Action::Notice(1));
    assert_eq!(act(owing(300, chased(3, 60))), Action::WriteOff);
    assert_eq!(act(owing(500, chased(3, 60))), Action::WriteOff);
    assert_eq!(act(owing(501, chased(3, 60))), Action::Escalate);
}

/// Zero is a choice, not a missing value: every balance reaches a human.
#[test]
fn escalates_a_small_balance_when_the_practice_turned_the_threshold_off() {
    let no_write_off = DunningPolicy {
        small_balance_cents: 0,
        ..DunningPolicy::default()
    };
    let one_cent = BalanceState {
        balance_cents: 1,
        ..chased(3, 60)
    };
    assert_eq!(
        next_action(&one_cent, &no_write_off, TODAY),
        Action::Escalate
    );
}

/// A hold is a promise not to chase, not a reason to keep billing a patient who has already paid.
#[test]
fn honours_a_hold_over_everything_except_a_settled_balance() {
    let held = BalanceState {
        held_until: Some(from_now(12)),
        ..chased(3, 60)
    };
    assert_eq!(act(held), Action::Held(from_now(12)));
    let paid = BalanceState {
        balance_cents: 0,
        ..held
    };
    assert_eq!(act(paid), Action::Settled);
}

#[test]
fn resumes_on_the_day_the_hold_expires() {
    let expired = BalanceState {
        held_until: Some(TODAY),
        ..balance()
    };
    assert_eq!(act(expired), Action::Notice(1));
}

/// A credit balance is the practice's problem to refund, and it is certainly not something to send a
/// demand for.
#[test]
fn treats_nothing_owed_and_a_credit_as_settled() {
    for balance_cents in [0, -250] {
        let state = BalanceState {
            balance_cents,
            ..balance()
        };
        assert_eq!(act(state), Action::Settled, "{balance_cents}");
    }
}

/// A date for the last notice with a count saying none was sent should not happen, and neither
/// should the reverse. Failing towards sending the notice is the recoverable direction: a patient
/// can query a bill they did not expect, and nobody can query one that was never sent.
#[test]
fn bills_a_row_whose_notice_count_and_notice_date_contradict_each_other() {
    assert_eq!(act(chased(0, 1)), Action::Notice(1));
    let undated = BalanceState {
        notices_sent: 1,
        ..balance()
    };
    assert_eq!(act(undated), Action::Notice(2));
}

#[test]
fn carries_the_ageing_and_the_decision_together_which_is_a_worklist_row() {
    let state = BalanceState {
        due_since: ago(75),
        ..balance()
    };
    assert_eq!(
        age_balance(&state, &DunningPolicy::default(), TODAY),
        AgedBalance {
            days_overdue: 75,
            bucket: AgingBucket::To90,
            action: Action::Notice(1),
        }
    );
}

/// A worklist is filtered by these, so they are part of the interface.
#[test]
fn names_every_action() {
    let names = [
        Action::Wait(TODAY),
        Action::Notice(1),
        Action::WriteOff,
        Action::Escalate,
        Action::Held(TODAY),
        Action::Settled,
    ]
    .map(Action::name);
    assert_eq!(
        names,
        ["wait", "notice", "write-off", "escalate", "held", "settled"]
    );
}

fn problems(change: impl FnOnce(&mut DunningPolicy)) -> Vec<&'static str> {
    let mut policy = DunningPolicy::default();
    change(&mut policy);
    validate_dunning_policy(&policy)
}

#[test]
fn accepts_the_default_policy() {
    assert_eq!(problems(|_| {}), Vec::<&str>::new());
    assert_eq!(problems(|policy| policy.small_balance_cents = 0).len(), 0);
}

#[test]
fn refuses_a_schedule_that_would_never_send_anything() {
    assert_eq!(
        problems(|policy| policy.interval_days.clear()),
        ["intervalDays must contain at least one interval, or no notice is ever sent."]
    );
}

#[test]
fn refuses_a_policy_that_would_misbehave_silently() {
    assert_eq!(
        problems(|policy| policy.interval_days = vec![30, 0]),
        ["Every interval must be a whole number of days, one or more."]
    );
    assert_eq!(
        problems(|policy| policy.minimum_notice_gap_days = 0),
        ["minimumNoticeGapDays must be a whole number of days, one or more."]
    );
    assert_eq!(
        problems(|policy| policy.small_balance_cents = -1),
        ["smallBalanceCents must be a whole number of cents, zero or more."]
    );
}

/// An operator fixing one thing at a time, guided by one error per save, is how a five-field form
/// takes five round trips.
#[test]
fn reports_every_problem_at_once_rather_than_the_first() {
    let policy = DunningPolicy {
        interval_days: Vec::new(),
        small_balance_cents: -1,
        minimum_notice_gap_days: 0,
    };
    assert_eq!(validate_dunning_policy(&policy).len(), 3);
}
