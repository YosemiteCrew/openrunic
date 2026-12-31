//! Orders: what a practice asks somebody else to do for a patient, and how far that has got.

use openrunic_api_core::{
    About, Body, Caller, Change, Created, Direction, Handler, Held, Id, Json, MaybeBody, Method,
    Nothing, Page, Paging, Permission, Problem, Query, Resource, Route, needs, transition,
};
use openrunic_database::{
    Filter,
    tables::orders::{
        DiagnosticReport, DiagnosticReportStatus, OrderPriority, ServiceRequest,
        ServiceRequestCategory, ServiceRequestIntent, ServiceRequestStatus,
    },
};
use openrunic_schema::{Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{WRONG_STATE, path};

/// Which orders to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Ordered at this moment or later.
    pub from: Option<Instant>,
    /// Ordered before this moment.
    pub to: Option<Instant>,
    /// For this patient.
    pub patient_id: Option<Uuid>,
    /// From this visit.
    pub encounter_id: Option<Uuid>,
    /// In this state. Those that are pended wait for a signature.
    pub status: Option<ServiceRequestStatus>,
    /// For this kind of work, such as a laboratory test.
    pub category: Option<ServiceRequestCategory>,
    /// This urgent.
    pub priority: Option<OrderPriority>,
    /// Ordered by this person.
    pub ordered_by_id: Option<Uuid>,
    /// What to sort by.
    #[serde(default)]
    pub sort: OrderSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of orders can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OrderSort {
    /// By when they were ordered.
    #[default]
    RequestedAt,
    /// By when the work is planned.
    ScheduledFor,
    /// By when they were recorded here.
    CreatedAt,
}

/// As many characters as the name of whoever carries an order out can have.
pub const LONGEST_PERFORMER: usize = 256;

/// An order to record. What is not given gets the value the table has for it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewOrder {
    /// Who it is for.
    pub patient_id: Uuid,
    /// From which visit it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter_id: Option<Uuid>,
    /// Who ordered it.
    pub ordered_by_id: Uuid,
    /// What kind of work it asks for. That is a laboratory test unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<ServiceRequestCategory>,
    /// How far it has got. It is a draft unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ServiceRequestStatus>,
    /// Whether it is an order, or only a plan for one. It is an order unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intent: Option<ServiceRequestIntent>,
    /// The code of what is asked for.
    #[schemars(length(min = 1, max = 64))]
    pub code: String,
    /// The list that code is from, such as `http://loinc.org`.
    #[schemars(length(min = 1, max = 255))]
    pub code_system: String,
    /// What is asked for, in words.
    #[schemars(length(min = 1, max = 512))]
    pub display: String,
    /// Everything that can still be corrected later.
    #[serde(flatten)]
    pub details: OrderChange,
}

impl Rules for NewOrder {}

/// What to correct about an order. What is not mentioned stays as it is.
///
/// Its state is not something to correct. An order is signed, sent and called off at an address of its
/// own, because otherwise a correction could say that a laboratory has an order nobody ever sent.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderChange {
    /// How urgent it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<OrderPriority>,
    /// The code of the kind of specimen it needs.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub specimen_type_code: Option<String>,
    /// The codes of why it is ordered.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 64), inner(length(min = 1, max = 64)))]
    pub reason_codes: Option<Vec<String>>,
    /// What the laboratory wants to know before it starts, such as whether the patient has fasted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aoe_answers: Option<Map<String, Value>>,
    /// What else whoever does the work should know.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 20_000))]
    pub note: Option<String>,
    /// The number on the requisition.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub requisition_number: Option<String>,
    /// Which laboratory is to do it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = LONGEST_PERFORMER))]
    pub performing_lab_name: Option<String>,
    /// For when it is planned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled_for: Option<Instant>,
}

impl Rules for OrderChange {}

