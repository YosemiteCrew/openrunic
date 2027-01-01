//! The list of orders: what the practice has asked somebody else to do for a patient, and how far that has got.

use jiff::{SignedDuration, Timestamp};
use maud::{Html, html};
use openrunic_api_core::{Direction, Flag, Nothing, Page as Rows, Paging, Permission};
use openrunic_api_orders::orders::{OrderAnswer, OrderQuery, OrderSort};
use openrunic_api_orders::path;
use openrunic_api_patients::path::PATIENTS;
use openrunic_api_patients::patients::PatientAnswer;
use openrunic_api_platform::path::{ME, USERS};
use openrunic_api_platform::session::MeAnswer;
use openrunic_api_platform::users::{UserAnswer, UserQuery};
use openrunic_app_core::{
    Answer, Asked, Change, Command, Failure, Form, Id, Message, Mistakes, Page, PostForm, Reply,
    Visit, address, field, format,
};
use openrunic_database::tables::orders::{OrderPriority, ServiceRequestStatus as Status};
use openrunic_i18n::{Language, Message as Words, counted, message, say};
use openrunic_ui::{
    Badge, BadgeTone, Button, ButtonVariant, Card, CardTone, Column, EmptyState, Icon, Press,
    Select, Size, Table, Tag,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::around::name_of;
use crate::composer::{self, NEW};
use crate::question::Question;

/// The address of the list.
pub(crate) const ORDERS: &str = "/orders";

/// Where a signed order is sent that has not gone out yet.
pub(crate) const TRANSMIT: &str = "/orders/{id}/transmit";

/// Where an order is cancelled.
pub(crate) const CANCEL: &str = "/orders/{id}/cancel";

/// As many as the API gives at once.
const ROWS: u32 = 100;

/// The id of the form that chooses a state.
const FILTER: &str = "filter";

/// After this time without a word from whoever an order was sent to, somebody has to ask them.
const PATIENCE: SignedDuration = SignedDuration::from_hours(24);

/// The states of an order in the order in which it goes through them.
const STATES: [Status; 9] = [
    Status::Draft,
    Status::Pended,
    Status::Signed,
    Status::Transmitted,
    Status::InProgress,
    Status::Resulted,
    Status::Completed,
    Status::Cancelled,
    Status::EnteredInError,
];

/// What the address of the list says.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Shown {
    status: Option<Status>,
}

/// What can be done with an order from the list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Act {
    /// It is signed, and only did not go out.
    Transmit,
    Cancel,
}

impl Act {
    fn address(self, order: Uuid, shown: Shown) -> String {
        let act = match self {
            Self::Transmit => "transmit",
            Self::Cancel => "cancel",
        };
        address(&format!("{ORDERS}/{order}/{act}"), &shown)
    }

    /// Whether an order in this state still has it ahead. The API decides that again.
    fn is_open_to(self, status: Status) -> bool {
        match self {
            Self::Transmit => status == Status::Signed,
            Self::Cancel => composer::is_open(status),
        }
    }
}

pub(crate) async fn show(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
    page(&visit, shown, Html::default()).await
}

pub(crate) async fn transmitting(visit: Visit, asked: Asked<Shown>, id: Id) -> Answer {
    ask(&visit, asked, id, Act::Transmit).await
}

pub(crate) async fn cancelling(visit: Visit, asked: Asked<Shown>, id: Id) -> Answer {
    ask(&visit, asked, id, Act::Cancel).await
}

pub(crate) async fn transmit(asked: Asked<Shown>, id: Id, change: Change<()>) -> Answer<Reply> {
    act(asked, id, &change, Act::Transmit).await
}

pub(crate) async fn cancel(asked: Asked<Shown>, id: Id, change: Change<()>) -> Answer<Reply> {
    act(asked, id, &change, Act::Cancel).await
}

