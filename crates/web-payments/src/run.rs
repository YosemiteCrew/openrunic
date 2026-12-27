//! A run: the next notice for several accounts at once.

use maud::{Html, html};
use openrunic_api_payments::path;
use openrunic_api_payments::statements::{SendNotice, StatementAnswer};
use openrunic_api_payments::worklist::{NextAction, WorklistEntry};
use openrunic_app_core::format::Money;
use openrunic_app_core::{Answer, Change, Form, Message, Mistakes, PostForm, Reply, Visit};
use openrunic_database::tables::financial::{StatementDelivery, StatementStatus};
use openrunic_i18n::{Language, counted, say};
use openrunic_ui::{
    Badge, Button, ButtonVariant, Column, Control, Drawer, DrawerWidth, Icon, Table,
};
use openrunic_web_claims::shared::{beside, owed};
use uuid::Uuid;

use crate::accounts::{People, worklist};
use crate::statements::{self, Balances, List, STATEMENTS, Step, age, stage, step};

/// The id of the form around the drawer.
const RUN: &str = "run";

/// Whether something is to be sent about a balance now. The API has the last word, and refuses what is not due.
pub(crate) fn is_due(entry: &WorklistEntry) -> bool {
    entry.action == NextAction::Notice
}

/// Records that the next notice went out, and the first one is the statement itself. Nothing here sends a letter: a statement is in
/// the patient portal, or somebody prints it.
///
/// The API can also send a statement that is no notice. After that the first notice is due at once, so whoever presses twice
/// would have somebody chased twice on one day.
pub(crate) async fn send_next(
    change: &Change<Balances>,
    statement: Uuid,
    delivered_via: StatementDelivery,
) -> Result<StatementAnswer, Mistakes> {
    let said = SendNotice {
        delivered_via,
        balance_cents: None,
    };
    change.post(&path::send_notice(statement), &said).await
}

/// How a statement reaches somebody.
pub(crate) fn delivery(people: &People, patient: Uuid) -> StatementDelivery {
    let patient = people.get(patient);
    if patient.is_some_and(|patient| patient.portal_enabled) {
        StatementDelivery::Portal
    } else {
        StatementDelivery::Print
    }
}

/// The ticked accounts for which something is due, and how many there are for which nothing is.
pub(crate) struct Batch {
    due: Vec<WorklistEntry>,
    left_out: usize,
    people: People,
}

impl Batch {
    pub(crate) async fn of(visit: &Visit, balances: &Balances, list: &List) -> Self {
        let ticked: Vec<_> = list.ticked(balances).collect();
        let all = ticked.len();
        let due = ticked.into_iter().filter(|entry| is_due(entry)).cloned();
        let due: Vec<_> = due.collect();
        let people = People::of(visit, due.iter().map(|entry| entry.patient_id)).await;
        Self {
            left_out: all - due.len(),
            due,
            people,
        }
    }

    /// Those that are no longer where they were.
    fn gone(&self, now: &[WorklistEntry]) -> Vec<String> {
        let is_the_same = |before: &WorklistEntry, now: &WorklistEntry| {
            (now.statement_id, now.status, now.notices_sent)
                == (before.statement_id, before.status, before.notices_sent)
        };
        let is_gone = |before: &&WorklistEntry| !now.iter().any(|now| is_the_same(before, now));
        let gone = self.due.iter().filter(is_gone);
        gone.map(|entry| entry.statement_id.to_string()).collect()
    }
}

pub(crate) async fn send(change: &Change<Balances>) -> Answer<Reply> {
    let t = change.t;
    let mut balances = change.values.clone();
    balances.step = Step::Look;
    let mut mistakes = Mistakes::default();
    // Without the list nobody knows what is due. The page says that it did not come, and nothing is sent.
    let Ok(list) = List::of(change, &balances).await else {
        return change.ask(statements::page(change, &change.values, &mistakes).await?);
    };
    let batch = Batch::of(change, &balances, &list).await;
    if batch.due.is_empty() {
        mistakes.at("", say!(t, "billing.statementDrawer.runNothing"));
        return change.again(
            &mistakes,
            statements::page(change, &balances, &mistakes).await?,
        );
    }
    let mut refused = None;
    for entry in &batch.due {
        let via = delivery(&batch.people, entry.patient_id);
        if let Err(mistakes) = send_next(change, entry.statement_id, via).await {
            refused.get_or_insert(mistakes);
        }
    }
    let all = batch.due.len();
    if let Some(refused) = refused {
        mistakes = refused;
        // An answer that got lost does not say what became of it, but the list does.
        let now = worklist(change).await;
        let gone = now.map_or_else(|_| Vec::new(), |now| batch.gone(&now));
        if gone.len() < all {
            if !gone.is_empty() {
                mistakes = Mistakes::default();
                mistakes.at("", went_wrong(t, gone.len(), all - gone.len()));
            }
            balances.chosen.retain(|tick| !gone.contains(tick));
            return change.again(
                &mistakes,
                statements::page(change, &balances, &mistakes).await?,
            );
        }
    }
    let message = Message::done(
        sent(t, all),
        say!(t, "billing.statements.toast.sentMessage"),
    );
    change.done(balances.address(None, None), message)
}

