//! The growth charts: which reading is on which of them, which lines are drawn, and what is said about a
//! reading that is on none.

use openrunic_api_clinical::{
    growth::{GrowthAnswer, GrowthCurve, GrowthPoint},
    path, routes,
};
use openrunic_api_core::{Kind, Permission, openapi, testing::Demo};
use openrunic_database::tables::{Table, clinical::Observation, registration::Patient};
use openrunic_growth::{
    Measure::{
        self, BmiForAge, HeadCircumferenceForAge, LengthForAge, StatureForAge, WeightForAge,
    },
    Sex,
};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::support::{demo, entries_of, join_care_team, noted};

/// A child who was born on 15 February 2024, and whom the clinician looks after.
struct Child {
    demo: Demo,
    id: Uuid,
}

impl Child {
    async fn new(sex: &str) -> Self {
        let demo = demo().await;
        let id = born(&demo, sex).await;
        Self { demo, id }
    }

    async fn girl() -> Self {
        Self::new("FEMALE").await
    }

    /// Records a reading of hers, with whatever is different from nine kilograms on her first birthday.
    async fn reading(&self, different: Value) -> Uuid {
        reading(&self.demo, self.id, different).await
    }

    async fn weight(&self, kilograms: f64, day: &str) -> Uuid {
        self.reading(json!({ "valueNumber": kilograms, "effectiveAt": midnight(day) }))
            .await
    }

    async fn chart(&self, query: &str) -> GrowthAnswer {
        let path = format!("{}{query}", path::growth(self.id));
        self.demo
            .signed_in_as("clinician")
            .get(&path)
            .await
            .json()
            .unwrap()
    }
}

async fn born(demo: &Demo, sex: &str) -> Uuid {
    let new = json!({
        "mrn": Uuid::now_v7(),
        "givenName": "Infanta",
        "familyName": "Testgrow",
        "birthDate": "2024-02-15",
        "sexAtBirth": sex,
    });
    let child = demo.insert::<Patient>(&new).await.unwrap().id;
    join_care_team(demo, child, demo.signed_in_as("clinician").user).await;
    child
}

async fn reading(demo: &Demo, child: Uuid, different: Value) -> Uuid {
    let mut reading = json!({
        "patientId": child,
        "code": "29463-7",
        "display": "Body weight",
        "valueNumber": 9,
        "unit": "kg",
        "effectiveAt": midnight("2025-02-15"),
    });
    reading
        .as_object_mut()
        .unwrap()
        .extend(different.as_object().unwrap().clone());
    demo.insert::<Observation>(&reading).await.unwrap().id
}

fn midnight(day: &str) -> String {
    format!("{day}T00:00:00.000Z")
}

