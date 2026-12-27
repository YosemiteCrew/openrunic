//! One statement: what the patient reads on it, sending it, and the two other things that can become of a balance.

use maud::{Html, html};
use openrunic_api_patients::patients::PatientAnswer;
use openrunic_api_payments::lines::StatementLineAnswer;
use openrunic_api_payments::path;
use openrunic_api_payments::statements::{HoldStatement, StatementAnswer, WriteOffStatement};
use openrunic_api_payments::worklist::{NextAction, WorklistEntry};
use openrunic_app_core::format::{self, Money};
use openrunic_app_core::{
    Answer, Change, Form, Link, Message, Mistakes, PostForm, Reply, Visit, field, name,
};
use openrunic_database::tables::financial::{StatementDelivery, StatementStatus};
use openrunic_i18n::{Language, say};
use openrunic_schema::{Day, Instant};
use openrunic_ui::{
    Button, ButtonVariant, Column, Control, Drawer, DrawerWidth, Icon, Input, InputKind, Modal,
    ModalWidth, Press, Table,
};
use openrunic_web_claims::shared::totals;
use serde::Serialize;
use uuid::Uuid;

use crate::accounts::{People, lines, outstanding};
use crate::receipt;
use crate::run::{delivery, is_due, send_next};
use crate::statements::{self, Balances, List, STATEMENTS, Step, stage, step, times_sent};

/// The id of the form around the drawer and the two questions.
/// How long the API lets a reason be.
const REASON: usize = 500;

const FORM: &str = "statement";

/// The sentence that says why something cannot be pressed.
const WHY_NOT: &str = "statement-why-not";

/// A statement, with everything that stands on it.
struct Sheet {
    statement: StatementAnswer,
    lines: Vec<StatementLineAnswer>,
    people: People,
}

impl Sheet {
    async fn read(visit: &Visit, id: Uuid) -> Answer<Self> {
        let subject = say!(visit.t, "billing.statementDrawer.subject");
        let statement: Answer<StatementAnswer> = visit.get(&path::statement(id)).await;
        let statement = statement.map_err(|failure| failure.about(subject))?;
        let lines = lines(visit, id)
            .await
            .map_err(|failure| failure.about(subject))?;
        let people = People::of(visit, [statement.patient_id]).await;
        Ok(Self {
            statement,
            lines,
            people,
        })
    }

    fn patient(&self) -> Option<&PatientAnswer> {
        self.people.get(self.statement.patient_id)
    }

    fn name(&self, t: Language) -> String {
        self.people.full(t, self.statement.patient_id)
    }

    fn money(&self, t: Language, cents: impl Into<i64>) -> Money<'_> {
        Money::new(t, cents.into(), &self.statement.currency)
    }

    fn balance(&self, t: Language) -> String {
        self.money(t, self.statement.balance_cents).text()
    }

    /// Nothing can be done any more about one that is paid, void or given up.
    const fn is_open(&self) -> bool {
        matches!(
            self.statement.status,
            StatementStatus::Draft | StatementStatus::Generated | StatementStatus::Sent
        )
    }

    /// Only somebody who has had the bill can have it forgiven. The API sees it the same way.
    fn can_be_written_off(&self) -> bool {
        self.statement.status == StatementStatus::Sent
    }

    /// Until when the practice does not chase it, and why.
    fn held(&self, visit: &Visit) -> Option<String> {
        let t = visit.t;
        let until = self.statement.hold_until;
        let until = until.filter(|until| **until > visit.now)?;
        Some(say!(
            t,
            "billing.statementDrawer.heldUntil",
            date = format::date(t, until.day()),
            reason = self.statement.hold_reason.as_deref().unwrap_or_default(),
        ))
    }

    /// When it was changed last. Whoever decides about it has seen it like this.
    fn seen(&self) -> String {
        self.statement.updated_at.to_string()
    }

    fn sum(&self, of: impl Fn(&StatementLineAnswer) -> i64) -> i64 {
        self.lines.iter().map(of).sum()
    }
}

