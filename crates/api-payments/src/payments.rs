//! Payments: what came in, what it was applied to, and what became of it.
//!
//! Nothing here has a field for the number of a card or of a bank account. The service that takes the
//! money knows those, and all that is kept is what it calls the payment.

use openrunic_api_core::{
    About, Body, Caller, Change, Created, Direction, Flag, Held, Id, Json, MaybeBody, Method, Page,
    Paging, Permission, Problem, Query, Resource, Route, needs, transition,
};
use openrunic_database::{
    Filter, Order,
    tables::financial::{
        ChargeItem, ChargeItemStatus, Claim, ClaimLine, Payment, PaymentAllocation, PaymentMethod,
        PaymentSource, PaymentStatus,
    },
};
use openrunic_schema::{Broken, Day, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{
    lines::{Owed, StillOpen},
    path,
};

pub use openrunic_api_core::{AdjustmentGroup, PaymentAnswer};

/// Which payments to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// From this patient.
    pub patient_id: Option<Uuid>,
    /// From this payer.
    pub payer_id: Option<Uuid>,
    /// That came with this remittance.
    pub remittance_id: Option<Uuid>,
    /// In this state.
    pub status: Option<PaymentStatus>,
    /// That came in this way.
    pub source: Option<PaymentSource>,
    /// Received at this moment or later.
    pub from: Option<Instant>,
    /// Received before this moment. So a day is from its midnight to the next one.
    pub to: Option<Instant>,
    /// What to sort by.
    #[serde(default)]
    pub sort: PaymentSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// Which parts of a payment to list.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AllocationQuery {
    /// Whether parts in closed accounts are left out and counted in `leftOut`. Without it one of them keeps all of them
    /// back, with a 404.
    pub leave_out_closed: Option<Flag>,
}

/// What a list of payments can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaymentSort {
    /// By when they were received.
    #[default]
    ReceivedAt,
    /// By how much they are.
    AmountCents,
    /// By when they were recorded.
    CreatedAt,
}

/// What there may be to say about a payment, when it is recorded and later.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentDetails {
    /// The number of the cheque or of the transfer.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub reference: Option<String>,
    /// What the service that took the money calls it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 128))]
    pub adapter_ref: Option<String>,
    /// When it came in. That is now unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub received_at: Option<Instant>,
    /// Anything else there is to say about it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub note: Option<String>,
}

/// A payment to record.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewPayment {
    /// Its identifier, when whoever sends it has given it one. Nothing is recorded twice under the same one,
    /// so whoever got no answer can send the same payment once more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<Uuid>,
    /// The patient it is from, or whose account it is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patient_id: Option<Uuid>,
    /// The payer it is from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payer_id: Option<Uuid>,
    /// The remittance it came with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remittance_id: Option<Uuid>,
    /// Which way it came in.
    pub source: PaymentSource,
    /// How it was paid.
    pub method: PaymentMethod,
    /// What state it is in. It is pending unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<PaymentStatus>,
    /// How much it is.
    pub amount_cents: i32,
    /// In which currency, in three letters. That is dollars unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(equal = 3))]
    pub currency: Option<String>,
    /// Whatever else there is to say about it.
    #[serde(flatten)]
    pub details: PaymentDetails,
    /// What it is applied to. It may be less than the payment, and the rest is applied to nothing yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 500))]
    pub allocations: Option<Vec<NewAllocation>>,
    /// Whether the balances of the statements that asked for a visit it is for are brought up to date. They stay as they
    /// are unless this is said. For a payment that is still pending it is said when it is posted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settles: Option<bool>,
    /// What was open on the statements that it is for when the amount was agreed on. The answer is a 409 and nothing is
    /// recorded when something else is open by now, such as when somebody else has just taken a payment. Without it nothing is
    /// compared. Only a posted payment that settles can say it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 500))]
    pub still_open: Option<Vec<StillOpen>>,
}

