//! Taking a payment: who is paying, how, and which visits it pays. Beside it what was taken today, and the last receipts.

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};

use maud::{Html, html};
use openrunic_api_core::{Direction, Flag, Page as Rows, Paging, PaymentAnswer};
use openrunic_api_payments::lines::OpenVisit;
use openrunic_api_payments::lines::StillOpen;
use openrunic_api_payments::path;
use openrunic_api_payments::payments::{NewPayment, PaymentDetails, PaymentQuery};
use openrunic_app_core::format::{self, Money, sums};
use openrunic_app_core::{
    Answer, Asked, Change, Closed, Command, Form, Message, Mistakes, Page, PostForm, Reply, Visit,
    address, closed, field, name, rows,
};
use openrunic_database::tables::financial::{PaymentMethod, PaymentSource, PaymentStatus};
use openrunic_i18n::{Language, message, say};
use openrunic_schema::Instant;
use openrunic_ui::{
    Badge, BadgeTone, Button, ButtonVariant, Card, Column, EmptyState, Icon, Input, InputKind,
    Press, Radio, StatusTone, Table, VitalStat,
};
use openrunic_web_claims::shared::{action, cents};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::accounts::{Account, People, accounts, divided, open_visits, worklist};
use crate::money::typed;
use crate::receipt::{self, Undo, amount, is_undone, method, number};

/// The address of the page.
pub(crate) const PAYMENTS: &str = "/billing/payments";

/// The id of the form, and the beginning of the ids in it.
const FORM: &str = "tender";

/// As many receipts as stand beside the form.
const RECENT: u32 = 50;

/// What the address says.
#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Shown {
    /// Who is paying: a patient. Whoever owes the most is, when nobody is named.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) account: Option<Uuid>,
    /// How the next payment is paid. Whoever takes many of them says it once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) method: Option<PaymentMethod>,
    /// The payment whose receipt lies open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) receipt: Option<Uuid>,
    /// Which way to take it back somebody is asked about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) ask: Option<Undo>,
}

/// What somebody types to take a payment.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Tender {
    account: String,
    /// The account that everything below was typed for.
    typed_for: String,
    /// Stands for what was open on its visits when somebody began with it.
    seen: String,
    amount: String,
    method: String,
    reference: String,
    lines: Vec<Line>,
    /// The identifier that the payment gets. The button that takes it says it, so pressing twice records one payment.
    take: Option<Uuid>,
    /// An older receipt that somebody looks at in between.
    receipt: Option<Uuid>,
    step: Step,
}

/// How much of the payment is for one visit.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Line {
    visit: String,
    amount: String,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Step {
    /// Look over what is there. Nothing is recorded, so it is also what happens when no button was pressed.
    #[default]
    Look,
    /// The whole amount goes to the visits. What their statements ask for is paid first, and of two visits the older one.
    Oldest,
    /// Nothing is for any visit any more.
    Clear,
}

