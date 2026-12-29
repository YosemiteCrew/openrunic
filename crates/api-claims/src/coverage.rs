//! Coverage: the policies of a patient, which of them is asked first, and whether one covers a day.

use openrunic_api_core::{
    About, Body, Caller, Change, Created, Direction, Id, Json, MaybeBody, Method, Page, Paging,
    Permission, Problem, Query, Resource, Route, needs, transition,
};
use openrunic_database::{
    Filter,
    tables::registration::{Coverage, CoverageRank, CoverageStatus},
};
use openrunic_schema::{Broken, Day, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{WRONG_STATE, path};

/// Which coverage records to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverageQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Of this patient.
    pub patient_id: Option<Uuid>,
    /// With this payer.
    pub payer_id: Option<Uuid>,
    /// In this place among the policies of the patient.
    pub rank: Option<CoverageRank>,
    /// In this state.
    pub status: Option<CoverageStatus>,
    /// What to sort by.
    #[serde(default)]
    pub sort: CoverageSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of coverage records can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CoverageSort {
    /// By rank, so the payer who is asked first comes first.
    #[default]
    Rank,
    /// By when the policy began.
    EffectiveFrom,
    /// By when it was recorded.
    CreatedAt,
}

/// A policy to record.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewCoverage {
    /// Whose it is.
    pub patient_id: Uuid,
    /// Who pays.
    pub payer_id: Uuid,
    /// The number the payer knows the patient by.
    #[schemars(length(min = 1, max = 64))]
    pub member_id: String,
    /// Everything that can be told later.
    #[serde(flatten)]
    pub details: CoverageDetails,
}

impl Rules for NewCoverage {
    fn check(&self, broken: &mut Broken<'_>) {
        self.details.check(broken);
    }
}

/// What to change about a policy. What is not mentioned stays as it is.
///
/// The patient and the payer cannot be changed. A policy of somebody else is one that was entered in
/// error, and every claim that was built from it still has to say what was billed.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverageChange {
    /// The number the payer knows the patient by.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub member_id: Option<String>,
    /// Everything else.
    #[serde(flatten)]
    pub details: CoverageDetails,
}

// Its days are compared with those that stay as they are, so that is asked once the policy has been read.
impl Rules for CoverageChange {}

/// What there may be to say about a policy besides whose it is and its number.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverageDetails {
    /// Whether it is asked first, second or third. It is the first unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rank: Option<CoverageRank>,
    /// What state it is in. It is active unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<CoverageStatus>,
    /// The number of the group it belongs to.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub group_number: Option<String>,
    /// What the plan is called.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub plan_name: Option<String>,
    /// What the patient is to the subscriber, such as `self`, `spouse` or `child`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub subscriber_relationship_code: Option<String>,
    /// The given name of the subscriber.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 128))]
    pub subscriber_given_name: Option<String>,
    /// The family name of the subscriber.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 128))]
    pub subscriber_family_name: Option<String>,
    /// The date of birth of the subscriber.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscriber_birth_date: Option<Day>,
    /// The first day it covers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective_from: Option<Day>,
    /// The last day it covers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective_to: Option<Day>,
    /// What the patient pays at each visit.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0))]
    pub copay_cents: Option<i32>,
    /// What the patient pays in a year before the payer does.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0))]
    pub deductible_cents: Option<i32>,
    /// Whether the payer pays the practice and not the patient.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accept_assignment: Option<bool>,
}

impl CoverageDetails {
    fn check(&self, broken: &mut Broken<'_>) {
        let in_order = in_order(self.effective_from, self.effective_to);
        broken.unless(in_order, "effectiveTo", ENDS_AFTER_IT_BEGAN);
    }
}

/// Whether a policy does not end before it began. One that is open at an end does not.
fn in_order(from: Option<Day>, to: Option<Day>) -> bool {
    from.zip(to).is_none_or(|(from, to)| to >= from)
}

const ENDS_AFTER_IT_BEGAN: &str = "effectiveTo must not precede effectiveFrom";