impl Rules for NewPayment {
    fn check(&self, broken: &mut Broken<'_>) {
        let allocations = self.allocations.as_deref();
        for (place, allocation) in allocations.unwrap_or_default().iter().enumerate() {
            broken.within(&format!("allocations.{place}"), allocation);
        }
        broken.unless(
            self.patient_id.is_some() || self.payer_id.is_some(),
            "",
            "a payment must come from a patient or a payer",
        );
        broken.unless(
            self.source != PaymentSource::PayerEra || self.remittance_id.is_some(),
            "remittanceId",
            "an ERA payment must name the remittance it was posted from",
        );
        // Money that is given back is a payment of less than nothing. One that does not say what it is
        // applied to is not measured, or nothing at all would be too much for it.
        let sum = |parts: &[NewAllocation]| -> i64 {
            parts.iter().map(|part| i64::from(part.amount_cents)).sum()
        };
        broken.unless(
            allocations.is_none_or(|parts| sum(parts) <= self.amount_cents.into()),
            "allocations",
            "allocations must not exceed the payment amount",
        );
        // Nothing keeps the statements as they are while any other payment is recorded.
        let settles = self.settles == Some(true) && self.status == Some(PaymentStatus::Posted);
        broken.unless(
            self.still_open.is_none() || settles,
            "stillOpen",
            "only a posted payment that settles can say what is still open",
        );
    }
}

/// A part of a payment, and what it is applied to.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewAllocation {
    /// Whose account it is.
    pub patient_id: Uuid,
    /// The claim it pays.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claim_id: Option<Uuid>,
    /// The line of a claim it pays.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claim_line_id: Option<Uuid>,
    /// The charge it pays.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charge_item_id: Option<Uuid>,
    /// How much of the payment. Less than nothing takes something back.
    // The smallest number there is has no counterpart above nothing, so it could never be taken back.
    #[schemars(range(min = -i32::MAX))]
    pub amount_cents: i32,
    /// Who bears it, when it is an adjustment and not money.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adjustment_group_code: Option<AdjustmentGroup>,
    /// The code of the reason for the adjustment.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub adjustment_reason_code: Option<String>,
    /// When it is applied. That is now unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub applied_at: Option<Instant>,
    /// Anything else there is to say about it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub note: Option<String>,
}

impl Rules for NewAllocation {
    fn check(&self, broken: &mut Broken<'_>) {
        broken.unless(
            self.claim_id.is_some()
                || self.claim_line_id.is_some()
                || self.charge_item_id.is_some(),
            "",
            "an allocation must target a claim, a claim line or a charge",
        );
        broken.unless(
            self.amount_cents != 0,
            "amountCents",
            "a zero allocation records nothing; omit it",
        );
    }
}

/// What to correct about a payment. What is not mentioned stays as it is.
///
/// The amount cannot be changed: what came in came in, and a wrong figure is put right by voiding the
/// payment and recording it anew. The state changes when it is posted, voided or refunded.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentChange {
    /// The patient it is from, or whose account it is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patient_id: Option<Uuid>,
    /// The payer it is from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payer_id: Option<Uuid>,
    /// The remittance it came with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remittance_id: Option<Uuid>,
    /// How it was paid.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<PaymentMethod>,
    /// Whatever else there is to say about it.
    #[serde(flatten)]
    pub details: PaymentDetails,
}

impl Rules for PaymentChange {}

/// What can be said when a payment is posted, voided or refunded.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentMove {
    /// Why, or anything else. It takes the place of the note the payment has.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub note: Option<String>,
    /// Why. It is put behind the note the payment has, and nothing of that is lost.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub reason: Option<String>,
    /// Whether the balances of the statements that asked for a visit it is for are brought up to date. They stay as they
    /// are unless this is said. Nobody is asked again for something that is gone, such as a visit that was cancelled or a
    /// charge that was voided. A statement from before 0.6.0 does not say what it asked for. What had got another price before
    /// the first payment for one of its visits, or before it was sent out again, stays in its balance as it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settles: Option<bool>,
}

impl Rules for PaymentMove {}

impl PaymentMove {
    /// What the payment says from now on, or nothing when it goes on saying what it says.
    fn noted(&self, payment: &Payment) -> Option<String> {
        let Some(reason) = &self.reason else {
            return self.note.clone();
        };
        let before = self.note.as_ref().or(payment.note.as_ref());
        let before = before.map_or("", |note| note.trim_end());
        Some(match before.chars().next_back() {
            None => reason.clone(),
            Some('.' | '!' | '?' | '…') => format!("{before} {reason}"),
            Some(_) => format!("{before}. {reason}"),
        })
    }
}

