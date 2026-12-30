//! One payment: its receipt, and taking it back.

use maud::{Html, html};
use openrunic_api_core::{Flag, Page as Rows, PaymentAnswer};
use openrunic_api_payments::path;
use openrunic_api_payments::payments::{
    AllocationAnswer, AllocationQuery, PaidService, PaymentMove,
};
use openrunic_api_platform::path::user;
use openrunic_api_platform::users::UserAnswer;
use openrunic_app_core::format::{self, BelowZero, Money};
use openrunic_app_core::{
    Answer, Change, Closed, Form, Id, Message, Mistakes, PostForm, Reply, Visit, address, closed,
    field, name,
};
use openrunic_database::tables::financial::{PaymentMethod, PaymentStatus};
use openrunic_i18n::{Language, say};
use openrunic_schema::Day;
use openrunic_ui::{
    Badge, BadgeTone, Button, ButtonVariant, Column, Control, Drawer, DrawerWidth, Icon, Modal,
    ModalWidth, Press, Table,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::accounts::People;
use crate::desk::{self, PAYMENTS, Shown};

/// The two ways to take a payment back. Each is a word in the address, and a question.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Undo {
    /// The money never came.
    Void,
    /// The money went back.
    Refund,
}

impl Undo {
    fn path(self, payment: Uuid) -> String {
        match self {
            Self::Void => path::void_payment(payment),
            Self::Refund => path::refund_payment(payment),
        }
    }

    /// Where the question is sent to.
    fn action(self, payment: Uuid) -> String {
        match self {
            Self::Void => format!("{PAYMENTS}/{payment}/void"),
            Self::Refund => format!("{PAYMENTS}/{payment}/refund"),
        }
    }

    /// What becomes of the payment.
    const fn status(self) -> PaymentStatus {
        match self {
            Self::Void => PaymentStatus::Voided,
            Self::Refund => PaymentStatus::Refunded,
        }
    }
}

/// Why a payment is taken back.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Why {
    /// Who is at the desk meanwhile. It need not be whose payment it is.
    account: Option<Uuid>,
    /// How the next payment is paid.
    method: Option<PaymentMethod>,
    note: String,
}

impl Why {
    /// What stands behind the question.
    fn behind(&self) -> Shown {
        Shown {
            account: self.account,
            method: self.method,
            ..Shown::default()
        }
    }
}

/// The number that a receipt has on it.
///
/// It is the end of the identifier of the payment, so it is always the same and needs no place of its own. Two payments share
/// one hardly ever, and the name and the time are on the receipt as well. A payment that already had such a number when it came
/// to openrunic keeps it, because the patient has it on paper.
pub(crate) fn number(payment: &PaymentAnswer) -> String {
    if let Some(own) = payment
        .reference
        .as_deref()
        .filter(|reference| is_receipt(reference))
    {
        return own.to_owned();
    }
    let id = payment.id.simple().to_string().to_uppercase();
    let end: String = id.chars().skip(24).collect();
    format!("RCP-{end}")
}

fn is_receipt(reference: &str) -> bool {
    reference.starts_with("RCP-")
}

/// How it was paid, in a word. Two kinds of bank transfer have the same one.
pub(crate) fn way(t: Language, method: PaymentMethod) -> &'static str {
    match method {
        PaymentMethod::Card => say!(t, "billing.payments.method.card"),
        PaymentMethod::Cash => say!(t, "billing.payments.method.cash"),
        PaymentMethod::Check => say!(t, "billing.payments.method.check"),
        PaymentMethod::Ach | PaymentMethod::Eft => say!(t, "billing.payments.method.transfer"),
        PaymentMethod::Other => say!(t, "billing.payments.method.other"),
    }
}

/// How it was paid, with the number of the check when there is one.
pub(crate) fn method(t: Language, payment: &PaymentAnswer) -> String {
    let number = payment.reference.as_deref();
    match number.filter(|number| !is_receipt(number)) {
        Some(number) if payment.method == PaymentMethod::Check => {
            say!(t, "billing.payments.checkReference", reference = number)
        }
        _ => way(t, payment.method).to_owned(),
    }
}