/// A policy.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverageAnswer {
    /// Which one.
    pub id: Uuid,
    /// Whose it is.
    pub patient_id: Uuid,
    /// Who pays.
    pub payer_id: Uuid,
    /// Whether it is asked first, second or third.
    pub rank: CoverageRank,
    /// What state it is in.
    pub status: CoverageStatus,
    /// The number the payer knows the patient by.
    pub member_id: String,
    /// The number of the group it belongs to.
    pub group_number: Option<String>,
    /// What the plan is called.
    pub plan_name: Option<String>,
    /// Who took it out.
    pub subscriber: Subscriber,
    /// The first day it covers.
    pub effective_from: Option<Day>,
    /// The last day it covers.
    pub effective_to: Option<Day>,
    /// What the patient pays at each visit.
    pub copay_cents: Option<i32>,
    /// What the patient pays in a year before the payer does.
    pub deductible_cents: Option<i32>,
    /// Whether the payer pays the practice and not the patient.
    pub accept_assignment: bool,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

/// Who took a policy out. That is often the patient, and then only the relationship is filled in.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Subscriber {
    /// What the patient is to them, such as `self`, `spouse` or `child`.
    pub relationship_code: String,
    /// The given name.
    pub given_name: Option<String>,
    /// The family name.
    pub family_name: Option<String>,
    /// The date of birth.
    pub birth_date: Option<Day>,
}

impl From<Coverage> for CoverageAnswer {
    fn from(row: Coverage) -> Self {
        Self {
            id: row.id,
            patient_id: row.patient_id,
            payer_id: row.payer_id,
            rank: row.rank,
            status: row.status,
            member_id: row.member_id,
            group_number: row.group_number,
            plan_name: row.plan_name,
            subscriber: Subscriber {
                relationship_code: row.subscriber_relationship_code,
                given_name: row.subscriber_given_name,
                family_name: row.subscriber_family_name,
                birth_date: row.subscriber_birth_date,
            },
            effective_from: row.effective_from,
            effective_to: row.effective_to,
            copay_cents: row.copay_cents,
            deductible_cents: row.deductible_cents,
            accept_assignment: row.accept_assignment,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// Which day to ask about.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EligibilityQuestion {
    /// The day of the service.
    pub service_date: Day,
}

impl Rules for EligibilityQuestion {}

/// Whether a policy covers a day, going by what the practice has written down about it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EligibilityAnswer {
    /// Which policy.
    pub coverage_id: Uuid,
    /// Whose it is.
    pub patient_id: Uuid,
    /// Who pays.
    pub payer_id: Uuid,
    /// The day that was asked about.
    pub service_date: Day,
    /// Whether it covers that day.
    pub eligible: bool,
    /// Whether the policy is asked first, second or third.
    pub rank: CoverageRank,
    /// What state it is in.
    pub status: CoverageStatus,
    /// What the plan is called.
    pub plan_name: Option<String>,
    /// The number the payer knows the patient by.
    pub member_id: String,
    /// What the patient pays at each visit.
    pub copay_cents: Option<i32>,
    /// What the patient pays in a year before the payer does.
    pub deductible_cents: Option<i32>,
    /// Why it does not cover that day. There is none exactly when it does.
    pub reasons: Vec<String>,
    /// Who says so.
    pub determination: Determination,
    /// When it was asked.
    pub determined_at: Instant,
}

/// Who says that a policy covers a day.
///
/// It stands in the answer and not only in the documentation, so that nobody takes one of these for
/// the word of a payer.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Determination {
    /// The practice's own record of the policy. No payer was asked.
    Local,
}

