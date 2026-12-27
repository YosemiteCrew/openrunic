//! Remittances: what a payer says it paid, line by line, and turning that into a payment.

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use openrunic_api_core::{
    About, AdjustmentGroup, Body, Caller, Change, Created, Direction, Id, Json, MaybeBody, Method,
    Nothing, Page, Paging, PaymentAnswer, Permission, Problem, Query, Resource, Route, needs,
    transition,
};
use openrunic_database::{
    Filter, Order,
    tables::financial::{
        Claim, ClaimLine, Payment, PaymentAllocation, PaymentMethod, PaymentSource, PaymentStatus,
        Remittance, RemittanceLine, RemittanceStatus,
    },
};
use openrunic_schema::{Broken, Day, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{WRONG_STATE, claims::object, path, total};

/// Which remittances to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemittanceQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// From this payer.
    pub payer_id: Option<Uuid>,
    /// In this state.
    pub status: Option<RemittanceStatus>,
    /// Received at this moment or later.
    pub from: Option<Instant>,
    /// Received before this moment. So a day is from its midnight to the next one.
    pub to: Option<Instant>,
    /// What to sort by.
    #[serde(default)]
    pub sort: RemittanceSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of remittances can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RemittanceSort {
    /// By when it was received.
    #[default]
    ReceivedAt,
    /// By how much was paid.
    TotalPaidCents,
    /// By when it was recorded.
    CreatedAt,
}

/// A remittance to record, with its lines.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewRemittance {
    /// What stands in the remittance itself.
    #[serde(flatten)]
    pub remittance: RemittanceFields,
    /// What was paid, service by service.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 5000))]
    pub lines: Option<Vec<NewRemittanceLine>>,
}

/// What stands in a remittance, apart from its lines.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemittanceFields {
    /// Who paid.
    pub payer_id: Uuid,
    /// What state it is in. It is received unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<RemittanceStatus>,
    /// How much was paid. That is what the lines add up to unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0))]
    pub total_paid_cents: Option<i32>,
    /// When it was received. It is now unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub received_at: Option<Instant>,
    /// What there is to say about the money and the message.
    #[serde(flatten)]
    pub details: RemittanceDetails,
}

impl Rules for NewRemittance {
    fn check(&self, broken: &mut Broken<'_>) {
        let lines = self.lines.as_deref().unwrap_or_default();
        let places: HashSet<_> = lines.iter().map(|line| line.sequence).collect();
        broken.unless(
            places.len() == lines.len(),
            "lines",
            "remittance line sequences must be unique",
        );
        // Whatever the total says, the lines are what is handed out when the remittance is posted.
        broken.unless(
            paid(lines).is_some(),
            "lines",
            "the lines pay more than one payment can hold",
        );
    }
}

/// What the lines pay together.
fn paid(lines: &[NewRemittanceLine]) -> Option<i32> {
    total(lines.iter().filter_map(|line| line.paid_cents))
}

/// A line of a remittance to record.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewRemittanceLine {
    /// The claim it is about, when it is known which.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claim_id: Option<Uuid>,
    /// The line of that claim.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claim_line_id: Option<Uuid>,
    /// Its place among the lines. No other line of the remittance has it.
    #[schemars(range(min = 0))]
    pub sequence: i32,
    /// The number the payer gave the claim.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub payer_control_number: Option<String>,
    /// The code of the service.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub code: Option<String>,
    /// How much was asked for. It is below nothing in a line that takes back an earlier one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -2_147_483_647))]
    pub charged_cents: Option<i32>,
    /// How much of that the contract with the payer allows. It is below nothing in a line that takes back an earlier one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -2_147_483_647))]
    pub allowed_cents: Option<i32>,
    /// How much was paid. It is below nothing in a line that takes back an earlier one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -2_147_483_647))]
    pub paid_cents: Option<i32>,
    /// How much is left for the patient to pay. It is below nothing in a line that takes back an earlier one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -2_147_483_647))]
    pub patient_responsibility_cents: Option<i32>,
    /// Whose doing it is that less was paid than was asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adjustment_group_code: Option<AdjustmentGroup>,
    /// The code of the reason for that.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub adjustment_reason_code: Option<String>,
    /// The codes of what the payer remarks on it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 16), inner(length(min = 1, max = 64)))]
    pub remark_codes: Option<Vec<String>>,
    /// The first day of the service.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_date_from: Option<Day>,
    /// Whether it is settled which claim it is about. It is not unless that is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched: Option<bool>,
}

