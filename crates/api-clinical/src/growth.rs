//! The growth charts of a child: every weight, length and head circumference that was recorded, against
//! the lines children usually follow.

use openrunic_api_core::{
    About, Caller, Id, Json, Method, Permission, Problem, Query, Route, needs,
};
use openrunic_database::{
    Filter, Order,
    tables::{
        clinical::{Observation, ObservationCategory, ObservationStatus},
        registration::{AdministrativeGender, Patient},
    },
};
use openrunic_growth::{Chart, Measure, Sex, Standing, percentile_for};
use openrunic_schema::{Day, Instant};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::path;

/// Which charts to draw.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrowthQuery {
    /// Only this measure, such as `weight-for-age`. Without it there is a chart for everything that was
    /// measured.
    pub measure: Option<String>,
}

/// The growth charts of a patient.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrowthAnswer {
    /// Whose they are.
    pub patient_id: Uuid,
    /// The sex the lines are for.
    #[schemars(with = "String")]
    pub sex: Sex,
    /// The day of birth the ages are counted from.
    pub birth_date: Day,
    /// Every reading that is on a chart, from the first to the last.
    pub points: Vec<GrowthPoint>,
    /// The lines to draw under them.
    pub curves: Vec<GrowthCurve>,
    /// Every reading that is on no chart, and why. A chart without it would look as if it had never been
    /// taken.
    pub uncharted: Vec<UnchartedReading>,
    /// Where the lines are from. Without that nobody can say what a percentile is worth.
    pub reference: String,
}

/// A reading on a chart.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrowthPoint {
    /// The observation it is.
    pub observation_id: Uuid,
    /// What was measured.
    #[schemars(with = "String")]
    pub measure: Measure,
    /// How old they were, in months.
    pub age_months: f64,
    /// What came out.
    pub value: f64,
    /// In which unit.
    pub unit: String,
    /// How far it is from the median, in standard deviations.
    pub z: f64,
    /// How many children in a hundred have less.
    pub percentile: f64,
    /// What half of the children have at this age.
    pub median: f64,
    /// When it was measured.
    pub recorded_at: Instant,
}

/// One line of a chart.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrowthCurve {
    /// What it is about.
    #[schemars(with = "String")]
    pub measure: Measure,
    /// How many children in a hundred are below it.
    pub percentile: f64,
    /// Where it goes, from the left to the right.
    pub points: Vec<CurvePoint>,
}

/// One point of a line.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurvePoint {
    /// The age in months.
    pub index: f64,
    /// The measurement at that age.
    pub value: f64,
}

/// A reading that is on no chart.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnchartedReading {
    /// The observation it is.
    pub observation_id: Uuid,
    /// The code it was recorded with.
    pub code: String,
    /// What it is called.
    pub display: String,
    /// Why it is not on a chart.
    pub reason: String,
}

/// The lines a chart for children usually has.
const LINES: [f64; 7] = [3.0, 10.0, 25.0, 50.0, 75.0, 90.0, 97.0];

pub(crate) fn route() -> Route {
    Route::new(
        Method::GET,
        path::growth("{id}"),
        // The readings are the chart, and the sex and the day of birth are the patient's data. Whoever may
        // not see the one of them does not find it here either.
        needs(Permission::EncounterRead, chart).and(Permission::PatientRead),
        About {
            operation: "getPatientGrowth",
            tag: "observations",
            summary: "Plot a patient's recorded vitals against the growth charts.",
            description: "Reads the vital signs already recorded for a patient, scores each against \
                          the CDC 2000 growth charts, and returns a point per reading alongside the \
                          percentile curves to draw them on. Which chart a reading belongs to is \
                          decided by its LOINC code and nothing else, because recumbent length and \
                          standing height are different codes precisely because they are different \
                          measurements. A reading that cannot be charted is returned in \
                          `uncharted` with the reason rather than omitted: a chart missing a \
                          measurement looks like a measurement that was never taken.",
            answers: &[(
                200,
                "The charted points, the curves, and whatever could not be charted.",
            )],
        },
    )
    .id_is("Patient id (UUIDv7).")
    .says(
        400,
        "The patient has no sex recorded at birth, and every one of these charts is sex-specific.",
    )
    .says(401, "No bearer token.")
    .says(403, "The role lacks encounter.read.")
    .says(404, "No such patient.")
}