const fn step(value: &'static str) -> Press<'static> {
    Press::SubmitAs {
        name: "step",
        value,
    }
}

const OLDEST: Press = step("oldest");
const CLEAR: Press = step("clear");

/// A way to pay, with its name in the form.
struct Way {
    id: &'static str,
    method: PaymentMethod,
    label: openrunic_i18n::Message,
    hint: openrunic_i18n::Message,
}

const WAYS: [Way; 3] = [
    Way {
        id: "CARD",
        method: PaymentMethod::Card,
        label: message!("billing.payments.method.cardManual"),
        hint: message!("billing.payments.method.cardManualHint"),
    },
    Way {
        id: "CASH",
        method: PaymentMethod::Cash,
        label: message!("billing.payments.method.cash"),
        hint: message!("billing.payments.method.cashHint"),
    },
    Way {
        id: "CHECK",
        method: PaymentMethod::Check,
        label: message!("billing.payments.method.check"),
        hint: message!("billing.payments.method.checkHint"),
    },
];

const CARD: &str = "CARD";

impl Tender {
    /// Nothing is typed yet. It is paid by card, unless the address names another way that there is at the desk.
    fn blank(method: Option<PaymentMethod>) -> Self {
        let way = WAYS.iter().find(|way| Some(way.method) == method);
        Self {
            method: way.map_or(CARD, |way| way.id).to_owned(),
            ..Self::default()
        }
    }

    /// As much of it as an address may say: who is paying, and how.
    fn shown(&self) -> Shown {
        Shown {
            account: chosen(self),
            method: self.way(),
            ..Shown::default()
        }
    }

    fn way(&self) -> Option<PaymentMethod> {
        let way = WAYS.iter().find(|way| way.id == self.method);
        way.map(|way| way.method)
    }

    fn takes(&self) -> i64 {
        cents(&self.amount).unwrap_or_default()
    }

    /// Whether anything would be lost with this form. An address says who is paying and how, and nothing else.
    fn has_something(&self) -> bool {
        let lines = self.lines.iter().map(|line| &line.amount);
        let mut typed = lines.chain([&self.amount, &self.reference]);
        typed.any(|typed| !typed.is_empty())
    }

    /// What is for the visits altogether. A line that is no amount counts as nothing, and says so itself.
    fn allocated(&self) -> i64 {
        let lines = self.lines.iter();
        lines.filter_map(|line| cents(&line.amount)).sum()
    }

    fn split(&self) -> Split {
        let left = self.takes() - self.allocated();
        match left {
            ..0 => Split::Over,
            0 if self.takes() > 0 => Split::Balanced,
            _ => Split::Short,
        }
    }

    /// Puts one line under each visit, with what was typed for it.
    ///
    /// The visits are those of now. One that somebody has paid in the meantime is gone, and what was typed for it with it.
    fn fit(&mut self, desk: &Desk) {
        let before = std::mem::take(&mut self.lines);
        self.lines = desk
            .visits
            .iter()
            .map(|visit| {
                let id = visit.id.to_string();
                let line = before.iter().find(|line| line.visit == id);
                Line {
                    amount: line.map(|line| line.amount.clone()).unwrap_or_default(),
                    visit: id,
                }
            })
            .collect();
        self.account = desk
            .account
            .as_ref()
            .map_or_else(String::new, |account| account.patient.to_string());
        if self.typed_for != self.account {
            self.typed_for.clone_from(&self.account);
            self.seen = desk.outstanding();
        }
    }

    /// Divides what is being paid over the visits. What a statement asks for comes first, on every visit, and then what has
    /// come in since. So whoever pays what the statement says has settled it. No visit gets more than is open on it, and all
    /// of them together no more than there is.
    fn oldest_first(&mut self, visits: &[OpenVisit]) {
        let mut left = self.takes();
        let mut parts = vec![0; visits.len()];
        for most in [OpenVisit::asked_for, |visit: &OpenVisit| visit.outstanding] {
            for (part, visit) in parts.iter_mut().zip(visits) {
                let more = left.min(most(visit) - *part);
                left -= more;
                *part += more;
            }
        }
        for (line, part) in self.lines.iter_mut().zip(parts) {
            line.amount = typed(part);
        }
    }

    fn clear(&mut self) {
        for line in &mut self.lines {
            line.amount.clear();
        }
    }

    /// What the API is to record, or what is wrong.
    fn checked(&self, t: Language, desk: &Desk) -> Result<NewPayment, Mistakes> {
        let mut mistakes = Mistakes::default();
        let Some(account) = &desk.account else {
            mistakes.at(
                name!(self.account),
                say!(t, "billing.payments.mistake.account"),
            );
            return Err(mistakes);
        };
        let money = |cents: i64| Money::new(t, cents, account.currency()).text();
        if self.seen != desk.outstanding() {
            let name = desk.people.full(t, account.patient);
            mistakes.at("", say!(t, "billing.payments.mistake.changed", name = name));
        }
        let paid = cents(&self.amount).filter(|paid| *paid > 0);
        if paid.is_none() {
            mistakes.at(
                name!(self.amount),
                say!(t, "billing.payments.mistake.amount"),
            );
        }
        let paid = paid.unwrap_or_default();
        let paid = i32::try_from(paid).unwrap_or_else(|_| {
            let most = money(i32::MAX.into());
            mistakes.at(
                name!(self.amount),
                say!(t, "billing.payments.mistake.amountTooLarge", amount = most),
            );
            i32::MAX
        });
        let mut allocations = Vec::new();
        for (row, (line, visit)) in self.lines.iter().zip(&desk.visits).enumerate() {
            let part = match line.amount.trim() {
                "" => Some(0),
                amount => cents(amount),
            };
            let mut wrong = Mistakes::default();
            match part {
                None => wrong.at(name!(line.amount), say!(t, "billing.payments.mistake.line")),
                Some(part) if part > visit.outstanding => {
                    let most = money(visit.outstanding);
                    wrong.at(
                        name!(line.amount),
                        say!(t, "billing.payments.mistake.lineTooLarge", amount = most),
                    );
                }
                // More than fits into a payment is more than this one, which is said below.
                Some(part) => {
                    let part = i32::try_from(part).unwrap_or(i32::MAX);
                    allocations.extend(divided(visit, account.patient, part));
                }
            }
            mistakes.within(name!(self.lines), row, wrong);
        }
        if mistakes.is_empty() && self.split() != Split::Balanced {
            // The line beside the button says it too, and the fields themselves are right.
            mistakes.at("", t.text(self.split().hint()));
        }
        if !mistakes.is_empty() {
            return Err(mistakes);
        }
        let method = self.way().unwrap_or(PaymentMethod::Other);
        let reference = self.reference.trim();
        Ok(NewPayment {
            id: self.take,
            patient_id: Some(account.patient),
            payer_id: None,
            remittance_id: None,
            source: PaymentSource::Patient,
            method,
            status: Some(PaymentStatus::Posted),
            amount_cents: paid,
            currency: Some(account.currency().to_owned()),
            details: PaymentDetails {
                reference: (method == PaymentMethod::Check && !reference.is_empty())
                    .then(|| reference.to_owned()),
                ..PaymentDetails::default()
            },
            allocations: Some(allocations),
            settles: Some(true),
            still_open: Some(desk.still_open.clone()),
        })
    }
}

/// How what is for the visits compares with what is being paid.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Split {
    Over,
    Balanced,
    Short,
}

