//! The final score, and the part of it this software cannot know.
//!
//! **Cost is calculated by CMS from submitted claims across every setting a patient was seen in**,
//! including hospitals and specialists this practice has no record of. No EMR has the data. One that
//! produced a Cost score would be inventing it.
//!
//! So a composite reports the weight it covered and the weight it did not, and it never renormalises
//! the three categories to 100. A number presented as a final score that silently omits thirty per cent
//! of the weight is the kind of wrong that gets acted on, because it looks exactly like the real thing
//! and it is the number a practice plans around.

use crate::quality_score::{QualityOutcome, QualityScore};
use crate::to_tenth;

/// The four categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    /// Clinical quality measures.
    Quality,
    /// What the software did.
    PromotingInteroperability,
    /// What the practice changed.
    ImprovementActivities,
    /// What CMS works out from claims.
    Cost,
}

/// The categories this software can compute: all but Cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComputedCategory {
    /// Clinical quality measures.
    Quality,
    /// What the software did.
    PromotingInteroperability,
    /// What the practice changed.
    ImprovementActivities,
}

impl From<ComputedCategory> for Category {
    fn from(category: ComputedCategory) -> Self {
        match category {
            ComputedCategory::Quality => Self::Quality,
            ComputedCategory::PromotingInteroperability => Self::PromotingInteroperability,
            ComputedCategory::ImprovementActivities => Self::ImprovementActivities,
        }
    }
}

/// Statutory weights, as percentages of the final score.
///
/// These are set by CMS and move between performance years, so they are supplied with the year they
/// describe rather than fixed here, for the same reason benchmarks are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CategoryWeights {
    /// The performance year.
    pub year: u16,
    /// Quality.
    pub quality: f64,
    /// Promoting Interoperability.
    pub promoting_interoperability: f64,
    /// Improvement Activities.
    pub improvement_activities: f64,
    /// Cost.
    pub cost: f64,
}

impl CategoryWeights {
    const fn of(&self, category: ComputedCategory) -> f64 {
        match category {
            ComputedCategory::Quality => self.quality,
            ComputedCategory::PromotingInteroperability => self.promoting_interoperability,
            ComputedCategory::ImprovementActivities => self.improvement_activities,
        }
    }
}

/// One category this software computed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CategoryResult {
    /// The category.
    pub category: ComputedCategory,
    /// 0 to 1, the proportion of the category's available points earned.
    pub achieved: f64,
}

/// A category that was not computed, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotComputed {
    /// The category.
    pub category: Category,
    /// What to tell the practice.
    pub reason: &'static str,
}

/// The score so far, and what is missing from it.
#[derive(Debug, Clone, PartialEq)]
pub struct CompositeScore {
    /// The performance year the weights are for.
    pub year: u16,
    /// Points out of 100, counting ONLY the categories this software computed. Deliberately not
    /// renormalised: see `covered_weight`.
    pub points: f64,
    /// The share of the statutory weight the score above is drawn from.
    pub covered_weight: f64,
    /// The categories that were not computed, and why.
    ///
    /// Always contains Cost. It is here rather than absent because a caller rendering this must be
    /// able to say so, and an empty list would let a screen present `points` as a final score.
    pub not_computed: Vec<NotComputed>,
}

const COST: NotComputed = NotComputed {
    category: Category::Cost,
    reason: "CMS calculates Cost from claims across every setting the patient was seen in, including care this practice has no record of. No EMR holds that data.",
};

/// Combines the categories this software computed.
///
/// A category that was computed but earned nothing still counts towards `covered_weight`: a practice
/// that scored zero on Promoting Interoperability has been measured on it, and leaving it out would
/// raise the apparent completeness of a worse score.
#[must_use]
pub fn composite_score(results: &[CategoryResult], weights: &CategoryWeights) -> CompositeScore {
    let missing = [
        ComputedCategory::Quality,
        ComputedCategory::PromotingInteroperability,
        ComputedCategory::ImprovementActivities,
    ]
    .into_iter()
    .filter(|category| results.iter().all(|result| result.category != *category))
    .map(|category| NotComputed {
        category: category.into(),
        reason: "Not reported for this performance year.",
    });

    let (points, covered_weight) = results
        .iter()
        .fold((0.0, 0.0), |(points, covered), result| {
            let weight = weights.of(result.category);
            (points + result.achieved * weight, covered + weight)
        });

    CompositeScore {
        year: weights.year,
        points: to_tenth(points),
        covered_weight,
        not_computed: std::iter::once(COST).chain(missing).collect(),
    }
}

/// The quality category's contribution, from the measures that could be scored.
///
/// Unscored measures are excluded from the denominator rather than counted as zero: a measure with no
/// benchmark is one nobody has scored, and treating it as a failure would report a practice as
/// performing badly at something it was never measured on.
///
/// `None` when nothing could be scored, rather than zero. Zero says the practice scored nothing;
/// `None` says there is nothing to say.
#[must_use]
pub fn quality_category(scores: &[QualityScore]) -> Option<CategoryResult> {
    let (earned, available) = scores
        .iter()
        .filter_map(|score| match score.outcome {
            QualityOutcome::Scored { points, .. } => Some(f64::from(points)),
            QualityOutcome::Unscored(_) => None,
        })
        .fold((0.0, 0.0), |(earned, available), points| {
            (earned + points, available + 10.0)
        });

    (available > 0.0).then_some(CategoryResult {
        category: ComputedCategory::Quality,
        achieved: earned / available,
    })
}
