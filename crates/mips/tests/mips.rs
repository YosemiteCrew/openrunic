//! Unscored is not zero. Most of what follows asserts which of the two a practice is told.

use jiff::Timestamp;
use openrunic_mips::{
    Benchmark, CASE_MINIMUM, Category, CategoryResult, CategoryWeights, ComputedCategory,
    PI_MEASURES, PiAnswer, PiCategoryScore, PiOutcome, PiUnscored, QualityOutcome, QualityScore,
    QualityUnscored, benchmark_problems, composite_score, quality_category,
    score_promoting_interoperability, score_quality_measure,
};
use openrunic_quality::{MeasureReport, MeasurementPeriod};

fn near(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() < 1e-9
}

const WEIGHTS: CategoryWeights = CategoryWeights {
    year: 2026,
    quality: 30.0,
    promoting_interoperability: 25.0,
    improvement_activities: 15.0,
    cost: 30.0,
};

fn report() -> MeasureReport {
    MeasureReport {
        measure_id: "CMS165".into(),
        title: "Controlling High Blood Pressure".into(),
        version: "2026".into(),
        period: MeasurementPeriod {
            start: Timestamp::UNIX_EPOCH,
            end: Timestamp::UNIX_EPOCH,
        },
        higher_is_better: true,
        initial_population: 100,
        denominator: 100,
        denominator_exclusion: 0,
        denominator_exception: 0,
        numerator: 70,
        numerator_unknown: 0,
        performance_rate: Some(0.7),
    }
}

fn benchmark(deciles: &[f64]) -> Benchmark {
    Benchmark {
        measure_id: "CMS165".into(),
        year: 2026,
        deciles: deciles.to_vec(),
    }
}

/// Ascending, for a measure where a higher rate is better.
fn ascending() -> Benchmark {
    benchmark(&[0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 0.95])
}

fn descending() -> Benchmark {
    benchmark(&[0.4, 0.35, 0.3, 0.25, 0.2, 0.15, 0.1, 0.05, 0.02])
}

fn scored(decile: u8, points: u8) -> QualityOutcome {
    QualityOutcome::Scored { decile, points }
}

fn unscored(reason: QualityUnscored) -> QualityOutcome {
    QualityOutcome::Unscored(reason)
}

/// 0.7 clears six of the nine boundaries (0.2 through 0.7 inclusive), which puts it in decile 7.
/// Counted out longhand because getting this off by one is how a practice is scored a decile better
/// than it performed.
#[test]
fn places_a_rate_in_a_decile_and_never_scores_a_reported_measure_below_the_floor() {
    assert_eq!(
        score_quality_measure(&report(), Some(&ascending())),
        QualityScore {
            measure_id: "CMS165".into(),
            outcome: scored(7, 7),
        }
    );

    // The floor of three points ended with the performance year 2022.
    for (year, rate, expected) in [
        (2022, 0.05, scored(1, 3)),
        (2022, 0.2, scored(2, 3)),
        (2022, 0.4, scored(4, 4)),
        (2023, 0.05, scored(1, 1)),
        (2026, 0.2, scored(2, 2)),
        (2026, 1.0, scored(10, 10)),
    ] {
        let report = MeasureReport {
            performance_rate: Some(rate),
            ..report()
        };
        let benchmark = Benchmark {
            year,
            ..ascending()
        };
        let score = score_quality_measure(&report, Some(&benchmark));
        assert_eq!(score.outcome, expected, "{rate} in {year}");
    }
}

/// A low rate is the good one here, so 0.1 clears seven boundaries, the last of them exactly.
#[test]
fn reads_an_inverse_measure_in_the_other_direction() {
    let poor_control = MeasureReport {
        higher_is_better: false,
        performance_rate: Some(0.1),
        ..report()
    };

    let score = score_quality_measure(&poor_control, Some(&descending()));
    assert_eq!(score.outcome, scored(8, 8));
}

