//! The test that matters here is not that the code does what it did last week. It is that it agrees
//! with the CDC.
//!
//! The CDC's files carry percentiles beside the parameters, so a measurement equal to the published
//! 5th percentile has to read back as the 5th. If it does not, either the parameters were copied
//! wrongly or the arithmetic is wrong, and both give a plausible number on a chart somebody acts on.
//!
//! The files in `published/` are rows of the CDC's own, in the CDC's layout. Any percentile column
//! in them is checked, so the CDC's whole file can be put in place of the sample.

use openrunic_growth::{
    Chart, Sex,
    chart::{
        BMI_FOR_AGE, HEAD_CIRCUMFERENCE_FOR_AGE_INFANT, LENGTH_FOR_AGE_INFANT, STATURE_FOR_AGE,
        WEIGHT_FOR_AGE, WEIGHT_FOR_AGE_INFANT, WEIGHT_FOR_LENGTH_INFANT,
    },
};

fn published() -> [(&'static Chart, &'static str); 7] {
    [
        (
            &WEIGHT_FOR_AGE_INFANT,
            include_str!("published/wtageinf.csv"),
        ),
        (
            &LENGTH_FOR_AGE_INFANT,
            include_str!("published/lenageinf.csv"),
        ),
        (
            &HEAD_CIRCUMFERENCE_FOR_AGE_INFANT,
            include_str!("published/hcageinf.csv"),
        ),
        (
            &WEIGHT_FOR_LENGTH_INFANT,
            include_str!("published/wtleninf.csv"),
        ),
        (&WEIGHT_FOR_AGE, include_str!("published/wtage.csv")),
        (&STATURE_FOR_AGE, include_str!("published/statage.csv")),
        (&BMI_FOR_AGE, include_str!("published/bmiagerev.csv")),
    ]
}

/// Every published percentile in a file: the sex, the age or length, the percentile and the value.
fn percentiles(file: &str) -> Vec<(Sex, f64, f64, f64)> {
    let mut lines = file.lines();
    let columns: Vec<&str> = lines.next().unwrap().split(',').collect();
    let mut found = Vec::new();
    for line in lines {
        let cells: Vec<&str> = line.split(',').collect();
        let sex = match cells[0] {
            "1" => Sex::Male,
            "2" => Sex::Female,
            // Two of the CDC's files repeat the names between the boys and the girls.
            _ => {
                assert_eq!(cells[1..], columns[1..]);
                continue;
            }
        };
        for (column, cell) in columns.iter().zip(&cells) {
            if let Some(Ok(percentile)) = column.strip_prefix('P').map(str::parse) {
                found.push((
                    sex,
                    cells[1].parse().unwrap(),
                    percentile,
                    cell.parse().unwrap(),
                ));
            }
        }
    }
    found
}

#[test]
fn each_published_percentile_reads_back_as_the_percentile_it_is() {
    let mut checked = 0;
    for (chart, file) in published() {
        for (sex, index, percentile, value) in percentiles(file) {
            let read = chart.place(sex, value, index).unwrap();
            // Finer than a chart is read to, and enough for the figures the CDC rounds to.
            assert!(
                (read.percentile - percentile).abs() < 0.1,
                "{} {sex:?} at {index}: expected P{percentile}, read P{}",
                chart.name,
                read.percentile
            );
            assert_eq!(read.chart, chart);
            checked += 1;
        }
    }
    assert!(checked >= 126, "only {checked} values were checked");
}

#[test]
fn each_line_goes_through_the_values_that_were_published() {
    for (chart, file) in published() {
        for (sex, index, percentile, value) in percentiles(file) {
            let line = chart.curve(sex, percentile).unwrap();
            let drawn = line.iter().find(|point| point.index == index).unwrap();
            assert!(
                (drawn.value - value).abs() / value < 1e-4,
                "{} {sex:?} P{percentile} at {index}: published {value}, drew {}",
                chart.name,
                drawn.value
            );
        }
    }
}

#[test]
fn both_sexes_of_every_chart_are_checked() {
    for (chart, file) in published() {
        for wanted in [Sex::Male, Sex::Female] {
            let count = percentiles(file)
                .iter()
                .filter(|(sex, ..)| *sex == wanted)
                .count();
            assert!(count >= 9, "{} {wanted:?}: {count}", chart.name);
        }
    }
}