fn sent(t: Language, count: usize) -> String {
    counted!(
        t,
        "billing.statements.toast.sent.one",
        "billing.statements.toast.sent.other",
        count
    )
}

/// How many went out and how many did not, because both have happened.
fn went_wrong(t: Language, went: usize, left: usize) -> String {
    let left = counted!(
        t,
        "billing.statements.toast.notSent.one",
        "billing.statements.toast.notSent.other",
        left
    );
    format!(
        "{}. {left}. {}",
        sent(t, went),
        say!(t, "billing.statements.toast.notSentMessage")
    )
}

/// What a run would do, before it does it.
pub(crate) fn drawer(t: Language, balances: &Balances, batch: &Batch) -> Html {
    let form = Form::new(balances).named(RUN);
    let count = batch.due.len();
    let total = beside(&owed(t, &batch.due));
    let comes_to = counted!(
        t,
        "billing.statementDrawer.runSubtitle.one",
        "billing.statementDrawer.runSubtitle.other",
        count,
        total = total
    );
    let send = counted!(
        t,
        "billing.statementDrawer.sendCount.one",
        "billing.statementDrawer.sendCount.other",
        count
    );
    let left_out = counted!(
        t,
        "billing.statementDrawer.runLeftOut.one",
        "billing.statementDrawer.runLeftOut.other",
        batch.left_out
    );
    let is_due = count > 0;
    let drawer = Drawer {
        title: say!(t, "billing.statementDrawer.runTitle"),
        description: Some(html! { (comes_to) }),
        close: Some(Control {
            label: say!(t, "common.close"),
            press: step("close"),
        }),
        body: html! {
            div class="or-statement" {
                @if is_due {
                    p class="or-body" { (say!(t, "billing.statementDrawer.runBody")) }
                    (accounts(t, batch))
                    @if batch.left_out > 0 { p class="or-small" { (left_out) } }
                } @else {
                    p class="or-body" { (say!(t, "billing.statementDrawer.runNothing")) }
                }
            }
        },
        footer: Some(html! {
            (Button {
                label: say!(t, "billing.statementDrawer.cancel"),
                variant: ButtonVariant::Ghost,
                press: step("close"),
                closes: true,
                ..Button::default()
            })
            @if is_due {
                (Button {
                    label: &send,
                    icon: Some(Icon::Mail),
                    press: step("run"),
                    ..Button::default()
                })
            }
        }),
        width: DrawerWidth::Record,
        ..Drawer::default()
    };
    html! { (PostForm::new(t, &form, STATEMENTS, html! { (balances.along(&form)) (drawer) })) }
}

fn accounts(t: Language, batch: &Batch) -> Html {
    html! {
        (Table {
            caption: say!(t, "billing.statementDrawer.runCaption"),
            rows: &batch.due,
            columns: &[
                Column {
                    header: say!(t, "billing.statementDrawer.run.patient"),
                    cell: &|entry| html! { (batch.people.listing(t, entry.patient_id)) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.statementDrawer.run.balance"),
                    numeric: true,
                    cell: &|entry| html! { (Money::new(t, entry.balance_cents, &entry.currency)) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.statementDrawer.run.bucket"),
                    cell: &|entry| age(t, entry),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.statementDrawer.run.escalation"),
                    cell: &|entry| escalation(t, entry),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.statementDrawer.run.delivery"),
                    cell: &|entry| html! { (reaches(t, delivery(&batch.people, entry.patient_id))) },
                    ..Column::default()
                },
            ],
            ..Table::default()
        })
    }
}

fn reaches(t: Language, via: StatementDelivery) -> &'static str {
    match via {
        StatementDelivery::Portal => say!(t, "billing.statementDrawer.delivery.portal"),
        _ => say!(t, "billing.statementDrawer.delivery.print"),
    }
}

/// From which stage to which a balance goes.
fn escalation(t: Language, entry: &WorklistEntry) -> Html {
    let next = stage(t, StatementStatus::Sent, entry.notices_sent + 1);
    html! {
        span class="or-escalation" {
            span { (stage(t, entry.status, entry.notices_sent)) }
            span class="or-caption" { (say!(t, "billing.statementDrawer.escalatesTo")) }
            (Badge { label: next, ..Badge::default() })
        }
    }
}
