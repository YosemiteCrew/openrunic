//! Statements: what a patient is told they owe, how often they are reminded, and when that ends.

use openrunic_api_core::{
    About, Body, Caller, Change, Created, Direction, Flag, Held, Id, Json, MaybeBody, Method, Page,
    Paging, Permission, Problem, Query, Resource, Route, needs, transition,
};
use openrunic_collections::{Action, BalanceState, DunningPolicy, next_action};
use openrunic_database::{
    Filter,
    tables::financial::{Asked, Statement, StatementDelivery, StatementStatus},
};
use openrunic_schema::{Broken, Day, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{
    lines::{Scope, told, told_again},
    path,
};

/// Which statements to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// To this patient.
    pub patient_id: Option<Uuid>,
    /// In this state.
    pub status: Option<StatementStatus>,
    /// After which so many notices have gone out.
    #[schemars(range(min = 1, max = 12))]
    pub dunning_cycle: Option<i32>,
    /// Whether anything is left to pay on it. On one that is settled for good nothing is, whatever amount it still has: it
    /// was paid, taken back or written off. One that was paid through its account keeps its state and has no amount.
    pub is_owed: Option<Flag>,
    /// Generated at this moment or later.
    pub from: Option<Instant>,
    /// Generated before this moment. So a day is from its midnight to the next one.
    pub to: Option<Instant>,
    /// What to sort by.
    #[serde(default)]
    pub sort: StatementSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of statements can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StatementSort {
    /// By when they were generated.
    #[default]
    GeneratedAt,
    /// By how much is owed.
    BalanceCents,
    /// By when they were recorded.
    CreatedAt,
}

/// A statement to record.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewStatement {
    /// Who owes it.
    pub patient_id: Uuid,
    /// What state it is in. It is a draft unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<StatementStatus>,
    /// How much is owed. Less than nothing is what the practice owes the patient.
    pub balance_cents: i32,
    /// In which currency, in three letters. That is dollars unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(equal = 3))]
    pub currency: Option<String>,
    /// How many notices have gone out already.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0, max = 12))]
    pub dunning_cycle: Option<i32>,
    /// When the last of them went out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_notice_at: Option<Instant>,
    /// Until when the practice has agreed not to chase it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold_until: Option<Instant>,
    /// Why it has agreed to that.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 500))]
    pub hold_reason: Option<String>,
    /// Why the practice has given it up.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 500))]
    pub closed_reason: Option<String>,
    /// The first day it covers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period_start: Option<Day>,
    /// The last day it covers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period_end: Option<Day>,
    /// When it was generated. That is now unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generated_at: Option<Instant>,
    /// How it is to reach the patient.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivered_via: Option<StatementDelivery>,
    /// Where its document is kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 1024))]
    pub pdf_storage_key: Option<String>,
    /// What opens the page where it can be paid. No answer ever has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 32, max = 128))]
    pub pay_link_token: Option<String>,
    /// Until when it does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pay_link_expires_at: Option<Instant>,
}

impl Rules for NewStatement {
    fn check(&self, broken: &mut Broken<'_>) {
        broken.unless(
            in_order(self.period_start, self.period_end),
            "periodEnd",
            ENDS_AFTER_IT_STARTS,
        );
        broken.unless(
            self.pay_link_token.is_none() || self.pay_link_expires_at.is_some(),
            "payLinkExpiresAt",
            LINK_EXPIRES,
        );
        broken.unless(
            self.hold_until.is_none() || self.hold_reason.is_some(),
            "holdReason",
            "a hold must say why",
        );
    }
}

const ENDS_AFTER_IT_STARTS: &str = "periodEnd must not precede periodStart";
const LINK_EXPIRES: &str = "a pay link must expire";

fn in_order(start: Option<Day>, end: Option<Day>) -> bool {
    // Every day comes after no day, so a period without a beginning needs no word of its own.
    end.is_none() || end >= start
}

/// What to correct about a statement. What is not mentioned stays as it is.
///
/// Its state changes when it is generated, sent or written off, and only then.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementChange {
    /// How much is owed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub balance_cents: Option<i32>,
    /// How many notices have gone out.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 12))]
    pub dunning_cycle: Option<i32>,
    /// The first day it covers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period_start: Option<Day>,
    /// The last day it covers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period_end: Option<Day>,
    /// Where its document is kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 1024))]
    pub pdf_storage_key: Option<String>,
}

impl Rules for StatementChange {
    fn check(&self, broken: &mut Broken<'_>) {
        broken.unless(
            in_order(self.period_start, self.period_end),
            "periodEnd",
            ENDS_AFTER_IT_STARTS,
        );
    }
}