pub(crate) async fn send(change: &Change<Balances>) -> Answer<Reply> {
    let (t, balances) = (change.t, &change.values);
    let Some(sheet) = about(change).await else {
        return change.ask(as_it_was(change).await?);
    };
    let Ok(list) = List::of(change, balances).await else {
        return change.ask(as_it_was(change).await?);
    };
    let mut mistakes = Mistakes::default();
    let entry = entry(&list, sheet.statement.id);
    if entry.is_some_and(is_due) {
        let via = delivery(&sheet.people, sheet.statement.patient_id);
        match send_next(change, sheet.statement.id, via).await {
            // It closes, because it would cover what the page has to say.
            Ok(statement) => {
                let message = went_out(t, balances, &sheet, &statement);
                return change.done(balances.address(None, None), message);
            }
            Err(refused) => mistakes = refused,
        }
    } else {
        // Somebody else has sent it in the meantime, or has put it on hold.
        mistakes.at("", why_not(t, &sheet, entry));
    }
    again(change, &mistakes).await
}

/// How it went out is what the API has recorded. One that goes by post is not with the patient before somebody has printed it,
/// so the message leads back to it.
fn went_out(
    t: Language,
    balances: &Balances,
    sheet: &Sheet,
    statement: &StatementAnswer,
) -> Message {
    let title = say!(t, "billing.statementDrawer.sent", name = sheet.name(t));
    if statement.delivered_via == Some(StatementDelivery::Portal) {
        return Message::done(title, say!(t, "billing.statementDrawer.sentPortal"));
    }
    Message {
        link: Some(Link {
            label: say!(t, "billing.statementDrawer.open").to_owned(),
            address: balances.address(Some(statement.id), None),
        }),
        ..Message::done(title, say!(t, "billing.statementDrawer.sentPrint"))
    }
}

fn wrong_with(t: Language, reason: &str) -> Option<String> {
    let missing = say!(t, "billing.statementDrawer.reasonMissing");
    receipt::wrong_with(t, reason, REASON, missing)
}

pub(crate) async fn hold(change: &Change<Balances>) -> Answer<Reply> {
    let (t, balances) = (change.t, &change.values);
    let Some(sheet) = about(change).await else {
        return change.ask(as_it_was(change).await?);
    };
    let mut mistakes = Mistakes::default();
    let today = Instant::from(change.now).day();
    let until = balances
        .until
        .trim()
        .parse::<Day>()
        .ok()
        .filter(|until| *until > today);
    if until.is_none() {
        mistakes.at(
            name!(balances.until),
            say!(t, "billing.statementDrawer.holdUntilMistake"),
        );
    }
    let reason = balances.reason.trim();
    if let Some(wrong) = wrong_with(t, reason) {
        mistakes.at(name!(balances.reason), wrong);
    }
    if let Some(until) = until.filter(|_| mistakes.is_empty()) {
        let said = HoldStatement {
            reason: reason.to_owned(),
            until: until.begins(),
        };
        let is_done = |statement: &StatementAnswer| {
            statement.hold_until == Some(said.until)
                && statement.hold_reason.as_deref() == Some(reason)
        };
        match decide(change, &sheet, path::hold_statement, &said, is_done).await {
            Ok(statement) => {
                let until = format::date(t, statement.hold_until.map(|until| until.day()));
                let title = say!(t, "billing.statementDrawer.holdDone", date = until);
                let says = say!(
                    t,
                    "billing.statementDrawer.holdDoneMessage",
                    name = sheet.name(t)
                );
                return change.done(balances.address(None, None), Message::done(title, says));
            }
            Err(refused) => mistakes = refused,
        }
    }
    again(change, &mistakes).await
}