impl Split {
    fn label(self) -> openrunic_i18n::Message {
        match self {
            Self::Over => message!("billing.allocationState.over"),
            Self::Balanced => message!("billing.allocationState.balanced"),
            Self::Short => message!("billing.allocationState.short"),
        }
    }

    /// The line beside the button, which says why it cannot be pressed.
    fn hint(self) -> openrunic_i18n::Message {
        match self {
            Self::Over => message!("billing.allocationHint.over"),
            Self::Balanced => message!("billing.allocationHint.balanced"),
            Self::Short => message!("billing.allocationHint.short"),
        }
    }
}

/// Everybody who owes something, and what the one who is paying owes it for.
struct Desk {
    accounts: Vec<Account>,
    /// How many balances nobody can take a payment for here, because the account is closed to whoever is looking.
    closed: u64,
    people: People,
    account: Option<Account>,
    visits: Vec<OpenVisit>,
    /// The same, statement by statement.
    still_open: Vec<StillOpen>,
}

impl Desk {
    async fn of(visit: &Visit, asked: Option<Uuid>) -> Answer<Self> {
        let (owing, closed) = worklist(visit).await?;
        let mut owing = accounts(owing);
        let first = owing.first().filter(|account| account.balance() > 0);
        let chosen = asked.or_else(|| first.map(|account| account.patient));
        // Whoever has paid all of it stays on the page they have just paid on.
        let account = chosen.map(|patient| {
            let place = owing.iter().position(|account| account.patient == patient);
            place.map_or_else(
                || Account {
                    patient,
                    statements: Vec::new(),
                },
                |place| owing.remove(place),
            )
        });
        // Whoever owes in two currencies pays the larger amount first, and is asked for the other one after that.
        let mut listed = BTreeSet::from_iter(chosen);
        owing.retain(|account| account.balance() > 0 && listed.insert(account.patient));
        let named = owing.iter().chain(&account).map(|account| account.patient);
        let people = People::of(visit, named).await;
        let (visits, still_open) = match &account {
            Some(account) => open_visits(visit, &account.statements).await?,
            None => Default::default(),
        };
        Ok(Self {
            accounts: owing,
            closed,
            people,
            account,
            visits,
            still_open,
        })
    }

    /// Stands for all that is open, part by part. It is another one as soon as something else is, also when that comes to as
    /// much, such as in another currency. A newer version of this app may say it in another way, and then the page is only
    /// shown once more.
    fn outstanding(&self) -> String {
        let mut open = DefaultHasher::new();
        self.still_open.hash(&mut open);
        format!("{:x}", open.finish())
    }

    /// Everybody who can be chosen, with whoever owes the most first.
    fn choices(&self, t: Language) -> Vec<(String, String)> {
        let mut choices: Vec<_> = self.accounts.iter().chain(&self.account).collect();
        choices.sort_by_key(|account| std::cmp::Reverse(account.balance()));
        let choices = choices.into_iter().map(|account| {
            let name = self.people.listing(t, account.patient);
            let balance = Money::new(t, account.balance(), account.currency()).text();
            (account.patient.to_string(), format!("{name} {balance}"))
        });
        choices.collect()
    }
}

