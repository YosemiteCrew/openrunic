//! The worklist of unpaid balances: what is owed, for how long, and what to do about it today.

use std::{cmp::Reverse, collections::BTreeMap};

use openrunic_api_core::{
    About, Caller, Flag, Json, Method, Permission, Problem, Query, Route, needs,
};
use openrunic_collections::{Action, AgingBucket, DunningPolicy, age_balance};
use openrunic_database::{
    Filter, Order,
    tables::financial::{Payment, PaymentSource, PaymentStatus, Statement, StatementStatus},
};
use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    lines::together,
    path,
    statements::{SCHEDULED, balance, policy},
};

/// Which balances to list. There are no pages: whoever works through the list wants all of it, and
/// one that is sorted anew whenever a balance changes would lose rows between two pages.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorklistQuery {
    /// Only those for which this is to be done.
    pub action: Option<NextAction>,
    /// Whether balances in closed accounts are left out and counted in `leftOut`. Without it one of them keeps the whole
    /// list back, with a 404.
    pub leave_out_closed: Option<Flag>,
}

/// What to do next about a balance.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NextAction {
    /// Nothing yet, because the next notice is not due.
    Wait,
    /// Send the next notice.
    Notice,
    /// Give it up. It is so little that asking for it costs more.
    WriteOff,
    /// Decide what happens. Every notice has gone out.
    Escalate,
    /// Nothing, because the practice has agreed not to chase it for now.
    Held,
    /// Nothing, because nothing is owed.
    Settled,
}

/// How long a balance has been owed, in the columns that every report about it has.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
pub enum AgeingBucket {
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

/// The worklist, with the oldest debt first.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Worklist {
    /// The balances on it.
    pub items: Vec<WorklistEntry>,
    /// How many there are.
    pub total: usize,
    /// How many more there are on which something is owed, in accounts that are closed to whoever asks, whatever is to be
    /// done about them. It is there when they were to be left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_out: Option<u64>,
}

/// A balance on the worklist.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorklistEntry {
    /// The statement that says it.
    pub statement_id: Uuid,
    /// Who owes it.
    pub patient_id: Uuid,
    /// What state the statement is in: generated, or sent.
    pub status: StatementStatus,
    /// How much is owed, as the statement says.
    pub balance_cents: i32,
    /// What is owed with this balance besides those further up on this list. It is there when two of the patient's balances on
    /// it ask for the same visit, and goes by what was charged, decided and paid until now. So it is less than the balance
    /// when one of the others asks for the same, and when something was paid since and the balance still says it. Without this
    /// the whole balance counts. It is about this list and not about the statement: on a list with other balances it can be
    /// something else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adds_cents: Option<i64>,
    /// In which currency, in three letters.
    pub currency: String,
    /// For how many days the patient has had the bill.
    pub days_overdue: i64,
    /// The same as a column of a report.
    pub bucket: AgeingBucket,
    /// How many notices have gone out.
    pub notices_sent: i32,
    /// When the last of them went out.
    pub last_notice_at: Option<Instant>,
    /// What to do next.
    pub action: NextAction,
    /// When there will be something to do, while there is nothing yet: when the next notice is due, or
    /// when the hold ends.
    pub actionable_at: Option<Instant>,
    /// When the patient has paid something for the last time, for whichever visit.
    pub last_payment_at: Option<Instant>,
    /// How much that was.
    pub last_payment_cents: Option<i32>,
    /// In which currency it was, which need not be the one of the balance.
    pub last_payment_currency: Option<String>,
}

impl WorklistEntry {
    fn new(
        statement: &Statement,
        paid: Option<&Payment>,
        policy: &DunningPolicy,
        now: Instant,
    ) -> Self {
        let aged = age_balance(&balance(statement), policy, *now);
        let (action, actionable_at) = match aged.action {
            Action::Wait(day) => (NextAction::Wait, Some(day.into())),
            Action::Held(day) => (NextAction::Held, Some(day.into())),
            Action::Notice(_) => (NextAction::Notice, None),
            Action::WriteOff => (NextAction::WriteOff, None),
            Action::Escalate => (NextAction::Escalate, None),
            Action::Settled => (NextAction::Settled, None),
        };
        Self {
            statement_id: statement.id,
            patient_id: statement.patient_id,
            status: statement.status,
            balance_cents: statement.balance_cents,
            adds_cents: None,
            currency: statement.currency.clone(),
            days_overdue: aged.days_overdue,
            bucket: match aged.bucket {
                AgingBucket::Current => AgeingBucket::Current,
                AgingBucket::To30 => AgeingBucket::To30,
                AgingBucket::To60 => AgeingBucket::To60,
                AgingBucket::To90 => AgeingBucket::To90,
                AgingBucket::Over90 => AgeingBucket::Over90,
            },
            notices_sent: statement.dunning_cycle,
            last_notice_at: statement.last_notice_at,
            action,
            actionable_at,
            last_payment_at: paid.map(|payment| payment.received_at),
            last_payment_cents: paid.map(|payment| payment.amount_cents),
            last_payment_currency: paid.map(|payment| payment.currency.clone()),
        }
    }

