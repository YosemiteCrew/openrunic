//! `referrals.reviewPreparation`: what a referral still needs, what has happened, and whose turn it
//! is.
//!
//! All of it is worked out by code from what is stored. The model says which referral and nothing
//! else, so an answer that is spoken and one that is typed say the same. It only reads: sending a
//! referral, making the appointment, recording the report and closing it are buttons on the
//! referral's own screen. The priority the practice gave it is not repeated here, because this
//! ranks nothing.
//!
//! A report the person may not read is `unavailable` and never `present`. The report is what a
//! referral waits for, and calling it filed because the referral carries an id would make it look
//! finished when it is not.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::shared::{Nullable, Source};
use crate::{Context, Definition, Error, Request, Surface, Tier, Tool};

const ID: &str = "referrals.reviewPreparation";

const REPORT: &str = "specialist-report";

/// Reviews one referral of the patient whose chart is open.
#[must_use]
pub fn referrals_review_preparation() -> Tool {
    let definition = Definition {
        id: ID,
        tier: Tier::Read,
        surface: Surface::Staff,
        scopes: &["order.read", "document.read"],
        summary: "Reads a referral's preparation checklist, what has been recorded so far, and who acts next.",
        activity: "Checking the referral",
        most_rows: 1,
        open_chart_only: true,
    };
    Tool::new(definition, review)
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReferralReference {
    referral_id: Uuid,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Referral {
    id: String,
    patient_id: String,
    referred_by_id: String,
    status: String,
    receiving_practice: String,
    receiving_npi: Nullable<String>,
    receiving_phone: Nullable<String>,
    reason_codes: Vec<String>,
    authorisation_number: Nullable<String>,
    sent_at: Nullable<String>,
    scheduled_for: Nullable<String>,
    seen_at: Nullable<String>,
    report_received_at: Nullable<String>,
    report_document_id: Nullable<Uuid>,
    awaiting: Nullable<String>,
    updated_at: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Document {
    id: String,
    patient_id: Nullable<String>,
    status: String,
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
struct Preparation {
    query_ran: String,
    referral_id: String,
    patient_id: String,
    /// When the referral last changed. It is the same before and after everything else was read.
    source_version: String,
    #[schemars(length(max = 32))]
    status: String,
    lifecycle: [Fact; 5],
    checklist: [Item; 4],
    /// Whether every item is there. A referral that lacks something is said to lack it.
    all_present: bool,
    #[schemars(length(max = 64))]
    awaiting: Nullable<String>,
    next_owner: Owner,
}

/// Something that happens to a referral, and whether it has.
#[derive(Deserialize, JsonSchema, Serialize)]
struct Fact {
    fact: String,
    recorded: bool,
    /// As it is stored. Writing it as a time of day takes the reader's time zone.
    at: Nullable<String>,
    source: Source,
}

/// Something a referral needs: `present`, `missing` or `unavailable`.
#[derive(Deserialize, JsonSchema, Serialize)]
struct Item {
    item: String,
    state: String,
    /// Why it is not there, in the words of somebody who works on referrals.
    #[schemars(length(max = 256))]
    reason: Nullable<String>,
    /// Where that was read. Nothing, when there is nowhere to look.
    source: Nullable<Source>,
}

/// Who has to do something next.
#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
struct Owner {
    party: String,
    /// The clinician, when it is theirs.
    staff_id: Nullable<String>,
    /// The other practice as it is recorded, when it is theirs.
    #[schemars(length(max = 200))]
    practice: Nullable<String>,
    source: Source,
}

async fn review(asked: ReferralReference, context: Context) -> Result<Preparation, Error> {
    let referral = read(asked.referral_id, &context).await?;
    let report = report(&referral, &context).await?;
    // The report was looked at as this version of the referral names it. If anything changed in the
    // meantime, an answer would describe a referral that no longer exists.
    if read(asked.referral_id, &context).await?.updated_at != referral.updated_at {
        return Err(Error::Failed(
            "The referral changed while it was being read. Ask again for its current state."
                .to_owned(),
        ));
    }
    Ok(preparation(referral, report))
}

async fn read(referral: Uuid, context: &Context) -> Result<Referral, Error> {
    let request = Request::get(format!("/bff/v0/referrals/{referral}"), Vec::new());
    context.read(ID, "a referral", request).await
}

/// The specialist's report, as far as this person can see it.
///
/// That they may not see it is one thing, that there is none is another, and that it is there is a
/// third. Any other failure is the API's, and is passed on.
async fn report(referral: &Referral, context: &Context) -> Result<Item, Error> {
    let Some(id) = referral.report_document_id.0 else {
        let reason = if referral.report_received_at.0.is_none() {
            "No report has been received."
        } else {
            "A report was recorded as received but no document is filed against it."
        };
        return Ok(item(REPORT, Some(reason), None));
    };
    let unavailable = || Item {
        state: "unavailable".to_owned(),
        ..item(
            REPORT,
            Some("The report document cannot be read with your access."),
            Some(source(referral, "reportDocumentId")),
        )
    };
    let request = Request::get(format!("/bff/v0/documents/{id}"), Vec::new());
    let document: Document = match context.read(ID, "a document", request).await {
        Err(Error::Refused {
            status: 403 | 404, ..
        }) => return Ok(unavailable()),
        document => document?,
    };
    // A document in another chart is not this patient's report, whatever the referral says.
    if document.patient_id.0.as_ref() != Some(&referral.patient_id) {
        return Ok(unavailable());
    }
    let missing = match document.status.as_str() {
        "FILED" => None,
        "INBOX" => Some("The report is in the inbox and has not been filed."),
        _ => Some("The report document was superseded or entered in error."),
    };
    let source = Source::new("Document", document.id, "status");
    Ok(item(REPORT, missing, Some(source)))
}

fn preparation(referral: Referral, report: Item) -> Preparation {
    let source = |field| source(&referral, field);
    let fact = |fact: &str, at: &Nullable<String>, field| Fact {
        fact: fact.to_owned(),
        recorded: at.0.is_some(),
        at: Nullable(at.0.clone()),
        source: source(field),
    };
    let needs = |name, is_there: bool, reason, field| {
        item(name, (!is_there).then_some(reason), Some(source(field)))
    };
    let (npi, phone) = (&referral.receiving_npi.0, &referral.receiving_phone.0);
    let checklist = [
        needs(
            "reason-codes",
            !referral.reason_codes.is_empty(),
            "No reason code is recorded.",
            "reasonCodes",
        ),
        needs(
            "receiving-contact",
            npi.is_some() || phone.is_some(),
            "Neither an NPI nor a phone number is recorded for the receiving practice.",
            if npi.is_some() {
                "receivingNpi"
            } else {
                "receivingPhone"
            },
        ),
        needs(
            "authorisation-number",
            referral.authorisation_number.0.is_some(),
            "No authorisation number is recorded.",
            "authorisationNumber",
        ),
        report,
    ];
    let lifecycle = [
        fact("sent", &referral.sent_at, "sentAt"),
        fact("scheduled", &referral.scheduled_for, "scheduledFor"),
        fact("seen", &referral.seen_at, "seenAt"),
        fact(
            "report-received",
            &referral.report_received_at,
            "reportReceivedAt",
        ),
        // When a referral was completed is not stored. The status says that it was, and the date of
        // the report says nothing about it.
        Fact {
            fact: "completed".to_owned(),
            recorded: referral.status == "COMPLETED",
            at: Nullable(None),
            source: source("status"),
        },
    ];
    Preparation {
        query_ran: format!("referral preparation for {}", referral.id),
        next_owner: next_owner(&referral),
        lifecycle,
        all_present: checklist.iter().all(|item| item.state == "present"),
        checklist,
        referral_id: referral.id,
        patient_id: referral.patient_id,
        source_version: referral.updated_at,
        status: referral.status,
        awaiting: referral.awaiting,
    }
}

/// Whose turn it is.
///
/// Between sending a referral and the report coming back everything is up to the other practice: it
/// makes the appointment, sees the patient and writes. Before that, and when it declined, the
/// clinician who referred has to do something. When a referral is over, nobody has to.
fn next_owner(referral: &Referral) -> Owner {
    let (party, field) = match referral.status.as_str() {
        "COMPLETED" | "CANCELLED" | "ENTERED_IN_ERROR" => ("none", "status"),
        "DRAFT" | "DECLINED" => ("referring-clinician", "referredById"),
        _ => ("receiving-practice", "receivingPractice"),
    };
    let when = |owner: &str, id: &String| Nullable((party == owner).then(|| id.clone()));
    Owner {
        party: party.to_owned(),
        staff_id: when("referring-clinician", &referral.referred_by_id),
        practice: when("receiving-practice", &referral.receiving_practice),
        source: source(referral, field),
    }
}

/// Something a referral needs, which is there unless there is a reason why it is missing.
fn item(name: &str, missing: Option<&str>, source: Option<Source>) -> Item {
    let state = if missing.is_some() {
        "missing"
    } else {
        "present"
    };
    Item {
        item: name.to_owned(),
        state: state.to_owned(),
        reason: Nullable(missing.map(str::to_owned)),
        source: Nullable(source),
    }
}

fn source(referral: &Referral, field: &str) -> Source {
    Source::new("Referral", &referral.id, field)
}