/// Every code there is a chart for. The length and the height were taken on the same day, and still they
/// are on different charts, because one was taken lying down and the other standing.
#[tokio::test]
async fn a_reading_stands_where_the_chart_of_its_code_says() {
    let child = Child::girl().await;
    // The last three are how far it is from the median, the percentile, and the median.
    let readings = [
        (
            "29463-7",
            5.2,
            "2024-04-15",
            WeightForAge,
            1.97,
            0.5271,
            70.1,
            4.868,
        ),
        (
            "8306-3",
            57.0,
            "2024-04-15",
            LengthForAge,
            1.97,
            0.1615,
            56.4,
            56.6093,
        ),
        (
            "9843-4",
            38.4,
            "2024-04-15",
            HeadCircumferenceForAge,
            1.97,
            -0.1694,
            43.3,
            38.6381,
        ),
        (
            "3141-9",
            9.1,
            "2025-02-15",
            WeightForAge,
            12.02,
            -0.4256,
            33.5,
            9.5237,
        ),
        (
            "8287-5",
            46.0,
            "2025-05-15",
            HeadCircumferenceForAge,
            14.95,
            0.1143,
            54.6,
            45.8516,
        ),
        (
            "29463-7",
            12.4,
            "2026-05-15",
            WeightForAge,
            26.94,
            -0.0819,
            46.7,
            12.5114,
        ),
        (
            "8302-2",
            88.5,
            "2026-05-15",
            StatureForAge,
            26.94,
            0.2685,
            60.6,
            87.5266,
        ),
        (
            "8306-3",
            89.0,
            "2026-05-15",
            LengthForAge,
            26.94,
            0.1841,
            57.3,
            88.3266,
        ),
        (
            "39156-5",
            16.1,
            "2026-05-15",
            BmiForAge,
            26.94,
            -0.0924,
            46.3,
            16.2236,
        ),
        (
            "59576-9",
            60.0,
            "2026-06-15",
            BmiForAge,
            27.96,
            7.6062,
            100.0,
            16.1586,
        ),
    ];
    let mut expected = Vec::new();
    for (code, value, day, measure, age_months, z, percentile, median) in readings {
        let unit = match measure {
            WeightForAge => "kg",
            BmiForAge => "kg/m2",
            _ => "cm",
        };
        let (at, unit) = (midnight(day), unit.to_owned());
        let reading =
            json!({ "code": code, "valueNumber": value, "unit": unit, "effectiveAt": at });
        expected.push(GrowthPoint {
            observation_id: child.reading(reading).await,
            measure,
            age_months,
            value,
            unit,
            z,
            percentile,
            median,
            recorded_at: at.parse().unwrap(),
        });
    }
    let chart = child.chart("").await;
    assert_eq!(chart.points, expected);
    assert_eq!(chart.uncharted, []);
    assert_eq!((chart.patient_id, chart.sex), (child.id, Sex::Female));
    assert_eq!(chart.birth_date.to_string(), "2024-02-15");
    assert_eq!(chart.reference, "CDC 2000 growth charts");
}

/// A practice that has no LOINC code for something fills in only the other column.
#[tokio::test]
async fn the_loinc_code_decides_where_there_is_one_and_the_other_code_where_there_is_none() {
    let child = Child::girl().await;
    child
        .reading(json!({ "loincCode": "8306-3", "code": "LOCAL-1", "unit": "cm" }))
        .await;
    child
        .reading(json!({ "loincCode": null, "code": "29463-7" }))
        .await;
    child
        .reading(json!({ "loincCode": "8867-4", "code": "29463-7" }))
        .await;
    child
        .reading(json!({ "loincCode": null, "code": "LOCAL-PULSE" }))
        .await;
    let chart = child.chart("").await;
    let measures: Vec<_> = chart.points.iter().map(|point| point.measure).collect();
    assert_eq!(measures, [LengthForAge, WeightForAge]);
    let codes: Vec<_> = chart
        .uncharted
        .iter()
        .map(|reading| reading.code.as_str())
        .collect();
    assert_eq!(codes, ["8867-4", "LOCAL-PULSE"]);
}

/// Which lines are drawn: the measure, the percentile, and the ages at which each begins and ends.
fn lines(chart: &GrowthAnswer) -> Vec<(Measure, f64, f64, f64)> {
    let ends = |line: &GrowthCurve| {
        let (first, last) = (line.points[0], line.points[line.points.len() - 1]);
        (line.measure, line.percentile, first.index, last.index)
    };
    chart.curves.iter().map(ends).collect()
}

