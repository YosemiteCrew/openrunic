//! Where a child stands among others of the same age: the lines of the published charts, and the child's own points.

use std::fmt::Write;

use maud::{Html, html};
use openrunic_api_clinical::growth::{GrowthAnswer, GrowthPoint, UnchartedReading};
use openrunic_api_clinical::path;
use openrunic_app_core::{Answer, Visit, format};
use openrunic_growth::Measure;
use openrunic_i18n::{Language, Message, message, say};
use openrunic_schema::Instant;
use openrunic_ui::{Card, Column, Table};

use crate::record::{Record, today};

/// How old somebody can be, in years, and still be on a chart.
const UNTIL: i32 = 20;

/// The codes of what the charts are about. The API gives a reason for every reading that is on no chart, and nobody looks
/// for a pulse on one.
const CODES: [&str; 8] = [
    "29463-7", "3141-9", "8306-3", "8302-2", "9843-4", "8287-5", "39156-5", "59576-9",
];

/// The charts, or nothing for a grown-up.
pub(crate) async fn panel(visit: &Visit, record: &Record) -> Answer<Html> {
    let t = visit.t;
    let patient = &record.patient;
    // Whoever died as a child never grew up.
    let died = patient.deceased_at.map(Instant::day);
    let last = died.unwrap_or_else(|| today(visit));
    let lived = last.since((jiff::Unit::Year, *patient.birth_date));
    if lived.is_ok_and(|lived| i32::from(lived.get_years()) >= UNTIL) {
        return Ok(Html::default());
    }
    let answer = visit.get::<GrowthAnswer>(&path::growth(patient.id)).await;
    visit.part(say!(t, "chart.subject.growth"), answer, |answer| {
        let mut measures: Vec<Measure> = Vec::new();
        for point in &answer.points {
            if !measures.contains(&point.measure) {
                measures.push(point.measure);
            }
        }
        let uncharted = answer
            .uncharted
            .iter()
            .filter(|one| CODES.contains(&one.code.as_str()));
        let uncharted: Vec<_> = uncharted.collect();
        html! {
            @for measure in measures { (chart(t, measure, &answer)) }
            @if !uncharted.is_empty() { (left_out(t, &uncharted)) }
        }
    })
}

fn name(measure: Measure) -> Message {
    match measure {
        Measure::WeightForAge => message!("chart.growth.weight"),
        Measure::LengthForAge => message!("chart.growth.length"),
        Measure::StatureForAge => message!("chart.growth.stature"),
        Measure::HeadCircumferenceForAge => message!("chart.growth.head"),
        Measure::BmiForAge => message!("chart.growth.bmi"),
    }
}

/// The size of a drawing, in units of its own. The stylesheet makes it as wide as there is room.
const WIDTH: f64 = 640.0;
const HEIGHT: f64 = 360.0;
const LEFT: f64 = 44.0;
const RIGHT: f64 = 40.0;
const TOP: f64 = 12.0;
const BOTTOM: f64 = 32.0;

/// From an age and a value to a place in the drawing.
struct Scale {
    ages: (f64, f64),
    values: (f64, f64),
}

impl Scale {
    /// Everything that is drawn has to be inside.
    fn around(points: impl Iterator<Item = (f64, f64)>) -> Self {
        let none = (f64::INFINITY, f64::NEG_INFINITY);
        let wider = |(low, high): (f64, f64), one: f64| (low.min(one), high.max(one));
        let (ages, values) = points.fold((none, none), |(ages, values), (age, value)| {
            (wider(ages, age), wider(values, value))
        });
        Self { ages, values }
    }

    fn x(&self, age: f64) -> f64 {
        let (low, high) = self.ages;
        LEFT + (age - low) / (high - low).max(1.0) * (WIDTH - LEFT - RIGHT)
    }

    fn y(&self, value: f64) -> f64 {
        let (low, high) = self.values;
        HEIGHT - BOTTOM - (value - low) / (high - low).max(0.1) * (HEIGHT - TOP - BOTTOM)
    }

    fn line(&self, points: impl Iterator<Item = (f64, f64)>) -> String {
        points.fold(String::new(), |mut line, (age, value)| {
            // Writing into a text cannot fail.
            let _ = write!(line, "{:.1},{:.1} ", self.x(age), self.y(value));
            line
        })
    }
}

/// Round numbers between two others, at most eight of them.
fn marks((low, high): (f64, f64), steps: &[f64]) -> Vec<f64> {
    let step = steps.iter().find(|step| (high - low) / **step <= 8.0);
    let step = step.or(steps.last()).copied().unwrap_or(1.0);
    let first = (low / step).ceil();
    let marks = (0..=8).map(|at| (first + f64::from(at)) * step);
    marks.take_while(|mark| *mark <= high).collect()
}

