//! What payers say they paid: which of it fits the claims, what does not, and making a payment of it.

use std::cmp::Reverse;

use maud::{Html, html};
use openrunic_api_claims::path;
use openrunic_api_claims::remittances::{
    LineQuery, ParsedRemittance, PostedRemittance, RemittanceAnswer, RemittanceLineAnswer,
    RemittancePosting, RemittanceQuery,
};
use openrunic_api_core::{AdjustmentGroup, Direction, Flag, Page as Rows, Paging, PaymentAnswer};
use openrunic_api_payments::path::PAYMENTS;
use openrunic_api_payments::payments::PaymentQuery;
use openrunic_app_core::{
    Answer, Asked, Change, Closed, Command, FailureKind, Form, Message as Told, Mistakes, Page,
    PostForm, Reply, Visit, address, closed, field, format,
};
use openrunic_database::tables::financial::{PaymentMethod, RemittanceStatus};
use openrunic_i18n::{Language, Message, counted, message, say};
use openrunic_ui::{
    Badge, BadgeTone, Button, ButtonVariant, Card, Column, Control, EmptyState, Icon, Modal,
    ModalWidth, Press, Select, Size, StatusTone, Switch, Table, Tag, VitalStat,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::names::Names;
use crate::queue::CLAIMS;
use crate::shared::{action, dollars, strip, sum, who};

/// The address of the remittances.
pub(crate) const REMITTANCES: &str = "/billing/remittance";

/// The id of the form around the one that is open, and the beginning of the ids in it.
const FORM: &str = "advice";

/// How many of the latest remittances the list has. Older ones are in it as long as nobody has posted them.
const ROWS: u32 = 100;

/// The ways in which payers pay, with what the page calls them.
const METHODS: [(PaymentMethod, Message); 2] = [
    (
        PaymentMethod::Eft,
        message!("billing.remittance.method.eft"),
    ),
    (
        PaymentMethod::Check,
        message!("billing.remittance.method.check"),
    ),
];

/// What the address of the page says.
#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Shown {
    /// The remittance that is open. Without one it is the first in the list.
    advice: Option<Uuid>,
    /// Whether the list only has those with exceptions.
    only: Option<Only>,
    /// Whether it asks about posting the open one.
    confirm: Option<bool>,
}

/// What the list can be narrowed down to.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Only {
    Exceptions,
}

/// What the page sends.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Posting {
    advice: Option<Uuid>,
    only: Option<Only>,
    /// How the money came.
    method: Option<PaymentMethod>,
    step: Step,
}

impl Posting {
    /// The address of the page with this one open.
    fn address(&self, advice: Option<Uuid>, confirm: Option<bool>) -> String {
        let only = self.only;
        let shown = Shown {
            advice,
            only,
            confirm,
        };
        address(REMITTANCES, &shown)
    }
}

/// Which button it was.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Step {
    #[default]
    Look,
    /// Count the lines that somebody has to look at.
    Read,
    /// Ask whether to post it.
    Ask,
    /// Make a payment of it.
    Post,
}

pub(crate) async fn show(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
    let asks = shown.confirm == Some(true);
    let sent = Posting {
        advice: shown.advice,
        only: shown.only,
        method: None,
        step: if asks { Step::Ask } else { Step::Look },
    };
    page(&visit, &sent, &Mistakes::default()).await
}

pub(crate) async fn act(change: Change<Posting>) -> Answer<Reply> {
    let sent = &change.values;
    let told = match (sent.advice, sent.step) {
        (Some(id), Step::Read) => read(&change, id).await,
        (Some(id), Step::Post) => post(&change, id).await,
        _ => return change.ask(page(&change, sent, &Mistakes::default()).await?),
    };
    match told {
        Ok(told) => change.done(sent.address(sent.advice, None), told),
        Err(mut mistakes) => {
            if is_late(&change).await? {
                mistakes = Mistakes::default();
                mistakes.at("step", say!(change.t, "billing.remittance.mistake.late"));
            }
            change.again(&mistakes, page(&change, sent, &mistakes).await?)
        }
    }
}