/// A weight, a length and a height each have a chart that begins at birth, one that begins at two years,
/// or both. The lines are those of the chart the point was held against, or it would seem to be far away
/// from all of them.
#[tokio::test]
async fn there_are_seven_lines_on_every_chart_with_a_point_on_it_and_no_others() {
    let seven = |measure, from: f64, to: f64| {
        [3.0, 10.0, 25.0, 50.0, 75.0, 90.0, 97.0].map(|line| (measure, line, from, to))
    };
    let height = json!({
        "code": "8302-2", "valueNumber": 95, "unit": "cm", "effectiveAt": midnight("2028-02-15"),
    });
    // Two and a half years old, and still measured lying down.
    let length = json!({
        "code": "8306-3", "valueNumber": 92, "unit": "cm", "effectiveAt": midnight("2026-08-15"),
    });
    let infant = seven(WeightForAge, 0.0, 36.0);
    let child = seven(WeightForAge, 24.0, 240.0);

    // A child whom nobody has measured yet has a chart as well, and nothing is on it.
    let girl = Child::girl().await;
    let empty = girl.chart("").await;
    assert_eq!((empty.points, empty.curves), (vec![], vec![]));
    assert_eq!(empty.uncharted, []);
    girl.weight(9.0, "2024-08-15").await;
    assert_eq!(lines(&girl.chart("").await), infant);
    girl.weight(9.5, "2025-08-15").await;
    assert_eq!(lines(&girl.chart("").await), infant);
    girl.reading(length).await;
    girl.reading(height).await;
    let of_length = seven(LengthForAge, 0.0, 35.5);
    let of_height = seven(StatureForAge, 24.0, 240.0);
    assert_eq!(
        lines(&girl.chart("").await),
        [infant, of_length, of_height].concat()
    );
    girl.weight(18.0, "2029-02-15").await;
    let chart = girl.chart("").await;
    assert_eq!(
        lines(&chart),
        [infant, child, of_length, of_height].concat()
    );
    // So there is a line before and after every point.
    for point in &chart.points {
        let around = |line: &(Measure, f64, f64, f64)| {
            line.0 == point.measure && line.2 <= point.age_months && line.3 >= point.age_months
        };
        assert!(lines(&chart).iter().any(around), "{point:?}");
    }

    let older = Child::girl().await;
    older.weight(15.0, "2028-02-15").await;
    assert_eq!(lines(&older.chart("").await), child);
}

#[tokio::test]
async fn boys_and_girls_have_lines_of_their_own() {
    let mut medians = Vec::new();
    for sex in ["FEMALE", "MALE"] {
        let child = Child::new(sex).await;
        child.weight(9.0, "2025-02-15").await;
        let chart = child.chart("").await;
        assert_eq!(json!(chart.sex), sex.to_lowercase());
        let middle = chart
            .curves
            .iter()
            .find(|line| line.percentile == 50.0)
            .unwrap();
        medians.push((
            middle.points[0].value,
            middle.points.len(),
            chart.points[0].percentile,
        ));
    }
    // What half of the children have at birth, in kilograms.
    assert_eq!(medians, [(3.3992, 38, 29.8), (3.5302, 38, 10.5)]);
}

/// What was asked for is what is there, and what nobody can tell the measure of is there as well.
#[tokio::test]
async fn one_measure_can_be_asked_for() {
    let child = Child::girl().await;
    let weight = child.weight(9.0, "2025-02-15").await;
    child
        .reading(json!({ "code": "8306-3", "unit": "cm", "valueNumber": 74 }))
        .await;
    child
        .reading(json!({ "code": "8306-3", "unit": "cm", "valueNumber": 0 }))
        .await;
    let pulse = child
        .reading(json!({ "code": "8867-4", "unit": "/min" }))
        .await;

    let chart = child.chart("?measure=weight-for-age").await;
    let points: Vec<_> = chart
        .points
        .iter()
        .map(|point| point.observation_id)
        .collect();
    assert_eq!(points, [weight]);
    assert_eq!(chart.curves.len(), 7);
    let uncharted: Vec<_> = chart
        .uncharted
        .iter()
        .map(|one| one.observation_id)
        .collect();
    assert_eq!(uncharted, [pulse]);

    for nothing in ["?measure=nothing-for-age", "?measure="] {
        let chart = child.chart(nothing).await;
        assert_eq!(
            (
                chart.points.len(),
                chart.curves.len(),
                chart.uncharted.len()
            ),
            (0, 0, 1)
        );
    }
}

