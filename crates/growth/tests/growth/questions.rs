//! Which chart answers a question, and what is refused and not guessed at.

use openrunic_growth::{
    Measure::{
        self, BmiForAge, HeadCircumferenceForAge, LengthForAge, StatureForAge, WeightForAge,
    },
    Refusal,
    Sex::{self, Female, Male},
    chart, percentile_for, weight_for_length,
};

/// The chart that answered.
fn answered_by(measure: Measure, value: f64, age_months: f64) -> &'static str {
    percentile_for(measure, Male, value, age_months)
        .unwrap()
        .chart
        .name
}

/// The sentence somebody is shown instead of a number.
fn refused(measure: Measure, value: f64, age_months: f64) -> String {
    percentile_for(measure, Female, value, age_months)
        .unwrap_err()
        .to_string()
}

#[test]
fn a_weight_is_on_the_infant_chart_below_24_months_and_on_the_child_chart_from_24() {
    assert_eq!(answered_by(WeightForAge, 12.0, 0.0), "weightForAgeInfant");
    assert_eq!(answered_by(WeightForAge, 12.0, 23.99), "weightForAgeInfant");
    assert_eq!(answered_by(WeightForAge, 12.0, 24.0), "weightForAge");
}

#[test]
fn an_answer_has_the_figures_and_the_chart_they_came_from() {
    let answer = percentile_for(WeightForAge, Female, 12.0, 24.0).unwrap();
    assert_eq!(
        (answer.z, answer.percentile, answer.median),
        (-0.0427, 48.3, 12.055)
    );
    assert_eq!(answer.chart.unit, "kg");
    assert!(answer.chart.source.contains("cdc.gov"));
}

/// Four places are too few to show it, and nobody writes nothing as "-0".
#[test]
fn a_measurement_a_hair_under_the_median_has_a_z_score_of_zero() {
    let median = chart::WEIGHT_FOR_AGE.at(Female, 24.0).unwrap().m;
    let answer = percentile_for(WeightForAge, Female, median * 0.999_999, 24.0).unwrap();
    assert_eq!(answer.z.to_string(), "0");
}

#[test]
fn between_24_and_36_months_what_was_measured_picks_the_chart() {
    for age in [24.0, 30.0, 35.5] {
        assert_eq!(answered_by(LengthForAge, 90.0, age), "lengthForAgeInfant");
        assert_eq!(answered_by(StatureForAge, 90.0, age), "statureForAge");
        assert_eq!(
            answered_by(HeadCircumferenceForAge, 49.0, age),
            "headCircumferenceForAgeInfant"
        );
        assert_eq!(answered_by(BmiForAge, 16.0, age), "bmiForAge");
    }
}

/// They are different measurements taken differently, and the sentence names the one to take.
#[test]
fn a_measure_not_charted_at_an_age_says_what_to_measure_instead() {
    assert_eq!(
        refused(StatureForAge, 80.0, 12.0),
        "Stature is measured standing and is charted from 24 months; at 12 months the recumbent measurement, length-for-age, is the one to ask for."
    );
    assert_eq!(
        refused(LengthForAge, 105.0, 48.5),
        "Length is measured lying down and is charted to 36 months; at 48.5 months the standing measurement, stature-for-age, is the one to ask for."
    );
    assert_eq!(
        refused(BmiForAge, 17.0, 23.9),
        "BMI is charted from 24 months; below that, weight-for-length is the measure that answers the same question."
    );
    assert_eq!(
        refused(HeadCircumferenceForAge, 50.0, 60.0),
        "Head circumference is charted to 36 months and not routinely past it; this query asked about 60 months."
    );
    assert!(matches!(
        percentile_for(BmiForAge, Male, 17.0, 12.0),
        Err(Refusal::NotCharted(_))
    ));
}