/// "No points" has three different causes: obtain a benchmark, start recording the measure, or see
/// more patients.
#[test]
fn names_why_a_measure_was_not_scored() {
    let outcome =
        |report: MeasureReport| score_quality_measure(&report, Some(&ascending())).outcome;

    assert_eq!(
        score_quality_measure(&report(), None).outcome,
        unscored(QualityUnscored::NoBenchmark)
    );
    assert_eq!(
        outcome(MeasureReport {
            performance_rate: None,
            ..report()
        }),
        unscored(QualityUnscored::NoRate)
    );
    assert_eq!(
        outcome(MeasureReport {
            denominator: CASE_MINIMUM - 1,
            ..report()
        }),
        unscored(QualityUnscored::BelowCaseMinimum)
    );
    assert_eq!(
        outcome(MeasureReport {
            denominator: CASE_MINIMUM,
            ..report()
        }),
        scored(7, 7)
    );
    // Exclusions and exceptions come out of the case minimum, as they come out of the rate.
    assert_eq!(
        outcome(MeasureReport {
            denominator: 25,
            denominator_exclusion: 3,
            denominator_exception: 3,
            ..report()
        }),
        unscored(QualityUnscored::BelowCaseMinimum)
    );
}

/// The failure worth catching: a benchmark loaded the wrong way round scores every practice backwards.
/// The best performers get the fewest points, the worst get ten, and nothing about the output looks
/// wrong.
#[test]
fn checks_a_benchmark_before_trusting_it() {
    const NINE: &str =
        "A benchmark needs exactly nine decile boundaries, for deciles 2 through 10.";
    const RATE: &str = "Every decile boundary is a rate between 0 and 1.";
    const ASCEND: &str =
        "Decile boundaries must ascend for a measure where a higher rate is better.";
    const DESCEND: &str =
        "Decile boundaries must descend for an inverse measure, where a lower rate is better.";

    assert!(benchmark_problems(&ascending(), true).is_empty());
    assert!(benchmark_problems(&descending(), false).is_empty());
    assert!(benchmark_problems(&benchmark(&[0.5; 9]), true).is_empty());
    assert!(benchmark_problems(&benchmark(&[0.5; 9]), false).is_empty());
    assert_eq!(benchmark_problems(&ascending(), false), [DESCEND]);
    assert_eq!(benchmark_problems(&descending(), true), [ASCEND]);
    assert_eq!(benchmark_problems(&benchmark(&[]), true), [NINE]);

    let mut percentage = ascending();
    percentage.deciles.pop();
    percentage.deciles.push(42.0);
    assert_eq!(benchmark_problems(&percentage, true), [RATE]);
}

/// Counting an unscored measure as zero would report a practice as performing badly at something it
/// was never measured on.
#[test]
fn averages_the_measures_it_could_score_and_leaves_the_rest_out() {
    let score = |outcome| QualityScore {
        measure_id: "CMS165".into(),
        outcome,
    };
    let none = score(unscored(QualityUnscored::NoBenchmark));
    let achieved = |scores: &[QualityScore]| quality_category(scores).map(|found| found.achieved);

    assert_eq!(
        quality_category(&[score(scored(8, 8)), none.clone()]),
        Some(CategoryResult {
            category: ComputedCategory::Quality,
            achieved: 0.8,
        })
    );
    assert_eq!(
        achieved(&[score(scored(8, 8)), score(scored(6, 6))]),
        Some(0.7)
    );
    // Zero would say the practice scored nothing.
    assert_eq!(achieved(&[none]), None);
}

fn attest(attested: bool) -> PiAnswer {
    PiAnswer::Attestation {
        measure_id: "PI_PPHI_1".into(),
        attested,
    }
}

fn counted(measure_id: &str, numerator: u32, denominator: u32) -> PiAnswer {
    PiAnswer::Rate {
        measure_id: measure_id.into(),
        numerator,
        denominator,
    }
}

fn outcome_of(score: &PiCategoryScore, id: &str) -> Option<PiOutcome> {
    let found = score
        .measures
        .iter()
        .find(|measure| measure.measure_id == id);
    found.map(|measure| measure.outcome)
}