/// Whether it was read or posted already, by somebody else or by a request whose answer got lost. The API only answers with the
/// states that are left, and nobody would gather from those what has happened.
async fn is_late(change: &Change<Posting>) -> Answer<bool> {
    let Some(id) = change.values.advice else {
        return Ok(false);
    };
    let now: RemittanceAnswer = change.get(&path::remittance(id)).await?;
    Ok(match change.values.step {
        Step::Read => now.status != RemittanceStatus::Received,
        _ => !can_be_posted(now.status),
    })
}

async fn read(change: &Change<Posting>, id: Uuid) -> Result<Told, Mistakes> {
    let t = change.t;
    let none = serde_json::Map::new();
    let read: ParsedRemittance = change.post(&path::parse_remittance(id), &none).await?;
    let text = say!(
        t,
        "billing.remittance.toast.readMessage",
        matched = t.number(read.matched_count),
        total = t.number(read.line_count),
    );
    Ok(Told::done(say!(t, "billing.remittance.toast.read"), text))
}

async fn post(change: &Change<Posting>, id: Uuid) -> Result<Told, Mistakes> {
    let t = change.t;
    let method = change.values.method;
    // Only what is not matched to a claim is left out, and the answer counts the lines that pay nothing as well. It is
    // asked before, because afterwards a list that does not come would look as if nothing was posted.
    let left_out = unmatched(&lines_of(change, id).await?);
    let posting = RemittancePosting { method };
    let posted: PostedRemittance = change.post(&path::post_remittance(id), &posting).await?;
    let mut text = say!(
        t,
        "billing.remittance.toast.postedMessage",
        amount = dollars(t, posted.payment.amount_cents).text(),
        allocated = dollars(t, posted.allocated_cents).text(),
    );
    if left_out > 0 {
        text.push(' ');
        text.push_str(&counted!(
            t,
            "billing.remittance.toast.leftOut.one",
            "billing.remittance.toast.leftOut.other",
            left_out,
        ));
    }
    Ok(Told::done(say!(t, "billing.remittance.toast.posted"), text))
}

/// The lines about accounts that are open to whoever is looking, with the number of the others. The API refuses to do anything
/// with a remittance that has others, and says who can. A list that is refused as a whole says neither.
async fn lines_of(visit: &Visit, id: Uuid) -> Answer<Rows<RemittanceLineAnswer>> {
    let open = LineQuery {
        leave_out_closed: Some(Flag::True),
    };
    visit.find(&path::remittance_lines(id), &open).await
}

/// The remittance that is open, with everything on it.
struct Open {
    remittance: RemittanceAnswer,
    lines: Vec<RemittanceLineAnswer>,
    /// How many more lines it has, about accounts that are closed to whoever is looking.
    closed: u64,
    /// How the money came. Only the payment that was made of it knows.
    method: Option<PaymentMethod>,
}

impl Open {
    async fn of(visit: &Visit, remittance: RemittanceAnswer) -> Answer<Self> {
        let lines = lines_of(visit, remittance.id).await?;
        let method = if remittance.status == RemittanceStatus::Posted {
            let made_of_it = PaymentQuery {
                remittance_id: Some(remittance.id),
                ..PaymentQuery::default()
            };
            let (payments, _): (Vec<PaymentAnswer>, _) =
                visit.all_open(PAYMENTS, &made_of_it).await?;
            payments.first().map(|payment| payment.method)
        } else {
            None
        };
        Ok(Self {
            remittance,
            lines: lines.data,
            closed: lines.left_out.unwrap_or_default(),
            method,
        })
    }

    /// The lines that somebody has to look at.
    fn exceptions(&self) -> impl Iterator<Item = &RemittanceLineAnswer> {
        self.lines.iter().filter(|line| line.is_exception())
    }

    /// How many lines somebody has to look at.
    ///
    /// Whoever may not read claims is not told by the lines what the claims expect, and nobody is told of a line about a
    /// closed account. For them it is no less than what was counted when the lines were read.
    fn count(&self) -> usize {
        let on_lines = self.exceptions().count();
        let is_told =
            |line: &RemittanceLineAnswer| line.claim_id.is_none() || line.patient_id.is_some();
        if self.closed == 0 && self.lines.iter().all(is_told) {
            return on_lines;
        }
        let counted = usize::try_from(self.remittance.exception_count);
        on_lines.max(counted.unwrap_or_default())
    }