pub(crate) async fn write_off(change: &Change<Balances>) -> Answer<Reply> {
    let (t, balances) = (change.t, &change.values);
    let Some(sheet) = about(change).await else {
        return change.ask(as_it_was(change).await?);
    };
    let mut mistakes = Mistakes::default();
    let reason = balances.reason.trim();
    if let Some(wrong) = wrong_with(t, reason) {
        mistakes.at(name!(balances.reason), wrong);
    } else {
        let said = WriteOffStatement {
            reason: reason.to_owned(),
        };
        let is_done = |statement: &StatementAnswer| {
            statement.status == StatementStatus::WrittenOff
                && statement.closed_reason.as_deref() == Some(reason)
        };
        match decide(change, &sheet, path::write_off_statement, &said, is_done).await {
            Ok(statement) => {
                let amount = Money::new(t, statement.balance_cents, &statement.currency).text();
                let title = say!(t, "billing.statementDrawer.writeOffDone", amount = amount);
                let says = say!(
                    t,
                    "billing.statementDrawer.writeOffDoneMessage",
                    name = sheet.name(t)
                );
                return change.done(balances.address(None, None), Message::done(title, says));
            }
            Err(refused) => mistakes = refused,
        }
    }
    again(change, &mistakes).await
}

/// Records what somebody has decided about a statement, unless it is no longer the one they have seen.
///
/// `is_done` says whether it is recorded already. Then somebody has pressed twice, or once more because no answer came.
async fn decide<T: Serialize + Sync>(
    change: &Change<Balances>,
    sheet: &Sheet,
    path: fn(Uuid) -> String,
    said: &T,
    is_done: impl Fn(&StatementAnswer) -> bool,
) -> Result<StatementAnswer, Mistakes> {
    if is_done(&sheet.statement) {
        return Ok(sheet.statement.clone());
    }
    if change.values.seen != sheet.seen() {
        let mut mistakes = Mistakes::default();
        mistakes.at("", say!(change.t, "billing.statementDrawer.changed"));
        return Err(mistakes);
    }
    change.post(&path(sheet.statement.id), said).await
}

/// The statement that somebody decides about. There is none while the API is away, and none that does not exist: the page
/// that is shown in its place says which of the two it is.
async fn about(change: &Change<Balances>) -> Option<Sheet> {
    let id = change.values.statement.unwrap_or_default();
    Sheet::read(change, id).await.ok()
}

/// The page with everything that was typed, when something it needs did not come. Nothing was recorded.
async fn as_it_was(change: &Change<Balances>) -> Answer {
    statements::page(change, &change.values, &Mistakes::default()).await
}

async fn again(change: &Change<Balances>, mistakes: &Mistakes) -> Answer<Reply> {
    let page = statements::page(change, &change.values, mistakes).await?;
    change.again(mistakes, page)
}

fn entry(list: &List, statement: Uuid) -> Option<&WorklistEntry> {
    list.every
        .iter()
        .find(|entry| entry.statement_id == statement)
}

/// Why nothing can be sent about it now.
fn why_not(t: Language, sheet: &Sheet, entry: Option<&WorklistEntry>) -> String {
    let Some(entry) = entry else {
        let why = match sheet.statement.status {
            StatementStatus::Draft => say!(t, "billing.statementDrawer.whyNot.draft"),
            _ if sheet.is_open() => say!(t, "billing.statementDrawer.whyNot.settled"),
            _ => say!(t, "billing.statementDrawer.whyNot.closed"),
        };
        return why.to_owned();
    };
    let day = format::date(t, entry.actionable_at.map(|at| at.day()));
    match entry.action {
        NextAction::Held => say!(t, "billing.statementDrawer.whyNot.held", date = day),
        NextAction::WriteOff => say!(t, "billing.statementDrawer.whyNot.writeOff").to_owned(),
        NextAction::Escalate => say!(t, "billing.statementDrawer.whyNot.escalate").to_owned(),
        NextAction::Settled => say!(t, "billing.statementDrawer.whyNot.settled").to_owned(),
        NextAction::Wait | NextAction::Notice => {
            say!(t, "billing.statementDrawer.whyNot.wait", date = day)
        }
    }
}