/// What a draft says once it is generated.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateStatement {
    /// How much is owed, when that is not what the draft says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub balance_cents: Option<i32>,
    /// Where its document is kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 1024))]
    pub pdf_storage_key: Option<String>,
}

impl Rules for GenerateStatement {}

/// How a statement is sent.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendStatement {
    /// How it reaches the patient.
    pub delivered_via: StatementDelivery,
    /// What opens the page where it can be paid. No answer ever has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 32, max = 128))]
    pub pay_link_token: Option<String>,
    /// Until when it does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pay_link_expires_at: Option<Instant>,
}

impl Rules for SendStatement {
    fn check(&self, broken: &mut Broken<'_>) {
        broken.unless(
            self.pay_link_token.is_none() || self.pay_link_expires_at.is_some(),
            "payLinkExpiresAt",
            LINK_EXPIRES,
        );
    }
}

/// How the next notice is sent.
///
/// Which one it is cannot be said. That follows from the statement and from the policy of the practice,
/// or a job that runs twice could move a patient to the end of the schedule.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendNotice {
    /// How it reaches the patient.
    pub delivered_via: StatementDelivery,
    /// How much is owed by now, when that is not what the statement says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub balance_cents: Option<i32>,
}

impl Rules for SendNotice {}

/// An agreement not to chase a balance for a while.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HoldStatement {
    /// Why. A month later nobody can tell a hold without a reason from a mistake, and whoever has to
    /// explain it then is not the person who agreed to it.
    #[schemars(length(min = 1, max = 500))]
    pub reason: String,
    /// Until when.
    pub until: Instant,
}

impl Rules for HoldStatement {}

/// The decision not to pursue a debt any longer.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteOffStatement {
    /// Why. The practice has to be able to justify it later.
    #[schemars(length(min = 1, max = 500))]
    pub reason: String,
}

impl Rules for WriteOffStatement {}