    /// How many lines it has, with those that are not shown.
    fn all(&self) -> usize {
        self.lines.len() + usize::try_from(self.closed).unwrap_or(usize::MAX)
    }

    /// What posting hands out to the claims.
    fn allocated(&self) -> i64 {
        let theirs = self.lines.iter().filter(|line| line.has_claim());
        sum(theirs.map(|line| line.paid_cents))
    }
}

const fn can_be_posted(status: RemittanceStatus) -> bool {
    matches!(
        status,
        RemittanceStatus::Parsed | RemittanceStatus::Exceptions
    )
}

/// How many lines posting leaves out: those that nobody has matched to a claim.
fn unmatched(lines: &[RemittanceLineAnswer]) -> usize {
    lines.iter().filter(|line| !line.has_claim()).count()
}

/// The remittances that the list has, the latest first, and whether there are older ones that it does not have. What
/// nobody has posted is all in it.
pub(crate) async fn listed(visit: &Visit) -> Answer<(Vec<RemittanceAnswer>, bool)> {
    let latest = RemittanceQuery {
        paging: Paging {
            page_size: ROWS,
            ..Paging::default()
        },
        order: Direction::Desc,
        ..RemittanceQuery::default()
    };
    let latest: Rows<RemittanceAnswer> = visit.find(path::REMITTANCES, &latest).await?;
    let (mut list, is_short) = (latest.data, latest.page.total_pages > 1);
    if is_short {
        let mut older = unposted(visit).await?;
        older.retain(|one| list.iter().all(|listed| listed.id != one.id));
        list.extend(older);
        list.sort_by_key(|one| Reverse(one.received_at));
    }
    Ok((list, is_short))
}

/// The remittances that no payment was made of yet.
async fn unposted(visit: &Visit) -> Answer<Vec<RemittanceAnswer>> {
    let mut all = Vec::new();
    for status in [
        RemittanceStatus::Received,
        RemittanceStatus::Parsed,
        RemittanceStatus::Exceptions,
    ] {
        let query = RemittanceQuery {
            status: Some(status),
            ..RemittanceQuery::default()
        };
        let some: Vec<RemittanceAnswer> = visit.all(path::REMITTANCES, &query).await?;
        all.extend(some);
    }
    Ok(all)
}

/// Everything that the page is about.
struct Desk {
    list: Vec<RemittanceAnswer>,
    /// Whether there are older ones that the list does not have.
    is_short: bool,
    open: Option<Open>,
    names: Names,
}

impl Desk {
    async fn of(visit: &Visit, sent: &Posting) -> Answer<Self> {
        let (mut list, is_short) = listed(visit).await?;
        if sent.only.is_some() {
            list.retain(has_exceptions);
        }
        let asked = list.iter().find(|one| Some(one.id) == sent.advice);
        let open = match (asked, sent.advice) {
            (Some(open), _) => Some(open.clone()),
            // One that the filter hides closes. One that is not among the latest is still to be had.
            (None, Some(id)) if sent.only.is_none() => {
                Some(visit.get(&path::remittance(id)).await?)
            }
            _ => list.first().cloned(),
        };
        let open = match open {
            Some(remittance) => Some(Open::of(visit, remittance).await?),
            None => None,
        };
        // About the one that is open the list says the same as the page beside it.
        for one in &mut list {
            if let Some(open) = open.as_ref().filter(|open| open.remittance.id == one.id) {
                one.exception_count = i32::try_from(open.count()).unwrap_or(i32::MAX);
            }
        }
        let lines = open.iter().flat_map(|open| &open.lines);
        let remittances = list.iter().chain(open.iter().map(|open| &open.remittance));
        let names = Names::of(
            visit,
            lines.filter_map(|line| line.patient_id),
            remittances.map(|one| one.payer_id),
        );
        let names = names.await;
        Ok(Self {
            list,
            is_short,
            open,
            names,
        })
    }