/// "Nobody has weighed this child at two years" and "somebody has, and it is on no chart" are different
/// things to do something about.
#[tokio::test]
async fn a_reading_that_is_on_no_chart_is_there_with_the_reason() {
    let child = Child::girl().await;
    let readings = [
        (
            json!({ "code": "8867-4", "display": "Heart rate", "unit": "/min" }),
            "This code is not one of the measurements the growth charts describe.",
        ),
        (
            json!({ "valueNumber": null, "valueText": "refused" }),
            "The reading has no numeric value to plot.",
        ),
        // Nobody has measured nine kilograms in any of these.
        (
            json!({ "valueText": "<9" }),
            "There is a sign beside the number, so the exact value is not known.",
        ),
        (
            json!({ "interpretationCode": ">" }),
            "There is a sign beside the number, so the exact value is not known.",
        ),
        (
            json!({ "valueText": "<8" }),
            "There is a sign beside the number, so the exact value is not known.",
        ),
        (
            json!({ "valueNumber": 0 }),
            "A measurement must be a positive number.",
        ),
        (
            json!({ "status": "ENTERED_IN_ERROR" }),
            "The reading was entered in error.",
        ),
        (
            json!({ "status": "CANCELLED" }),
            "The reading was cancelled.",
        ),
        (
            json!({ "unit": "[lb_av]" }),
            "The reading is in [lb_av], and the chart is in kg.",
        ),
        (
            json!({ "unit": null }),
            "The reading has no unit, and the chart is in kg.",
        ),
        (
            json!({ "code": "8302-2", "unit": "cm", "effectiveAt": midnight("2025-08-15") }),
            "Stature is measured standing and is charted from 24 months; at 17.971252566735114 months \
             the recumbent measurement, length-for-age, is the one to ask for.",
        ),
        (
            json!({ "code": "9843-4", "unit": "cm", "effectiveAt": midnight("2027-04-15") }),
            "Head circumference is charted to 36 months and not routinely past it; this query asked \
             about 37.946611909650926 months.",
        ),
        (
            json!({ "valueNumber": 70, "effectiveAt": midnight("2050-02-15") }),
            "weightForAge runs from 24 to 240; this query asked for 312.01642710472277.",
        ),
    ];
    let mut expected = Vec::new();
    for (different, reason) in readings {
        let id = child.reading(different.clone()).await;
        let or = |name: &str, usual: &str| different[name].as_str().unwrap_or(usual).to_owned();
        expected.push(json!({
            "observationId": id,
            "code": or("code", "29463-7"),
            "display": or("display", "Body weight"),
            "reason": reason,
        }));
    }
    let chart = child.chart("").await;
    assert_eq!(chart.points, []);
    assert_eq!(chart.curves, []);
    // They were taken at different times, and are listed in that order.
    let mut there: Vec<Value> = chart.uncharted.iter().map(|one| json!(one)).collect();
    there.sort_by_key(|one| one["observationId"].as_str().unwrap().to_owned());
    assert_eq!(there, expected);
}

#[tokio::test]
async fn everything_else_that_was_observed_stays_on_the_chart_whatever_its_state() {
    let child = Child::girl().await;
    let states = ["REGISTERED", "PRELIMINARY", "FINAL", "AMENDED", "CORRECTED"];
    for status in states {
        child.reading(json!({ "status": status })).await;
    }
    assert_eq!(child.chart("").await.points.len(), states.len());
    // A remark says how it was measured, and the number is still what was measured.
    child
        .reading(json!({ "valueText": "with clothes on" }))
        .await;
    let chart = child.chart("").await;
    assert_eq!(chart.points.len(), states.len() + 1);
    assert_eq!(chart.uncharted, []);
}