/// An order.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderAnswer {
    /// Which one.
    pub id: Uuid,
    /// Who it is for.
    pub patient_id: Uuid,
    /// From which visit it is.
    pub encounter_id: Option<Uuid>,
    /// Who ordered it.
    pub ordered_by_id: Uuid,
    /// What kind of work it asks for.
    pub category: ServiceRequestCategory,
    /// How far it has got.
    pub status: ServiceRequestStatus,
    /// Whether it is an order, or only a plan for one.
    pub intent: ServiceRequestIntent,
    /// How urgent it is.
    pub priority: OrderPriority,
    /// The code of what is asked for.
    pub code: String,
    /// The list that code is from.
    pub code_system: String,
    /// What is asked for, in words.
    pub display: String,
    /// The code of the kind of specimen it needs.
    pub specimen_type_code: Option<String>,
    /// The codes of why it was ordered.
    pub reason_codes: Vec<String>,
    /// What the laboratory wanted to know before it starts.
    pub aoe_answers: Option<Map<String, Value>>,
    /// What else whoever does the work should know.
    pub note: Option<String>,
    /// The number on the requisition.
    pub requisition_number: Option<String>,
    /// Which laboratory is to do it.
    pub performing_lab_name: Option<String>,
    /// The number the laboratory gave it.
    pub lab_ref: Option<String>,
    /// When it was ordered.
    pub requested_at: Instant,
    /// For when it is planned.
    pub scheduled_for: Option<Instant>,
    /// When it was sent.
    pub transmitted_at: Option<Instant>,
    /// When it was recorded here.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<ServiceRequest> for OrderAnswer {
    fn from(row: ServiceRequest) -> Self {
        Self {
            id: row.id,
            patient_id: row.patient_id,
            encounter_id: row.encounter_id,
            ordered_by_id: row.ordered_by_id,
            category: row.category,
            status: row.status,
            intent: row.intent,
            priority: row.priority,
            code: row.code,
            code_system: row.code_system,
            display: row.display,
            specimen_type_code: row.specimen_type_code,
            reason_codes: row.reason_codes,
            aoe_answers: match row.aoe_answers {
                Some(Value::Object(answers)) => Some(answers),
                _ => None,
            },
            note: row.note,
            requisition_number: row.requisition_number,
            performing_lab_name: said(row.performing_lab_name),
            lab_ref: row.lab_ref,
            requested_at: row.requested_at,
            scheduled_for: row.scheduled_for,
            transmitted_at: row.transmitted_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// The name of a laboratory. One of nothing but blanks, as another program may send it, says as little as none does.
pub(crate) fn said(name: Option<String>) -> Option<String> {
    name.filter(|name| !name.trim().is_empty())
}

const ORDERS: Resource = Resource {
    path: path::ORDERS,
    one: "order",
    many: "orders",
    operation: "Order",
    tag: "orders",
    read: Permission::OrderRead,
    write: Permission::OrderWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    vec![
        ORDERS.list(list).describe(
            "The pended-orders tray is `status=PENDED`; the outstanding-orders report is \
             `status=TRANSMITTED` plus a `from`/`to` window on `requestedAt`, where `from` is \
             inclusive and `to` exclusive.",
        ),
        ORDERS.create(record),
        ORDERS.read(read),
        ORDERS.update(correct),
        step(
            path::sign_order("{id}"),
            needs(ORDERS.write, sign),
            "signOrder",
            "Sign an order.",
            "A draft or pended order becomes signed. Nothing else may be signed.",
        ),
        step(
            path::transmit_order("{id}"),
            needs(ORDERS.write, transmit),
            "transmitOrder",
            "Transmit a signed order.",
            "A signed order becomes transmitted, and `transmittedAt` is stamped.",
        ),
        step(
            path::cancel_order("{id}"),
            needs(ORDERS.write, cancel),
            "cancelOrder",
            "Cancel an order.",
            "Any order that has no result yet becomes cancelled. One that has its result, is completed, \
             is cancelled already or was entered in error is refused.",
        ),
    ]
}

fn step(
    path: String,
    handler: Handler,
    operation: &'static str,
    summary: &'static str,
    description: &'static str,
) -> Route {
    let about = About {
        operation,
        tag: ORDERS.tag,
        summary,
        description,
        answers: &[(200, "The order after the move.")],
    };
    Route::new(Method::POST, path, handler, about)
        .id_is("The order's id (UUIDv7).")
        .says(409, WRONG_STATE)
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<OrderQuery>,
) -> Result<Json<Page<OrderAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("encounterId", query.encounter_id)
        .maybe_is("status", query.status)
        .maybe_is("category", query.category)
        .maybe_is("priority", query.priority)
        .maybe_is("orderedById", query.ordered_by_id)
        .within("requestedAt", query.from, query.to);
    let order = query.order.of(match query.sort {
        OrderSort::RequestedAt => "requestedAt",
        OrderSort::ScheduledFor => "scheduledFor",
        OrderSort::CreatedAt => "createdAt",
    });
    let page = caller
        .list::<ServiceRequest>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(OrderAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<OrderAnswer>, Problem> {
    Ok(Json(caller.read::<ServiceRequest>(id).await?.into()))
}

async fn record(
    caller: &mut Caller,
    Body(new): Body<NewOrder>,
) -> Result<Created<OrderAnswer>, Problem> {
    let order: ServiceRequest = caller.insert(&new).await?;
    Ok(Created::at(path::order(order.id), order.into()))
}

async fn correct(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<OrderChange>,
) -> Result<Json<OrderAnswer>, Problem> {
    let order = caller.hold::<ServiceRequest>(id).await?;
    Ok(Json(caller.update(order, &change).await?.into()))
}

/// What can become of an order.
///
/// What is completed or cancelled is over. All that can still be said about it is that it was a
/// mistake, because otherwise an order could be opened again and nobody would notice. A mistake is a
/// state as well and never a deletion: whoever checks later has to find the order that should not have
/// been there.
const fn next(status: ServiceRequestStatus) -> &'static [ServiceRequestStatus] {
    use ServiceRequestStatus::{
        Cancelled, Completed, Draft, EnteredInError, InProgress, Pended, Resulted, Signed,
        Transmitted,
    };
    match status {
        Draft => &[Pended, Signed, Cancelled, EnteredInError],
        Pended => &[Signed, Cancelled, EnteredInError],
        Signed => &[Transmitted, Cancelled, EnteredInError],
        Transmitted => &[InProgress, Cancelled, EnteredInError],
        InProgress => &[Resulted, Cancelled, EnteredInError],
        Resulted => &[Completed, EnteredInError],
        Completed | Cancelled | EnteredInError => &[EnteredInError],
    }
}

async fn sign(
    caller: &mut Caller,
    Id(id): Id,
    _: MaybeBody<Nothing>,
) -> Result<Json<OrderAnswer>, Problem> {
    move_on(caller, id, ServiceRequestStatus::Signed).await
}

async fn transmit(
    caller: &mut Caller,
    Id(id): Id,
    _: MaybeBody<Nothing>,
) -> Result<Json<OrderAnswer>, Problem> {
    move_on(caller, id, ServiceRequestStatus::Transmitted).await
}

async fn cancel(
    caller: &mut Caller,
    Id(id): Id,
    _: MaybeBody<Nothing>,
) -> Result<Json<OrderAnswer>, Problem> {
    move_on(caller, id, ServiceRequestStatus::Cancelled).await
}

async fn move_on(
    caller: &mut Caller,
    id: Uuid,
    to: ServiceRequestStatus,
) -> Result<Json<OrderAnswer>, Problem> {
    let order = caller.hold::<ServiceRequest>(id).await?;
    transition("order", order.status, to, next(order.status))?;
    // An order that was sent and does not say when is one that nobody can ask the laboratory about.
    let sent = to == ServiceRequestStatus::Transmitted;
    let moved = json!({ "status": to, "transmittedAt": sent.then(|| caller.now()) });
    Ok(Json(caller.update(order, &moved).await?.into()))
}

/// How far an order has got by a report in this state. One that was taken back says nothing.
const fn answered_by(report: DiagnosticReportStatus) -> Option<ServiceRequestStatus> {
    use DiagnosticReportStatus::{
        Amended, Appended, Cancelled, Corrected, EnteredInError, Final, Partial, Preliminary,
        Registered,
    };
    match report {
        Final | Amended | Corrected | Appended => Some(ServiceRequestStatus::Resulted),
        Registered | Partial | Preliminary => Some(ServiceRequestStatus::InProgress),
        Cancelled | EnteredInError => None,
    }
}

/// Moves the order that a report names to where the report says it is. `before` is the state the report was in, if it
/// is not a new one.
///
/// An order that stays open after its result is asked for in vain, and whoever orders the same again is held up. An
/// order without a result that does not say so is worse, because nobody asks for it at all. So when a report is taken
/// back and there is no other, its order waits again.
pub(crate) async fn follow(
    caller: &mut Caller,
    report: &DiagnosticReport,
    before: Option<DiagnosticReportStatus>,
) -> Result<(), Problem> {
    use ServiceRequestStatus::{InProgress, Resulted, Signed, Transmitted};
    let (says, said) = (answered_by(report.status), before.and_then(answered_by));
    if says == said {
        return Ok(());
    }
    let named = caller.hold_named(report, "serviceRequestId").await?;
    let Some(order): Option<Held<ServiceRequest>> = named else {
        return Ok(());
    };
    // Nobody has signed the others yet, or they are over.
    if !matches!(order.status, Signed | Transmitted | InProgress | Resulted) {
        return Ok(());
    }
    let to = match says {
        Some(Resulted) => Resulted,
        // Laboratories send another part after the result, and that is no reason to wait for it again.
        Some(InProgress) if said != Some(Resulted) => match order.status {
            Resulted => Resulted,
            _ => InProgress,
        },
        // It says less than before. What counts then is everything that there is about the order.
        _ => {
            let of_the_order = Filter::default()
                .is("serviceRequestId", order.id)
                .is("patientId", order.patient_id);
            let reports: Vec<DiagnosticReport> = caller.unseen().all(&of_the_order, &[]).await?;
            let standing = reports.iter().filter_map(|one| answered_by(one.status));
            match standing.max_by_key(|status| *status == Resulted) {
                Some(status) => status,
                None if order.transmitted_at.is_some() => Transmitted,
                None => Signed,
            }
        }
    };
    if order.status != to {
        caller.update(order, &json!({ "status": to })).await?;
    }
    Ok(())
}