    /// The next one with exceptions after the one that is open, from the beginning again at the end.
    fn next(&self) -> Option<Uuid> {
        let open = self.open.as_ref().map(|open| open.remittance.id);
        let place = self.list.iter().position(|one| Some(one.id) == open);
        let (before, after) = self.list.split_at(place.unwrap_or(0));
        let mut others = after.iter().chain(before);
        let next = others.find(|one| has_exceptions(one) && Some(one.id) != open)?;
        Some(next.id)
    }
}

const fn has_exceptions(remittance: &RemittanceAnswer) -> bool {
    remittance.exception_count > 0
}

/// What a remittance goes by: the number on the check or the transfer, or the day it came.
fn called(t: Language, remittance: &RemittanceAnswer) -> String {
    remittance.check_or_eft_number.clone().unwrap_or_else(|| {
        let day = format::date(t, remittance.received_at.day());
        say!(t, "billing.remittance.unnumbered", date = day)
    })
}

async fn page(visit: &Visit, sent: &Posting, mistakes: &Mistakes) -> Answer {
    let t = visit.t;
    let form = Form::sent(sent, mistakes).named(FORM);
    let desk = match Desk::of(visit, sent).await {
        Err(failure) if failure.kind == FailureKind::NotFound => {
            return Err(failure.about(say!(t, "billing.remittance.oneSubject")));
        }
        desk => desk,
    };
    let mut frame = Page {
        description: say!(t, "billing.remittance.description").to_owned(),
        controls: Some(filter(t, sent)),
        ..Page::new(say!(t, "billing.remittance.title"), Html::default())
    };
    if let Ok(desk) = &desk {
        frame.commands = Some(commands(t, sent, desk.next()));
        frame.actions = desk.open.as_ref().and_then(|open| steps(t, sent, open));
        frame.rail = (!desk.list.is_empty()).then(|| list(visit, sent, desk));
    }
    let subject = say!(t, "billing.remittance.subject");
    frame.body = visit.part(subject, desk, |desk| match &desk.open {
        Some(open) => advice(t, &form, open, &desk.names),
        None => nothing(t, sent),
    })?;
    Ok(frame)
}

/// Nothing has come yet, or nothing that the filter lets through.
fn nothing(t: Language, sent: &Posting) -> Html {
    let (title, message, icon, label, there) = if sent.only.is_some() {
        (
            say!(t, "billing.remittance.nothingToWork"),
            say!(t, "billing.remittance.noExceptions"),
            Icon::CheckCheck,
            say!(t, "billing.remittance.command.showAll"),
            REMITTANCES,
        )
    } else {
        (
            say!(t, "billing.remittance.empty.title"),
            say!(t, "billing.remittance.empty.message"),
            Icon::FileInput,
            say!(t, "billing.remittance.empty.action"),
            CLAIMS,
        )
    };
    html! {
        (EmptyState {
            title,
            message,
            icon: Some(icon),
            action: Some(html! {
                (Button { label, press: Press::Open(there), ..Button::default() })
            }),
        })
    }
}

fn filter(t: Language, sent: &Posting) -> Html {
    html! {
        form id="filter" method="get" action=(REMITTANCES) data-live {
            @if let Some(id) = sent.advice { input type="hidden" name="advice" value=(id); }
            (Switch {
                label: say!(t, "billing.remittance.exceptionsOnly"),
                name: "only",
                value: "exceptions",
                id: "filter-only",
                checked: sent.only.is_some(),
                ..Switch::default()
            })
            (Button {
                label: say!(t, "billing.remittance.filter"),
                variant: ButtonVariant::Secondary,
                size: Size::Small,
                alone: true,
                ..Button::default()
            })
        }
    }
}