/// An empty chart would say that nobody has ever measured this child.
#[tokio::test]
async fn there_is_no_chart_for_somebody_whose_sex_at_birth_is_not_known() {
    for (place, sex) in ["OTHER", "UNKNOWN"].into_iter().enumerate() {
        let child = Child::new(sex).await;
        child.weight(9.0, "2025-02-15").await;
        let answer = child
            .demo
            .signed_in_as("clinician")
            .get(&path::growth(child.id))
            .await;
        assert_eq!(answer.status, 400, "{place}: {answer}");
        let problem = answer.problem().unwrap();
        assert_eq!(problem.kind, Kind::MalformedRequest);
        assert_eq!(
            problem.detail,
            "These growth charts are sex-specific and this patient has no sex recorded at birth, so \
             there is no reference to plot against."
        );
    }
}

/// Whoever misspells the measure would otherwise get every chart there is, and believe that this was the
/// one they asked for.
#[tokio::test]
async fn a_question_that_cannot_be_understood_is_refused() {
    let child = Child::girl().await;
    let clinician = child.demo.signed_in_as("clinician");
    for (query, path, message) in [
        (
            "?measuer=weight-for-age",
            "",
            "Unrecognized key: \"measuer\"",
        ),
        (
            "?measure=weight-for-age&measure=bmi-for-age",
            "measure",
            "sent more than once",
        ),
    ] {
        let answer = clinician
            .get(&format!("{}{query}", path::growth(child.id)))
            .await;
        assert_eq!(answer.status, 400, "{query}: {answer}");
        let said = answer.problem().unwrap().errors;
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(
            (said[0].path.as_str(), said[0].message.as_str()),
            (path, message)
        );
    }
}

#[tokio::test]
async fn only_the_vital_signs_of_this_child_are_there_and_all_of_them() {
    let child = Child::girl().await;
    let sibling = born(&child.demo, "FEMALE").await;
    reading(&child.demo, sibling, json!({})).await;
    child.reading(json!({ "category": "LABORATORY" })).await;
    // More than there are on any page. What came last is what somebody looks for.
    let mut expected = Vec::new();
    for number in 0..101 {
        let kilograms = 9.0 + f64::from(number) / 100.0;
        expected.push(child.weight(kilograms, "2025-02-15").await);
    }
    // It is the first one, although it was written down last.
    expected.insert(0, child.weight(5.0, "2024-04-15").await);
    let chart = child.chart("").await;
    let points: Vec<_> = chart
        .points
        .iter()
        .map(|point| point.observation_id)
        .collect();
    assert_eq!(points, expected);
    assert_eq!(chart.uncharted, []);
}

/// The answer has the sex and the day of birth of the patient in it. Whoever may not read those from the
/// patient does not find them here either.
#[test]
fn whoever_sees_the_charts_has_to_be_allowed_to_see_the_patient_as_well() {
    let both = [Permission::EncounterRead, Permission::PatientRead];
    let routes = routes();
    let growth = path::growth("{id}");
    let route = routes.iter().find(|route| route.path() == growth).unwrap();
    assert_eq!(route.permissions(), Some(&both[..]));
    let document = openapi::document(&routes).unwrap();
    assert_eq!(
        document["paths"][&growth]["get"]["x-openrunic-permissions"],
        json!(both)
    );
}

#[tokio::test]
async fn the_trail_names_the_patient_and_every_reading() {
    let child = Child::girl().await;
    let weight = child.weight(9.0, "2025-02-15").await;
    let pulse = child
        .reading(json!({ "code": "8867-4", "unit": "/min" }))
        .await;
    let clinician = child.demo.signed_in_as("clinician");
    let (_, entries) = entries_of(&child.demo, clinician.get(&path::growth(child.id))).await;
    let read: Map<String, Value> = noted(&entries, "phi.read");
    let one = |table: &str, id| json!({ "type": table, "id": id, "patientId": child.id });
    let expected = [
        one(Patient::NAME, child.id),
        one(Observation::NAME, weight),
        one(Observation::NAME, pulse),
    ];
    assert_eq!(read["targets"], json!(expected));
}
