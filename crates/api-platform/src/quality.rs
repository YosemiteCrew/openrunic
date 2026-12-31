//! Quality measures: how many of the patients whose blood pressure should be under control have it under
//! control.
//!
//! What a measure asks is in [`openrunic_quality`]. This finds out what it asks about: who the patients
//! are, what is in their charts, and which codes the measure means. A rate is worth something only when
//! nothing is missing from what it was made of. So everything is read to the end, and where that cannot
//! be done there is no rate.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use jiff::Timestamp;
use openrunic_api_core::{
    About, Caller, Json, Method, Named, Permission, Problem, Purpose, Query, Route, Shared,
    limits::Kept, needs,
};
use openrunic_database::{
    Filter,
    tables::{
        clinical::{
            Condition, ConditionVerificationStatus, Observation, ObservationStatus, Procedure,
            ProcedureStatus,
        },
        orders::{DiagnosticReport, DiagnosticReportStatus, ResultObservation},
        records::{TerminologyCode, ValueSet},
        registration::Patient,
        scheduling::{Appointment, AppointmentStatus},
    },
};
use openrunic_fhir::system::{APPOINTMENT_TYPE, LOINC};
use openrunic_quality::{
    CodedEvent, EvaluateOptions, MEASURES, MeasureDefinition, MeasureReport, MeasureSubject,
    MeasurementPeriod, NumericEvent, Reading, evaluate_measure, measure_by_id,
};
use openrunic_schema::{Day, Instant, Issue, Measured, read};
use openrunic_terminology::{Concept, Rule, ValueSet as Definition};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::path;

/// How many patients a report is made for at most, for a server that can take more than the usual number
/// or less. It is given to the route with [`Route::with`].
///
/// A practice with more of them gets no report. One about the first ones would be about nobody in
/// particular, and nothing about it would look wrong.
#[derive(Clone, Copy, Debug)]
pub struct MostPatients(pub u64);

/// How many charts are read at once.
const AT_ONCE: usize = 1_000;

/// How long it may take, which is long enough for that many patients with several years behind them.
const LONGEST: Duration = Duration::from_secs(120);

/// The quality measures there are.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasuresAnswer {
    /// All of them.
    pub data: Vec<MeasureAnswer>,
}

/// A quality measure.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasureAnswer {
    /// What CMS calls it, such as `CMS165`.
    pub id: String,
    /// What it is about.
    pub title: String,
    /// The year whose specification it follows.
    pub version: String,
    /// Whether more is better. For the share of patients whose diabetes is out of control it is not.
    pub higher_is_better: bool,
    /// Whether there can be a report, because every value set it reads is loaded.
    pub computable: bool,
    /// The addresses of the value sets that are not.
    pub missing_value_sets: Vec<String>,
}

/// The time a report is about.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportQuery {
    /// From this moment on.
    pub period_start: Instant,
    /// Up to this moment, but not at it.
    pub period_end: Instant,
}

/// What a quality measure says about the practice.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportAnswer {
    /// What CMS calls the measure.
    pub measure_id: String,
    /// What it is about.
    pub title: String,
    /// The year whose specification it follows.
    pub version: String,
    /// Whether more is better.
    pub higher_is_better: bool,
    /// From this moment on.
    pub period_start: Instant,
    /// Up to this moment, but not at it.
    pub period_end: Instant,
    /// How many patients the measure is about.
    pub initial_population: u32,
    /// How many of them it counts.
    pub denominator: u32,
    /// How many it was never meant for, because they are in hospice care for instance.
    pub denominator_exclusion: u32,
    /// How many there was a good reason for.
    pub denominator_exception: u32,
    /// How many of those it counts are what it looks for.
    pub numerator: u32,
    /// How many have nothing in their chart that would say so, or only a value that leaves it open. They
    /// count against the practice, because a result that nobody wrote down is not a result.
    pub numerator_unknown: u32,
    /// The share, from 0 to 1. There is none when nobody is counted.
    pub performance_rate: Option<f64>,
}