/// What can be done with the one that is open. A posted one is done.
fn steps(t: Language, sent: &Posting, open: &Open) -> Option<Html> {
    if open.remittance.status == RemittanceStatus::Posted {
        return None;
    }
    // The API leaves it to somebody who can open every account in it.
    if open.closed > 0 {
        return Some(html! {
            p class="or-caption or-billing__action-hint" { (say!(t, "billing.remittance.notYours")) }
        });
    }
    if can_be_posted(open.remittance.status) {
        let there = sent.address(Some(open.remittance.id), Some(true));
        let button = html! {
            (Button {
                label: say!(t, "billing.remittance.post"),
                icon: Some(Icon::Check),
                press: Press::Open(&there),
                id: "post-advice",
                ..Button::default()
            })
        };
        return Some(action(&button, &left_out(t, open)));
    }
    let button = html! {
        (Button {
            label: say!(t, "billing.remittance.read"),
            icon: Some(Icon::FileInput),
            press: step("read"),
            form: FORM,
            ..Button::default()
        })
    };
    Some(action(&button, say!(t, "billing.remittance.readHint")))
}

const fn step(value: &str) -> Press<'_> {
    let name = "step";
    Press::SubmitAs { name, value }
}

/// How many lines posting leaves alone.
fn left_out(t: Language, open: &Open) -> String {
    match unmatched(&open.lines) {
        0 => String::new(),
        count => counted!(
            t,
            "billing.remittance.posting.leftOut.one",
            "billing.remittance.posting.leftOut.other",
            count,
        ),
    }
}

fn commands(t: Language, sent: &Posting, next: Option<Uuid>) -> Html {
    let there = next.map(|next| sent.address(Some(next), None));
    let filtered = Shown {
        advice: sent.advice,
        only: Some(Only::Exceptions),
        confirm: None,
    };
    html! {
        @if let Some(there) = &there {
            (Command {
                words: say!(t, "billing.remittance.command.exceptions.keywords"),
                ..Command::new(
                    "next-exceptions",
                    Icon::TriangleAlert,
                    say!(t, "billing.remittance.command.exceptions"),
                    Press::Open(there),
                )
            })
        }
        (Command {
            words: say!(t, "billing.remittance.command.filterExceptions.keywords"),
            ..Command::new(
                "filter-exceptions",
                Icon::Filter,
                say!(t, "billing.remittance.command.filterExceptions"),
                Press::Open(&address(REMITTANCES, &filtered)),
            )
        })
        (Command {
            words: say!(t, "billing.remittance.command.showAll.keywords"),
            ..Command::new(
                "show-all",
                Icon::List,
                say!(t, "billing.remittance.command.showAll"),
                Press::Open(&Posting::default().address(sent.advice, None)),
            )
        })
    }
}

/// The remittances that came, beside the one that is open.
fn list(visit: &Visit, sent: &Posting, desk: &Desk) -> Html {
    let t = visit.t;
    let open = desk.open.as_ref().map(|open| open.remittance.id);
    html! {
        (Card {
            overline: say!(t, "billing.remittance.listOverline"),
            title: say!(t, "billing.remittance.listTitle"),
            body: html! {
                ul class="or-era-list" {
                    @for one in &desk.list {
                        li {
                            a class="or-era-list__button" id={ "advice-" (one.id) }
                                href=(sent.address(Some(one.id), None))
                                aria-current=[(Some(one.id) == open).then_some("true")] {
                                span class="or-era-list__payer" {
                                    (desk.names.payer(t, one.payer_id))
                                }
                                span class="or-mono or-caption" { (called(t, one)) }
                                span class="or-era-list__meta" {
                                    span class="or-mono" {
                                        (dollars(t, one.total_paid_cents).text())
                                    }
                                    span class="or-caption" {
                                        (format::recent_date(t, one.received_at.day(), visit.now))
                                    }
                                }
                                (state(t, one))
                            }
                        }
                    }
                }
                @if desk.is_short {
                    p class="or-caption or-billing__hint" {
                        (say!(t, "billing.remittance.listShort", count = t.number(ROWS)))
                    }
                }
            },
            ..Card::default()
        })
    }
}

/// How far a remittance is.
fn state(t: Language, remittance: &RemittanceAnswer) -> Html {
    let exceptions = counted!(
        t,
        "billing.remittance.exceptionCount.one",
        "billing.remittance.exceptionCount.other",
        remittance.exception_count,
    );
    let (label, tone) = match remittance.status {
        RemittanceStatus::Received => (say!(t, "billing.remittance.notRead"), BadgeTone::Neutral),
        _ if has_exceptions(remittance) => (exceptions.as_str(), BadgeTone::Danger),
        RemittanceStatus::Posted => (
            say!(t, "billing.remittance.postedInFull"),
            BadgeTone::Success,
        ),
        _ => (
            say!(t, "billing.remittance.readyToPost"),
            BadgeTone::Neutral,
        ),
    };
    html! { (Badge { label, tone, ..Badge::default() }) }
}