fn chart(t: Language, measure: Measure, answer: &GrowthAnswer) -> Html {
    let title = t.text(name(measure));
    let points: Vec<&GrowthPoint> = answer
        .points
        .iter()
        .filter(|point| point.measure == measure)
        .collect();
    let curves: Vec<_> = answer
        .curves
        .iter()
        .filter(|curve| curve.measure == measure)
        .collect();
    let drawn = curves
        .iter()
        .flat_map(|curve| &curve.points)
        .map(|point| (point.index, point.value));
    let measured = points.iter().map(|point| (point.age_months, point.value));
    let scale = Scale::around(drawn.chain(measured.clone()));
    let unit = points.first().map_or("", |point| point.unit.as_str());
    let in_years = scale.ages.1 > 36.0;
    let ages = if in_years {
        marks(scale.ages, &[24.0, 36.0])
    } else {
        marks(scale.ages, &[3.0, 6.0])
    };
    let drawing = html! {
        svg class="or-growth__chart" viewBox={ "0 0 " (WIDTH) " " (HEIGHT) } role="img"
            aria-label=(say!(t, "chart.growth.drawing", measure = title)) {
            @for value in marks(scale.values, &[1.0, 2.0, 5.0, 10.0, 20.0, 50.0]) {
                @let y = scale.y(value);
                line class="or-growth__grid" x1=(LEFT) x2=(WIDTH - RIGHT) y1=(y) y2=(y) {}
                text class="or-growth__mark" x=(LEFT - 6.0) y=(y + 4.0) text-anchor="end" { (value) }
            }
            @for age in ages {
                @let words = if in_years { age / 12.0 } else { age };
                text class="or-growth__mark" x=(scale.x(age)) y=(HEIGHT - 10.0) text-anchor="middle" { (words) }
            }
            @for curve in &curves {
                @let is_median = (curve.percentile - 50.0).abs() < 0.5;
                polyline class={ "or-growth__line" @if is_median { " or-growth__line--median" } }
                    points=(scale.line(curve.points.iter().map(|point| (point.index, point.value)))) {}
                @if let Some(last) = curve.points.last() {
                    @if last.index >= scale.ages.1 - 1.0 {
                        text class="or-growth__mark" x=(scale.x(last.index) + 6.0) y=(scale.y(last.value) + 4.0) {
                            (curve.percentile)
                        }
                    }
                }
            }
            polyline class="or-growth__own" points=(scale.line(measured)) {}
            @for point in &points {
                circle class="or-growth__point" cx=(scale.x(point.age_months)) cy=(scale.y(point.value)) r="4" {}
            }
        }
    };
    let age_in = if in_years {
        say!(t, "chart.growth.inYears", unit = unit)
    } else {
        say!(t, "chart.growth.inMonths", unit = unit)
    };
    html! {
        (Card {
            title,
            body: html! {
                figure class="or-growth" {
                    (drawing)
                    figcaption class="or-caption" { (age_in) " " (say!(t, "chart.growth.reference", name = answer.reference.as_str())) }
                }
                (table(t, title, &points))
            },
            ..Card::default()
        })
    }
}

/// The same as the drawing, for whoever cannot see it and for whoever wants the number.
fn table(t: Language, title: &str, points: &[&GrowthPoint]) -> Html {
    let newest_first: Vec<_> = points.iter().rev().copied().collect();
    let first = points
        .first()
        .map(|point| point.observation_id.to_string())
        .unwrap_or_default();
    html! {
        (Table {
            caption: &say!(t, "chart.growth.caption", measure = title),
            id: &format!("growth-{first}"),
            rows: &newest_first,
            row_id: &|point: &&GrowthPoint| format!("growth-point-{}", point.observation_id),
            columns: &[
                Column {
                    header: say!(t, "chart.growth.column.date"),
                    cell: &|point| html! { (format::date(t, point.recorded_at.day())) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "chart.growth.column.age"),
                    numeric: true,
                    cell: &|point| html! { (say!(t, "chart.growth.months", count = point.age_months.to_string())) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "chart.growth.column.value"),
                    numeric: true,
                    cell: &|point| html! { (point.value) " " (format::unit(&point.unit)) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "chart.growth.column.percentile"),
                    numeric: true,
                    cell: &|point| html! { (point.percentile) },
                    ..Column::default()
                },
            ],
        })
    }
}

/// What was measured and is on no chart, each with the reason. A chart that lacks a weight looks as if nobody had
/// weighed the child.
fn left_out(t: Language, uncharted: &[&UnchartedReading]) -> Html {
    html! {
        (Card {
            title: say!(t, "chart.growth.uncharted"),
            body: html! {
                ul class="or-chart-list" {
                    @for reading in uncharted {
                        li class="or-chart-item" {
                            p class="or-chart-item__title" { (reading.display) }
                            p class="or-caption or-chart-item__meta" { (reading.reason) }
                        }
                    }
                }
            },
            ..Card::default()
        })
    }
}