    /// What this balance adds to those further up on the list. All of them together come to what is owed.
    #[must_use]
    pub fn adds(&self) -> i64 {
        self.adds_cents.unwrap_or(self.balance_cents.into())
    }

    /// Whether that is something else than the balance. Whoever adds up the balances then comes to another sum.
    #[must_use]
    pub fn is_worked_out(&self) -> bool {
        self.adds() != i64::from(self.balance_cents)
    }
}

pub(crate) fn route() -> Route {
    Route::new(
        Method::GET,
        path::WORKLIST,
        needs(Permission::PaymentRead, worklist),
        About {
            operation: "listCollectionsWorklist",
            tag: "statements",
            summary: "What needs chasing today.",
            description: "Outstanding balances with their ageing bucket and what the practice policy \
                says to do with each, oldest debt first. The action is worked out on read from what each \
                statement says by then. A payment changes that when it is recorded with `settles`.",
            answers: &[(200, "The worklist.")],
        },
    )
}

/// Paid, voided and written off are outcomes and no work. A list that kept them would only ever grow,
/// and nobody would look at it any more. A statement on which nothing is open any more stays here, as settled, for as
/// long as its state does not say that it is paid.
async fn worklist(
    caller: &mut Caller,
    Query(query): Query<WorklistQuery>,
) -> Result<Json<Worklist>, Problem> {
    let filter = Filter::default().is_one_of("status", SCHEDULED);
    let order = [Order::Rising("status"), Order::Rising("generatedAt")];
    let (statements, left_out) = caller
        .all_open::<Statement>(&filter, &order, query.leave_out_closed)
        .await?;
    // A bill that was paid can keep its state for years. Nobody misses it in the list, so it is not counted.
    let left_out = match left_out {
        Some(_) => {
            let owing = filter.after("balanceCents", 0);
            caller.closed::<Statement>(&owing).await?
        }
        None => None,
    };
    let paid = last_payments(caller, &statements).await?;
    let (policy, now) = (policy(), caller.now());
    let entries = statements.iter().map(|statement| {
        let paid = paid.get(&statement.patient_id);
        let entry = WorklistEntry::new(statement, paid, &policy, now);
        (statement, entry)
    });
    let wanted = |entry: &WorklistEntry| query.action.is_none_or(|action| entry.action == action);
    let mut listed: Vec<_> = entries.filter(|(_, entry)| wanted(entry)).collect();
    // Whoever works down the list gets to what is hardest to collect before what has only just come due.
    listed.sort_by_key(|(_, entry)| Reverse(entry.days_overdue));
    let adds = together(caller, listed.iter().map(|(statement, _)| *statement)).await?;
    let items = listed.into_iter().map(|(_, entry)| WorklistEntry {
        adds_cents: adds.get(&entry.statement_id).copied(),
        ..entry
    });
    let items: Vec<_> = items.collect();
    let total = items.len();
    Ok(Json(Worklist {
        items,
        total,
        left_out,
    }))
}

/// The last payment of everybody who owes something.
///
/// A filter cannot ask for the last one of each, so all of theirs are read. That is little as long as
/// there are thousands of them. For a practice where there are millions, this would be a question for
/// the database.
async fn last_payments(
    caller: &mut Caller,
    statements: &[Statement],
) -> Result<BTreeMap<Uuid, Payment>, Problem> {
    let filter = Filter::default()
        .is_one_of("patientId", statements.iter().map(|one| one.patient_id))
        .is("status", PaymentStatus::Posted)
        .is_one_of("source", [PaymentSource::Patient, PaymentSource::Adapter])
        // One of less than nothing went the other way.
        .after("amountCents", 0);
    let payments: Vec<Payment> = caller.all(&filter, &[Order::Rising("receivedAt")]).await?;
    let by_patient = payments.into_iter().filter_map(|payment| {
        // Of two with the same key the later one stays.
        Some((payment.patient_id?, payment))
    });
    Ok(by_patient.collect())
}