async fn chart(
    caller: &mut Caller,
    Id(id): Id,
    Query(query): Query<GrowthQuery>,
) -> Result<Json<GrowthAnswer>, Problem> {
    let patient: Patient = caller.read(id).await?;
    let sex = match patient.sex_at_birth {
        AdministrativeGender::Male => Sex::Male,
        AdministrativeGender::Female => Sex::Female,
        // Without lines an empty chart would say that nothing was ever measured.
        AdministrativeGender::Other | AdministrativeGender::Unknown => {
            let missing = "These growth charts are sex-specific and this patient has no sex recorded \
                           at birth, so there is no reference to plot against.";
            return Err(Problem::malformed(missing));
        }
    };
    let vitals = Filter::default()
        .is("patientId", id)
        .is("category", ObservationCategory::VitalSigns);
    let first_to_last = [Order::Rising("effectiveAt")];
    let readings: Vec<Observation> = caller.all(&vitals, &first_to_last).await?;

    let mut points = Vec::new();
    let mut charts: Vec<(Measure, &'static Chart)> = Vec::new();
    let mut uncharted = Vec::new();
    for reading in readings {
        let code = reading.loinc_code.as_ref().unwrap_or(&reading.code);
        let measure = measure_of(code);
        let asked_for = query.measure.as_ref();
        if measure.is_some_and(|measure| asked_for.is_some_and(|it| *it != measure.to_string())) {
            continue;
        }
        let age_months = age_in_months(patient.birth_date, reading.effective_at);
        match place(&reading, measure, sex, age_months) {
            Ok((measure, value, standing)) => {
                if !charts.contains(&(measure, standing.chart)) {
                    // Next to the other one of the same measure, if there is one.
                    let same = charts.iter().rposition(|(other, _)| *other == measure);
                    let place = same.map_or(charts.len(), |same| same + 1);
                    charts.insert(place, (measure, standing.chart));
                }
                points.push(GrowthPoint {
                    observation_id: reading.id,
                    measure,
                    age_months: (age_months * 100.0).round() / 100.0,
                    value,
                    unit: standing.chart.unit.to_owned(),
                    z: standing.z,
                    percentile: standing.percentile,
                    median: standing.median,
                    recorded_at: reading.effective_at,
                });
            }
            Err(reason) => uncharted.push(UnchartedReading {
                observation_id: reading.id,
                code: code.clone(),
                display: reading.display,
                reason,
            }),
        }
    }
    Ok(Json(GrowthAnswer {
        patient_id: id,
        sex,
        birth_date: patient.birth_date,
        points,
        curves: curves(&charts, sex),
        uncharted,
        reference: "CDC 2000 growth charts".to_owned(),
    }))
}

/// What a LOINC code stands for on a growth chart, and nothing else decides it.
///
/// Length lying down and height standing have different codes because they are different measurements.
/// Guessing by age would hold a standing height against the lines for lying down. That is about a
/// centimetre, which is enough to move a percentile and too little for anybody to notice.
fn measure_of(code: &str) -> Option<Measure> {
    match code {
        "29463-7" | "3141-9" => Some(Measure::WeightForAge),
        "8306-3" => Some(Measure::LengthForAge),
        "8302-2" => Some(Measure::StatureForAge),
        "9843-4" | "8287-5" => Some(Measure::HeadCircumferenceForAge),
        "39156-5" | "59576-9" => Some(Measure::BmiForAge),
        _ => None,
    }
}

/// How old somebody was, in months of the average length and with everything after the point. The
/// charts go in halves of a month, and at three months of age that is a sixth of a life.
fn age_in_months(birth_date: Day, at: Instant) -> f64 {
    let born = *birth_date.begins();
    let days = (*at - born).as_millis() as f64 / 86_400_000.0;
    days / 30.4375
}

/// Where a reading stands, or why it is on no chart.
fn place(
    reading: &Observation,
    measure: Option<Measure>,
    sex: Sex,
    age_months: f64,
) -> Result<(Measure, f64, Standing), String> {
    let measure =
        measure.ok_or("This code is not one of the measurements the growth charts describe.")?;
    match reading.status {
        ObservationStatus::EnteredInError => {
            return Err("The reading was entered in error.".to_owned());
        }
        ObservationStatus::Cancelled => return Err("The reading was cancelled.".to_owned()),
        _ => {}
    }
    let measured = reading
        .measured()
        .ok_or("The reading has no numeric value to plot.")?;
    // A point on a chart says that exactly this was measured.
    if measured.sign().is_some() || measured.is_unsettled() {
        let unknown = "There is a sign beside the number, so the exact value is not known.";
        return Err(unknown.to_owned());
    }
    let value = measured.number;
    let standing = percentile_for(measure, sex, value, age_months);
    let standing = standing.map_err(|refusal| refusal.to_string())?;
    let unit = standing.chart.unit;
    match reading.unit.as_deref() {
        Some(theirs) if theirs == unit => Ok((measure, value, standing)),
        Some(theirs) => Err(format!(
            "The reading is in {theirs}, and the chart is in {unit}."
        )),
        None => Err(format!(
            "The reading has no unit, and the chart is in {unit}."
        )),
    }
}

/// The lines under the points: those of every chart that has a point on it, and of no other.
///
/// A child who was weighed as an infant and later on has points on two charts for weight, and gets the
/// lines of both. With only one of them the points on the other would hang in the air.
fn curves(charts: &[(Measure, &'static Chart)], sex: Sex) -> Vec<GrowthCurve> {
    let mut curves = Vec::new();
    for (measure, chart) in charts {
        for percentile in LINES {
            let line = chart.curve(sex, percentile).unwrap_or_default();
            curves.push(GrowthCurve {
                measure: *measure,
                percentile,
                points: line
                    .into_iter()
                    .map(|point| CurvePoint {
                        index: point.index,
                        value: point.value,
                    })
                    .collect(),
            });
        }
    }
    curves
}