/// The statement, or what somebody is asked about it.
pub(crate) async fn dialog(
    visit: &Visit,
    balances: &Balances,
    list: &List,
    id: Uuid,
    mistakes: &Mistakes,
) -> Answer<Html> {
    let t = visit.t;
    let sheet = Sheet::read(visit, id).await;
    let mut balances = balances.clone();
    if let Ok(sheet) = &sheet {
        balances.seen = sheet.seen();
    }
    let balances = &balances;
    let form = Form::sent(balances, mistakes).named(FORM);
    let inside = match sheet {
        Err(failure) if failure.kind.is_a_no() => return Err(failure),
        // What was typed stands around the button then, so that trying again brings it back.
        Err(failure) => {
            let subject = say!(t, "billing.statementDrawer.subject");
            let again = form.part(visit, subject, Err(failure), |()| Html::default())?;
            html! { (Balances::typed(&form)) (again) }
        }
        Ok(sheet) => match balances.step {
            Step::AskHold if sheet.is_open() => hold_question(visit, balances, &sheet, &form),
            Step::AskWriteOff if sheet.can_be_written_off() => {
                write_off_question(t, balances, &sheet, &form)
            }
            _ => drawer(visit, balances, &sheet, entry(list, id), &form),
        },
    };
    Ok(html! { (PostForm::new(t, &form, STATEMENTS, html! { (balances.along(&form)) (inside) })) })
}

fn drawer(
    visit: &Visit,
    balances: &Balances,
    sheet: &Sheet,
    entry: Option<&WorklistEntry>,
    form: &Form<'_, Balances>,
) -> Html {
    let t = visit.t;
    let statement = &sheet.statement;
    let stage = stage(t, statement.status, statement.dunning_cycle).to_lowercase();
    let sent = t.number(times_sent(statement.status, statement.dunning_cycle));
    let insurance = sheet.sum(|line| line.insurance_paid_cents);
    let share = sheet.sum(|line| line.patient_share_cents);
    let sentence = say!(
        t,
        "billing.statementDrawer.sentence",
        insurance = sheet.money(t, insurance).text(),
        share = sheet.money(t, share).text(),
    );
    let owed = outstanding(&sheet.lines);
    let differs = say!(
        t,
        "billing.statementDrawer.differs",
        sum = sheet.money(t, owed).text(),
        balance = sheet.balance(t),
    );
    let back = balances.address(None, None);
    let close = if balances.fits_address() {
        Press::Open(&back)
    } else {
        step("close")
    };
    html! {
        (Drawer {
            title: &say!(t, "billing.statementDrawer.title", name = sheet.name(t)),
            description: Some(html! {
                @if let Some(patient) = sheet.patient() {
                    span class="or-mono" { (format::mrn(&patient.mrn)) } ", "
                }
                (say!(t, "billing.statementDrawer.subtitle", stage = stage, sent = sent))
            }),
            close: Some(Control { label: say!(t, "common.close"), press: close }),
            body: html! {
                div class="or-statement" {
                    (form.summary(t))
                    p class="or-body-lg or-statement__sentence" { (sentence) }
                    (visits(t, sheet))
                    (come_to(t, sheet))
                    @if owed != i64::from(statement.balance_cents) {
                        p class="or-small or-office" { (differs) }
                    }
                    (reaching(visit, sheet, entry))
                }
            },
            footer: Some(footer(t, balances, sheet, entry)),
            width: DrawerWidth::Record,
            ..Drawer::default()
        })
    }
}