/// A part of a payment, and what it was applied to.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AllocationAnswer {
    /// Which one.
    pub id: Uuid,
    /// The payment it is a part of.
    pub payment_id: Uuid,
    /// Whose account it is.
    pub patient_id: Uuid,
    /// The claim it pays.
    pub claim_id: Option<Uuid>,
    /// The line of a claim it pays.
    pub claim_line_id: Option<Uuid>,
    /// The charge it pays.
    pub charge_item_id: Option<Uuid>,
    /// The visit that was for. There is none when the allocation names neither a claim, a line of one nor a
    /// charge of this patient, and when the visit was at a site without a grant.
    pub encounter_id: Option<Uuid>,
    /// The day of that visit.
    pub service_date: Option<Day>,
    /// What was done. One that names the line of a claim and no charge is for the charge on that line, and one that
    /// names only a claim for all that is on it.
    #[serde(default)]
    pub services: Vec<PaidService>,
    /// How much of the payment. Less than nothing takes something back.
    pub amount_cents: i32,
    /// Who bears it, when it is an adjustment and not money.
    pub adjustment_group_code: Option<AdjustmentGroup>,
    /// The code of the reason for the adjustment.
    pub adjustment_reason_code: Option<String>,
    /// When it was applied.
    pub applied_at: Instant,
    /// Anything else there is to say about it.
    pub note: Option<String>,
    /// The part of the same payment that this one takes back. Each part is taken back by another one when the payment is
    /// voided or refunded, so together they come to nothing. Release 0.5.0 left the parts of such a payment as they were.
    pub reverses_allocation_id: Option<Uuid>,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

/// Something that was done, and that a part of a payment is for.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaidService {
    /// The charge for it. That tells two of them apart that are called the same.
    pub charge_item_id: Uuid,
    /// The words of that charge.
    pub display: String,
}

impl From<ChargeItem> for PaidService {
    fn from(charge: ChargeItem) -> Self {
        Self {
            charge_item_id: charge.id,
            display: charge.display,
        }
    }
}