/// The list with a question about one of its orders.
async fn ask(visit: &Visit, Asked(shown): Asked<Shown>, Id(id): Id, act: Act) -> Answer {
    let about = |failure: Failure| failure.in_a_chart(say!(visit.t, "orders.one.subject"));
    let order: OrderAnswer = visit.get(&path::order(id)).await.map_err(about)?;
    let question = if act.is_open_to(order.status) {
        question(visit, &order, shown, act, &Form::new(&())).await
    } else {
        // Somebody was faster. The list says how far it has got.
        Html::default()
    };
    page(visit, shown, question).await
}

async fn act(
    Asked(shown): Asked<Shown>,
    Id(id): Id,
    change: &Change<()>,
    act: Act,
) -> Answer<Reply> {
    let t = change.t;
    let path = match act {
        Act::Transmit => path::transmit_order(id),
        Act::Cancel => path::cancel_order(id),
    };
    let mistakes: Mistakes = match change.post::<OrderAnswer>(&path, &Nothing {}).await {
        Ok(order) => {
            let message = match act {
                Act::Transmit => Message::done(
                    say!(t, "orders.list.transmitted.title", order = order.display),
                    match &order.performing_lab_name {
                        Some(there) => {
                            say!(t, "orders.list.transmitted.message", destination = there)
                        }
                        None => say!(t, "orders.list.transmitted.nowhere").to_owned(),
                    },
                ),
                Act::Cancel => Message::done(
                    say!(t, "orders.list.cancelled.title", order = order.display),
                    say!(t, "orders.list.cancelled.message"),
                ),
            };
            return change.done(address(ORDERS, &shown), message);
        }
        Err(mistakes) => mistakes,
    };
    let order: Option<OrderAnswer> = change.get(&path::order(id)).await.ok();
    let form = change.form(&mistakes);
    let question = match &order {
        Some(order) => question(change, order, shown, act, &form).await,
        None => Html::default(),
    };
    change.again(&mistakes, page(change, shown, question).await?)
}

/// What is asked before an order goes out or is cancelled. It says whose it is, because the list has many of the same.
async fn question(
    visit: &Visit,
    order: &OrderAnswer,
    shown: Shown,
    act: Act,
    form: &Form<'_, ()>,
) -> Html {
    let t = visit.t;
    let patients: Vec<PatientAnswer> = visit.named(PATIENTS, [order.patient_id]).await;
    let patient = patients.first().map_or_else(
        || say!(t, "orders.new.thisPatient").to_owned(),
        |patient| format!("{} ({})", patient.name.full(), format::mrn(&patient.mrn)),
    );
    let (title, description, label) = match act {
        Act::Transmit => (
            say!(t, "orders.list.transmit.title"),
            match &order.performing_lab_name {
                Some(there) => say!(
                    t,
                    "orders.list.transmit.description",
                    order = order.display,
                    patient = patient,
                    destination = there
                ),
                None => say!(
                    t,
                    "orders.list.transmit.nowhere",
                    order = order.display,
                    patient = patient
                ),
            },
            say!(t, "orders.list.transmit"),
        ),
        Act::Cancel => (
            say!(t, "orders.list.cancel.title"),
            say!(
                t,
                "orders.list.cancel.description",
                order = order.display,
                patient = patient
            ),
            say!(t, "orders.list.cancel.confirm"),
        ),
    };
    let back = address(ORDERS, &shown);
    let question = Question {
        title,
        description: &description,
        body: form.summary(t),
        back: (say!(t, "orders.list.keep"), Press::Open(&back)),
        button: Button {
            label,
            ..Button::default()
        },
        alert: true,
    };
    let question = question.draw(t);
    html! { (PostForm::new(t, form, &act.address(order.id, shown), question)) }
}