pub(crate) async fn show(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
    let dialog = match shown.receipt {
        Some(id) => receipt::dialog(&visit, id, shown, None).await?,
        None => Html::default(),
    };
    around(&visit, shown, dialog).await
}

/// The page with nothing typed into it, and with this in front of it.
pub(crate) async fn around(visit: &Visit, shown: Shown, dialog: Html) -> Answer {
    let desk = Desk::of(visit, shown.account).await;
    let mut tender = Tender::blank(shown.method);
    if let Ok(desk) = &desk {
        tender.fit(desk);
    }
    page(visit, &Form::new(&tender).named(FORM), desk, dialog).await
}

/// Everything that the form can do. Only one of its buttons records something.
pub(crate) async fn act(mut change: Change<Tender>) -> Answer<Reply> {
    let t = change.t;
    let (step, take) = (change.values.step, change.values.take);
    let has_turned = change.values.account != change.values.typed_for;
    if has_turned && step == Step::Look && take.is_none() {
        // Somebody else is paying, so the amounts mean nothing any more. How it is paid stays.
        change.values.amount.clear();
        change.values.reference.clear();
        change.values.lines.clear();
    }
    let mut desk = match Desk::of(&change, chosen(&change.values)).await {
        Ok(desk) => desk,
        Err(failure) => {
            let none = Mistakes::default();
            let form = change.form(&none).named(FORM);
            return change.ask(page(&change, &form, Err(failure), Html::default()).await?);
        }
    };
    change.values.fit(&desk);
    match step {
        Step::Oldest => change.values.oldest_first(&desk.visits),
        Step::Clear => change.values.clear(),
        Step::Look => {}
    }
    let checked = change.values.checked(t, &desk);
    let Some(take) = take else {
        let mistakes = checked.err().unwrap_or_default();
        let form = change.form_so_far(&mistakes).named(FORM);
        let dialog = in_between(&change).await?;
        return change.ask(page(&change, &form, Ok(desk), dialog).await?);
    };
    let is_sent = checked.is_ok();
    let recorded = match checked {
        Ok(new) => change.post(path::PAYMENTS, &new).await,
        Err(mistakes) => Err(mistakes),
    };
    let recorded = match recorded {
        // Somebody may have pressed twice, or once more because no answer came. Then it is there already.
        Err(mistakes) => {
            let there: Answer<PaymentAnswer> = change.get(&path::payment(take)).await;
            let takes = change.values.takes();
            let is_this = |payment: &PaymentAnswer| {
                !is_undone(payment) && i64::from(payment.amount_cents) == takes
            };
            there.ok().filter(is_this).ok_or(mistakes)
        }
        recorded => recorded,
    };
    match recorded {
        // What the next page says is what the API has recorded, and not what was typed.
        Ok(payment) => {
            let amount = amount(t, &payment).text();
            let number = number(&payment);
            let message = Message::done(
                say!(t, "billing.payments.toast.taken", amount = amount),
                say!(t, "billing.payments.toast.recorded", number = number),
            );
            let behind = Shown {
                account: payment.patient_id,
                ..change.values.shown()
            };
            change.done(receipt_of(&payment, behind), message)
        }
        Err(mut mistakes) => {
            // The API refuses it when somebody else has taken a payment since the page has looked at what is open.
            if is_sent && let Ok(now) = Desk::of(&change, chosen(&change.values)).await {
                change.values.fit(&now);
                mistakes = change.values.checked(t, &now).err().unwrap_or(mistakes);
                desk = now;
            }
            // Whoever presses once more has seen what is open now.
            change.values.seen = desk.outstanding();
            let form = change.form(&mistakes).named(FORM);
            let page = page(&change, &form, Ok(desk), Html::default()).await?;
            change.again(&mistakes, page)
        }
    }
}

/// The receipt that somebody looks at while they take a payment. What they have typed so far stands around it, so that
/// closing it brings that back.
async fn in_between(change: &Change<Tender>) -> Answer<Html> {
    let t = change.t;
    let Some(id) = change.values.receipt else {
        return Ok(Html::default());
    };
    let shown = change.values.shown();
    let receipt = receipt::dialog(change, id, shown, Some(step("look"))).await?;
    let form = Form::new(&change.values).named("behind");
    let inside = html! { (kept(&form)) (receipt) };
    Ok(html! { (PostForm::new(t, &form, PAYMENTS, inside)) })
}