/// Whether what it paid is owed again.
pub(crate) const fn is_undone(payment: &PaymentAnswer) -> bool {
    matches!(
        payment.status,
        PaymentStatus::Voided | PaymentStatus::Refunded
    )
}

/// What became of a payment. A payment service also records what has not come yet and what never did.
pub(crate) fn state(t: Language, payment: &PaymentAnswer) -> (BadgeTone, &'static str) {
    match payment.status {
        PaymentStatus::Posted => (BadgeTone::Success, say!(t, "billing.receipt.captured")),
        PaymentStatus::Pending => (BadgeTone::Neutral, say!(t, "billing.receipt.pending")),
        PaymentStatus::Failed => (BadgeTone::Danger, say!(t, "billing.receipt.failed")),
        PaymentStatus::Refunded | PaymentStatus::Voided => {
            (BadgeTone::Danger, say!(t, "billing.receipt.reversed"))
        }
    }
}

pub(crate) fn amount<'a>(t: Language, payment: &'a PaymentAnswer) -> Money<'a> {
    or_refund(Money::new(t, payment.amount_cents, &payment.currency))
}

/// The same, where less than nothing is money that was given back.
const fn or_refund(amount: Money<'_>) -> Money<'_> {
    Money {
        below_zero: BelowZero::Refund,
        ..amount
    }
}

pub(crate) async fn void(Id(id): Id<Uuid>, change: Change<Why>) -> Answer<Reply> {
    undo(change, id, Undo::Void).await
}

pub(crate) async fn refund(Id(id): Id<Uuid>, change: Change<Why>) -> Answer<Reply> {
    undo(change, id, Undo::Refund).await
}

/// How long the API lets the note of a payment be.
const NOTE: usize = 256;

/// The least room there is for a reason in it.
const REASON: usize = 100;

/// What is wrong with a reason: there is none, or it is longer than the room for it.
pub(crate) fn wrong_with(t: Language, reason: &str, room: usize, missing: &str) -> Option<String> {
    if reason.is_empty() {
        return Some(missing.to_owned());
    }
    let is_too_long = reason.chars().count() > room;
    is_too_long.then(|| say!(t, "billing.reasonTooLong", count = room.to_string()))
}

async fn undo(change: Change<Why>, id: Uuid, undo: Undo) -> Answer<Reply> {
    let (t, behind) = (change.t, change.values.behind());
    let receipt = match Receipt::read(&change, id).await {
        Err(failure) if !failure.kind.is_a_no() => {
            // The reason is nowhere else. It stands around the button, so that trying again sends it once more.
            let none = Mistakes::default();
            let form = change.form(&none).named(FORM);
            let subject = say!(t, "billing.receipt.subject");
            let again = form.part(&change, subject, Err(failure), |()| Html::default())?;
            let kept = html! {
                (field!(form.account).hidden())
                (field!(form.method).hidden())
                (field!(form.note).hidden())
                (again)
            };
            let kept = html! { (PostForm::new(t, &form, &undo.action(id), kept)) };
            return change.ask(desk::around(&change, behind, kept).await?);
        }
        receipt => receipt?,
    };
    let why = change.values.note.trim();
    let note = receipt.noted(why);
    // What the note said before takes some of the room.
    let room = (NOTE + why.chars().count()).saturating_sub(note.chars().count());
    let mut mistakes = Mistakes::default();
    if let Some(wrong) = wrong_with(t, why, room, say!(t, "billing.receipt.reasonMissing")) {
        mistakes.at(name!(change.values.note), wrong);
    } else {
        let said = PaymentMove {
            note: Some(note),
            settles: Some(true),
        };
        let undone = match change.post(&undo.path(id), &said).await {
            // Somebody may have pressed twice, or once more because no answer came. Then it is done already.
            Err(refused) => {
                let there: Answer<PaymentAnswer> = change.get(&path::payment(id)).await;
                let is_done = |payment: &PaymentAnswer| {
                    let note = payment.note.as_deref().unwrap_or_default();
                    payment.status == undo.status() && note.ends_with(why)
                };
                there.ok().filter(is_done).ok_or(refused)
            }
            undone => undone,
        };
        match undone {
            Ok(payment) => {
                let amount = amount(t, &payment).text();
                let title = match undo {
                    Undo::Void => say!(t, "billing.receipt.voided", amount = amount),
                    Undo::Refund => say!(t, "billing.receipt.refunded", amount = amount),
                };
                let says = say!(t, "billing.receipt.undone", name = receipt.name(t));
                // The receipt closes, because it would cover what the page has to say. Behind it is who owes it again.
                let shown = Shown {
                    account: payment.patient_id,
                    ..behind
                };
                return change.done(address(PAYMENTS, &shown), Message::done(title, says));
            }
            Err(refused) => mistakes = refused,
        }
    }
    let form = change.form(&mistakes).named(FORM);
    let question = question(t, &receipt, undo, &form);
    let page = desk::around(&change, behind, question).await?;
    change.again(&mistakes, page)
}

const FORM: &str = "undo";

/// A payment, and everything its receipt says.
struct Receipt {
    payment: PaymentAnswer,
    parts: Vec<AllocationAnswer>,
    /// How many more parts it has, in accounts that are closed to whoever is looking.
    closed: u64,
    people: People,
    /// Who took it. There is no name when somebody else than a person did, or when the person is out of reach.
    by: Option<String>,
}

/// What one visit got of a payment, or what the payment took back for it.
#[derive(Default)]
struct Paid {
    visit: Option<Uuid>,
    day: Option<Day>,
    /// What was done, and each of it once. Several parts can be for the same one, and two of them can be called the same.
    services: Vec<PaidService>,
    cents: i64,
}

impl Receipt {
    async fn read(visit: &Visit, id: Uuid) -> Answer<Self> {
        let subject = say!(visit.t, "billing.receipt.subject");
        let payment: Answer<PaymentAnswer> = visit.get(&path::payment(id)).await;
        let payment = payment.map_err(|failure| failure.about(subject))?;
        let open = AllocationQuery {
            leave_out_closed: Some(Flag::True),
        };
        let parts: Answer<Rows<AllocationAnswer>> = visit.find(&path::allocations(id), &open).await;
        let parts = parts.map_err(|failure| failure.about(subject))?;
        let (parts, closed) = (parts.data, parts.left_out.unwrap_or_default());
        let people = People::of(visit, payment.patient_id).await;
        let by = match payment.posted_by_id {
            Some(id) => visit.get::<UserAnswer>(&user(id)).await.ok(),
            None => None,
        };
        let by = by.map(|by| format!("{} {}", by.given_name, by.family_name));
        Ok(Self {
            payment,
            parts,
            closed,
            people,
            by,
        })
    }

    fn name(&self, t: Language) -> String {
        let payer = self.payment.patient_id.unwrap_or_default();
        self.people.full(t, payer)
    }

    /// The reason beside whatever was noted before, because the API has room for one note. A long note from before is cut.
    /// It would leave no room for a reason, and nobody could take the payment back.
    fn noted(&self, why: &str) -> String {
        let before = self.payment.note.as_deref().unwrap_or_default();
        let before = before.trim_end_matches(['.', ' ']);
        // The end of it and the space behind it need two.
        let room = NOTE - REASON - 2;
        if before.is_empty() {
            why.to_owned()
        } else if before.chars().count() > room {
            let cut: String = before.chars().take(room).collect();
            format!("{cut}… {why}")
        } else {
            format!("{before}. {why}")
        }
    }

    /// What each visit got, from the oldest to the newest. A payment for one thing can take something back for another, and
    /// money that was given back is a payment that does nothing else. What was taken back has a line of its own, so all of them
    /// together come to what was applied.
    fn paid(&self) -> Vec<Paid> {
        let mut paid: Vec<Paid> = Vec::new();
        for part in self.own_parts() {
            let goes_back = part.amount_cents.is_negative();
            let same = |known: &&mut Paid| {
                known.visit.is_some()
                    && known.visit == part.encounter_id
                    && known.cents.is_negative() == goes_back
            };
            if let Some(known) = paid.iter_mut().find(same) {
                known.is_also_for(part);
                // A visit can go on for several days, and it is the first of those that were paid for.
                known.day = known.day.into_iter().chain(part.service_date).min();
            } else {
                let mut new = Paid {
                    visit: part.encounter_id,
                    day: part.service_date,
                    ..Paid::default()
                };
                new.is_also_for(part);
                paid.push(new);
            }
        }
        paid.sort_by_key(|paid| paid.day);
        paid
    }

    /// The parts of the payment itself, from the first to the last. When one is taken back, an opposite of each part is written
    /// after them, and those are not what it paid. Release 0.5.0 wrote none, so they are left out only when they are there.
    fn own_parts(&self) -> Vec<&AllocationAnswer> {
        let mut parts: Vec<_> = self.parts.iter().collect();
        parts.sort_by_key(|part| part.created_at);
        let half = parts.len() / 2;
        let told = |parts: &[&AllocationAnswer], sign: i64| {
            let told = parts.iter().map(|part| {
                let of = (part.claim_id, part.claim_line_id, part.charge_item_id);
                (of, sign * i64::from(part.amount_cents))
            });
            let mut told: Vec<_> = told.collect();
            told.sort_unstable();
            told
        };
        let undone = [Undo::Void, Undo::Refund].map(Undo::status);
        let is_undone = undone.contains(&self.payment.status);
        let (own, after) = parts.split_at(half);
        if is_undone && told(own, -1) == told(after, 1) {
            parts.truncate(half);
        }
        parts
    }
}

impl Paid {
    fn is_also_for(&mut self, part: &AllocationAnswer) {
        self.cents += i64::from(part.amount_cents);
        for service in &part.services {
            if !self.services.contains(service) {
                self.services.push(service.clone());
            }
        }
    }

    fn names(&self) -> String {
        let names = self.services.iter().map(|service| service.display.as_str());
        names.collect::<Vec<_>>().join(", ")
    }
}

/// The receipt, or the question that is asked before it is taken back.
pub(crate) async fn dialog(
    visit: &Visit,
    id: Uuid,
    shown: Shown,
    close: Option<Press<'_>>,
) -> Answer<Html> {
    let receipt = Receipt::read(visit, id).await?;
    let can = shown
        .ask
        .filter(|_| receipt.payment.status == PaymentStatus::Posted);
    Ok(can.map_or_else(
        || drawer(visit.t, &receipt, shown, close),
        |undo| {
            let why = Why {
                account: shown.account,
                method: shown.method,
                note: String::new(),
            };
            question(visit.t, &receipt, undo, &Form::new(&why).named(FORM))
        },
    ))
}

fn drawer(t: Language, receipt: &Receipt, shown: Shown, close: Option<Press<'_>>) -> Html {
    let payment = &receipt.payment;
    let (tone, status) = state(t, payment);
    let taken = format::moment(t, *payment.received_at);
    let taken = receipt.by.as_ref().map_or_else(
        || taken.clone(),
        |by| say!(t, "billing.receipt.takenAtBy", at = taken, by = by),
    );
    let mrn = payment.patient_id.and_then(|id| receipt.people.get(id));
    let total = Money {
        is_total: true,
        ..amount(t, payment)
    };
    let body = html! {
        div class="or-receipt" {
            dl class="or-totals" {
                div class="or-totals__row" { dt { (say!(t, "billing.receipt.amount")) } dd { (total) } }
                div class="or-totals__row" { dt { (say!(t, "billing.receipt.method")) } dd { (method(t, payment)) } }
                div class="or-totals__row" { dt { (say!(t, "billing.receipt.taken")) } dd { (taken) } }
                @if let Some(note) = &payment.note {
                    div class="or-totals__row or-office" {
                        dt { (say!(t, "billing.receipt.note")) }
                        dd { (note) }
                    }
                }
            }
            (Badge { label: status, tone, ..Badge::default() })
            (what_it_paid(t, receipt))
        }
    };
    let undo = |undo, label, icon| {
        let there = Shown {
            receipt: Some(payment.id),
            ask: Some(undo),
            ..shown
        };
        html! {
            (Button {
                label,
                icon: Some(icon),
                variant: ButtonVariant::Ghost,
                press: Press::Open(&address(PAYMENTS, &there)),
                ..Button::default()
            })
        }
    };
    let closed = Shown {
        receipt: None,
        ask: None,
        ..shown
    };
    html! {
        (Drawer {
            title: &say!(t, "billing.receipt.title", number = number(payment)),
            description: Some(html! {
                (receipt.name(t)) " "
                @if let Some(patient) = mrn { span class="or-mono" { (format::mrn(&patient.mrn)) } }
            }),
            body,
            footer: Some(html! {
                @if payment.status == PaymentStatus::Posted {
                    (undo(Undo::Void, say!(t, "billing.receipt.void"), Icon::Ban))
                    (undo(Undo::Refund, say!(t, "billing.receipt.refund"), Icon::RotateCcw))
                }
                (Button {
                    label: say!(t, "billing.receipt.print"),
                    icon: Some(Icon::Printer),
                    variant: ButtonVariant::Secondary,
                    press: Press::Print,
                    ..Button::default()
                })
            }),
            close: Some(Control { label: say!(t, "common.close"), press: close.unwrap_or(Press::Open(&address(PAYMENTS, &closed))) }),
            width: DrawerWidth::Record,
            ..Drawer::default()
        })
    }
}

fn what_it_paid(t: Language, receipt: &Receipt) -> Html {
    let paid = receipt.paid();
    let not_shown = closed(t, Closed::Accounts, receipt.closed);
    if paid.is_empty() {
        let is_nothing = receipt.closed == 0;
        return html! {
            @if is_nothing { p class="or-body" { (say!(t, "billing.receipt.nothingPaid")) } }
            (not_shown)
        };
    }
    let currency = &receipt.payment.currency;
    html! {
        (Table {
            caption: say!(t, "billing.receipt.caption"),
            rows: &paid,
            columns: &[
                Column {
                    header: say!(t, "billing.receipt.column.visit"),
                    cell: &|paid| html! { (format::date(t, paid.day)) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.receipt.column.description"),
                    cell: &|paid| html! { (paid.names()) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.receipt.column.applied"),
                    numeric: true,
                    cell: &|paid| html! { (or_refund(Money::new(t, paid.cents, currency))) },
                    ..Column::default()
                },
            ],
            ..Table::default()
        })
        (not_shown)
    }
}

fn question(t: Language, receipt: &Receipt, undo: Undo, form: &Form<'_, Why>) -> Html {
    let amount = amount(t, &receipt.payment).text();
    let (title, body, reason, label) = match undo {
        Undo::Void => (
            say!(t, "billing.receipt.voidTitle"),
            say!(t, "billing.receipt.voidBody", amount = amount),
            say!(t, "billing.receipt.voidReason"),
            say!(t, "billing.receipt.void"),
        ),
        Undo::Refund => (
            say!(t, "billing.receipt.refundTitle"),
            say!(t, "billing.receipt.refundBody", amount = amount),
            say!(t, "billing.receipt.refundReason"),
            say!(t, "billing.receipt.refund"),
        ),
    };
    let back = Shown {
        receipt: Some(receipt.payment.id),
        ..form.values.behind()
    };
    let back = address(PAYMENTS, &back);
    let modal = html! {
        (field!(form.account).hidden())
        (field!(form.method).hidden())
        (Modal {
            alert: true,
            width: ModalWidth::Decision,
            title,
            description: &body,
            body: Some(html! {
                div class="or-question" {
                    (form.summary(t))
                    (openrunic_ui::Input { required: true, autofocus: true, ..field!(form.note).input(reason) })
                }
            }),
            close: Some(Control { label: say!(t, "common.close"), press: Press::Open(&back) }),
            footer: Some(html! {
                (Button {
                    label: say!(t, "billing.receipt.keep"),
                    variant: ButtonVariant::Secondary,
                    press: Press::Open(&back),
                    closes: true,
                    ..Button::default()
                })
                (Button { label, variant: ButtonVariant::Danger, ..Button::default() })
            }),
            ..Modal::default()
        })
    };
    html! { (PostForm::new(t, form, &undo.action(receipt.payment.id), modal)) }
}