/// What CMS calls a measure.
#[derive(Deserialize, JsonSchema)]
struct MeasureId(#[schemars(regex(pattern = r"^CMS\d{2,4}$"))] String);

pub(crate) fn routes() -> Vec<Route> {
    vec![
        Route::new(
            Method::GET,
            path::MEASURES,
            needs(Permission::FacilityAll, list),
            About {
                operation: "listQualityMeasures",
                tag: "quality",
                summary: "The quality measures this build carries.",
                description: "Each measure says whether this deployment can compute it, and names the \
                    value sets it is waiting on. The specifications are public; the code lists are \
                    licensed and are supplied by the deployment. A code that a value set lists counts \
                    as it stands there. A set that names a family of codes or a whole system waits \
                    until codes of it are loaded.",
                answers: &[
                    (200, "The measures."),
                    (401, "No bearer token, or one that is not valid."),
                    (403, "The principal lacks the permission this route needs."),
                ],
            },
        ),
        Route::new(
            Method::GET,
            path::measure_report("{id}"),
            needs(Permission::FacilityAll, report),
            About {
                operation: "reportQualityMeasure",
                tag: "quality",
                summary: "Compute one measure over this organisation.",
                description: "Answers 409 when the deployment has not loaded the value sets the measure \
                    reads, naming them, rather than computing a rate from a partial code list. \
                    `numeratorUnknown` counts patients whose record does not contain what the numerator \
                    needs, or only a value that leaves it open; they count against the rate, because an \
                    unrecorded result is not a result.",
                answers: &[
                    (200, "The report."),
                    (400, "The request was malformed."),
                    (401, "No bearer token, or one that is not valid."),
                    (403, "The principal lacks the permission this route needs."),
                    (404, "No such quality measure."),
                    (
                        409,
                        "Value sets are not loaded, the population is larger than this endpoint \
                         reports over, or another report or check of the audit trail of this \
                         organisation is still being made.",
                    ),
                    (422, "The period failed validation."),
                ],
            },
        )
        .id_is("Measure identifier, e.g. CMS165.")
        .with(Arc::new(MostPatients(20_000)))
        .may_take(LONGEST),
    ]
}

/// The codes of each value set, by the address of the set and by the system the codes belong to.
type Codes = HashMap<String, HashMap<String, HashSet<String>>>;

async fn list(caller: &mut Caller) -> Result<Json<MeasuresAnswer>, Problem> {
    let urls = MEASURES.iter().flat_map(|measure| measure.value_sets);
    let urls: Vec<_> = urls.copied().collect();
    let loaded = codes(caller, &urls).await?;
    let is_missing = |url: &&&str| !loaded.contains_key(**url);
    let answer = |measure: &MeasureDefinition| {
        let missing = measure.value_sets.iter().filter(is_missing);
        let missing: Vec<_> = missing.map(ToString::to_string).collect();
        MeasureAnswer {
            id: measure.id.to_owned(),
            title: measure.title.to_owned(),
            version: measure.version.to_owned(),
            higher_is_better: measure.higher_is_better,
            computable: missing.is_empty(),
            missing_value_sets: missing,
        }
    };
    let data = MEASURES.iter().map(answer).collect();
    Ok(Json(MeasuresAnswer { data }))
}

/// Whoever asks may see every facility, because a measure is about the practice. Over some of its
/// facilities it would be about other patients under the same name.
async fn report(
    caller: &mut Caller,
    Named(MeasureId(id)): Named<MeasureId>,
    Query(period): Query<ReportQuery>,
    most: Shared<MostPatients>,
) -> Result<Json<ReportAnswer>, Problem> {
    let measure =
        measure_by_id(&id).ok_or_else(|| Problem::not_found("No such quality measure."))?;
    if period.period_end <= period.period_start {
        let wrong = Issue {
            path: "periodEnd".to_owned(),
            message: "must be after periodStart".to_owned(),
        };
        let sentence = "The measurement period must end after it starts.";
        return Err(Problem::validation(sentence, vec![wrong]));
    }
    // It takes turns with the check of the audit trail, which has a connection to the database for as long as this.
    caller.take_turn(caller.principal().practice).await?;
    let patients = caller
        .every_chart(Purpose::WholePractice)?
        .count::<Patient>(&Filter::default())
        .await?;
    let MostPatients(most) = *most;
    if patients > most {
        return Err(Problem::conflict(format!(
            "This organisation has {patients} patients and this endpoint reports over at most {most}."
        )));
    }
    let codes = codes(caller, measure.value_sets).await?;
    // Once without anybody, because no chart is opened for a report that cannot be made.
    evaluate(measure, &codes, &period, &[])?;
    let subjects = subjects(caller, &codes, &period).await?;
    let report = evaluate(measure, &codes, &period, &subjects)?;
    Ok(Json(ReportAnswer {
        measure_id: measure.id.to_owned(),
        title: measure.title.to_owned(),
        version: measure.version.to_owned(),
        higher_is_better: measure.higher_is_better,
        period_start: period.period_start,
        period_end: period.period_end,
        initial_population: report.initial_population,
        denominator: report.denominator,
        denominator_exclusion: report.denominator_exclusion,
        denominator_exception: report.denominator_exception,
        numerator: report.numerator,
        numerator_unknown: report.numerator_unknown,
        performance_rate: report.performance_rate,
    }))
}

fn evaluate(
    measure: &MeasureDefinition,
    codes: &Codes,
    period: &ReportQuery,
    subjects: &[MeasureSubject],
) -> Result<MeasureReport, Problem> {
    let is_in = |url: &str, event: &CodedEvent| {
        let of_system = codes.get(url).and_then(|set| set.get(&event.system));
        of_system.is_some_and(|codes| codes.contains(&event.code))
    };
    let period = MeasurementPeriod {
        start: *period.period_start,
        end: *period.period_end,
    };
    let options = EvaluateOptions {
        in_value_set: &is_in,
        loaded_value_sets: &codes.keys().cloned().collect(),
    };
    evaluate_measure(measure, subjects, period, &options).map_err(|unavailable| {
        Problem::conflict(format!(
            "This deployment has not loaded the value sets {} reads: {}",
            measure.id,
            unavailable.missing_value_sets.join(", ")
        ))
    })
}

/// What these value sets mean, as far as that is known.
///
/// A code that a rule lists counts as it stands there: a chart has the same two things of it, the system and
/// the code. Which codes a family or a whole system has is known from those that are loaded. All of them are
/// read, because one that was left out would be a patient who is not counted. One that its publisher has
/// withdrawn since counts as well, because the chart it stands in was written while it was in use.
///
/// A set with a rule that selects nothing is not in the answer, and neither is one whose rules cannot be read.
/// It is named as missing. Nobody would be found who has what it stands for, and the rate would look like any
/// other.
async fn codes(caller: &mut Caller, urls: &[&str]) -> Result<Codes, Problem> {
    let mut codes = Codes::new();
    let filter = Filter::default().is_one_of("url", urls);
    for row in caller.all::<ValueSet>(&filter, &[]).await? {
        let Ok(definition) = read::<Definition>(row.definition) else {
            continue;
        };
        let rules = definition.include.iter().map(|rule| {
            Filter::default()
                .is("system", &rule.system)
                .given(rule.codes.as_ref(), |filter, codes| {
                    filter.is_one_of("code", codes)
                })
                .maybe_is("parentCode", rule.parent_code.as_ref())
                .maybe_is("version", rule.version.as_ref())
        });
        let filter = Filter::default().either(rules);
        let loaded = caller.all::<TerminologyCode>(&filter, &[]).await?;
        let mut concepts: Vec<_> = loaded.into_iter().map(concept).collect();
        // Only the row of a code says of which family and release it is. Where that decides whether a code is out, the
        // list is not enough.
        let needs_rows = |rule: &Rule| rule.parent_code.is_some() || rule.version.is_some();
        if !definition.exclude.iter().any(needs_rows) {
            concepts.extend(definition.include.iter().flat_map(listed));
        }
        let is_known = |rule: &Rule| {
            let mut selected = concepts.iter().filter(|concept| rule.selects(concept));
            match &rule.codes {
                None => selected.next().is_some(),
                Some(codes) => {
                    let selected: HashSet<_> = selected.map(|concept| &concept.code).collect();
                    codes.iter().all(|code| selected.contains(code))
                }
            }
        };
        if definition.include.iter().all(is_known) {
            let set = codes.entry(row.url).or_default();
            concepts.retain(|concept| definition.contains(concept));
            for concept in concepts {
                let of_system = set.entry(concept.system).or_default();
                of_system.insert(concept.code);
            }
        }
    }
    Ok(codes)
}

/// A code that is loaded, with all that a rule can ask about it.
fn concept(row: TerminologyCode) -> Concept {
    Concept {
        system: row.system,
        code: row.code,
        version: row.version,
        parent_code: row.parent_code,
        ..Concept::default()
    }
}

/// The codes that a rule lists. The list does not say of which family they are, so a rule that asks for one as well
/// selects none of them.
fn listed(rule: &Rule) -> impl Iterator<Item = Concept> {
    rule.codes.iter().flatten().map(|code| Concept {
        system: rule.system.clone(),
        code: code.clone(),
        version: rule.version.clone().unwrap_or_default(),
        ..Concept::default()
    })
}

/// Every patient, with everything in their chart that has one of these codes and that happened.
async fn subjects(
    caller: &mut Caller,
    codes: &Codes,
    period: &ReportQuery,
) -> Result<Vec<MeasureSubject>, Problem> {
    let patients = caller
        .every_chart(Purpose::WholePractice)?
        .all::<Patient>(&Filter::default(), &[])
        .await?;
    let mut subjects = Vec::with_capacity(patients.len());
    for patients in patients.chunks(AT_ONCE) {
        let wanted = Wanted {
            charts: patients.iter().map(|patient| patient.id).collect(),
            codes,
            period,
        };
        let mut conditions = wanted.conditions(caller).await?;
        let mut encounters = wanted.encounters(caller).await?;
        let mut observations = wanted.observations(caller).await?;
        let mut procedures = wanted.procedures(caller).await?;
        subjects.extend(patients.iter().map(|patient| MeasureSubject {
            patient_id: patient.id.to_string(),
            birth_date: Some(midnight(patient.birth_date)),
            deceased_at: patient.deceased_at.map(|at| *at),
            conditions: conditions.remove(&patient.id).unwrap_or_default(),
            encounters: encounters.remove(&patient.id).unwrap_or_default(),
            observations: observations.remove(&patient.id).unwrap_or_default(),
            procedures: procedures.remove(&patient.id).unwrap_or_default(),
            // No measure asks about vaccines or medicines. The first one that does needs them read here.
            immunisations: Vec::new(),
            medications: Vec::new(),
        }));
    }
    Ok(subjects)
}

/// What a measure has to know about some patients.
///
/// What did not happen, what is not final yet, and what somebody took back is never a part of it. Whoever
/// evaluates the measure sees a code and a moment and could not tell.
struct Wanted<'a> {
    charts: Vec<Uuid>,
    codes: &'a Codes,
    period: &'a ReportQuery,
}