fn chosen(tender: &Tender) -> Option<Uuid> {
    Uuid::try_parse(&tender.account).ok()
}

async fn page(visit: &Visit, form: &Form<'_, Tender>, desk: Answer<Desk>, dialog: Html) -> Answer {
    let t = visit.t;
    let is_ready = desk.as_ref().is_ok_and(|desk| desk.account.is_some());
    let subject = say!(t, "billing.payments.subject");
    let draw = |desk: Desk| match &desk.account {
        Some(account) => fields(t, form, &desk, account),
        // With all of them in closed accounts nobody can say that nothing is owed.
        None if desk.closed > 0 => closed(t, Closed::Accounts, desk.closed),
        None => nobody(t),
    };
    // What was typed is on no page when the accounts did not come. It stands around the button then, so that trying again
    // brings it back.
    let has_typed = !form.values.typed_for.is_empty();
    let taking = match desk {
        Err(failure) if has_typed => {
            let again = form.part(visit, subject, Err(failure), draw)?;
            html! { (PostForm::new(t, form, PAYMENTS, html! { (kept(form)) (again) })) }
        }
        desk => visit.part(subject, desk, draw)?,
    };
    let recent = recent(visit).await;
    let newest = recent.as_ref().ok().and_then(|(recent, _)| recent.first());
    let newest = newest.cloned();
    let payers = recent
        .iter()
        .flat_map(|(recent, _)| recent.iter())
        .filter_map(|payment| payment.patient_id);
    let people = People::of(visit, payers).await;
    let recent = visit.part(
        say!(t, "billing.payments.recentSubject"),
        recent,
        |(recent, closed)| receipts(visit, &recent, closed, &people, form.values),
    )?;
    let body = html! {
        @if is_ready {
            (PostForm { live: PAYMENTS, class: "or-tender", ..PostForm::new(t, form, PAYMENTS, taking) })
        } @else {
            (taking)
        }
        (dialog)
    };
    let split = form.values.split();
    let take = form.values.take.unwrap_or_else(Uuid::now_v7).to_string();
    Ok(Page {
        description: say!(t, "billing.payments.description").to_owned(),
        actions: is_ready.then(|| {
            let button = html! {
                // Enter in a field presses the first button of its form. It must not take a payment, so the first one is
                // this, which only looks over what is there.
                button type="submit" form=(FORM) name="step" value="look" hidden {}
                (Button {
                    label: say!(t, "billing.payments.take"),
                    icon: Some(Icon::Check),
                    press: Press::SubmitAs { name: "take", value: &take },
                    form: FORM,
                    disabled: split != Split::Balanced,
                    ..Button::default()
                })
            };
            action(&button, t.text(split.hint()))
        }),
        rail: Some(html! { (today(visit).await?) (recent) }),
        commands: Some(commands(t, is_ready, form.values, newest.as_ref())),
        ..Page::new(say!(t, "billing.payments.title"), body)
    })
}

/// The newest payments of patients, whether somebody at the desk took them or a payment service did. The API lists one kind
/// at a time. When one of the two does not come there is no list, because half of it would look like all of it. The number
/// says how many more there are in closed accounts, however old they are.
async fn recent(visit: &Visit) -> Answer<(Vec<PaymentAnswer>, u64)> {
    let (mut recent, mut closed) = (Vec::new(), 0);
    for source in [PaymentSource::Patient, PaymentSource::Adapter] {
        let query = PaymentQuery {
            paging: Paging {
                page_size: RECENT,
                leave_out_closed: Some(Flag::True),
                ..Paging::default()
            },
            source: Some(source),
            order: Direction::Desc,
            ..PaymentQuery::default()
        };
        let some: Rows<PaymentAnswer> = visit.find(path::PAYMENTS, &query).await?;
        recent.extend(some.data);
        closed += some.left_out.unwrap_or_default();
    }
    recent.sort_by_key(|payment| Reverse(payment.received_at));
    recent.truncate(RECENT as usize);
    Ok((recent, closed))
}

/// Everything that was typed, for a page that has no room to show it.
fn kept(form: &Form<'_, Tender>) -> Html {
    html! {
        (field!(form.account).hidden())
        (field!(form.typed_for).hidden())
        (field!(form.seen).hidden())
        (field!(form.amount).hidden())
        (field!(form.method).hidden())
        (field!(form.reference).hidden())
        @for line in rows!(form.lines) {
            (field!(line.visit).hidden())
            (field!(line.amount).hidden())
        }
    }
}