#[test]
fn scores_a_rate_in_proportion_and_caps_it_at_what_the_measure_is_worth() {
    for (numerator, points, achieved) in [(45, 9.0, 0.9), (80, 10.0, 1.0), (0, 0.0, 0.0)] {
        let score =
            score_promoting_interoperability(&[attest(true), counted("PI_EP_1", numerator, 50)]);

        assert_eq!(
            outcome_of(&score, "PI_EP_1"),
            Some(PiOutcome::Scored(points))
        );
        assert!(score.achieved.is_some_and(|actual| near(actual, achieved)));
        assert!(!score.zeroed_by_requirement);
    }
}

#[test]
fn weighs_each_measure_by_what_it_is_worth() {
    let score = score_promoting_interoperability(&[
        attest(true),
        counted("PI_EP_1", 1, 1),
        counted("PI_HIE_1", 1, 3),
    ]);

    // Ten of ten and five of fifteen.
    assert_eq!(outcome_of(&score, "PI_HIE_1"), Some(PiOutcome::Scored(5.0)));
    assert!(score.achieved.is_some_and(|actual| near(actual, 0.6)));
}

/// A practice that wrote no prescriptions did not fail to send them electronically.
#[test]
fn does_not_penalise_a_practice_for_a_case_mix_it_does_not_have() {
    let score = score_promoting_interoperability(&[attest(true), counted("PI_EP_1", 0, 0)]);

    assert_eq!(
        outcome_of(&score, "PI_EP_1"),
        Some(PiOutcome::Unscored(PiUnscored::NoEligibleActs))
    );
    assert_eq!(
        outcome_of(&score, "PI_HIE_1"),
        Some(PiOutcome::Unscored(PiUnscored::Unanswered))
    );
    assert_eq!(score.achieved, None);
}

/// A practice that has not done a security risk analysis does not get a smaller score; it gets none. A
/// practice nobody has asked has not failed anything.
#[test]
fn tells_a_refused_requirement_from_one_nobody_asked_about() {
    let refused = score_promoting_interoperability(&[attest(false), counted("PI_EP_1", 50, 50)]);
    assert_eq!(refused.achieved, Some(0.0));
    assert!(refused.zeroed_by_requirement);

    let unasked = score_promoting_interoperability(&[counted("PI_EP_1", 50, 50)]);
    assert_eq!(unasked.achieved, None);
    assert!(!unasked.zeroed_by_requirement);
    assert_eq!(
        outcome_of(&unasked, "PI_PPHI_1"),
        Some(PiOutcome::Unscored(PiUnscored::Unattested))
    );
}

/// The practice says whether it works with a registry. A no was answered, so it counts, and it earns
/// nothing.
#[test]
fn takes_a_yes_or_a_no_for_the_immunisation_registry() {
    for (attested, points, achieved) in [(true, 25.0, 1.0), (false, 0.0, 0.0)] {
        let registry = PiAnswer::Attestation {
            measure_id: "PI_PHCDRR_1".into(),
            attested,
        };
        let score = score_promoting_interoperability(&[attest(true), registry]);
        assert_eq!(
            outcome_of(&score, "PI_PHCDRR_1"),
            Some(PiOutcome::Scored(points))
        );
        assert_eq!(score.achieved, Some(achieved));
        assert!(!score.zeroed_by_requirement);
    }
}

/// Only the practice can say whether it did the analysis, so a count under the same identifier is not
/// an answer, and it does not replace one either.
#[test]
fn takes_no_count_for_an_attestation() {
    let count = counted("PI_PPHI_1", 1, 1);
    let prescriptions = counted("PI_EP_1", 50, 50);

    let unasked = score_promoting_interoperability(&[
        count.clone(),
        counted("PI_PHCDRR_1", 45, 60),
        prescriptions.clone(),
    ]);
    assert_eq!(unasked.achieved, None);
    for measure in ["PI_PPHI_1", "PI_PHCDRR_1"] {
        assert_eq!(
            outcome_of(&unasked, measure),
            Some(PiOutcome::Unscored(PiUnscored::Unattested)),
            "{measure}"
        );
    }

    let refused = score_promoting_interoperability(&[attest(false), count, prescriptions]);
    assert_eq!(refused.achieved, Some(0.0));
}

