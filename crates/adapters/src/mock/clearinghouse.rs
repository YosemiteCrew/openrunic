//! A clearinghouse in memory.
//!
//! Being paid is a circle that takes days to go round: a claim goes out, an acknowledgement comes
//! back, then a remittance, then the claim to the second payer. Here it takes milliseconds. What
//! was sent is in the next batch of acknowledgements, and what was acknowledged is in the next
//! batch of remittances, so posting, exceptions and the second payer can be tested at all.
//!
//! The envelopes are as short as they can be and plainly made up. They are here to be carried, and
//! `crates/x12` has the realistic ones.

use openrunic_schema::Instant;

use super::{Answers, Simulation, World, at_most};
use crate::{
    Failure,
    clearinghouse::{
        Acknowledgement, AcknowledgementBatch, AcknowledgementLevel, AcknowledgementStatus,
        CheckEligibility, ClaimMeta, Clearinghouse, EligibilityResponse, FetchAcknowledgements,
        FetchRemittances, RemittanceBatch, RemittanceFile, SubmissionReceipt, SubmitClaim,
    },
};

/// Every claim that was sent, in the order in which they came.
#[derive(Default)]
pub struct Submissions(Vec<Submission>);

struct Submission {
    submission_ref: String,
    accepted_at: Instant,
    claim: ClaimMeta,
    stage: Stage,
}

/// The last that was said about a claim.
#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Received,
    Acknowledged,
    Remitted,
}

impl Submissions {
    /// The claims that are at a stage, for whoever fetches what comes after it.
    fn at(
        &mut self,
        stage: Stage,
        since: Instant,
        limit: Option<i32>,
    ) -> impl Iterator<Item = &mut Submission> {
        let wanted =
            move |claim: &&mut Submission| claim.stage == stage && claim.accepted_at >= since;
        self.0.iter_mut().filter(wanted).take(at_most(limit))
    }

    fn references(&mut self, stage: Stage, since: Instant, limit: Option<i32>) -> Vec<String> {
        let claims = self.at(stage, since, limit);
        claims.map(|claim| claim.submission_ref.clone()).collect()
    }
}

/// An amount as X12 has it.
fn amount(minor_units: i64) -> String {
    format!("{}.{:02}", minor_units / 100, minor_units % 100)
}

impl Simulation for Submissions {
    type Seam = dyn Clearinghouse;
}

impl Answers<SubmitClaim> for Submissions {
    fn items(&mut self, operation: &SubmitClaim, _: &mut World) -> Vec<String> {
        vec![operation.meta.claim_id.clone()]
    }

    fn answer(
        &mut self,
        operation: SubmitClaim,
        world: &mut World,
    ) -> Result<SubmissionReceipt, Failure> {
        let submission_ref = world.reference("sub");
        let accepted_at = world.now();
        self.0.push(Submission {
            submission_ref: submission_ref.clone(),
            accepted_at,
            claim: operation.meta,
            stage: Stage::Received,
        });
        Ok(SubmissionReceipt {
            submission_ref,
            accepted_at,
            claim_count: 1,
        })
    }
}

impl Answers<CheckEligibility> for Submissions {
    /// The question has no reference of its own, and to quote it would give the patient away. How
    /// long it is says nothing about anybody.
    fn items(&mut self, operation: &CheckEligibility, _: &mut World) -> Vec<String> {
        vec![operation.edi270.len().to_string()]
    }

    fn answer(
        &mut self,
        _: CheckEligibility,
        world: &mut World,
    ) -> Result<EligibilityResponse, Failure> {
        let trace_ref = world.reference("trace");
        Ok(EligibilityResponse {
            edi271: format!("ST*271*0001~TRN*2*{trace_ref}*9SYNTHETIC~EB*1**30~SE*4*0001~"),
            checked_at: world.now(),
            trace_ref,
        })
    }
}

impl Answers<FetchRemittances> for Submissions {
    fn items(&mut self, operation: &FetchRemittances, _: &mut World) -> Vec<String> {
        self.references(Stage::Acknowledged, operation.since, operation.limit)
    }

    fn answer(
        &mut self,
        operation: FetchRemittances,
        world: &mut World,
    ) -> Result<RemittanceBatch, Failure> {
        let remit = |submission: &mut Submission| {
            submission.stage = Stage::Remitted;
            let claim = &submission.claim;
            let charged = claim.total_charged_minor_units;
            // The payer pays four fifths, to the nearest unit.
            let paid = charged - charged.saturating_add(2) / 5;
            RemittanceFile {
                remittance_ref: world.reference("era"),
                edi835: format!(
                    "ST*835*0001~CLP*{}*1*{}*{}~SE*3*0001~",
                    claim.patient_control_number,
                    amount(charged),
                    amount(paid),
                ),
                received_at: world.now(),
                total_paid_minor_units: paid,
                payer_id: claim.payer_id.clone(),
            }
        };
        let claims = self.at(Stage::Acknowledged, operation.since, operation.limit);
        let files = claims.map(remit).collect();
        Ok(RemittanceBatch { files })
    }
}

impl Answers<FetchAcknowledgements> for Submissions {
    fn items(&mut self, operation: &FetchAcknowledgements, _: &mut World) -> Vec<String> {
        self.references(Stage::Received, operation.since, operation.limit)
    }

    fn answer(
        &mut self,
        operation: FetchAcknowledgements,
        world: &mut World,
    ) -> Result<AcknowledgementBatch, Failure> {
        let acknowledge = |submission: &mut Submission| {
            submission.stage = Stage::Acknowledged;
            Acknowledgement {
                acknowledgement_ref: world.reference("ack"),
                submission_ref: submission.submission_ref.clone(),
                level: AcknowledgementLevel::Syntax,
                status: AcknowledgementStatus::Accepted,
                received_at: world.now(),
                reason_code: None,
            }
        };
        let claims = self.at(Stage::Received, operation.since, operation.limit);
        let acknowledgements = claims.map(acknowledge).collect();
        Ok(AcknowledgementBatch { acknowledgements })
    }
}