async fn page(visit: &Visit, shown: Shown, question: Html) -> Answer {
    let t = visit.t;
    let query = OrderQuery {
        paging: Paging {
            page_size: ROWS,
            // One closed chart would keep the orders of all the others back.
            leave_out_closed: Some(Flag::True),
            ..Paging::default()
        },
        status: shown.status,
        sort: OrderSort::RequestedAt,
        order: Direction::Desc,
        ..OrderQuery::default()
    };
    let found = visit.find::<Rows<OrderAnswer>>(path::ORDERS, &query).await;
    let orders = found.as_ref().map(|found| &**found);
    let names = Names::of(visit, orders.unwrap_or_default()).await;
    let list = visit.part(say!(t, "orders.list.subject"), found, |found| {
        let closed = found.left_out.unwrap_or_default();
        html! {
            @if !found.is_empty() {
                (table(visit, &found, &names, shown))
            } @else if closed == 0 {
                (nothing(t, shown))
            }
            @if closed > 0 {
                p class="or-caption" {
                    strong { (counted!(t, "orders.list.closedOne", "orders.list.closedOther", closed)) }
                    " "
                    (say!(t, "common.closed.charts.who"))
                }
            }
        }
    })?;
    let body = html! {
        (Card { tone: CardTone::Cream, title: say!(t, "orders.list.card"), body: list, ..Card::default() })
        (question)
    };
    Ok(Page {
        tab: say!(t, "orders.page.title").to_owned(),
        description: say!(t, "orders.list.description").to_owned(),
        actions: Some(new_order(t)),
        controls: Some(filter(t, shown)),
        commands: Some(commands(t)),
        ..Page::new(say!(t, "orders.list.title"), body)
    })
}

fn new_order(t: Language) -> Html {
    html! {
        (Button {
            label: say!(t, "orders.list.newOrder"),
            icon: Some(Icon::CirclePlus),
            press: Press::Open(NEW),
            ..Button::default()
        })
    }
}

fn filter(t: Language, shown: Shown) -> Html {
    let form = Form::new(&shown).named(FILTER);
    let status = field!(form.status);
    let every = (None, say!(t, "orders.list.everyStatus"));
    let states = STATES.map(|status| (Some(status), t.text(state(status))));
    html! {
        form id=(FILTER) method="get" action=(ORDERS) data-live="" {
            (Select { ..status.select(say!(t, "orders.list.statusFilter"), [every].into_iter().chain(states)) })
            (Button {
                label: say!(t, "orders.list.show"),
                variant: ButtonVariant::Secondary,
                size: Size::Small,
                alone: true,
                ..Button::default()
            })
        }
    }
}

fn commands(t: Language) -> Html {
    let command = |id: &str, icon, label: &str, words: &str, status: Option<Status>| {
        let there = address(ORDERS, &Shown { status });
        html! { (Command { words, ..Command::new(id, icon, label, Press::Open(&there)) }) }
    };
    html! {
        (command("orders-pended", Icon::CircleDashed, say!(t, "orders.list.command.pended"),
            say!(t, "orders.list.command.pendedKeywords"), Some(Status::Pended)))
        (command("orders-transmitted", Icon::Send, say!(t, "orders.list.command.transmitted"),
            say!(t, "orders.list.command.transmittedKeywords"), Some(Status::Transmitted)))
        (command("orders-all", Icon::List, say!(t, "orders.list.command.all"),
            say!(t, "orders.list.command.allKeywords"), None))
    }
}

fn nothing(t: Language, shown: Shown) -> Html {
    let title = shown.status.map(|status| {
        let status = t.text(state(status)).to_lowercase();
        say!(t, "orders.list.empty.filteredTitle", status = status)
    });
    html! {
        (EmptyState {
            title: title.as_deref().unwrap_or(say!(t, "orders.list.empty.title")),
            message: if title.is_some() {
                say!(t, "orders.list.empty.filteredMessage")
            } else {
                say!(t, "orders.list.empty.message")
            },
            icon: Some(Icon::ClipboardList),
            action: Some(new_order(t)),
        })
    }
}

/// Who is named in the list, and whether whoever is looking may do something about it.
struct Names {
    patients: Vec<PatientAnswer>,
    staff: Vec<UserAnswer>,
    may_order: bool,
}

impl Names {
    async fn of(visit: &Visit, orders: &[OrderAnswer]) -> Self {
        let me: Option<MeAnswer> = visit.get(ME).await.ok();
        let staff = visit.all(USERS, &UserQuery::default()).await;
        Self {
            patients: visit
                .named(PATIENTS, orders.iter().map(|order| order.patient_id))
                .await,
            staff: staff.unwrap_or_default(),
            // It is only for not offering what the API would refuse, so it says yes when nobody could be asked.
            may_order: me.is_none_or(|me| me.permissions.contains(&Permission::OrderWrite)),
        }
    }