fn commands(t: Language, is_ready: bool, tender: &Tender, newest: Option<&PaymentAnswer>) -> Html {
    html! {
        @if is_ready {
            (Command {
                words: say!(t, "billing.payments.command.amount.keywords"),
                ..Command::new(
                    "take-payment",
                    Icon::CreditCard,
                    say!(t, "billing.payments.command.amount"),
                    Press::Open("#tender-amount"),
                )
            })
            (Command {
                words: say!(t, "billing.payments.command.allocate.keywords"),
                form: FORM,
                ..Command::new(
                    "allocate",
                    Icon::WandSparkles,
                    say!(t, "billing.payments.command.allocate"),
                    OLDEST,
                )
            })
        }
        @if let Some(newest) = newest {
            @let there = receipt_of(newest, tender.shown());
            @let id = newest.id.to_string();
            (Command {
                words: say!(t, "billing.payments.command.receipt.keywords"),
                form: if tender.has_something() { FORM } else { "" },
                ..Command::new(
                    "last-receipt",
                    Icon::Receipt,
                    say!(t, "billing.payments.command.receipt"),
                    if tender.has_something() {
                        Press::SubmitAs { name: "receipt", value: &id }
                    } else {
                        Press::Open(&there)
                    },
                )
            })
        }
    }
}

fn nobody(t: Language) -> Html {
    html! {
        (EmptyState {
            title: say!(t, "billing.payments.empty.title"),
            message: say!(t, "billing.payments.empty.message"),
            icon: Some(Icon::CreditCard),
            action: Some(html! {
                (Button {
                    label: say!(t, "billing.payments.empty.action"),
                    press: Press::Open("/schedule"),
                    ..Button::default()
                })
            }),
        })
    }
}

fn fields(t: Language, form: &Form<'_, Tender>, desk: &Desk, account: &Account) -> Html {
    let person = desk.people.get(account.patient);
    let balance = Money::new(t, account.balance(), account.currency()).text();
    html! {
        (field!(form.typed_for).hidden())
        (field!(form.seen).hidden())
        (Card {
            overline: say!(t, "billing.payments.payer"),
            title: say!(t, "billing.payments.whoIsPaying"),
            body: html! {
                div class="or-field-row" {
                    (field!(form.account).select(say!(t, "billing.payments.patient"), desk.choices(t)))
                    (Input {
                        kind: InputKind::Number,
                        mono: true,
                        placeholder: "0.00",
                        ..field!(form.amount).input(say!(t, "billing.payments.amount"))
                    })
                    (apply(t))
                }
                div class="or-visit-header" {
                    @if let Some(person) = person { span class="or-mono" { (format::mrn(&person.mrn)) } }
                    span class="or-small" { (say!(t, "billing.payments.balance", amount = balance)) }
                }
                (closed(t, Closed::Accounts, desk.closed))
            },
            ..Card::default()
        })
        (Card {
            overline: say!(t, "billing.payments.method.overline"),
            title: say!(t, "billing.payments.method.title"),
            body: ways(t, form),
            ..Card::default()
        })
        (Card {
            overline: say!(t, "billing.payments.allocationOverline"),
            title: say!(t, "billing.payments.allocationTitle"),
            body: html! {
                @if desk.visits.is_empty() {
                    p class="or-body" {
                        (say!(t, "billing.payments.noOpenVisits", name = desk.people.full(t, account.patient)))
                    }
                } @else {
                    (allocation(t, form, desk, account.currency()))
                }
            },
            footer: Some(remainder(t, form.values, account.currency())),
            ..Card::default()
        })
    }
}

/// Sends the form where nothing sends it by itself, so that the page shows what was chosen and typed.
fn apply(t: Language) -> Html {
    let label = say!(t, "common.show");
    html! {
        (Button { label, variant: ButtonVariant::Secondary, alone: true, ..Button::default() })
    }
}

fn ways(t: Language, form: &Form<'_, Tender>) -> Html {
    let method = field!(form.method);
    html! {
        fieldset class="or-method-set" {
            legend class="or-visually-hidden" { (say!(t, "billing.payments.method.legend")) }
            @for way in &WAYS {
                (Radio { hint: t.text(way.hint), ..method.radio(t.text(way.label), way.id) })
            }
        }
        @if form.values.way() == Some(PaymentMethod::Check) {
            (Input {
                mono: true,
                autocomplete: "off",
                ..field!(form.reference).input(say!(t, "billing.payments.checkNumber"))
            })
        } @else {
            // It comes back when somebody changes their mind.
            (field!(form.reference).hidden())
        }
    }
}