impl Wanted<'_> {
    /// Diagnoses from any time, because somebody who had diabetes before the period has it still. One
    /// without a day it began on counts from when it was written down.
    async fn conditions(
        &self,
        caller: &mut Caller,
    ) -> Result<HashMap<Uuid, Vec<CodedEvent>>, Problem> {
        use ConditionVerificationStatus::{EnteredInError, Refuted};
        let filter = self
            .has_code("codeSystem", "code")
            .is_none_of("verificationStatus", [Refuted, EnteredInError]);
        self.read(caller, filter, |row: Condition| {
            let event = CodedEvent {
                system: row.code_system,
                code: row.code,
                at: row.onset_date.map_or(*row.recorded_at, midnight),
            };
            Some((row.patient_id, event))
        })
        .await
    }

    /// Visits. One that is only booked counts, because not every practice marks who has arrived.
    async fn encounters(
        &self,
        caller: &mut Caller,
    ) -> Result<HashMap<Uuid, Vec<CodedEvent>>, Problem> {
        use AppointmentStatus::{Cancelled, EnteredInError, Noshow};
        let sets = self.codes.values();
        let types = sets.filter_map(|set| set.get(APPOINTMENT_TYPE)).flatten();
        let filter = Filter::default()
            .is_one_of("typeCode", types)
            .is_none_of("status", [Cancelled, Noshow, EnteredInError]);
        self.read(caller, self.during(filter, "start"), |row: Appointment| {
            let event = CodedEvent {
                system: APPOINTMENT_TYPE.to_owned(),
                code: row.type_code,
                at: *row.start,
            };
            Some((row.patient_id?, event))
        })
        .await
    }

    /// Whatever was measured, by the practice itself or by a laboratory. A test without a number is there as well: that it
    /// was done and nobody knows what came out is an answer to some measures.
    async fn observations(
        &self,
        caller: &mut Caller,
    ) -> Result<HashMap<Uuid, Vec<NumericEvent>>, Problem> {
        let mut measured = self.readings(caller).await?;
        for (chart, results) in self.results(caller).await? {
            measured.entry(chart).or_default().extend(results);
        }
        Ok(measured)
    }

    /// What the practice has measured itself.
    async fn readings(
        &self,
        caller: &mut Caller,
    ) -> Result<HashMap<Uuid, Vec<NumericEvent>>, Problem> {
        let filter = self.has_code("codeSystem", "code");
        self.read(caller, self.measured(filter), |row: Observation| {
            let value = row.measured().map(known);
            let event = CodedEvent {
                system: row.code_system,
                code: row.code,
                at: *row.effective_at,
            };
            let event = NumericEvent {
                event,
                value,
                unit: row.unit,
            };
            Some((row.patient_id, event))
        })
        .await
    }

    /// What a laboratory has measured, in the reports that it stands by. One that uses codes of its own may send the LOINC
    /// code beside them, and the value counts under both.
    async fn results(
        &self,
        caller: &mut Caller,
    ) -> Result<HashMap<Uuid, Vec<NumericEvent>>, Problem> {
        use DiagnosticReportStatus::{Cancelled, EnteredInError};
        let standing = Filter::default().is_none_of("status", [Cancelled, EnteredInError]);
        let sets = self.codes.values();
        let loinc = sets.filter_map(|set| set.get(LOINC)).flatten();
        let filter = Filter::default()
            .either([
                self.has_code("codeSystem", "code"),
                Filter::default().is_one_of("loincCode", loinc),
            ])
            .whose::<DiagnosticReport>("diagnosticReportId", standing);
        self.read(caller, self.measured(filter), |row: ResultObservation| {
            let value = row.measured().map(known);
            let under = |system, code| CodedEvent {
                system,
                code,
                at: *row.effective_at,
            };
            let loinc = row.loinc_code.map(|code| under(LOINC.to_owned(), code));
            let events = [Some(under(row.code_system, row.code)), loinc].into_iter();
            events.flatten().map(move |event| {
                let event = NumericEvent {
                    event,
                    value,
                    unit: row.unit.clone(),
                };
                (row.patient_id, event)
            })
        })
        .await
    }

    /// Procedures, which is where hospice care is found. That goes on for months, so what began before the period and goes on
    /// in it counts from the first moment of the period.
    async fn procedures(
        &self,
        caller: &mut Caller,
    ) -> Result<HashMap<Uuid, Vec<CodedEvent>>, Problem> {
        use ProcedureStatus::{EnteredInError, InProgress, NotDone, OnHold, Preparation};
        let filter = self
            .has_code("codeSystem", "code")
            .is_none_of("status", [Preparation, NotDone, EnteredInError]);
        let ReportQuery {
            period_start,
            period_end,
        } = *self.period;
        let any = Filter::default;
        let filter = filter
            .within("performedStart", None::<Instant>, Some(period_end))
            .either([
                any().within("performedStart", Some(period_start), None::<Instant>),
                any().within("performedEnd", Some(period_start), None::<Instant>),
                any()
                    .is_one_of("status", [InProgress, OnHold])
                    .is_set("performedEnd", false),
            ]);
        self.read(caller, filter, |row: Procedure| {
            let event = CodedEvent {
                system: row.code_system,
                code: row.code,
                at: *row.performed_start.max(period_start),
            };
            Some((row.patient_id, event))
        })
        .await
    }

    /// Whatever has a code that is in any of the sets.
    fn has_code(&self, system: &'static str, code: &'static str) -> Filter {
        let of_system = |(name, codes)| {
            let filter = Filter::default().is(system, name);
            filter.is_one_of(code, codes)
        };
        Filter::default().either(self.codes.values().flatten().map(of_system))
    }

    /// What was measured during the period and stands. A preliminary result can still become another one, and the
    /// specifications wait for the final one.
    fn measured(&self, filter: Filter) -> Filter {
        use ObservationStatus::{Amended, Corrected, Final};
        let filter = filter.is_one_of("status", [Final, Amended, Corrected]);
        self.during(filter, "effectiveAt")
    }

    fn during(&self, filter: Filter, column: &'static str) -> Filter {
        let ReportQuery {
            period_start,
            period_end,
        } = *self.period;
        filter.within(column, Some(period_start), Some(period_end))
    }

    /// What every row that passes the filter says, by the patient it is about.
    async fn read<T: Kept, E, Said: IntoIterator<Item = (Uuid, E)>>(
        &self,
        caller: &mut Caller,
        filter: Filter,
        event: impl Fn(T) -> Said,
    ) -> Result<HashMap<Uuid, Vec<E>>, Problem> {
        let filter = filter.is_one_of("patientId", &self.charts);
        let mut every_chart = caller.every_chart(Purpose::WholePractice)?;
        let rows = every_chart.all::<T>(&filter, &[]).await?;
        let mut charts: HashMap<Uuid, Vec<E>> = HashMap::new();
        for (chart, event) in rows.into_iter().flat_map(event) {
            charts.entry(chart).or_default().push(event);
        }
        Ok(charts)
    }
}

/// What is known of the value that was measured.
fn known(measured: Measured<'_>) -> Reading {
    let number = measured.number;
    match measured.sign() {
        _ if !measured.is_sound() => Reading::Doubtful,
        None => Reading::Exactly(number),
        Some("<") => Reading::Below(number),
        Some("<=") => Reading::AtMost(number),
        Some(">=") => Reading::AtLeast(number),
        Some(_) => Reading::Above(number),
    }
}

/// The moment a day begins.
fn midnight(day: Day) -> Timestamp {
    *day.begins()
}