    fn patient(&self, order: &OrderAnswer) -> Option<&PatientAnswer> {
        self.patients
            .iter()
            .find(|patient| patient.id == order.patient_id)
    }

    fn orderer(&self, order: &OrderAnswer) -> Option<String> {
        let orderer = self
            .staff
            .iter()
            .find(|person| person.id == order.ordered_by_id);
        orderer.map(name_of)
    }
}

fn table(visit: &Visit, orders: &Rows<OrderAnswer>, names: &Names, shown: Shown) -> Html {
    let t = visit.t;
    let (here, total) = (orders.len() as u64, orders.page.total);
    html! {
        (Table {
            caption: say!(t, "orders.list.caption"),
            id: "orders",
            rows: orders,
            row_id: &|order| format!("order-{}", order.id),
            columns: &[
                Column {
                    header: say!(t, "orders.list.column.order"),
                    cell: &|order| what(t, order),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "orders.list.column.patient"),
                    cell: &|order| whose(t, names.patient(order)),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "orders.list.column.placed"),
                    cell: &|order| html! { (format::recent_moment(t, *order.requested_at, visit.now)) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "orders.list.column.provider"),
                    cell: &|order| html! {
                        (names.orderer(order).as_deref().unwrap_or(say!(t, "orders.list.nameNotAvailable")))
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "orders.list.column.destination"),
                    cell: &|order| html! { (destination(t, order)) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "orders.list.column.status"),
                    cell: &|order| status(t, order),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "orders.list.column.age"),
                    cell: &|order| age(t, order, visit.now),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "orders.list.column.actions"),
                    cell: &|order| actions(t, order, shown, names.may_order),
                    ..Column::default()
                },
            ],
        })
        p class="or-caption" {
            // The numbers are those of the API. What is on the page says how much of it somebody sees.
            @if here < total {
                (counted!(t, "orders.list.windowOne", "orders.list.windowOther", here, total = t.number(total)))
            } @else {
                (counted!(t, "orders.list.countOne", "orders.list.countOther", total))
            }
        }
    }
}

/// What was ordered, and the diagnoses it is for. Nobody is asked why an order is cancelled, so the note of one stands
/// below them under its own name.
fn what(t: Language, order: &OrderAnswer) -> Html {
    let note = order
        .note
        .as_deref()
        .filter(|_| order.status == Status::Cancelled);
    html! {
        span class="or-stack-tight" {
            span { (order.display) } " "
            span class="or-mono or-muted" { (order.code) } " "
            span class="or-small or-muted or-order__typed" {
                @if order.reason_codes.is_empty() {
                    (say!(t, "orders.list.noDiagnosis"))
                } @else {
                    (order.reason_codes.join(", "))
                }
            }
            @if let Some(note) = note {
                " "
                span class="or-small or-muted or-order__typed" { (say!(t, "orders.draft.note", note = note)) }
            }
        }
    }
}

fn whose(t: Language, patient: Option<&PatientAnswer>) -> Html {
    html! {
        @if let Some(patient) = patient {
            span class="or-stack-tight" {
                span { (patient.name.listing()) } " "
                span class="or-mono or-muted" { (format::mrn(&patient.mrn)) }
            }
        } @else {
            (say!(t, "orders.list.nameNotAvailable"))
        }
    }
}

fn destination(t: Language, order: &OrderAnswer) -> &str {
    order
        .performing_lab_name
        .as_deref()
        .unwrap_or(say!(t, "orders.list.destinationNotRecorded"))
}

/// What a state is called.
pub(crate) fn state(status: Status) -> Words {
    match status {
        Status::Draft => message!("orders.status.draft"),
        Status::Pended => message!("orders.status.pended"),
        Status::Signed => message!("orders.status.signed"),
        Status::Transmitted => message!("orders.status.transmitted"),
        Status::InProgress => message!("orders.status.inProgress"),
        Status::Resulted => message!("orders.status.resulted"),
        Status::Completed => message!("orders.status.completed"),
        Status::Cancelled => message!("orders.status.cancelled"),
        Status::EnteredInError => message!("orders.status.enteredInError"),
    }
}