fn allocation(t: Language, form: &Form<'_, Tender>, desk: &Desk, currency: &str) -> Html {
    let lines: Vec<_> = rows!(form.lines)
        .zip(&desk.visits)
        .map(|(line, visit)| (line.known_as(visit.id), visit))
        .collect();
    html! {
        div class="or-field-row" {
            (Button {
                label: say!(t, "billing.payments.allocateOldest"),
                icon: Some(Icon::WandSparkles),
                variant: ButtonVariant::Secondary,
                press: OLDEST,
                ..Button::default()
            })
            (Button {
                label: say!(t, "billing.payments.clearAllocation"),
                variant: ButtonVariant::Ghost,
                press: CLEAR,
                ..Button::default()
            })
            (apply(t))
        }
        (Table {
            caption: say!(t, "billing.allocation.caption"),
            rows: &lines,
            row_id: &|(_, visit)| format!("visit-{}", visit.id),
            columns: &[
                Column {
                    header: say!(t, "billing.allocation.column.visit"),
                    cell: &|(_, visit)| html! { (format::date(t, visit.day)) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.allocation.column.description"),
                    cell: &|(_, visit)| description(t, visit, currency),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.allocation.column.outstanding"),
                    numeric: true,
                    cell: &|(_, visit)| html! { (Money::new(t, visit.outstanding, currency)) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.allocation.column.allocated"),
                    numeric: true,
                    cell: &|(line, visit)| allocated(t, line, visit),
                    ..Column::default()
                },
            ],
            ..Table::default()
        })
    }
}

/// What was done on a visit, and how much of what is open on it no statement asks for: what has come in since, or what the
/// patient was let off. That part is paid last.
fn description(t: Language, visit: &OpenVisit, currency: &str) -> Html {
    let new = visit.outstanding - visit.asked_for();
    let new = (new > 0).then(|| Money::new(t, new, currency).text());
    html! {
        (visit.services.join(", "))
        @if let Some(new) = new {
            p class="or-caption" { (say!(t, "billing.allocation.notOnStatement", amount = new)) }
        }
    }
}

/// How much is still to be divided, and how much is.
fn remainder(t: Language, tender: &Tender, currency: &str) -> Html {
    let split = tender.split();
    let left = Money::new(t, tender.takes() - tender.allocated(), currency).text();
    html! {
        div class="or-remainder" {
            (VitalStat {
                label: say!(t, "billing.payments.unallocated"),
                value: html! { (left) },
                state: if split == Split::Balanced { StatusTone::Success } else { StatusTone::Danger },
                state_label: t.text(split.label()),
                ..VitalStat::default()
            })
            (Money::new(t, tender.allocated(), currency))
        }
    }
}

/// How much of the payment is for this visit.
fn allocated(t: Language, line: &Form<'_, Line>, visit: &OpenVisit) -> Html {
    let label = say!(
        t,
        "billing.allocation.amountFor",
        date = format::date(t, visit.day)
    );
    let amount = field!(line.amount);
    amount.draw(&label);
    let mistake = amount.mistake.map(|_| format!("{}-message", amount.id));
    html! {
        (field!(line.visit).hidden())
        input class="or-units-field or-mono" type="number" inputmode="decimal" min="0" step="0.01" placeholder="0"
            name=(amount.name) id=(amount.id) value=(amount.value) aria-label=(label)
            aria-invalid=[amount.mistake.map(|_| "true")] aria-describedby=[&mistake];
        @if let Some(says) = amount.mistake {
            p class="or-caption or-remainder__mistake" id=[&mistake] { (says) }
        }
    }
}

/// What was taken today and still stands, by the way it was paid. What was given back today for an earlier day is not
/// in it.
async fn today(visit: &Visit) -> Answer<Html> {
    let t = visit.t;
    let day = Instant::from(visit.now).day();
    let query = PaymentQuery {
        source: Some(PaymentSource::Patient),
        status: Some(PaymentStatus::Posted),
        from: Some(day.begins()),
        to: day
            .tomorrow()
            .ok()
            .map(|next| openrunic_schema::Day::from(next).begins()),
        ..PaymentQuery::default()
    };
    let taken = visit
        .all_open::<PaymentAnswer>(path::PAYMENTS, &query)
        .await;
    let subject = say!(t, "billing.payments.todaySubject");
    let taken = visit.part(subject, taken, |(taken, more)| {
        let not_shown = closed(t, Closed::Accounts, more);
        if taken.is_empty() {
            return html! {
                @if more == 0 { p class="or-small" { (say!(t, "billing.payments.todayNone")) } }
                (not_shown)
            };
        }
        let words = [
            say!(t, "billing.payments.method.card"),
            say!(t, "billing.payments.method.cash"),
            say!(t, "billing.payments.method.check"),
            say!(t, "billing.payments.method.transfer"),
            say!(t, "billing.payments.method.other"),
        ];
        let paid = |word: &'static str| {
            let taken = taken.iter();
            taken.filter(move |payment| receipt::way(t, payment.method) == word)
        };
        let ways = words.into_iter().filter(|word| paid(word).next().is_some());
        let mut rows: Vec<_> = ways.map(|word| (word, come_to(t, paid(word)))).collect();
        let all = come_to(t, &taken).into_iter();
        let all = all.map(|sum| Money {
            is_total: true,
            ..sum
        });
        rows.push((say!(t, "billing.payments.todayTotal"), all.collect()));
        html! {
            dl class="or-totals" {
                @for (word, amounts) in &rows {
                    div class="or-totals__row" {
                        dt { (word) }
                        dd { @for amount in amounts { (amount) " " } }
                    }
                }
            }
            (not_shown)
        }
    })?;
    Ok(html! {
        (Card {
            overline: say!(t, "billing.payments.todayOverline"),
            title: say!(t, "billing.payments.todayTitle"),
            body: taken,
            ..Card::default()
        })
    })
}

/// What these payments come to, with one amount for each currency.
fn come_to<'a>(
    t: Language,
    payments: impl IntoIterator<Item = &'a PaymentAnswer>,
) -> Vec<Money<'a>> {
    let payments = payments.into_iter();
    sums(
        t,
        payments.map(|payment| (&*payment.currency, payment.amount_cents)),
    )
}