fn visits(t: Language, sheet: &Sheet) -> Html {
    let money = |cents| html! { (sheet.money(t, cents)) };
    html! {
        (Table {
            caption: say!(t, "billing.statementDrawer.linesCaption"),
            rows: &sheet.lines,
            columns: &[
                Column {
                    header: say!(t, "billing.statementDrawer.ledger.visit"),
                    cell: &|line| html! { (format::date(t, line.service_date)) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.statementDrawer.ledger.description"),
                    cell: &|line| html! { (line.services.join(", ")) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.statementDrawer.ledger.charges"),
                    numeric: true,
                    cell: &|line| money(line.charged_cents),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.statementDrawer.ledger.insurancePaid"),
                    numeric: true,
                    cell: &|line| money(line.insurance_paid_cents),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.statementDrawer.ledger.adjustments"),
                    numeric: true,
                    cell: &|line| money(line.adjusted_cents),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.statementDrawer.ledger.outstanding"),
                    numeric: true,
                    cell: &|line| money(line.patient_share_cents),
                    ..Column::default()
                },
            ],
            ..Table::default()
        })
    }
}

fn come_to(t: Language, sheet: &Sheet) -> Html {
    let mut sums = vec![
        (
            say!(t, "billing.statementDrawer.totals.charges"),
            sheet.money(t, sheet.sum(|line| line.charged_cents)),
        ),
        (
            say!(t, "billing.statementDrawer.totals.insurancePaid"),
            sheet.money(t, sheet.sum(|line| line.insurance_paid_cents)),
        ),
    ];
    let paid = sheet.sum(|line| line.patient_paid_cents);
    if paid != 0 {
        sums.push((
            say!(t, "billing.statementDrawer.totals.patientPaid"),
            sheet.money(t, paid),
        ));
    }
    let due = Money {
        is_total: true,
        ..sheet.money(t, sheet.statement.balance_cents)
    };
    sums.push((say!(t, "billing.statementDrawer.totals.balanceDue"), due));
    totals(&sums)
}

/// How the patient gets it, and when they last did.
fn reaching(visit: &Visit, sheet: &Sheet, entry: Option<&WorklistEntry>) -> Html {
    let t = visit.t;
    let statement = &sheet.statement;
    let patient = sheet.patient();
    let mobile = patient.and_then(|patient| patient.telecom.phone_mobile.clone());
    let portal = if delivery(&sheet.people, statement.patient_id) == StatementDelivery::Portal {
        say!(t, "billing.statementDrawer.portalOn")
    } else {
        say!(t, "billing.statementDrawer.portalOff")
    };
    let last = statement.last_notice_at.max(statement.delivered_at);
    let next = entry.and_then(|entry| match entry.action {
        NextAction::Notice => Some(say!(t, "billing.statementDrawer.nextDue").to_owned()),
        NextAction::Wait => Some(format::date(t, entry.actionable_at.map(|at| at.day()))),
        NextAction::WriteOff | NextAction::Escalate => {
            Some(say!(t, "billing.statementDrawer.nextNone").to_owned())
        }
        NextAction::Held | NextAction::Settled => None,
    });
    html! {
        section class="or-office" aria-labelledby="statement-reaching" {
            h3 id="statement-reaching" class="or-h3" { (say!(t, "billing.statementDrawer.reaching")) }
            ul class="or-fact-list" {
                (fact(
                    say!(t, "billing.statementDrawer.mobile"),
                    mobile.as_deref().unwrap_or(say!(t, "common.notRecorded")),
                ))
                (fact(say!(t, "billing.statementDrawer.portal"), portal))
                (fact(
                    say!(t, "billing.statementDrawer.lastStatement"),
                    &last.map_or_else(
                        || say!(t, "billing.statementDrawer.noneSent").to_owned(),
                        |last| format::date(t, last.day()),
                    ),
                ))
                @if let Some(next) = next { (fact(say!(t, "billing.statementDrawer.next"), &next)) }
                (on_hold(visit, sheet))
            }
        }
    }
}

fn fact(term: &str, says: &str) -> Html {
    html! { li { span class="or-fact-list__term" { (term) } " " span { (says) } } }
}

/// The hold there is. Whoever puts a balance on hold again replaces it, so they see it then too.
fn on_hold(visit: &Visit, sheet: &Sheet) -> Html {
    html! {
        @if let Some(held) = sheet.held(visit) {
            (fact(say!(visit.t, "billing.statementDrawer.held"), &held))
        }
    }
}

fn footer(t: Language, balances: &Balances, sheet: &Sheet, entry: Option<&WorklistEntry>) -> Html {
    let id = Some(sheet.statement.id);
    let question = |ask, value, label, icon| {
        let there = balances.address(id, Some(ask));
        let press = if balances.fits_address() {
            Press::Open(&there)
        } else {
            step(value)
        };
        html! {
            (Button { label, icon: Some(icon), variant: ButtonVariant::Ghost, press, ..Button::default() })
        }
    };
    let can_send = entry.is_some_and(is_due);
    html! {
        @if !can_send { p id=(WHY_NOT) class="or-caption" { (why_not(t, sheet, entry)) } }
        @if sheet.is_open() {
            (question(Step::AskHold, "ask-hold", say!(t, "billing.statementDrawer.hold"), Icon::CalendarClock))
        }
        @if sheet.can_be_written_off() {
            (question(
                Step::AskWriteOff,
                "ask-write-off",
                say!(t, "billing.statementDrawer.writeOff"),
                Icon::Eraser,
            ))
        }
        (Button {
            label: say!(t, "billing.statementDrawer.print"),
            icon: Some(Icon::Printer),
            variant: ButtonVariant::Secondary,
            press: Press::Print,
            ..Button::default()
        })
        (Button {
            label: say!(t, "billing.statementDrawer.send"),
            icon: Some(Icon::Mail),
            press: step("send"),
            disabled: !can_send,
            described_by: if can_send { "" } else { WHY_NOT },
            ..Button::default()
        })
    }
}

fn hold_question(
    visit: &Visit,
    balances: &Balances,
    sheet: &Sheet,
    form: &Form<'_, Balances>,
) -> Html {
    let t = visit.t;
    let question = Question {
        title: say!(t, "billing.statementDrawer.holdTitle"),
        body: say!(t, "billing.statementDrawer.holdBody"),
        fields: html! {
            @if sheet.held(visit).is_some() {
                ul class="or-fact-list" { (on_hold(visit, sheet)) }
            }
            (Input {
                kind: InputKind::Date,
                required: true,
                autofocus: true,
                ..field!(form.until).input(say!(t, "billing.statementDrawer.holdUntil"))
            })
            (Input { required: true, ..field!(form.reason).input(say!(t, "billing.statementDrawer.holdReason")) })
        },
        label: say!(t, "billing.statementDrawer.hold"),
        confirms: "hold",
        variant: ButtonVariant::Primary,
    };
    question.draw(t, balances, sheet, form)
}

fn write_off_question(
    t: Language,
    balances: &Balances,
    sheet: &Sheet,
    form: &Form<'_, Balances>,
) -> Html {
    let question = Question {
        title: say!(t, "billing.statementDrawer.writeOffTitle"),
        body: &say!(
            t,
            "billing.statementDrawer.writeOffBody",
            name = sheet.name(t),
            amount = sheet.balance(t),
        ),
        fields: html! {
            (Input {
                required: true,
                autofocus: true,
                ..field!(form.reason).input(say!(t, "billing.statementDrawer.writeOffReason"))
            })
        },
        label: say!(t, "billing.statementDrawer.writeOff"),
        confirms: "write-off",
        variant: ButtonVariant::Danger,
    };
    question.draw(t, balances, sheet, form)
}

/// What somebody is asked before something is recorded.
struct Question<'a> {
    title: &'a str,
    body: &'a str,
    fields: Html,
    label: &'a str,
    /// The step that is taken with it.
    confirms: &'static str,
    variant: ButtonVariant,
}

impl Question<'_> {
    /// Whoever does not go through with it is back at the statement.
    fn draw(
        self,
        t: Language,
        balances: &Balances,
        sheet: &Sheet,
        form: &Form<'_, Balances>,
    ) -> Html {
        let there = balances.address(Some(sheet.statement.id), None);
        let back = || {
            if balances.fits_address() {
                Press::Open(&there)
            } else {
                step("look")
            }
        };
        html! {
            // Enter in a field presses the first button of its form, and that must not be one that goes back.
            button type="submit" name="step" value=(self.confirms) hidden {}
            (field!(form.seen).hidden())
            (Modal {
                alert: true,
                width: ModalWidth::Decision,
                title: self.title,
                description: self.body,
                body: Some(html! { div class="or-question" { (form.summary(t)) (self.fields) } }),
                close: Some(Control { label: say!(t, "common.close"), press: back() }),
                footer: Some(html! {
                    (Button {
                        label: say!(t, "billing.statementDrawer.cancel"),
                        variant: ButtonVariant::Secondary,
                        press: back(),
                        closes: true,
                        ..Button::default()
                    })
                    (Button { label: self.label, variant: self.variant, press: step(self.confirms), ..Button::default() })
                }),
                ..Modal::default()
            })
        }
    }
}
