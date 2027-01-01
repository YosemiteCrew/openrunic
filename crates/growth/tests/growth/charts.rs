//! The tables, what is read between their rows, and the lines drawn from them.

use openrunic_growth::{
    Chart, Refusal, Sex,
    chart::{
        BMI_FOR_AGE, HEAD_CIRCUMFERENCE_FOR_AGE_INFANT, LENGTH_FOR_AGE_INFANT, STATURE_FOR_AGE,
        WEIGHT_FOR_AGE, WEIGHT_FOR_AGE_INFANT, WEIGHT_FOR_LENGTH_INFANT,
    },
    lms::Lms,
};

const SEXES: [Sex; 2] = [Sex::Male, Sex::Female];

/// Each chart with the file it is read from.
fn charts() -> [(&'static Chart, &'static str); 7] {
    [
        (
            &WEIGHT_FOR_AGE_INFANT,
            include_str!("../../reference/wtageinf.csv"),
        ),
        (
            &LENGTH_FOR_AGE_INFANT,
            include_str!("../../reference/lenageinf.csv"),
        ),
        (
            &HEAD_CIRCUMFERENCE_FOR_AGE_INFANT,
            include_str!("../../reference/hcageinf.csv"),
        ),
        (
            &WEIGHT_FOR_LENGTH_INFANT,
            include_str!("../../reference/wtleninf.csv"),
        ),
        (&WEIGHT_FOR_AGE, include_str!("../../reference/wtage.csv")),
        (
            &STATURE_FOR_AGE,
            include_str!("../../reference/statage.csv"),
        ),
        (&BMI_FOR_AGE, include_str!("../../reference/bmiagerev.csv")),
    ]
}

/// The ages or lengths a chart has a row for.
fn indexes(chart: &Chart, sex: Sex) -> Vec<f64> {
    chart
        .curve(sex, 50.0)
        .unwrap()
        .iter()
        .map(|point| point.index)
        .collect()
}

#[test]
fn every_row_of_every_file_is_read() {
    for (chart, file) in charts() {
        let mut read = 0;
        for (sex, mark) in [(Sex::Male, "1,"), (Sex::Female, "2,")] {
            for line in file.lines().filter(|line| line.starts_with(mark)) {
                let row: Vec<f64> = line.split(',').map(|cell| cell.parse().unwrap()).collect();
                let lms = Lms {
                    l: row[2],
                    m: row[3],
                    s: row[4],
                };
                assert_eq!(chart.at(sex, row[1]), Some(lms), "{} {line}", chart.name);
                read += 1;
            }
            assert!(indexes(chart, sex).len() > 30, "{} {sex:?}", chart.name);
        }
        // Two of the CDC's files repeat the line of names between the boys and the girls.
        let rows = file.lines().filter(|line| !line.contains("Sex"));
        assert_eq!(read, rows.count(), "{}", chart.name);
    }
}

#[test]
fn a_chart_says_where_it_came_from() {
    let names = charts().map(|(chart, _)| chart.name);
    assert_eq!(
        names,
        [
            "weightForAgeInfant",
            "lengthForAgeInfant",
            "headCircumferenceForAgeInfant",
            "weightForLengthInfant",
            "weightForAge",
            "statureForAge",
            "bmiForAge",
        ]
    );
    assert_eq!(
        charts().map(|(chart, _)| chart.unit),
        ["kg", "cm", "cm", "kg", "kg", "cm", "kg/m2"]
    );
    for (chart, _) in charts() {
        assert!(
            chart
                .source
                .starts_with("https://www.cdc.gov/growthcharts/data/zscore/")
        );
    }
    assert!(BMI_FOR_AGE.source.ends_with("/bmiagerev.csv"));
}

#[test]
fn rows_are_in_order_which_reading_between_them_needs() {
    for (chart, _) in charts() {
        for sex in SEXES {
            let indexes = indexes(chart, sex);
            assert!(
                indexes.is_sorted_by(|one, next| one < next),
                "{} {sex:?}",
                chart.name
            );
        }
    }
}

/// Rows are a month apart, and half a month where a chart begins.
#[test]
fn an_age_between_two_rows_is_read_in_proportion() {
    for (chart, from, to) in [
        (&WEIGHT_FOR_AGE, 36.5, 37.5),
        (&WEIGHT_FOR_AGE_INFANT, 0.0, 0.5),
    ] {
        let at = |age| chart.at(Sex::Male, age).unwrap();
        let (low, high) = (at(from), at(to));
        for share in [0.25, 0.5, 0.75] {
            let age = from + (to - from) * share;
            let read = at(age);
            for (low, high, read) in [
                (low.l, high.l, read.l),
                (low.m, high.m, read.m),
                (low.s, high.s, read.s),
            ] {
                assert!((read - (low + (high - low) * share)).abs() < 1e-12, "{age}");
            }
            assert!(low.m < read.m && read.m < high.m);
        }
    }
}