/// What a priority is called.
pub(crate) fn priority(priority: OrderPriority) -> Words {
    match priority {
        OrderPriority::Routine => message!("orders.priority.routine"),
        OrderPriority::Urgent => message!("orders.priority.urgent"),
        OrderPriority::Asap => message!("orders.priority.asap"),
        OrderPriority::Stat => message!("orders.priority.stat"),
    }
}

fn status(t: Language, order: &OrderAnswer) -> Html {
    let (tone, icon) = match order.status {
        Status::Draft | Status::Pended => (BadgeTone::Neutral, Icon::CircleDashed),
        Status::Signed => (BadgeTone::Neutral, Icon::PenLine),
        Status::Transmitted => (BadgeTone::Neutral, Icon::Send),
        Status::InProgress => (BadgeTone::Neutral, Icon::Loader),
        Status::Resulted | Status::Completed => (BadgeTone::Success, Icon::Check),
        Status::Cancelled | Status::EnteredInError => (BadgeTone::Ink, Icon::Ban),
    };
    html! {
        span class="or-cluster-tight" {
            (Badge { label: t.text(state(order.status)), tone, icon: Some(icon), ..Badge::default() }) " "
            @if order.priority != OrderPriority::Routine {
                (Tag { label: t.text(priority(order.priority)), ..Tag::default() })
            }
        }
    }
}

/// How long it has been in its state. An order that went out and that nobody has confirmed since is one that may never
/// have arrived, and it must not look like the others.
fn age(t: Language, order: &OrderAnswer, now: Timestamp) -> Html {
    let sent = order
        .transmitted_at
        .filter(|_| order.status == Status::Transmitted);
    // Something else about an order can change after it went out, and that is no word from the laboratory.
    let since = *sent.unwrap_or(order.updated_at);
    let elapsed = format::elapsed(t, since, now);
    html! {
        @if order.status == Status::Transmitted && now.duration_since(since) > PATIENCE {
            (Badge {
                label: &say!(t, "orders.age.unacknowledged", elapsed = elapsed),
                tone: BadgeTone::Danger,
                icon: Some(Icon::TriangleAlert),
                ..Badge::default()
            })
        } @else {
            (elapsed)
        }
    }
}

/// What there is to do next with an order: sign it, send it, look at its result, or take it back.
fn actions(t: Language, order: &OrderAnswer, shown: Shown, may_order: bool) -> Html {
    let button = |label: &str, name: &str, icon, there: &str| {
        html! {
            (Button {
                label,
                name,
                icon: Some(icon),
                variant: ButtonVariant::Ghost,
                size: Size::Small,
                press: Press::Open(there),
                ..Button::default()
            })
        }
    };
    let what = order.display.as_str();
    html! {
        span class="or-cluster-tight" {
            @if matches!(order.status, Status::Resulted | Status::Completed) {
                (button(
                    &say!(t, "orders.list.openResult", order = what),
                    "",
                    Icon::FlaskConical,
                    &format!("/patients/{}?tab=results", order.patient_id),
                ))
                " "
            }
            @if may_order && composer::is_unsigned(order.status) {
                (button(
                    say!(t, "orders.list.sign"),
                    &say!(t, "orders.list.signThis", order = what),
                    Icon::PenLine,
                    &composer::address_of(order.patient_id, Some(order.id)),
                ))
                " "
            }
            @if may_order && Act::Transmit.is_open_to(order.status) {
                (button(
                    say!(t, "orders.list.transmit"),
                    &say!(t, "orders.list.transmitThis", order = what),
                    Icon::Send,
                    &Act::Transmit.address(order.id, shown),
                ))
                " "
            }
            @if may_order && Act::Cancel.is_open_to(order.status) {
                (button(
                    say!(t, "orders.list.cancel"),
                    &say!(t, "orders.list.cancelThis", order = what),
                    Icon::Ban,
                    &Act::Cancel.address(order.id, shown),
                ))
            }
        }
    }
}