/// The one that is open: what it comes to, what does not fit, and every line.
fn advice(t: Language, form: &Form<'_, Posting>, open: &Open, names: &Names) -> Html {
    let one = &open.remittance;
    let reference = called(t, one);
    let asks = can_be_posted(open.remittance.status)
        && open.closed == 0
        && matches!(form.values.step, Step::Ask | Step::Post);
    let method = METHODS
        .iter()
        .find(|(method, ..)| Some(*method) == open.method);
    let exceptions: Vec<_> = open.exceptions().collect();
    let all: Vec<_> = open.lines.iter().collect();
    html! {
        (PostForm::new(t, form, REMITTANCES, html! {
            input type="hidden" name="advice" value=(one.id);
            (field!(form.only).hidden())
            (Card {
                overline: names.payer(t, one.payer_id),
                title: &say!(t, "billing.remittance.cardTitle", reference = reference),
                body: html! {
                    div class="or-visit-header" {
                        @if let Some((_, words)) = method {
                            (Tag { label: t.text(*words), ..Tag::default() })
                        }
                        span class="or-small" {
                            (say!(
                                t,
                                "billing.remittance.received",
                                date = format::date(t, one.received_at.day()),
                            ))
                        }
                        @if let Some(number) = names.x12(one.payer_id) {
                            (Tag { label: number, mono: true, ..Tag::default() })
                        }
                        @if let Some(at) = one.posted_at {
                            (Badge {
                                label: &say!(
                                    t,
                                    "billing.remittance.postedOn",
                                    date = format::date(t, at.day()),
                                ),
                                tone: BadgeTone::Success,
                                ..Badge::default()
                            })
                        }
                    }
                    (summary(t, open))
                },
                ..Card::default()
            })
            @if asks { (confirm(t, form, open, names)) }
        }))
        @if exceptions.is_empty() {
            (Card {
                overline: say!(t, "billing.remittance.workQueue"),
                title: if open.count() == 0 {
                    say!(t, "billing.remittance.nothingToWork")
                } else {
                    say!(t, "billing.remittance.exceptions")
                },
                body: html! {
                    p class="or-body" {
                        @if open.all() == 0 {
                            (say!(t, "billing.remittance.noLines"))
                        } @else if open.count() > 0 {
                            (say!(t, "billing.remittance.exceptionsNotYours"))
                        } @else {
                            (say!(t, "billing.remittance.allMatched", reference = reference))
                        }
                    }
                },
                ..Card::default()
            })
        } @else {
            (Card {
                overline: say!(t, "billing.remittance.workQueue"),
                title: say!(t, "billing.remittance.exceptions"),
                body: html! {
                    p class="or-small or-billing__hint" {
                        (say!(t, "billing.remittance.exceptionsHint"))
                    }
                    (lines(
                        t,
                        "exceptions",
                        say!(t, "billing.remittance.exceptionCaption"),
                        &exceptions,
                        names,
                    ))
                },
                ..Card::default()
            })
        }
        @if !all.is_empty() {
            (Card {
                overline: say!(t, "billing.remittance.ledger"),
                title: say!(t, "billing.remittance.ledgerTitle"),
                body: lines(
                    t,
                    "ledger",
                    &say!(t, "billing.remittance.ledgerCaption", reference = reference),
                    &all,
                    names,
                ),
                ..Card::default()
            })
        }
    }
}