/// What to change about a remittance. What is not mentioned stays as it is.
///
/// The state cannot be changed. A remittance is parsed and then posted, and both are more than another
/// word in a column.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemittanceChange {
    /// How much was paid.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0))]
    pub total_paid_cents: Option<i32>,
    /// Everything else.
    #[serde(flatten)]
    pub details: RemittanceDetails,
}

impl Rules for RemittanceChange {}

/// What there may be to say about a remittance besides who paid how much.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemittanceDetails {
    /// The number of the cheque or of the transfer.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub check_or_eft_number: Option<String>,
    /// When the payer paid.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paid_at: Option<Instant>,
    /// Where the message is kept as it arrived.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 1024))]
    pub raw_storage_key: Option<String>,
    /// What was read out of the message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parsed: Option<Map<String, Value>>,
}

/// How the money of a remittance came in.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemittancePosting {
    /// How it was paid. That is by transfer unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<PaymentMethod>,
}

impl Rules for RemittancePosting {}

/// A remittance.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemittanceAnswer {
    /// Which one.
    pub id: Uuid,
    /// Who paid.
    pub payer_id: Uuid,
    /// What state it is in.
    pub status: RemittanceStatus,
    /// The number of the cheque or of the transfer.
    pub check_or_eft_number: Option<String>,
    /// How much was paid.
    pub total_paid_cents: i32,
    /// When it was received.
    pub received_at: Instant,
    /// When the payer paid.
    pub paid_at: Option<Instant>,
    /// Where the message is kept as it arrived.
    pub raw_storage_key: Option<String>,
    /// What was read out of the message.
    pub parsed: Option<Map<String, Value>>,
    /// How many of its lines nobody has matched to a claim, counted when it was parsed.
    pub exception_count: i32,
    /// When it was posted.
    pub posted_at: Option<Instant>,
    /// Who posted it.
    pub posted_by_id: Option<Uuid>,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<Remittance> for RemittanceAnswer {
    fn from(row: Remittance) -> Self {
        Self {
            id: row.id,
            payer_id: row.payer_id,
            status: row.status,
            check_or_eft_number: row.check_or_eft_number,
            total_paid_cents: row.total_paid_cents,
            received_at: row.received_at,
            paid_at: row.paid_at,
            raw_storage_key: row.raw_storage_key,
            parsed: row.parsed.and_then(object),
            exception_count: row.exception_count,
            posted_at: row.posted_at,
            posted_by_id: row.posted_by_id,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// A line of a remittance.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemittanceLineAnswer {
    /// Which one.
    pub id: Uuid,
    /// Of which remittance.
    pub remittance_id: Uuid,
    /// The claim it is about, when it is known which.
    pub claim_id: Option<Uuid>,
    /// The line of that claim.
    pub claim_line_id: Option<Uuid>,
    /// Whose claim it is, for whoever may read claims.
    pub patient_id: Option<Uuid>,
    /// The number that the claim was sent under, for whoever may read claims.
    pub claim_number: Option<String>,
    /// What the claim says that the payer pays for this service, in cents, for whoever may read claims.
    /// Nothing until the payer has decided.
    pub expected_cents: Option<i32>,
    /// Its place among the lines.
    pub sequence: i32,
    /// The number the payer gave the claim.
    pub payer_control_number: Option<String>,
    /// The code of the service.
    pub code: Option<String>,
    /// How much was asked for.
    pub charged_cents: i32,
    /// How much of that the contract with the payer allows.
    pub allowed_cents: i32,
    /// How much was paid. It is less than nothing when the payer takes back what it paid before.
    pub paid_cents: i32,
    /// How much is left for the patient to pay.
    pub patient_responsibility_cents: i32,
    /// Whose doing it is that less was paid than was asked for.
    pub adjustment_group_code: Option<AdjustmentGroup>,
    /// The code of the reason for that.
    pub adjustment_reason_code: Option<String>,
    /// The codes of what the payer remarks on it.
    pub remark_codes: Vec<String>,
    /// The first day of the service.
    pub service_date_from: Option<Day>,
    /// Whether it is settled which claim it is about.
    pub matched: bool,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl RemittanceLineAnswer {
    /// `claim` is the one that the line is about, if the caller may read claims, and `billed` are its lines.
    fn new(row: RemittanceLine, claim: Option<&Claim>, billed: &[ClaimLine]) -> Self {
        let number = claim.and_then(|claim| claim.control_numbers.get("patientControlNumber"));
        let number = number.and_then(Value::as_str);
        Self {
            id: row.id,
            remittance_id: row.remittance_id,
            claim_id: row.claim_id,
            claim_line_id: row.claim_line_id,
            patient_id: claim.map(|claim| claim.patient_id),
            claim_number: number.map(str::to_owned),
            expected_cents: expected(&row, billed),
            sequence: row.sequence,
            payer_control_number: row.payer_control_number,
            code: row.code,
            charged_cents: row.charged_cents,
            allowed_cents: row.allowed_cents,
            paid_cents: row.paid_cents,
            patient_responsibility_cents: row.patient_responsibility_cents,
            adjustment_group_code: AdjustmentGroup::named(row.adjustment_group_code.as_deref()),
            adjustment_reason_code: row.adjustment_reason_code,
            remark_codes: row.remark_codes,
            service_date_from: row.service_date_from,
            matched: row.matched,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// What the claim says that the payer pays for the service on a line.
///
/// A line that matched names the line of the claim. For the others it is the only one with the same code. Where there are
/// two of them nobody can tell which is meant, so nothing is said.
fn expected(row: &RemittanceLine, billed: &[ClaimLine]) -> Option<i32> {
    let is_same = |line: &&ClaimLine| match row.claim_line_id {
        Some(id) => line.id == id,
        None => Some(&line.code) == row.code.as_ref(),
    };
    let mut same = billed.iter().filter(is_same);
    let line = same.next().filter(|_| same.next().is_none())?;
    // An amount that the payer has not named yet is stored as zero, and only what it allows tells the two apart.
    line.allowed_cents.map(|_| line.paid_cents)
}

/// What came out of parsing a remittance.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedRemittance {
    /// The remittance as it is now.
    pub remittance: RemittanceAnswer,
    /// How many lines it has.
    pub line_count: usize,
    /// How many of them have a claim.
    pub matched_count: usize,
    /// How many have none, and wait for somebody to find it.
    pub exception_count: usize,
}

/// What came out of posting a remittance.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostedRemittance {
    /// The remittance as it is now.
    pub remittance: RemittanceAnswer,
    /// The payment that was made of it.
    pub payment: PaymentAnswer,
    /// How many lines the payment was divided over.
    pub allocation_count: usize,
    /// How much of the payment they got.
    pub allocated_cents: i32,
    /// How many lines got nothing: they have no claim, or the payer paid nothing for them.
    pub skipped_line_count: usize,
}

/// Whoever may read payments may read remittances, because that is what becomes of them.
const REMITTANCES: Resource = Resource {
    path: path::REMITTANCES,
    one: "remittance",
    many: "remittances",
    operation: "Remittance",
    tag: "remittances",
    read: Permission::PaymentRead,
    write: Permission::PaymentWrite,
};

/// How long recording or posting a remittance may take.
///
/// Every line is written by itself, and a payer can send 5,000 of them. One that is not done in time is
/// not there at all, and doing it once more would end in the same way.
const LONGEST: Duration = Duration::from_secs(300);

pub(crate) fn routes() -> Vec<Route> {
    let id = "Remittance id (UUIDv7).";
    vec![
        REMITTANCES.list(list).describe(
            "Electronic remittance advice, one row per 835. Service lines supplied on the create are \
             written in the same transaction.",
        ),
        REMITTANCES.create(record).may_take(LONGEST),
        REMITTANCES.read(read),
        REMITTANCES.update(change),
        Route::new(
            Method::POST,
            path::parse_remittance("{id}"),
            needs(REMITTANCES.write, parse),
            About {
                operation: "parseRemittance",
                tag: REMITTANCES.tag,
                summary: "Parse a received remittance.",
                description: "RECEIVED becomes PARSED and the count of unmatched lines is recorded in \
                              `exceptionCount`, because an unmatched line becomes somebody's work \
                              rather than being silently dropped.",
                answers: &[(200, "What parsing found.")],
            },
        )
        .id_is(id)
        .says(409, WRONG_STATE),
        Route::new(
            Method::POST,
            path::post_remittance("{id}"),
            needs(REMITTANCES.write, post),
            About {
                operation: "postRemittance",
                tag: REMITTANCES.tag,
                summary: "Post a parsed remittance.",
                description: "PARSED and EXCEPTIONS become POSTED. One payment is created for the \
                              advice, with an allocation per matched line. Posting with unmatched \
                              lines is allowed, and the response reports how many were skipped. A \
                              RECEIVED advice cannot be posted: nothing has looked at its lines yet.",
                answers: &[(200, "What posting applied.")],
            },
        )
        .id_is(id)
        .says(409, WRONG_STATE)
        .may_take(LONGEST),
        Route::new(
            Method::GET,
            path::remittance_lines("{id}"),
            needs(REMITTANCES.read, lines),
            About {
                operation: "listRemittanceLines",
                tag: REMITTANCES.tag,
                summary: "List a remittance's service lines.",
                description: "Ordered by `sequence`, which is the order the 835 carries them in.",
                answers: &[(200, "The service lines.")],
            },
        )
        .id_is(id),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<RemittanceQuery>,
) -> Result<Json<Page<RemittanceAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("payerId", query.payer_id)
        .maybe_is("status", query.status)
        .within("receivedAt", query.from, query.to);
    let order = match query.sort {
        RemittanceSort::ReceivedAt => query.order.of("receivedAt"),
        RemittanceSort::TotalPaidCents => query.order.of("totalPaidCents"),
        RemittanceSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<Remittance>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(RemittanceAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<RemittanceAnswer>, Problem> {
    Ok(Json(caller.read::<Remittance>(id).await?.into()))
}

async fn record(
    caller: &mut Caller,
    Body(new): Body<NewRemittance>,
) -> Result<Created<RemittanceAnswer>, Problem> {
    let NewRemittance {
        mut remittance,
        lines,
    } = new;
    let lines = lines.unwrap_or_default();
    // A payer that takes back more than it pays sends nothing. It keeps the rest from what it pays next.
    let arrived = || paid(&lines).map(|paid| paid.max(0));
    remittance.total_paid_cents = remittance.total_paid_cents.or_else(arrived);
    remittance.received_at.get_or_insert(caller.now());
    let remittance: Remittance = caller.insert(&remittance).await?;
    caller
        .insert_parts::<_, RemittanceLine>(&remittance, lines)
        .await?;
    Ok(Created::at(
        path::remittance(remittance.id),
        remittance.into(),
    ))
}

async fn change(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<RemittanceChange>,
) -> Result<Json<RemittanceAnswer>, Problem> {
    let remittance = caller.hold::<Remittance>(id).await?;
    Ok(Json(caller.update(remittance, &change).await?.into()))
}

/// Where a remittance can go from here.
///
/// One that was only received cannot be posted, because nobody has looked at its lines. EXCEPTIONS is
/// for one that needs a person. They can have it parsed once more, or post it as it is.
const fn next(status: RemittanceStatus) -> &'static [RemittanceStatus] {
    use RemittanceStatus::{Exceptions, Parsed, Posted, Received};
    match status {
        Received => &[Parsed],
        Parsed => &[Posted],
        Exceptions => &[Parsed, Posted],
        Posted => &[],
    }
}

/// The lines of a remittance in the order the payer sent them, and whose each claim is that they name.
///
/// A remittance is in nobody's chart, but its lines say what was done for whom, on which day, and what
/// they still owe. So whoever gets to the lines has to look after everybody whose claims they name.
/// Whatever reads the lines does it here.
async fn lines_of(
    caller: &mut Caller,
    remittance: &Remittance,
) -> Result<(Vec<RemittanceLine>, HashMap<Uuid, Claim>), Problem> {
    let order = [Order::Rising("sequence")];
    let lines: Vec<RemittanceLine> = caller.parts([remittance], &order).await?;
    let named: HashSet<_> = lines.iter().filter_map(|line| line.claim_id).collect();
    let claims = Filter::default().is_one_of("id", named);
    let claims = caller.all::<Claim>(&claims, &[]).await?;
    let claims = claims.into_iter().map(|claim| (claim.id, claim));
    Ok((lines, claims.collect()))
}

async fn lines(
    caller: &mut Caller,
    Id(id): Id,
) -> Result<Json<Page<RemittanceLineAnswer>>, Problem> {
    let remittance: Remittance = caller.read(id).await?;
    let (lines, mut claims) = lines_of(caller, &remittance).await?;
    // The front desk may read what was paid, and no claim. It is told nothing that is only on a claim.
    if !caller.may(Permission::ClaimRead) {
        claims.clear();
    }
    let on_claims: Vec<ClaimLine> = caller.parts(claims.values(), &[]).await?;
    let mut billed: HashMap<Uuid, Vec<ClaimLine>> = HashMap::new();
    for line in on_claims {
        billed.entry(line.claim_id).or_default().push(line);
    }
    let answer = |line: RemittanceLine| {
        let claim = line.claim_id.and_then(|id| claims.get(&id));
        let billed = line.claim_id.and_then(|id| billed.get(&id));
        RemittanceLineAnswer::new(line, claim, billed.map_or(&[], Vec::as_slice))
    };
    Ok(Json(Page::whole(lines, 5000).map(answer)))
}

async fn parse(
    caller: &mut Caller,
    Id(id): Id,
    _: MaybeBody<Nothing>,
) -> Result<Json<ParsedRemittance>, Problem> {
    let remittance = caller.hold::<Remittance>(id).await?;
    let to = RemittanceStatus::Parsed;
    transition("remittance", remittance.status, to, next(remittance.status))?;

    let (lines, _) = lines_of(caller, &remittance).await?;
    let matched = lines.iter().filter(|line| line.matched).count();
    let exceptions = lines.len() - matched;
    let parsed = json!({ "status": to, "exceptionCount": exceptions });
    let remittance = caller.update(remittance, &parsed).await?;
    Ok(Json(ParsedRemittance {
        remittance: remittance.into(),
        line_count: lines.len(),
        matched_count: matched,
        exception_count: exceptions,
    }))
}

/// The part of a payment that goes to one line of a claim, as it is written.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Allocation<'a> {
    patient_id: Uuid,
    claim_id: Uuid,
    claim_line_id: Option<Uuid>,
    amount_cents: i32,
    adjustment_group_code: Option<AdjustmentGroup>,
    adjustment_reason_code: Option<&'a str>,
}

/// What a line gets of the payment. It gets nothing when nobody has found its claim, or when the payer
/// paid nothing for it. That is no mistake, and whoever posts is told how many there were.
fn allocation<'a>(
    line: &'a RemittanceLine,
    claims: &HashMap<Uuid, Claim>,
) -> Option<Allocation<'a>> {
    let claim_id = line
        .claim_id
        .filter(|_| line.matched && line.paid_cents != 0)?;
    Some(Allocation {
        patient_id: claims.get(&claim_id)?.patient_id,
        claim_id,
        claim_line_id: line.claim_line_id,
        amount_cents: line.paid_cents,
        adjustment_group_code: AdjustmentGroup::named(line.adjustment_group_code.as_deref()),
        adjustment_reason_code: line.adjustment_reason_code.as_deref(),
    })
}

/// Makes one payment of a remittance, and divides it over the claims.
///
/// The remittance is held from the first line on, so of two who post it at once one makes the payment
/// and the other is told that it is posted. The payment, its parts and the new state are written
/// together or not at all.
async fn post(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(posting): MaybeBody<RemittancePosting>,
) -> Result<Json<PostedRemittance>, Problem> {
    let remittance = caller.hold::<Remittance>(id).await?;
    let to = RemittanceStatus::Posted;
    transition("remittance", remittance.status, to, next(remittance.status))?;
    let (at, by) = (caller.now(), caller.user()?);

    let (lines, claims) = lines_of(caller, &remittance).await?;
    let allocations = lines.iter().filter_map(|line| allocation(line, &claims));
    let allocations: Vec<_> = allocations.collect();
    let allocated = total(allocations.iter().map(|allocation| allocation.amount_cents));
    let too_much = || Problem::conflict("The lines pay more than one payment can hold.");
    let allocated = allocated.ok_or_else(too_much)?;
    let payment = json!({
        "payerId": remittance.payer_id,
        "remittanceId": remittance.id,
        "source": PaymentSource::PayerEra,
        "method": posting.method.unwrap_or(PaymentMethod::Eft),
        "status": PaymentStatus::Posted,
        // What the payer says it paid is what arrived. Where it says nothing, or less than its lines
        // do, the payment still has to hold what is handed out of it.
        "amountCents": remittance.total_paid_cents.max(allocated),
        "reference": remittance.check_or_eft_number,
        "receivedAt": remittance.received_at,
        "postedAt": at,
        "postedById": by,
    });
    let payment: Payment = caller.insert(&payment).await?;
    caller
        .insert_parts::<_, PaymentAllocation>(&payment, &allocations)
        .await?;

    let posted = json!({ "status": to, "postedAt": at, "postedById": by });
    let remittance = caller.update(remittance, &posted).await?;
    Ok(Json(PostedRemittance {
        remittance: remittance.into(),
        payment: payment.into(),
        allocation_count: allocations.len(),
        allocated_cents: allocated,
        skipped_line_count: lines.len() - allocations.len(),
    }))
}
