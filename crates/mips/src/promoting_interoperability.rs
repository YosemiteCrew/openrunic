//! Promoting Interoperability: the category an EMR actually knows about.
//!
//! Unlike Quality, these measures are about what the software did rather than what the clinician
//! achieved, so an EMR is the only thing that can answer them. Most are a numerator over a denominator
//! of eligible acts.
//!
//! # An unmet measure is not the same as an unattested one
//!
//! Some measures require an attestation that cannot be derived from stored data, such as whether a
//! practice completed a security risk analysis. The software has no way to know, and inferring "no"
//! from an absent record would report a practice as having failed something nobody asked it.
//!
//! So an attested measure with no attestation is unattested, which is distinct from an attestation of
//! `false`. One is a practice that says it did not do the thing; the other is a practice nobody has
//! asked.

use crate::to_tenth;

/// How a measure is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PiMeasureKind {
    /// Computed from stored data.
    Rate,
    /// A yes or no the practice supplies, because nothing in a chart records it.
    Attestation,
}

/// What a measure is worth, and how it is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PiMeasure {
    /// CMS identifier.
    pub id: &'static str,
    /// Its title, in this project's spelling.
    pub title: &'static str,
    /// Points available, out of the category's 100.
    pub points: u8,
    /// How it is answered.
    pub kind: PiMeasureKind,
    /// An attestation measure that is required: answering no scores the whole category zero.
    pub required: bool,
}

/// The measures this build knows about.
///
/// Not the full published set. Each one here is one this EMR can actually answer from what it stores
/// or from an attestation it can record, and a measure it cannot answer is absent rather than present
/// and permanently zero.
pub const PI_MEASURES: &[PiMeasure] = &[
    PiMeasure {
        id: "PI_EP_1",
        title: "e-Prescribing",
        points: 10,
        kind: PiMeasureKind::Rate,
        required: false,
    },
    PiMeasure {
        id: "PI_HIE_1",
        title: "Support Electronic Referral Loops by Sending Health Information",
        points: 15,
        kind: PiMeasureKind::Rate,
        required: false,
    },
    PiMeasure {
        id: "PI_PEA_1",
        title: "Provide Patients Electronic Access to Their Health Information",
        points: 25,
        kind: PiMeasureKind::Rate,
        required: false,
    },
    // A practice that is still being connected to a registry has nothing to count and may say yes.
    PiMeasure {
        id: "PI_PHCDRR_1",
        title: "Immunisation Registry Reporting",
        points: 25,
        kind: PiMeasureKind::Attestation,
        required: false,
    },
    // Worth no points and able to zero the category, which is how CMS defines it. A practice that has
    // not done one does not get a smaller score; it gets none.
    PiMeasure {
        id: "PI_PPHI_1",
        title: "Security Risk Analysis",
        points: 0,
        kind: PiMeasureKind::Attestation,
        required: true,
    },
];

/// How one measure was answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PiAnswer {
    /// Counted from stored data.
    Rate {
        /// The measure.
        measure_id: String,
        /// Acts that met it.
        numerator: u32,
        /// Acts it applies to.
        denominator: u32,
    },
    /// Supplied by the practice.
    Attestation {
        /// The measure.
        measure_id: String,
        /// What the practice said.
        attested: bool,
    },
}

impl PiAnswer {
    fn measure_id(&self) -> &str {
        match self {
            Self::Rate { measure_id, .. } | Self::Attestation { measure_id, .. } => measure_id,
        }
    }

    const fn kind(&self) -> PiMeasureKind {
        match self {
            Self::Rate { .. } => PiMeasureKind::Rate,
            Self::Attestation { .. } => PiMeasureKind::Attestation,
        }
    }
}

/// Why a measure was not scored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PiUnscored {
    /// No count was supplied.
    Unanswered,
    /// Nobody has asked the practice.
    Unattested,
    /// There was nothing to count.
    NoEligibleActs,
}

/// What a measure earned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PiOutcome {
    /// Points, to one decimal.
    Scored(f64),
    /// None, and this is why.
    Unscored(PiUnscored),
}

/// One measure's score.
#[derive(Debug, Clone, PartialEq)]
pub struct PiMeasureScore {
    /// The measure.
    pub measure_id: &'static str,
    /// What it earned.
    pub outcome: PiOutcome,
}

/// The category's score.
#[derive(Debug, Clone, PartialEq)]
pub struct PiCategoryScore {
    /// Every measure, scored or not.
    pub measures: Vec<PiMeasureScore>,
    /// 0 to 1, or `None` when the category cannot be scored.
    ///
    /// `None` when a required attestation is missing: not zero, because zero says the practice failed
    /// the requirement and missing says nobody asked it.
    pub achieved: Option<f64>,
    /// Whether a required attestation was answered no, which zeroes the category.
    pub zeroed_by_requirement: bool,
}

/// Scores the category. Where a measure is answered twice, the later answer stands. A count is no
/// answer to a question only the practice can answer, and a yes is no count.
///
/// A rate measure with no eligible acts is unscored rather than zero. A practice that wrote no
/// prescriptions at all did not fail to send them electronically, and scoring it as though it did
/// would penalise a practice for its case mix.
#[must_use]
pub fn score_promoting_interoperability(answers: &[PiAnswer]) -> PiCategoryScore {
    let mut measures = Vec::with_capacity(PI_MEASURES.len());
    let mut earned = 0.0;
    let mut available = 0.0;
    let mut refused_requirement = false;
    let mut missing_requirement = false;

    for measure in PI_MEASURES {
        let worth = f64::from(measure.points);
        let answer = answers
            .iter()
            .rev()
            .find(|answer| answer.measure_id() == measure.id && answer.kind() == measure.kind);

        let result = match answer {
            None => {
                missing_requirement |= measure.required;
                Err(match measure.kind {
                    PiMeasureKind::Rate => PiUnscored::Unanswered,
                    PiMeasureKind::Attestation => PiUnscored::Unattested,
                })
            }
            Some(PiAnswer::Attestation { attested, .. }) => {
                refused_requirement |= measure.required && !attested;
                Ok(if *attested { 1.0 } else { 0.0 })
            }
            Some(PiAnswer::Rate { denominator: 0, .. }) => Err(PiUnscored::NoEligibleActs),
            Some(PiAnswer::Rate {
                numerator,
                denominator,
                ..
            }) => Ok((f64::from(*numerator) / f64::from(*denominator)).min(1.0)),
        };
        let outcome = match result {
            Err(reason) => PiOutcome::Unscored(reason),
            Ok(share) => {
                available += worth;
                earned += share * worth;
                PiOutcome::Scored(to_tenth(share * worth))
            }
        };
        measures.push(PiMeasureScore {
            measure_id: measure.id,
            outcome,
        });
    }

    let zeroed_by_requirement = refused_requirement && !missing_requirement;
    let achieved = if missing_requirement {
        None
    } else if zeroed_by_requirement {
        Some(0.0)
    } else {
        (available > 0.0).then_some(earned / available)
    };
    PiCategoryScore {
        measures,
        achieved,
        zeroed_by_requirement,
    }
}