fn summary(t: Language, open: &Open) -> Html {
    let all = open.all();
    let exceptions = open.count();
    let matched = all.saturating_sub(exceptions);
    let percent = percent(matched, all);
    let (paid, on_lines) = (
        i64::from(open.remittance.total_paid_cents),
        sum(open.lines.iter().map(|line| line.paid_cents)),
    );
    let left = sum(open
        .lines
        .iter()
        .map(|line| line.patient_responsibility_cents));
    let count = counted!(
        t,
        "billing.remittance.serviceLineCount.one",
        "billing.remittance.serviceLineCount.other",
        all,
    );
    let readouts = [
        VitalStat {
            label: say!(t, "billing.remittance.payment"),
            value: html! { (dollars(t, paid).text()) },
            state_label: &count,
            ..VitalStat::default()
        },
        VitalStat {
            label: say!(t, "billing.variance.matched"),
            value: html! { (t.number(percent)) },
            unit: "%",
            state: if exceptions == 0 && all > 0 {
                StatusTone::Success
            } else {
                StatusTone::Neutral
            },
            state_label: &say!(
                t,
                "billing.remittance.autoPostedOf",
                posted = t.number(matched),
                total = t.number(all),
            ),
            ..VitalStat::default()
        },
        VitalStat {
            label: say!(t, "billing.remittance.exceptions"),
            value: html! { (t.number(exceptions)) },
            state: if exceptions == 0 {
                StatusTone::Success
            } else {
                StatusTone::Danger
            },
            state_label: if exceptions == 0 {
                say!(t, "billing.remittance.nothingToWork")
            } else {
                say!(t, "billing.remittance.needsDecision")
            },
            ..VitalStat::default()
        },
        VitalStat {
            label: say!(t, "billing.remittance.patientResponsibility"),
            value: html! { (dollars(t, left).text()) },
            state_label: say!(t, "billing.remittance.leftToPatients"),
            ..VitalStat::default()
        },
    ];
    html! {
        (strip(say!(t, "billing.remittance.summary"), &readouts))
        (closed(t, Closed::Accounts, open.closed))
        // What a payer takes off a whole payment is on none of its lines. Whoever posts it has to know that before.
        @if paid != on_lines && open.closed == 0 {
            p class="or-small or-billing__hint" {
                (say!(
                    t,
                    "billing.remittance.doesNotAddUp",
                    total = dollars(t, paid).text(),
                    lines = dollars(t, on_lines).text(),
                ))
            }
        }
    }
}