/// Length stops at 35.5 months and head circumference at 36, so the end is read off each chart.
#[test]
fn a_chart_is_used_to_its_own_end_and_not_past_it() {
    assert!(percentile_for(LengthForAge, Male, 95.0, 35.5).is_ok());
    assert!(percentile_for(HeadCircumferenceForAge, Male, 49.0, 36.0).is_ok());
    assert_eq!(
        refused(LengthForAge, 95.0, 36.0),
        "lengthForAgeInfant runs from 0 to 35.5; this query asked for 36."
    );
    // The last row is the middle of a month, and somebody of twenty is still on it.
    assert!(percentile_for(BmiForAge, Female, 22.0, 240.5).is_ok());
    assert_eq!(
        percentile_for(BmiForAge, Female, 22.0, 241.5),
        Err(Refusal::OffTheChart {
            chart: "bmiForAge",
            from: 24.0,
            to: 240.5,
            index: 241.5
        })
    );
}

#[test]
fn an_age_that_is_not_one_is_refused_and_not_read_as_birth() {
    for age in [-1.0, -0.01, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            percentile_for(WeightForAge, Male, 3.0, age),
            Err(Refusal::NoPosition { .. })
        ));
    }
    assert_eq!(
        refused(WeightForAge, 3.0, -1.0),
        "weight-for-age was asked at an index of -1, which is not a position on a chart."
    );
}

#[test]
fn a_measurement_has_to_be_a_positive_number() {
    for value in [0.0, -5.0, f64::NAN, f64::INFINITY] {
        assert_eq!(
            refused(WeightForAge, value, 12.0),
            "A measurement must be a positive number."
        );
        assert_eq!(
            weight_for_length(Male, value, 70.0),
            Err(Refusal::NotAMeasurement)
        );
    }
}

#[test]
fn a_weight_can_be_held_against_length_whatever_the_age() {
    let answer = weight_for_length(Male, 2.289_757_735, 45.0).unwrap();
    assert_eq!(
        (answer.z, answer.percentile, answer.median),
        (0.0, 50.0, 2.2898)
    );
    assert_eq!(answer.chart.name, "weightForLengthInfant");

    let refused = |length| {
        weight_for_length(Female, 10.0, length)
            .unwrap_err()
            .to_string()
    };
    assert_eq!(
        refused(20.0),
        "weightForLengthInfant runs from 45 to 103.5; this query asked for 20."
    );
    assert_eq!(
        refused(-1.0),
        "weight-for-length was asked at an index of -1, which is not a position on a chart."
    );
    for length in [f64::NAN, f64::INFINITY] {
        assert!(matches!(
            weight_for_length(Male, 10.0, length),
            Err(Refusal::NoPosition { .. })
        ));
    }
}

/// Percentiles run together at the ends and z-scores do not, which is why there are both.
#[test]
fn the_z_score_still_tells_two_children_apart_where_the_percentile_does_not() {
    let low = percentile_for(WeightForAge, Male, 5.0, 60.0).unwrap();
    let lower = percentile_for(WeightForAge, Male, 4.0, 60.0).unwrap();
    assert_eq!((low.percentile, lower.percentile), (0.0, 0.0));
    assert!(low.z > lower.z);
}

/// There is no nearest one to fall back to. A child charted as the other sex, or a height as a
/// weight, gets a percentile that looks like any other.
#[test]
fn a_name_that_is_not_one_of_these_is_not_read_as_one_of_these() {
    for (measure, name) in [
        (WeightForAge, "weight-for-age"),
        (LengthForAge, "length-for-age"),
        (StatureForAge, "stature-for-age"),
        (HeadCircumferenceForAge, "head-circumference-for-age"),
        (BmiForAge, "bmi-for-age"),
    ] {
        assert_eq!(measure.to_string(), name);
        assert_eq!(
            serde_json::from_value::<Measure>(name.into()).unwrap(),
            measure
        );
    }
    for name in ["", "weight", "WEIGHT-FOR-AGE", "height-for-age"] {
        assert!(
            serde_json::from_value::<Measure>(name.into()).is_err(),
            "{name}"
        );
    }
    assert_eq!(serde_json::to_value(Female).unwrap(), "female");
    for name in ["", "Female", "F", "other"] {
        assert!(
            serde_json::from_value::<Sex>(name.into()).is_err(),
            "{name}"
        );
    }
}