/// The address of a receipt, with this behind it. Whoever looks at it does not turn to somebody else, and goes on with the
/// same way to pay.
fn receipt_of(payment: &PaymentAnswer, behind: Shown) -> String {
    let shown = Shown {
        receipt: Some(payment.id),
        ask: None,
        ..behind
    };
    address(PAYMENTS, &shown)
}

fn receipt_line(visit: &Visit, payment: &PaymentAnswer, people: &People) -> Html {
    let t = visit.t;
    html! {
        span class="or-era-list__payer" {
            (people.listing(t, payment.patient_id.unwrap_or_default()))
        }
        " "
        span class="or-mono or-caption" { (number(payment)) }
        " "
        span class="or-era-list__meta" {
            (amount(t, payment))
            " "
            span class="or-caption" { (format::recent_date(t, payment.received_at.day(), visit.now)) }
        }
        " "
        @if is_undone(payment) {
            (Badge {
                label: say!(t, "billing.payments.reversed"),
                tone: BadgeTone::Danger,
                ..Badge::default()
            })
        } @else if payment.status != PaymentStatus::Posted {
            // No money has come, and the way it was to be paid would look as if it had.
            @let (tone, label) = receipt::state(t, payment);
            (Badge { label, tone, ..Badge::default() })
        } @else {
            (Badge {
                label: &method(t, payment),
                icon: Some(Icon::Minus),
                ..Badge::default()
            })
        }
    }
}

fn receipts(
    visit: &Visit,
    recent: &[PaymentAnswer],
    more: u64,
    people: &People,
    tender: &Tender,
) -> Html {
    let t = visit.t;
    let list = html! {
        @if recent.is_empty() && more == 0 {
            (EmptyState {
                title: say!(t, "billing.payments.recent.empty.title"),
                message: say!(t, "billing.payments.recent.empty.message"),
                icon: Some(Icon::Receipt),
                ..EmptyState::default()
            })
        } @else {
            ul class="or-era-list or-receipts" {
                @for payment in recent {
                    li {
                        // Once something is typed, the way to a receipt takes it along.
                        @if tender.has_something() {
                            button class="or-era-list__button" type="submit" form=(FORM) name="receipt" value=(payment.id) {
                                (receipt_line(visit, payment, people))
                            }
                        } @else {
                            a class="or-era-list__button" href=(receipt_of(payment, tender.shown())) {
                                (receipt_line(visit, payment, people))
                            }
                        }
                    }
                }
            }
            (closed(t, Closed::Accounts, more))
        }
    };
    html! {
        (Card {
            overline: say!(t, "billing.payments.recentOverline"),
            title: say!(t, "billing.payments.recentTitle"),
            body: list,
            ..Card::default()
        })
    }
}