fn lines(
    t: Language,
    id: &str,
    caption: &str,
    rows: &[&RemittanceLineAnswer],
    names: &Names,
) -> Html {
    let missing = say!(t, "common.notRecorded");
    let amount = |cents: i32| html! { (dollars(t, cents)) };
    let row = |line: &&RemittanceLineAnswer| format!("{id}-{}", line.id);
    html! {
        (Table {
            caption,
            id,
            rows,
            row_id: &row,
            columns: &[
                Column {
                    header: say!(t, "billing.remittanceLines.column.claim"),
                    mono: true,
                    cell: &|line| {
                        let number = line.claim_number.as_ref().or(line.payer_control_number.as_ref());
                        html! { (number.map_or(missing, String::as_str)) }
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.remittanceLines.column.patient"),
                    cell: &|line| {
                        // Without a claim nobody knows whose it is, which is something else than a name out of reach.
                        if line.claim_id.is_none() {
                            return html! { (missing) };
                        }
                        who(t, line.patient_id.and_then(|id| names.patient(id)))
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.remittanceLines.column.code"),
                    mono: true,
                    cell: &|line| html! { (line.code.as_deref().unwrap_or(missing)) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.remittanceLines.column.billed"),
                    numeric: true,
                    cell: &|line| amount(line.charged_cents),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.remittanceLines.column.allowed"),
                    numeric: true,
                    cell: &|line| amount(line.allowed_cents),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.remittanceLines.column.paid"),
                    numeric: true,
                    cell: &|line| amount(line.paid_cents),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.remittanceLines.column.adjustment"),
                    numeric: true,
                    cell: &|line| amount(adjusted(line)),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.remittanceLines.column.responsibility"),
                    numeric: true,
                    cell: &|line| amount(line.patient_responsibility_cents),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "billing.remittanceLines.column.variance"),
                    cell: &|line| difference(t, line),
                    ..Column::default()
                },
            ],
        })
    }
}

/// What the contract takes off the price. A payer that allows more than was asked for takes nothing off.
fn adjusted(line: &RemittanceLineAnswer) -> i32 {
    line.charged_cents.saturating_sub(line.allowed_cents).max(0)
}

/// How much of it that is in a hundred. Half a percent and more rounds up, and of nothing it is nothing.
const fn percent(part: usize, all: usize) -> usize {
    match (part * 200 + all).checked_div(2 * all) {
        Some(percent) => percent,
        None => 0,
    }
}

/// What a difference is called, and its colour.
fn verdict(t: Language, cents: i64) -> (&'static str, BadgeTone) {
    match cents {
        0 => (say!(t, "billing.variance.matched"), BadgeTone::Success),
        ..0 => (say!(t, "billing.variance.underpaid"), BadgeTone::Danger),
        1.. => (say!(t, "billing.variance.overpaid"), BadgeTone::Neutral),
    }
}

/// What there is to say about a line: that nobody has matched it, the difference as a word and a number, and the payer's
/// own code for the reason.
fn difference(t: Language, line: &RemittanceLineAnswer) -> Html {
    // A line that nobody has matched is not "Matched", however right the amount is.
    let cents = line
        .variance()
        .filter(|cents| line.has_claim() || *cents != 0);
    let verdict = if line.is_refused() {
        Some((say!(t, "billing.variance.refused"), BadgeTone::Danger))
    } else {
        cents.map(|cents| verdict(t, cents))
    };
    let reason = line.adjustment_reason_code.as_ref().map(|reason| {
        let group = line.adjustment_group_code.map(group);
        group.map_or_else(|| reason.clone(), |group| format!("{group}-{reason}"))
    });
    html! {
        span class="or-variance" {
            @if !line.has_claim() {
                (Badge {
                    label: say!(t, "billing.variance.unmatched"),
                    tone: BadgeTone::Danger,
                    ..Badge::default()
                }) " "
            }
            @if let Some((label, tone)) = verdict { (Badge { label, tone, ..Badge::default() }) " " }
            @if let Some(cents) = cents { (dollars(t, cents)) }
            @for code in reason.iter().chain(&line.remark_codes) {
                " " (Tag { label: code, mono: true, ..Tag::default() })
            }
        }
    }
}

/// Whose doing an adjustment is, as payers write it.
const fn group(code: AdjustmentGroup) -> &'static str {
    match code {
        AdjustmentGroup::Co => "CO",
        AdjustmentGroup::Cr => "CR",
        AdjustmentGroup::Oa => "OA",
        AdjustmentGroup::Pi => "PI",
        AdjustmentGroup::Pr => "PR",
    }
}

/// What posting leads to. It happens once and cannot be taken back here, so it is asked about.
fn confirm(t: Language, form: &Form<'_, Posting>, open: &Open, names: &Names) -> Html {
    let one = &open.remittance;
    let back = form.values.address(Some(one.id), None);
    let allocated = open.allocated();
    let paid = i64::from(one.total_paid_cents).max(allocated);
    let mut text = say!(
        t,
        "billing.remittance.posting.text",
        amount = dollars(t, paid).text(),
        payer = names.payer(t, one.payer_id),
        allocated = dollars(t, allocated).text(),
    );
    let left_out = left_out(t, open);
    if !left_out.is_empty() {
        text.push(' ');
        text.push_str(&left_out);
    }
    let methods = METHODS.map(|(method, words)| (Some(method), t.text(words)));
    html! {
        (Modal {
            alert: true,
            width: ModalWidth::Decision,
            title: say!(t, "billing.remittance.posting.title"),
            description: &text,
            body: Some(html! {
                (form.summary(t))
                (Select {
                    ..field!(form.method).select(say!(t, "billing.remittance.posting.method"), methods)
                })
            }),
            close: Some(Control {
                label: say!(t, "common.close"),
                press: Press::Open(&back),
            }),
            footer: Some(html! {
                (Button {
                    label: say!(t, "billing.charges.confirm.cancel"),
                    variant: ButtonVariant::Secondary,
                    press: Press::Open(&back),
                    closes: true,
                    ..Button::default()
                })
                (Button {
                    label: say!(t, "billing.remittance.post"),
                    press: step("post"),
                    ..Button::default()
                })
            }),
            ..Modal::default()
        })
    }
}

#[cfg(test)]
mod tests;