#[test]
fn there_is_nothing_outside_a_chart() {
    for (chart, _) in charts() {
        for sex in SEXES {
            let indexes = indexes(chart, sex);
            let (first, last) = (indexes[0], indexes[indexes.len() - 1]);
            assert!(chart.at(sex, first).is_some() && chart.at(sex, last).is_some());
            assert_eq!(chart.at(sex, first - 0.01), None);
            assert_eq!(chart.at(sex, last + 0.01), None);
        }
    }
    assert_eq!(WEIGHT_FOR_AGE.at(Sex::Male, f64::NAN), None);
}

#[test]
fn what_is_not_a_measurement_has_no_place_on_a_chart() {
    let birth = WEIGHT_FOR_AGE_INFANT.at(Sex::Male, 0.0).unwrap();
    for value in [0.0, -5.0, f64::NAN, f64::INFINITY] {
        assert_eq!(birth.z(value), None, "{value}");
        assert_eq!(
            WEIGHT_FOR_AGE_INFANT.place(Sex::Male, value, 0.0),
            Err(Refusal::NotAMeasurement),
            "{value}"
        );
    }
}

/// An infinite score cannot be sent either. JSON has no such number, and it would arrive as nothing.
#[test]
fn a_measurement_too_extreme_for_a_score_has_no_place_on_a_chart() {
    let birth = WEIGHT_FOR_AGE_INFANT.at(Sex::Male, 0.0).unwrap();
    let toddler = BMI_FOR_AGE.at(Sex::Male, 24.0).unwrap();
    assert_eq!(birth.z(1e300), None);
    assert_eq!(toddler.z(f64::MIN_POSITIVE), None);
    // This one has a score, and no number is large enough for rounding it.
    assert!(birth.z(1e168).is_some_and(f64::is_finite));

    for (chart, value, age) in [
        (&WEIGHT_FOR_AGE_INFANT, 1e300, 0.0),
        (&WEIGHT_FOR_AGE_INFANT, 1e168, 0.0),
        (&BMI_FOR_AGE, f64::MIN_POSITIVE, 24.0),
    ] {
        let refused = Err(Refusal::NotAMeasurement);
        assert_eq!(chart.place(Sex::Male, value, age), refused, "{value}");
    }
}

#[test]
fn a_measurement_on_a_line_reads_back_as_the_percentile_of_the_line() {
    for percentile in [5.0, 50.0, 95.0] {
        for point in STATURE_FOR_AGE.curve(Sex::Male, percentile).unwrap() {
            let read = STATURE_FOR_AGE
                .place(Sex::Male, point.value, point.index)
                .unwrap();
            assert_eq!(read.percentile, percentile, "at {} months", point.index);
        }
    }
}

#[test]
fn a_line_has_a_point_for_every_row_and_starts_where_its_chart_does() {
    let start = |chart: &Chart| indexes(chart, Sex::Female)[0];
    assert_eq!(start(&WEIGHT_FOR_AGE_INFANT), 0.0);
    assert_eq!(start(&WEIGHT_FOR_AGE), 24.0);
    assert_eq!(start(&WEIGHT_FOR_LENGTH_INFANT), 45.0);
    assert_eq!(indexes(&BMI_FOR_AGE, Sex::Female).len(), 219);

    let line = BMI_FOR_AGE.curve(Sex::Female, 97.0).unwrap();
    let json = serde_json::to_string(&line[0]).unwrap();
    assert!(json.starts_with(r#"{"index":24.0,"value":19."#), "{json}");
}

#[test]
fn the_two_sexes_have_lines_of_their_own() {
    for (chart, _) in charts() {
        assert_ne!(
            chart.curve(Sex::Male, 50.0),
            chart.curve(Sex::Female, 50.0),
            "{}",
            chart.name
        );
    }
}

#[test]
fn no_line_is_drawn_for_what_is_not_a_percentile() {
    for percentile in [0.0, 100.0, -5.0, 101.0, f64::NAN] {
        assert_eq!(
            BMI_FOR_AGE.curve(Sex::Male, percentile),
            None,
            "{percentile}"
        );
    }
    assert!(BMI_FOR_AGE.curve(Sex::Male, 0.1).is_some());
    assert!(BMI_FOR_AGE.curve(Sex::Male, 99.9).is_some());
}

/// Girls' body mass index is the most skewed of them all, and it reaches the 99.7th percentile. At
/// the other end it is the weight of boys at birth, which reaches the 0.02nd.
#[test]
fn a_line_has_no_points_where_there_is_no_such_measurement() {
    let points = |percentile| {
        let line = BMI_FOR_AGE.curve(Sex::Female, percentile).unwrap();
        assert!(line.iter().all(|point| point.value.is_finite()));
        line.len()
    };
    assert_eq!(points(97.0), 219);
    assert_eq!(points(99.7), 219);
    assert!((1..219).contains(&points(99.9)));

    let start = |percentile| {
        let line = WEIGHT_FOR_AGE_INFANT.curve(Sex::Male, percentile).unwrap();
        line[0].index
    };
    assert_eq!((start(0.02), start(0.01)), (0.0, 0.5));
}