/// A statement.
///
/// It says whether there is a link to pay it and until when, and not what the link is. That is between
/// the practice and the patient.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementAnswer {
    /// Which one.
    pub id: Uuid,
    /// Who owes it.
    pub patient_id: Uuid,
    /// What state it is in.
    pub status: StatementStatus,
    /// How much is owed.
    pub balance_cents: i32,
    /// In which currency, in three letters.
    #[schemars(length(equal = 3))]
    pub currency: String,
    /// How many notices have gone out.
    pub dunning_cycle: i32,
    /// When the last of them went out.
    pub last_notice_at: Option<Instant>,
    /// Until when the practice has agreed not to chase it.
    pub hold_until: Option<Instant>,
    /// Why it has agreed to that.
    pub hold_reason: Option<String>,
    /// Why the practice has given it up.
    pub closed_reason: Option<String>,
    /// The first day it covers.
    pub period_start: Option<Day>,
    /// The last day it covers.
    pub period_end: Option<Day>,
    /// When it was generated.
    pub generated_at: Instant,
    /// How it was sent last.
    pub delivered_via: Option<StatementDelivery>,
    /// When the patient first got it. How old the debt is counts from here, so a notice does not change
    /// it.
    pub delivered_at: Option<Instant>,
    /// Where its document is kept.
    pub pdf_storage_key: Option<String>,
    /// Whether there is a link to pay it.
    pub pay_link_set: bool,
    /// Until when the link works.
    pub pay_link_expires_at: Option<Instant>,
    /// When it was paid.
    pub paid_at: Option<Instant>,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<Statement> for StatementAnswer {
    fn from(row: Statement) -> Self {
        Self {
            id: row.id,
            patient_id: row.patient_id,
            status: row.status,
            balance_cents: row.balance_cents,
            currency: row.currency,
            dunning_cycle: row.dunning_cycle,
            last_notice_at: row.last_notice_at,
            hold_until: row.hold_until,
            hold_reason: row.hold_reason,
            closed_reason: row.closed_reason,
            period_start: row.period_start,
            period_end: row.period_end,
            generated_at: row.generated_at,
            delivered_via: row.delivered_via,
            delivered_at: row.delivered_at,
            pdf_storage_key: row.pdf_storage_key,
            pay_link_set: row.pay_link_token.is_some(),
            pay_link_expires_at: row.pay_link_expires_at,
            paid_at: row.paid_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const STATEMENTS: Resource = Resource {
    path: path::STATEMENTS,
    one: "statement",
    many: "statements",
    operation: "Statement",
    tag: "statements",
    read: Permission::PaymentRead,
    write: Permission::PaymentWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    let mut routes = vec![
        STATEMENTS.list(list).describe(
            "The dunning run is `status` plus `dunningCycle`. The pay-link token is never emitted; \
             `payLinkSet` and `payLinkExpiresAt` are what a screen actually needs.",
        ),
        STATEMENTS.create(record),
        STATEMENTS.read(read),
        STATEMENTS.update(correct),
    ];
    let steps = [
        Route::new(
            Method::POST,
            path::generate_statement("{id}"),
            needs(Permission::PaymentWrite, generate),
            About {
                operation: "generateStatement",
                tag: STATEMENTS.tag,
                summary: "Generate a draft statement.",
                description: "DRAFT becomes GENERATED and `generatedAt` is stamped.",
                answers: &[(200, "The generated statement.")],
            },
        ),
        Route::new(
            Method::POST,
            path::send_statement("{id}"),
            needs(Permission::PaymentWrite, send),
            About {
                operation: "sendStatement",
                tag: STATEMENTS.tag,
                summary: "Send a generated statement.",
                description: "GENERATED becomes SENT, recording the delivery channel and time. A \
                    pay-link token may be supplied and must carry an expiry; the token is stored but \
                    never emitted.",
                answers: &[(200, "The sent statement.")],
            },
        ),
        Route::new(
            Method::POST,
            path::send_notice("{id}"),
            needs(Permission::PaymentWrite, notice),
            About {
                operation: "sendStatementNotice",
                tag: STATEMENTS.tag,
                summary: "Send the next dunning notice.",
                description: "Advances the dunning cycle by one and stamps the notice date. Which \
                    notice this is comes from the practice policy and the statement, not from the \
                    caller. Answers 409 when the policy says to wait, when the balance is on hold, \
                    when nothing is owed, or when every notice has already been sent.",
                answers: &[(200, "The statement, with the cycle advanced.")],
            },
        ),
        Route::new(
            Method::POST,
            path::hold_statement("{id}"),
            needs(Permission::PaymentWrite, hold),
            About {
                operation: "holdStatement",
                tag: STATEMENTS.tag,
                summary: "Suspend dunning on a balance.",
                description: "Records that the practice agreed not to chase this balance until the \
                    given date, and why. The status does not change: the balance is still owed and \
                    stays in the ageing report. Answers 409 for a statement that is already paid, \
                    void or written off.",
                answers: &[(200, "The statement, now on hold.")],
            },
        ),
        Route::new(
            Method::POST,
            path::write_off_statement("{id}"),
            needs(Permission::PaymentWrite, write_off),
            About {
                operation: "writeOffStatement",
                tag: STATEMENTS.tag,
                summary: "Stop pursuing a real debt.",
                description: "SENT becomes WRITTEN_OFF, with the reason recorded. Distinct from \
                    voiding, which says the statement should never have been sent; a practice needs \
                    to tell abandoned debt from a billing error.",
                answers: &[(200, "The written-off statement.")],
            },
        ),
    ];
    let not_now = "The record is not in a state that allows this.";
    routes.extend(steps.map(|step| step.id_is("Statement id (UUIDv7).").says(409, not_now)));
    routes
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<StatementQuery>,
) -> Result<Json<Page<StatementAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("status", query.status)
        .maybe_is("dunningCycle", query.dunning_cycle)
        .given(query.is_owed, |filter, is_owed| match is_owed {
            Flag::True => filter
                .after("balanceCents", 0)
                .is_none_of("status", SETTLED),
            Flag::False => filter.either([
                Filter::default().within("balanceCents", None::<i32>, Some(1)),
                Filter::default().is_one_of("status", SETTLED),
            ]),
        })
        .within("generatedAt", query.from, query.to);
    let order = match query.sort {
        StatementSort::GeneratedAt => query.order.of("generatedAt"),
        StatementSort::BalanceCents => query.order.of("balanceCents"),
        StatementSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<Statement>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(StatementAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<StatementAnswer>, Problem> {
    Ok(Json(caller.read::<Statement>(id).await?.into()))
}

/// What is written about a statement when somebody says its balance, which is more than they say.
#[derive(Serialize)]
struct Told<T> {
    #[serde(flatten)]
    said: T,
    asked: Option<Asked>,
}

async fn record(
    caller: &mut Caller,
    Body(said): Body<NewStatement>,
) -> Result<Created<StatementAnswer>, Problem> {
    let mut written = Told { said, asked: None };
    let said = &written.said;
    // A statement can be recorded for whoever is a patient here. What it is made of is in their account, and not everybody
    // may open that. Without it the statement is like one from an earlier release.
    if caller.may_open_account(said.patient_id).await? {
        let generated_at = said.generated_at.unwrap_or_else(|| caller.now());
        let period = (said.period_start, said.period_end);
        let currency = said.currency.as_deref().unwrap_or(DOLLARS);
        let scope = Scope::new(said.patient_id, period, generated_at, currency);
        written.asked = Some(told(caller, &scope, said.balance_cents).await?);
    }
    let statement: Statement = caller.insert(&written).await?;
    Ok(Created::at(path::statement(statement.id), statement.into()))
}

/// What a statement asks for from now on, when its balance is said. There is none when it goes on asking for the same.
async fn told_anew(
    caller: &mut Caller,
    statement: &Statement,
    scope: Scope,
    balance: i32,
) -> Result<Option<Asked>, Problem> {
    if balance == statement.balance_cents {
        return told_again(caller, scope, statement).await;
    }
    Ok(Some(told(caller, &scope, balance).await?))
}

/// What the table has for a statement that names no currency.
const DOLLARS: &str = "USD";

async fn correct(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<StatementChange>,
) -> Result<Json<StatementAnswer>, Problem> {
    let statement = caller.hold::<Statement>(id).await?;
    let period = (statement.period_start, statement.period_end);
    // Moving only one end can put the two in the wrong order as well as moving both.
    let start = change.period_start.or(statement.period_start);
    let end = change.period_end.or(statement.period_end);
    let moves_the_period = (start, end) != period;
    if moves_the_period && !in_order(start, end) {
        return Err(Problem::invalid("periodEnd", ENDS_AFTER_IT_STARTS));
    }
    let asked = if moves_the_period {
        // About other visits it asks for something else, also when its balance stays.
        let balance = change.balance_cents.unwrap_or(statement.balance_cents);
        let (patient, currency) = (statement.patient_id, &statement.currency);
        let scope = Scope::new(patient, (start, end), statement.generated_at, currency);
        Some(told(caller, &scope, balance).await?)
    } else if let Some(balance) = change.balance_cents {
        let scope = Scope::from(&*statement);
        told_anew(caller, &statement, scope, balance).await?
    } else {
        None
    };
    let written = Told {
        said: change,
        asked,
    };
    Ok(Json(caller.update(statement, &written).await?.into()))
}

/// Where a statement can go from here. One that was written off stays that way: whoever pays later pays
/// what they owe the practice, and does not start the reminders again.
const fn next(status: StatementStatus) -> &'static [StatementStatus] {
    use StatementStatus::{Draft, Generated, Paid, Sent, Void, WrittenOff};
    match status {
        Draft => &[Generated],
        Generated => &[Sent],
        Sent => &[Paid, Void, WrittenOff],
        Paid | Void | WrittenOff => &[],
    }
}

/// A statement that can go to this state from the one it is in. Nobody else can move it meanwhile.
async fn ready(
    caller: &mut Caller,
    id: Uuid,
    to: StatementStatus,
) -> Result<Held<Statement>, Problem> {
    let statement = caller.hold::<Statement>(id).await?;
    transition("statement", statement.status, to, next(statement.status))?;
    Ok(statement)
}

async fn generate(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(said): MaybeBody<GenerateStatement>,
) -> Result<Json<StatementAnswer>, Problem> {
    let statement = ready(caller, id, StatementStatus::Generated).await?;
    let now = caller.now();
    // One that names no last day is about everything until now.
    let until_now = Statement {
        generated_at: now,
        ..Statement::clone(&statement)
    };
    let scope = Scope::from(&until_now);
    let balance = said.balance_cents.unwrap_or(statement.balance_cents);
    let asked = told_anew(caller, &statement, scope, balance).await?;
    let generated = json!({
        "status": StatementStatus::Generated,
        "generatedAt": now,
        "balanceCents": said.balance_cents,
        "asked": asked,
        "pdfStorageKey": said.pdf_storage_key,
    });
    Ok(Json(caller.update(statement, &generated).await?.into()))
}

async fn send(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(said): MaybeBody<SendStatement>,
) -> Result<Json<StatementAnswer>, Problem> {
    let statement = ready(caller, id, StatementStatus::Sent).await?;
    let sent = json!({
        "status": StatementStatus::Sent,
        "deliveredVia": said.delivered_via,
        "deliveredAt": caller.now(),
        "payLinkToken": said.pay_link_token,
        "payLinkExpiresAt": said.pay_link_expires_at,
    });
    Ok(Json(caller.update(statement, &sent).await?.into()))
}

/// Sends the next notice, if there is one and it is due.
///
/// That this can refuse is what it is for. It keeps a job that runs twice, or somebody who clicks twice,
/// from chasing a patient twice in a week.
async fn notice(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(said): MaybeBody<SendNotice>,
) -> Result<Json<StatementAnswer>, Problem> {
    let statement = caller.hold::<Statement>(id).await?;
    if !SCHEDULED.contains(&statement.status) {
        return Err(refused(&statement, "is not on a dunning schedule"));
    }
    let now = caller.now();
    let says = said.balance_cents.unwrap_or(statement.balance_cents);
    let mut state = balance(&statement);
    state.balance_cents = says.into();
    let cycle = due(next_action(&state, &policy(), *now))?;
    let scope = Scope::from(&*statement);
    let asked = told_anew(caller, &statement, scope, says).await?;
    let sent = json!({
        "status": StatementStatus::Sent,
        "dunningCycle": cycle,
        "lastNoticeAt": now,
        "deliveredVia": said.delivered_via,
        "deliveredAt": statement.delivered_at.is_none().then_some(now),
        "balanceCents": said.balance_cents,
        "asked": asked,
    });
    Ok(Json(caller.update(statement, &sent).await?.into()))
}

/// Which notice is due, or why none is.
fn due(action: Action) -> Result<u32, Problem> {
    let on = |day| Instant::from(day);
    let why_not = match action {
        Action::Notice(notice) => return Ok(notice),
        Action::Wait(day) => format!("The next notice is not due until {}.", on(day)),
        Action::Held(day) => format!("This balance is on hold until {}.", on(day)),
        Action::Settled => "There is no balance owed.".to_owned(),
        // Every letter there is has gone out. What comes now is a decision and not another letter.
        Action::WriteOff | Action::Escalate => {
            "Every notice in the policy has been sent. Write it off or escalate it.".to_owned()
        }
    };
    Err(Problem::conflict(why_not))
}

/// The state does not change. What is on hold is still owed, and with a state of its own it would be
/// missing from the report where it is needed most.
async fn hold(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(said): MaybeBody<HoldStatement>,
) -> Result<Json<StatementAnswer>, Problem> {
    let statement = caller.hold::<Statement>(id).await?;
    if SETTLED.contains(&statement.status) {
        return Err(refused(&statement, "is not being chased"));
    }
    let on_hold = json!({ "holdUntil": said.until, "holdReason": said.reason });
    Ok(Json(caller.update(statement, &on_hold).await?.into()))
}

async fn write_off(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(said): MaybeBody<WriteOffStatement>,
) -> Result<Json<StatementAnswer>, Problem> {
    let statement = ready(caller, id, StatementStatus::WrittenOff).await?;
    let written_off = json!({ "status": StatementStatus::WrittenOff, "closedReason": said.reason });
    Ok(Json(caller.update(statement, &written_off).await?.into()))
}

/// 409, because of the state a statement is in.
fn refused(statement: &Statement, why: &str) -> Problem {
    let status = json!(statement.status);
    let status = status.as_str().unwrap_or_default();
    Problem::conflict(format!("A statement in {status} {why}."))
}

/// The states in which a patient is reminded: the first notice goes out about a statement that was
/// generated, and every later one about a statement that was sent. All others are outcomes.
pub(crate) const SCHEDULED: [StatementStatus; 2] =
    [StatementStatus::Generated, StatementStatus::Sent];

/// The states in which nothing is left to pay, whatever amount the statement still has.
const SETTLED: [StatementStatus; 3] = [
    StatementStatus::Paid,
    StatementStatus::Void,
    StatementStatus::WrittenOff,
];

/// How the practice chases what it is owed.
///
/// Every practice does it the same way so far. Once one can decide for itself, this is the only place
/// that has to know.
pub(crate) fn policy() -> DunningPolicy {
    DunningPolicy::default()
}

/// What has to be known about a statement to say what comes next.
///
/// A debt is as old as the patient has had the bill. While it waits to be sent, that is counted from the
/// day it was generated.
pub(crate) fn balance(statement: &Statement) -> BalanceState {
    BalanceState {
        balance_cents: statement.balance_cents.into(),
        notices_sent: statement.dunning_cycle.max(0).unsigned_abs(),
        last_notice_at: statement.last_notice_at.map(|at| *at),
        due_since: *statement.delivered_at.unwrap_or(statement.generated_at),
        held_until: statement.hold_until.map(|until| *until),
    }
}