const COVERAGE: Resource = Resource {
    path: path::COVERAGE,
    one: "coverage record",
    many: "coverage records",
    operation: "Coverage",
    tag: "coverage",
    read: Permission::CoverageRead,
    write: Permission::CoverageWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    vec![
        COVERAGE.list(list).describe(
            "The coordination-of-benefits list for one chart is `patientId` sorted by `rank`, which \
             is why that is the default sort.",
        ),
        COVERAGE.create(record),
        COVERAGE.read(read),
        COVERAGE.update(change),
        Route::new(
            Method::POST,
            path::eligibility("{id}"),
            needs(COVERAGE.read, determine),
            About {
                operation: "checkCoverageEligibility",
                tag: COVERAGE.tag,
                summary: "Determine eligibility for a service date, locally.",
                description: "A local determination, with no clearing-house exchange behind it: it \
                              answers whether the stored policy covers the given service date, and \
                              what the plan says the copay and deductible are. The answer names \
                              itself `local` so it cannot be mistaken for a payer response. A \
                              coverage record in ENTERED_IN_ERROR is refused rather than answered.",
                answers: &[(200, "The determination.")],
            },
        )
        .id_is("Coverage record id (UUIDv7).")
        .says(409, WRONG_STATE),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<CoverageQuery>,
) -> Result<Json<Page<CoverageAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("payerId", query.payer_id)
        .maybe_is("rank", query.rank)
        .maybe_is("status", query.status);
    let order = match query.sort {
        CoverageSort::Rank => query.order.of("rank"),
        CoverageSort::EffectiveFrom => query.order.of("effectiveFrom"),
        CoverageSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<Coverage>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(CoverageAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<CoverageAnswer>, Problem> {
    Ok(Json(caller.read::<Coverage>(id).await?.into()))
}

async fn record(
    caller: &mut Caller,
    Body(new): Body<NewCoverage>,
) -> Result<Created<CoverageAnswer>, Problem> {
    let coverage: Coverage = caller.insert(&new).await?;
    Ok(Created::at(path::coverage(coverage.id), coverage.into()))
}

async fn change(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<CoverageChange>,
) -> Result<Json<CoverageAnswer>, Problem> {
    let coverage = caller.hold::<Coverage>(id).await?;
    // Moving only one end can put the two in the wrong order as well as moving both. A policy in which
    // they already are can still be marked as entered in error.
    let (from, to) = (change.details.effective_from, change.details.effective_to);
    let moves = from.is_some() || to.is_some();
    if moves
        && !in_order(
            from.or(coverage.effective_from),
            to.or(coverage.effective_to),
        )
    {
        return Err(Problem::invalid("effectiveTo", ENDS_AFTER_IT_BEGAN));
    }
    Ok(Json(caller.update(coverage, &change).await?.into()))
}

/// Says whether a policy covers a day. Every reason against it is a fact about the policy as it is
/// written down here, and the answer says so.
async fn determine(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(question): MaybeBody<EligibilityQuestion>,
) -> Result<Json<EligibilityAnswer>, Problem> {
    let coverage: Coverage = caller.read(id).await?;
    if coverage.status == CoverageStatus::EnteredInError {
        // This was never a policy of the patient. "Not eligible" would sound as if somebody had looked
        // at one.
        transition("coverage record", "ENTERED_IN_ERROR", "DETERMINED", &[])?;
    }
    let day = question.service_date;
    let reasons = [
        (
            coverage.status == CoverageStatus::Cancelled,
            "The coverage is cancelled.",
        ),
        (
            coverage.status == CoverageStatus::Draft,
            "The coverage has not been verified.",
        ),
        (
            coverage.effective_from.is_some_and(|from| day < from),
            "The service date precedes the policy effective date.",
        ),
        (
            coverage.effective_to.is_some_and(|to| day > to),
            "The service date falls after the policy end date.",
        ),
    ];
    let reasons = reasons.into_iter().filter(|(applies, _)| *applies);
    let reasons: Vec<_> = reasons.map(|(_, reason)| reason.to_owned()).collect();
    Ok(Json(EligibilityAnswer {
        coverage_id: coverage.id,
        patient_id: coverage.patient_id,
        payer_id: coverage.payer_id,
        service_date: day,
        eligible: reasons.is_empty(),
        rank: coverage.rank,
        status: coverage.status,
        plan_name: coverage.plan_name,
        member_id: coverage.member_id,
        copay_cents: coverage.copay_cents,
        deductible_cents: coverage.deductible_cents,
        reasons,
        determination: Determination::Local,
        determined_at: caller.now(),
    }))
}