impl From<PaymentAllocation> for AllocationAnswer {
    fn from(row: PaymentAllocation) -> Self {
        Self {
            id: row.id,
            payment_id: row.payment_id,
            patient_id: row.patient_id,
            claim_id: row.claim_id,
            claim_line_id: row.claim_line_id,
            charge_item_id: row.charge_item_id,
            encounter_id: None,
            service_date: None,
            services: Vec::new(),
            amount_cents: row.amount_cents,
            adjustment_group_code: AdjustmentGroup::named(row.adjustment_group_code.as_deref()),
            adjustment_reason_code: row.adjustment_reason_code,
            applied_at: row.applied_at,
            note: row.note,
            reverses_allocation_id: row.reverses_allocation_id,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const PAYMENTS: Resource = Resource {
    path: path::PAYMENTS,
    one: "payment",
    many: "payments",
    operation: "Payment",
    tag: "payments",
    read: Permission::PaymentRead,
    write: Permission::PaymentWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    let which = "Payment id (UUIDv7).";
    let mut routes = vec![
        PAYMENTS.list(list).describe(
            "Money in, from a patient or from a payer. Allocations supplied on the create are \
             written in the same transaction, so a payment never exists without knowing what it was \
             applied to. With `settles` the balances of its statements are brought up to date in it as \
             well.",
        ),
        PAYMENTS
            .create(record)
            .says(
                409,
                "There is a payment with this `id` already, it settles a statement in another currency, or \
                 something else is open by now than `stillOpen` says.",
            ),
        PAYMENTS.read(read),
        PAYMENTS.update(correct),
        Route::new(
            Method::GET,
            path::allocations("{id}"),
            needs(Permission::PaymentRead, allocations),
            About {
                operation: "listPaymentAllocations",
                tag: PAYMENTS.tag,
                summary: "List what a payment was applied to.",
                description: "Oldest first. A patient balance is charges minus these.",
                answers: &[(200, "The allocations.")],
            },
        )
        .id_is(which),
    ];
    let steps = [
        Route::new(
            Method::POST,
            path::post_payment("{id}"),
            needs(Permission::PaymentWrite, post),
            About {
                operation: "postPayment",
                tag: PAYMENTS.tag,
                summary: "Post a pending payment.",
                description: "PENDING becomes POSTED; `postedAt` and the acting principal are \
                    stamped.",
                answers: &[(200, "The posted payment.")],
            },
        ),
        Route::new(
            Method::POST,
            path::void_payment("{id}"),
            needs(Permission::PaymentWrite, void),
            About {
                operation: "voidPayment",
                tag: PAYMENTS.tag,
                summary: "Void a payment.",
                description: "PENDING and POSTED payments become VOIDED. What the payment was \
                    applied to is taken back with negative allocations, as by a refund.",
                answers: &[(200, "The voided payment.")],
            },
        ),
        Route::new(
            Method::POST,
            path::refund_payment("{id}"),
            needs(Permission::PaymentWrite, refund),
            About {
                operation: "refundPayment",
                tag: PAYMENTS.tag,
                summary: "Refund a posted payment.",
                description: "POSTED becomes REFUNDED. FAILED, VOIDED and REFUNDED are terminal. \
                    The refund itself is recorded as a negative allocation, never by editing the \
                    original amount.",
                answers: &[(200, "The refunded payment.")],
            },
        ),
    ];
    let not_now = "The record is not in a state that allows this";
    let [post, void, refund] = steps.map(|step| step.id_is(which));
    // Whoever gives money back is not refused for the currency of a statement.
    routes.extend([
        post.says(
            409,
            &format!("{not_now}, or it settles a statement in another currency."),
        ),
        void.says(409, &format!("{not_now}.")),
        refund.says(409, &format!("{not_now}.")),
    ]);
    routes
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<PaymentQuery>,
) -> Result<Json<Page<PaymentAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("payerId", query.payer_id)
        .maybe_is("remittanceId", query.remittance_id)
        .maybe_is("status", query.status)
        .maybe_is("source", query.source)
        .within("receivedAt", query.from, query.to);
    let order = match query.sort {
        PaymentSort::ReceivedAt => query.order.of("receivedAt"),
        PaymentSort::AmountCents => query.order.of("amountCents"),
        PaymentSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<Payment>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(PaymentAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<PaymentAnswer>, Problem> {
    Ok(Json(caller.read::<Payment>(id).await?.into()))
}

/// What is written about a new payment, which is more than whoever records it says.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Recorded {
    #[serde(flatten)]
    payment: NewPayment,
    posted_at: Option<Instant>,
    posted_by_id: Option<Uuid>,
}

async fn record(
    caller: &mut Caller,
    Body(mut payment): Body<NewPayment>,
) -> Result<Created<PaymentAnswer>, Problem> {
    let allocations = payment.allocations.take().unwrap_or_default();
    let is_posted = payment.status == Some(PaymentStatus::Posted);
    // One that has not come yet settles nothing.
    let settles = payment.settles.take().filter(|_| is_posted);
    let still_open = payment.still_open.take().unwrap_or_default();
    let recorded = Recorded {
        payment,
        posted_at: is_posted.then(|| caller.now()),
        posted_by_id: caller.staff().await?.filter(|_| is_posted),
    };
    let payment: Payment = caller.insert(&recorded).await?;
    // Nothing is applied to anything yet, so this is as it was before it came.
    let patients = allocations.iter().map(|part| part.patient_id);
    let owed = Owed::of(caller, settles, Filter::default(), patients).await?;
    owed.are_still(caller, &still_open).await?;
    let parts = caller.insert_parts(&payment, allocations).await?;
    owed.settle(caller, &payment.currency, &parts).await?;
    Ok(Created::at(path::payment(payment.id), payment.into()))
}

async fn correct(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<PaymentChange>,
) -> Result<Json<PaymentAnswer>, Problem> {
    let payment = caller.hold::<Payment>(id).await?;
    Ok(Json(caller.update(payment, &change).await?.into()))
}

/// Where a payment can go from here.
const fn next(status: PaymentStatus) -> &'static [PaymentStatus] {
    use PaymentStatus::{Failed, Pending, Posted, Refunded, Voided};
    match status {
        Pending => &[Posted, Voided],
        Posted => &[Refunded, Voided],
        Failed | Refunded | Voided => &[],
    }
}

/// A payment that can go to this state from the one it is in. Nobody else can move it meanwhile.
async fn ready(caller: &mut Caller, id: Uuid, to: PaymentStatus) -> Result<Held<Payment>, Problem> {
    let payment = caller.hold::<Payment>(id).await?;
    transition("payment", payment.status, to, next(payment.status))?;
    Ok(payment)
}

async fn post(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(said): MaybeBody<PaymentMove>,
) -> Result<Json<PaymentAnswer>, Problem> {
    let payment = ready(caller, id, PaymentStatus::Posted).await?;
    let (parts, owed) = paid(caller, &payment, said.settles, Filter::default()).await?;
    let posted = json!({
        "status": PaymentStatus::Posted,
        "note": said.noted(&payment),
        "postedAt": caller.now(),
        "postedById": caller.user().await?,
    });
    let payment = caller.update(payment, &posted).await?;
    owed.settle(caller, &payment.currency, &parts).await?;
    Ok(Json(payment.into()))
}

async fn void(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(said): MaybeBody<PaymentMove>,
) -> Result<Json<PaymentAnswer>, Problem> {
    undo(caller, id, PaymentStatus::Voided, said).await
}

async fn refund(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(said): MaybeBody<PaymentMove>,
) -> Result<Json<PaymentAnswer>, Problem> {
    undo(caller, id, PaymentStatus::Refunded, said).await
}

/// Ends a payment, and takes back everything it was applied to.
///
/// What a patient owes is what was charged minus what was allocated, whatever became of the payment. So
/// every allocation gets a counterpart, and together they come to nothing. Adjustments are among them:
/// whoever takes the money back takes back the decision that came with it.
///
/// It happens once and to all of it. While one person does it another waits, and is then told that it
/// is done, so nobody can give back more than there is.
async fn undo(
    caller: &mut Caller,
    id: Uuid,
    to: PaymentStatus,
    said: PaymentMove,
) -> Result<Json<PaymentAnswer>, Problem> {
    let payment = ready(caller, id, to).await?;
    // A statement in another currency never counted it, so that is no reason to keep the money.
    let alike = Filter::default().starts_with("currency", &payment.currency);
    let (parts, owed) = paid(caller, &payment, said.settles, alike).await?;
    let undone = json!({ "status": to, "note": said.noted(&payment) });
    let payment = caller.update(payment, &undone).await?;
    for part in &parts {
        let counterpart = json!({
            "paymentId": part.payment_id,
            "patientId": part.patient_id,
            "claimId": part.claim_id,
            "claimLineId": part.claim_line_id,
            "chargeItemId": part.charge_item_id,
            // In 64 bits, because the opposite of the smallest number the column can hold does not fit
            // into it. It is refused there, and does not turn into another number here.
            "amountCents": -i64::from(part.amount_cents),
            "adjustmentGroupCode": part.adjustment_group_code,
            "adjustmentReasonCode": part.adjustment_reason_code,
            "appliedAt": caller.now(),
            "note": said.reason.as_ref().or(said.note.as_ref()),
            "reversesAllocationId": part.id,
        });
        caller.insert::<PaymentAllocation>(&counterpart).await?;
    }
    owed.settle(caller, &payment.currency, &parts).await?;
    Ok(Json(payment.into()))
}

/// What a payment was applied to, and those statements of these patients for which this holds, before the payment moves.
async fn paid(
    caller: &mut Caller,
    payment: &Payment,
    settles: Option<bool>,
    which: Filter,
) -> Result<(Vec<PaymentAllocation>, Owed), Problem> {
    let parts = applied(caller, payment.id).await?;
    let patients = parts.iter().map(|part| part.patient_id);
    let owed = Owed::of(caller, settles, which, patients).await?;
    Ok((parts, owed))
}

/// What a payment was applied to, from the oldest to the newest.
///
/// The payment of a payer is in nobody's chart, and what it was applied to is in many. Whoever wants to
/// take it back has to look after each of these patients, and so does whoever wants to see all of it.
async fn applied(caller: &mut Caller, payment: Uuid) -> Result<Vec<PaymentAllocation>, Problem> {
    Ok(applied_without(caller, payment, None).await?.0)
}

/// The same, and when it is asked for without what is in closed accounts, and with how many parts that is.
async fn applied_without(
    caller: &mut Caller,
    payment: Uuid,
    leave_out_closed: Option<Flag>,
) -> Result<(Vec<PaymentAllocation>, Option<u64>), Problem> {
    let filter = Filter::default().is("paymentId", payment);
    let oldest = [Order::Rising("appliedAt")];
    caller.all_open(&filter, &oldest, leave_out_closed).await
}

async fn allocations(
    caller: &mut Caller,
    Id(id): Id,
    Query(query): Query<AllocationQuery>,
) -> Result<Json<Page<AllocationAnswer>>, Problem> {
    let payment: Payment = caller.read(id).await?;
    let (applied, left_out) = applied_without(caller, payment.id, query.leave_out_closed).await?;
    let visits = Visits::of(caller, &applied).await?;
    let applied = Page::whole(applied, 500).map(|part| visits.told(part.into()));
    Ok(Json(Page {
        left_out,
        ..applied
    }))
}

/// What the parts of a payment were for. A receipt says so in words, and an allocation has only
/// identifiers.
struct Visits {
    claims: Vec<Claim>,
    lines: Vec<ClaimLine>,
    charges: Vec<ChargeItem>,
}

impl Visits {
    async fn of(caller: &mut Caller, applied: &[PaymentAllocation]) -> Result<Self, Problem> {
        // An old allocation can name the claim of somebody else. That one is no business of whoever looks
        // after this patient.
        let theirs =
            Filter::default().is_one_of("patientId", applied.iter().map(|part| part.patient_id));
        // A part can name nothing but a line of a claim. That line says which claim it is.
        let on_a_claim: Vec<ClaimLine> = caller.unseen().named_by(applied).await?;
        let on_a_claim = on_a_claim.iter().map(|line| line.claim_id);
        let named = applied.iter().filter_map(|part| part.claim_id);
        let named = theirs.clone().is_one_of("id", named.chain(on_a_claim));
        let claims: Vec<Claim> = caller.all(&named, &[]).await?;
        let lines = caller.parts(&claims, &[]).await?;
        let charges = theirs.either([
            Filter::default()
                .is_one_of("id", applied.iter().filter_map(|part| part.charge_item_id)),
            Filter::default()
                .is_one_of("encounterId", claims.iter().map(|claim| claim.encounter_id)),
        ]);
        let order = [Order::Rising("serviceDate"), Order::Rising("id")];
        let charges = caller.all(&charges, &order).await?;
        Ok(Self {
            claims,
            lines,
            charges,
        })
    }

    /// Whether this claim is about this charge. An old one can say nothing about what it is about. That is then the whole
    /// visit.
    fn is_about(&self, claim: &Claim, charge: &ChargeItem) -> bool {
        let lines = self.lines.iter().filter(|line| line.claim_id == claim.id);
        let mut named = lines.map(|line| line.charge_item_id).peekable();
        claim.encounter_id == charge.encounter_id
            && (named.peek().is_none() || named.any(|named| named == charge.id))
    }

    fn told(&self, mut part: AllocationAnswer) -> AllocationAnswer {
        let mut claims = self.claims.iter();
        let claim = claims.find(|claim| Some(claim.id) == part.claim_id);
        let mut lines = self.lines.iter();
        let line = lines.find(|line| Some(line.id) == part.claim_line_id);
        let its_charge = line.map(|line| line.charge_item_id);
        let is_for = |charge: &&ChargeItem| match part.charge_item_id.or(its_charge) {
            Some(id) => charge.id == id,
            None => claim.is_some_and(|claim| self.is_about(claim, charge)),
        };
        // A payment can be for several patients. Each part says what was done for its own.
        let theirs = |charge: &&ChargeItem| charge.patient_id == part.patient_id;
        let mut about: Vec<_> = self.charges.iter().filter(theirs).filter(is_for).collect();
        // What was taken off the visit is named only when nothing else is left that it can be for.
        let stands = |charge: &&ChargeItem| charge.status != ChargeItemStatus::Voided;
        if about.iter().any(stands) {
            about.retain(stands);
        }
        part.encounter_id = about.first().map(|charge| charge.encounter_id);
        part.service_date = about.first().map(|charge| charge.service_date);
        part.services = about.into_iter().cloned().map(PaidService::from).collect();
        part
    }
}