/// Ten points for prescribing electronically take a count, not a word.
#[test]
fn takes_no_yes_for_a_count() {
    let yes = PiAnswer::Attestation {
        measure_id: "PI_EP_1".into(),
        attested: true,
    };
    let score = score_promoting_interoperability(&[attest(true), counted("PI_EP_1", 1, 2), yes]);
    assert_eq!(outcome_of(&score, "PI_EP_1"), Some(PiOutcome::Scored(5.0)));
}

#[test]
fn takes_the_later_of_two_answers() {
    let score =
        score_promoting_interoperability(&[attest(false), attest(true), counted("PI_EP_1", 1, 2)]);
    assert_eq!(score.achieved, Some(0.5));
}

#[test]
fn reports_every_measure_it_knows_in_order() {
    let score = score_promoting_interoperability(&[]);
    let reported: Vec<_> = score
        .measures
        .iter()
        .map(|found| found.measure_id)
        .collect();

    assert_eq!(
        reported,
        [
            "PI_EP_1",
            "PI_HIE_1",
            "PI_PEA_1",
            "PI_PHCDRR_1",
            "PI_PPHI_1"
        ]
    );
    assert_eq!(
        PI_MEASURES
            .iter()
            .map(|measure| measure.points)
            .collect::<Vec<_>>(),
        [10, 15, 25, 25, 0]
    );
}

fn result(category: ComputedCategory, achieved: f64) -> CategoryResult {
    CategoryResult { category, achieved }
}

/// 24 + 22.5 + 15 = 61.5 out of the 70 points this software can see, and deliberately not
/// renormalised to 100.
#[test]
fn never_claims_to_be_a_final_score() {
    let composite = composite_score(
        &[
            result(ComputedCategory::Quality, 0.8),
            result(ComputedCategory::PromotingInteroperability, 0.9),
            result(ComputedCategory::ImprovementActivities, 1.0),
        ],
        &WEIGHTS,
    );

    assert!(near(composite.points, 61.5));
    assert!(near(composite.covered_weight, 70.0));
    // Weights move between years, so the year they are for travels with the score.
    assert_eq!(composite.year, 2026);
    // Present rather than absent, so a screen rendering this cannot omit it.
    assert_eq!(composite.not_computed.len(), 1);
    assert!(composite.not_computed.iter().all(|missing| {
        missing.category == Category::Cost && missing.reason.contains("from claims")
    }));
}

/// A practice that scored nothing on Promoting Interoperability has been measured on it. Leaving it
/// out would raise the apparent completeness of a worse score.
#[test]
fn counts_a_category_that_scored_zero_and_names_the_ones_not_reported() {
    let names = |results: &[CategoryResult]| -> Vec<Category> {
        let composite = composite_score(results, &WEIGHTS);
        composite
            .not_computed
            .iter()
            .map(|missing| missing.category)
            .collect()
    };
    let reported = [
        result(ComputedCategory::Quality, 1.0),
        result(ComputedCategory::PromotingInteroperability, 0.0),
    ];

    let composite = composite_score(&reported, &WEIGHTS);
    assert!(near(composite.points, 30.0));
    assert!(near(composite.covered_weight, 55.0));
    assert_eq!(
        names(&reported),
        [Category::Cost, Category::ImprovementActivities]
    );
    assert_eq!(
        names(&[]),
        [
            Category::Cost,
            Category::Quality,
            Category::PromotingInteroperability,
            Category::ImprovementActivities,
        ]
    );
    let nothing = composite_score(&[], &WEIGHTS);
    assert!(near(nothing.points, 0.0) && near(nothing.covered_weight, 0.0));
}

#[test]
fn rounds_a_score_to_one_decimal() {
    let composite = composite_score(&[result(ComputedCategory::Quality, 0.123_4)], &WEIGHTS);
    assert!(near(composite.points, 3.7));
}
