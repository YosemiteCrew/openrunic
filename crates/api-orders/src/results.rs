//! Results: the reports that came back, the analytes they are made of, and who has looked at them.

use std::{cmp::Ordering, collections::HashSet};

use openrunic_api_core::{
    About, Body, Caller, Change, Created, Direction, Flag, Id, Ids, Json, MaybeBody, Method, Page,
    Paging, Permission, Problem, Query, Resource, Route, needs,
};
use openrunic_database::{
    Filter, Order,
    tables::{
        Table,
        clinical::ObservationStatus,
        inbox::{Task, TaskStatus, TaskType},
        orders::{
            AbnormalFlag, DiagnosticReport, DiagnosticReportStatus, ResultObservation,
            ServiceRequestCategory,
        },
    },
};
use openrunic_schema::{Broken, Instant, Measured, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{orders, path};

/// Which result reports to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Issued at this moment or later.
    pub from: Option<Instant>,
    /// Issued before this moment.
    pub to: Option<Instant>,
    /// Only these.
    pub ids: Option<Ids>,
    /// About this patient.
    pub patient_id: Option<Uuid>,
    /// From this visit.
    pub encounter_id: Option<Uuid>,
    /// For this order.
    pub service_request_id: Option<Uuid>,
    /// In this state.
    pub status: Option<DiagnosticReportStatus>,
    /// About this kind of work, such as a laboratory test.
    pub category: Option<ServiceRequestCategory>,
    /// This far from normal as a whole, as far as the laboratory says it of the report.
    pub abnormal_flag: Option<AbnormalFlag>,
    /// Whether it is abnormal or critical, as a whole or in any of its values.
    pub flagged: Option<Flag>,
    /// Whether somebody has signed it off.
    pub reviewed: Option<Flag>,
    /// What to sort by.
    #[serde(default)]
    pub sort: ReportSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of result reports can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ReportSort {
    /// By when they were issued.
    #[default]
    IssuedAt,
    /// By the time they are about.
    EffectiveAt,
    /// By when they were recorded here.
    CreatedAt,
}

/// As many characters as the text of a report can have with the note of whoever has signed it. That is 5,000 for the note
/// and a few for what says that it is one, below the longest text of a new report.
pub const LONGEST_WITH_A_NOTE: usize = 25_100;

/// A result report to record. What is not given gets the value the table has for it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewReport {
    /// Who it is about.
    pub patient_id: Uuid,
    /// From which visit it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter_id: Option<Uuid>,
    /// Which order it answers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_request_id: Option<Uuid>,
    /// Which specimen was looked at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub specimen_id: Option<Uuid>,
    /// The code of what was looked for.
    #[schemars(length(min = 1, max = 64))]
    pub code: String,
    /// The list that code is from. That is LOINC unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 255))]
    pub code_system: Option<String>,
    /// What was looked for, in words.
    #[schemars(length(min = 1, max = 512))]
    pub display: String,
    /// What the report says in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 20_000))]
    pub narrative: Option<String>,
    /// When it was issued. That is now unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issued_at: Option<Instant>,
    /// What was measured, one by one. It is recorded together with the report or not at all.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 500))]
    pub results: Option<Vec<NewAnalyte>>,
    /// Everything that can still be corrected later.
    #[serde(flatten)]
    pub details: ReportDetails,
}

impl Rules for NewReport {
    fn check(&self, broken: &mut Broken<'_>) {
        let mut places = HashSet::new();
        for (index, analyte) in self.results.iter().flatten().enumerate() {
            broken.unless(
                places.insert(analyte.sequence),
                &format!("results.{index}.sequence"),
                "another analyte of this report has the same sequence",
            );
            for (name, number) in [
                ("valueNumber", analyte.value_number),
                ("referenceLow", analyte.reference_low),
                ("referenceHigh", analyte.reference_high),
            ] {
                broken.unless(
                    number.is_none_or(can_be_kept),
                    &format!("results.{index}.{name}"),
                    "expected a number of at most twelve digits and six decimals",
                );
            }
        }
    }
}

/// Whether the database has room for this number: twelve digits, and six decimals to which it rounds. A
/// value that is there must not become one that is not.
fn can_be_kept(number: f64) -> bool {
    number == 0.0 || (0.000_000_5..1e12).contains(&number.abs())
}

/// One thing that was measured.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewAnalyte {
    /// Its place in the report. No other analyte of the report has it.
    #[schemars(range(min = 0))]
    pub sequence: i32,
    /// The code of what was measured.
    #[schemars(length(min = 1, max = 64))]
    pub code: String,
    /// The list that code is from. That is LOINC unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 255))]
    pub code_system: Option<String>,
    /// What was measured, in words.
    #[schemars(length(min = 1, max = 512))]
    pub display: String,
    /// Its LOINC code, when the laboratory uses codes of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub loinc_code: Option<String>,
    /// How certain it is. It is final unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ObservationStatus>,
    /// What came out, as a number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_number: Option<f64>,
    /// What came out, in words. Beside a number they say what it cannot: with `<20` beside 20 the value is less than 20,
    /// and that is what is compared with the limits. After any other words, such as `haemolysed`, the number is not
    /// taken for normal by its limits alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub value_text: Option<String>,
    /// What came out, as a code. Beside a number it counts like words, when there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub value_code: Option<String>,
    /// The unit of the number.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub unit: Option<String>,
    /// The least that is normal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_low: Option<f64>,
    /// The most that is normal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_high: Option<f64>,
    /// What is normal, in the words of the laboratory.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub reference_range_text: Option<String>,
    /// How the laboratory reads it, as a code. `N` is normal, `H`, `HU`, `L`, `LU` and `A` are not, and `HH`, `LL` and `AA`
    /// are critical. `<` and `>` say that the value is off the scale of the test, so `>` beside 500 counts like `>500` in
    /// words. After `AC`, `QCF` and `TOX` the test has failed, and its number is not taken for normal by its limits alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub interpretation_code: Option<String>,
    /// How far from normal it is. It is normal unless something else is said, so `NORMAL` alone does not say that
    /// anybody has judged it. Of a value in words, or of a number that cannot be compared with limits, the code `N` does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub abnormal_flag: Option<AbnormalFlag>,
    /// The time it is about.
    pub effective_at: Instant,
}

/// What to correct about a result report. What is not mentioned stays as it is.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportChange {
    /// What was looked for, in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 512))]
    pub display: Option<String>,
    /// What the report says in words, with the note of whoever has signed it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = LONGEST_WITH_A_NOTE))]
    pub narrative: Option<String>,
    /// Everything else.
    #[serde(flatten)]
    pub details: ReportDetails,
}

impl Rules for ReportChange {}

/// What there may be to say about a result report, when it is recorded and later.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportDetails {
    /// How certain it is. It is final unless something else is said, and what is corrected afterwards
    /// is said here as well, because the laboratory decides on that and not this practice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<DiagnosticReportStatus>,
    /// What kind of work it is about. That is a laboratory test unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<ServiceRequestCategory>,
    /// Which laboratory did it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub performing_lab_name: Option<String>,
    /// How far from normal it is as a whole. It is normal unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub abnormal_flag: Option<AbnormalFlag>,
    /// Where the report is in the object storage, exactly as it came.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 1024))]
    pub raw_storage_key: Option<String>,
    /// The time it is about, such as when the specimen was taken.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective_at: Option<Instant>,
}

/// Signing off a result report. Who does it is whoever asks, and when is now.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    /// What the reviewer has to say about it. It takes the place of the text of the report, so whoever wants to keep
    /// that text sends it along. There is room for the longest that a new report can have, and for 5,000 characters below
    /// it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = LONGEST_WITH_A_NOTE))]
    pub note: Option<String>,
}

impl Rules for Review {}

/// Which analytes of a result report to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyteQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// What to sort by.
    #[serde(default)]
    pub sort: AnalyteSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of analytes can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AnalyteSort {
    /// By their place in the report.
    #[default]
    Sequence,
    /// By the time they are about.
    EffectiveAt,
    /// By when they were recorded here.
    CreatedAt,
}

/// A result report.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportAnswer {
    /// Which one.
    pub id: Uuid,
    /// Who it is about.
    pub patient_id: Uuid,
    /// From which visit it is.
    pub encounter_id: Option<Uuid>,
    /// Which order it answers.
    pub service_request_id: Option<Uuid>,
    /// Which specimen was looked at.
    pub specimen_id: Option<Uuid>,
    /// How certain it is.
    pub status: DiagnosticReportStatus,
    /// What kind of work it is about.
    pub category: ServiceRequestCategory,
    /// The code of what was looked for.
    pub code: String,
    /// The list that code is from.
    pub code_system: String,
    /// What was looked for, in words.
    pub display: String,
    /// Which laboratory did it.
    pub performing_lab_name: Option<String>,
    /// How far from normal it is as a whole.
    pub abnormal_flag: AbnormalFlag,
    /// What the report says in words.
    pub narrative: Option<String>,
    /// Where the report is in the object storage, exactly as it came.
    pub raw_storage_key: Option<String>,
    /// The time it is about.
    pub effective_at: Option<Instant>,
    /// When it was issued.
    pub issued_at: Instant,
    /// Who signed it off.
    pub reviewed_by_id: Option<Uuid>,
    /// When it was signed off.
    pub reviewed_at: Option<Instant>,
    /// How many things were measured one by one.
    pub analyte_count: usize,
    /// How many of them have no final value: it is still to come, is preliminary, was taken back or is not there.
    /// Whoever writes an answer down by hand, as a test does, may leave this out.
    #[serde(default)]
    pub unsettled_count: usize,
    /// How many of the others nobody has judged. There is no limit for the number, the words beside it leave open on which
    /// side of a limit it is, or there are only words, and the laboratory says neither with a flag nor with a code how far
    /// from normal it is. Whether such a value is normal is known only to somebody who has read it. This may be left out
    /// like the one above.
    #[serde(default)]
    pub unjudged_count: usize,
    /// The one of them that is furthest from normal. Of those that are equally far it is the first that is out of its
    /// limits, and the first of all when none is. One that was taken back does not count. There is none when nothing is
    /// known to be out of its range.
    pub most_abnormal: Option<Finding>,
    /// When it was recorded here.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl ReportAnswer {
    /// A report and what was measured in it, in the order of the report.
    fn of(row: DiagnosticReport, analytes: &[&ResultObservation]) -> Self {
        let worst = [AbnormalFlag::Critical, AbnormalFlag::Abnormal];
        let worst = worst.into_iter().find_map(|flag| {
            let is_it = |analyte: &&&ResultObservation| distance(analyte) == Some(flag);
            let theirs = analytes.iter().filter(is_it);
            Some(Finding::of(theirs.min_by_key(|one| !is_out(one))?, flag))
        });
        let settled = analytes.iter().filter(|analyte| is_settled(analyte));
        let settled: Vec<_> = settled.collect();
        Self {
            id: row.id,
            patient_id: row.patient_id,
            encounter_id: row.encounter_id,
            service_request_id: row.service_request_id,
            specimen_id: row.specimen_id,
            status: row.status,
            category: row.category,
            code: row.code,
            code_system: row.code_system,
            display: row.display,
            performing_lab_name: orders::said(row.performing_lab_name),
            abnormal_flag: row.abnormal_flag,
            narrative: row.narrative,
            raw_storage_key: row.raw_storage_key,
            effective_at: row.effective_at,
            issued_at: row.issued_at,
            reviewed_by_id: row.reviewed_by_id,
            reviewed_at: row.reviewed_at,
            analyte_count: analytes.len(),
            unsettled_count: analytes.len() - settled.len(),
            unjudged_count: settled.iter().filter(|it| distance(it).is_none()).count(),
            most_abnormal: worst,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }

    /// How far from normal it is: what the laboratory says about all of it, or about its worst value when that is further
    /// away.
    ///
    /// The two can differ. A report that came without a flag of its own is normal as far as its own field says, and nobody
    /// would look for the critical value in it.
    #[must_use]
    pub fn flag(&self) -> AbnormalFlag {
        let worst = self.most_abnormal.as_ref();
        let flags = [
            Some(self.abnormal_flag),
            worst.map(|worst| worst.abnormal_flag),
        ];
        [AbnormalFlag::Critical, AbnormalFlag::Abnormal]
            .into_iter()
            .find(|flag| flags.contains(&Some(*flag)))
            .unwrap_or(AbnormalFlag::Normal)
    }
}

/// The states of a value that says nothing about the patient: nothing was measured, or it was a mistake.
const TAKEN_BACK: [ObservationStatus; 2] = [
    ObservationStatus::Cancelled,
    ObservationStatus::EnteredInError,
];

/// Whether something came out, and the laboratory stands by it.
fn is_settled(analyte: &ResultObservation) -> bool {
    let is_final = matches!(
        analyte.status,
        ObservationStatus::Final | ObservationStatus::Amended | ObservationStatus::Corrected
    );
    let words = analyte.value_text.as_ref().or(analyte.value_code.as_ref());
    is_final && (analyte.value_number.is_some() || words.is_some())
}

/// How far from normal a value is, when anything says that. What was taken back is not far from anything.
fn distance(analyte: &ResultObservation) -> Option<AbnormalFlag> {
    if TAKEN_BACK.contains(&analyte.status) {
        return None;
    }
    judged(
        analyte.abnormal_flag,
        analyte.interpretation_code.as_deref(),
        place(analyte),
    )
}

/// Whether a value is above or below its limits, whatever the laboratory says about it.
fn is_out(analyte: &ResultObservation) -> bool {
    matches!(place(analyte), Some(Ordering::Less | Ordering::Greater))
}

/// Where a value is, compared with its limits, when that can be told.
fn place(analyte: &ResultObservation) -> Option<Ordering> {
    let limits = (analyte.reference_low, analyte.reference_high);
    analyte.measured()?.place(limits)
}

/// How far from normal a value is by its flag, by the code of the laboratory and by where it is, compared with its limits.
/// The furthest of them counts, and there is no answer when none of them says anything.
///
/// A flag of normal says nothing. It is also what stands there when the laboratory has sent none.
#[must_use]
pub fn judged(
    flag: AbnormalFlag,
    code: Option<&str>,
    place: Option<Ordering>,
) -> Option<AbnormalFlag> {
    use AbnormalFlag::{Abnormal, Critical, Normal};
    let by_code = code.and_then(AbnormalFlag::by_code);
    let by_limits = place.map(|place| if place.is_eq() { Normal } else { Abnormal });
    let said = [
        Some(flag).filter(|flag| *flag != Normal),
        by_code,
        by_limits,
    ];
    let mut furthest_first = [Critical, Abnormal, Normal].into_iter();
    furthest_first.find(|flag| said.contains(&Some(*flag)))
}

/// The value in a report that is furthest from normal.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    /// What was measured, in words.
    pub display: String,
    /// What came out, as a number.
    pub value_number: Option<f64>,
    /// What came out, in words.
    pub value_text: Option<String>,
    /// What came out, as a code.
    pub value_code: Option<String>,
    /// The unit of the number.
    pub unit: Option<String>,
    /// The least that is normal.
    pub reference_low: Option<f64>,
    /// The most that is normal.
    pub reference_high: Option<f64>,
    /// How the laboratory reads it, as a code.
    pub interpretation_code: Option<String>,
    /// How far from normal it is, by its flag, by the code of the laboratory or by its limits, whichever is the
    /// furthest.
    pub abnormal_flag: AbnormalFlag,
}

impl Finding {
    fn of(row: &ResultObservation, abnormal_flag: AbnormalFlag) -> Self {
        Self {
            display: row.display.clone(),
            value_number: row.value_number,
            value_text: row.value_text.clone(),
            value_code: row.value_code.clone(),
            unit: row.unit.clone(),
            reference_low: row.reference_low,
            reference_high: row.reference_high,
            interpretation_code: row.interpretation_code.clone(),
            abnormal_flag,
        }
    }
}

/// One thing that was measured.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyteAnswer {
    /// Which one.
    pub id: Uuid,
    /// The report it is in.
    pub diagnostic_report_id: Uuid,
    /// Who it is about.
    pub patient_id: Uuid,
    /// How certain it is.
    pub status: ObservationStatus,
    /// Its place in the report.
    pub sequence: i32,
    /// Its LOINC code, when the laboratory uses codes of its own.
    pub loinc_code: Option<String>,
    /// The code of what was measured.
    pub code: String,
    /// The list that code is from.
    pub code_system: String,
    /// What was measured, in words.
    pub display: String,
    /// What came out, as a number.
    pub value_number: Option<f64>,
    /// What came out, in words.
    pub value_text: Option<String>,
    /// What came out, as a code.
    pub value_code: Option<String>,
    /// The unit of the number.
    pub unit: Option<String>,
    /// The least that is normal.
    pub reference_low: Option<f64>,
    /// The most that is normal.
    pub reference_high: Option<f64>,
    /// What is normal, in the words of the laboratory.
    pub reference_range_text: Option<String>,
    /// How the laboratory reads it, as a code.
    pub interpretation_code: Option<String>,
    /// How far from normal it is, as it was recorded. `NORMAL` is also what stands there when nobody has said anything.
    pub abnormal_flag: AbnormalFlag,
    /// The time it is about.
    pub effective_at: Instant,
    /// What came out the last times before that the same was measured for this patient, in this report or in
    /// another one. The newest comes first, and there are three at most.
    pub previous: Vec<EarlierValue>,
    /// When it was recorded here.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl AnalyteAnswer {
    /// How far from normal it is by its flag, by the code of the laboratory and by its limits, whichever is the
    /// furthest. `None` says that nobody has judged it: it is not normal before somebody has read it.
    #[must_use]
    pub fn judged(&self) -> Option<AbnormalFlag> {
        let words = self.value_text.as_ref().or(self.value_code.as_ref());
        let place = self.value_number.and_then(|number| {
            let measured = Measured {
                number,
                words: words.map(String::as_str),
                unit: self.unit.as_deref(),
                code: self.interpretation_code.as_deref(),
            };
            measured.place((self.reference_low, self.reference_high))
        });
        judged(
            self.abnormal_flag,
            self.interpretation_code.as_deref(),
            place,
        )
    }

    fn of(row: ResultObservation, previous: Vec<EarlierValue>) -> Self {
        Self {
            id: row.id,
            diagnostic_report_id: row.diagnostic_report_id,
            patient_id: row.patient_id,
            status: row.status,
            sequence: row.sequence,
            loinc_code: row.loinc_code,
            code: row.code,
            code_system: row.code_system,
            display: row.display,
            value_number: row.value_number,
            value_text: row.value_text,
            value_code: row.value_code,
            unit: row.unit,
            reference_low: row.reference_low,
            reference_high: row.reference_high,
            reference_range_text: row.reference_range_text,
            interpretation_code: row.interpretation_code,
            abnormal_flag: row.abnormal_flag,
            effective_at: row.effective_at,
            previous,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// What came out when the same was measured before.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EarlierValue {
    /// What came out, as a number.
    pub value_number: Option<f64>,
    /// What came out, in words.
    pub value_text: Option<String>,
    /// What came out, as a code.
    pub value_code: Option<String>,
    /// The unit of the number. It can be another one than today.
    pub unit: Option<String>,
    /// How the laboratory read it, as a code.
    pub interpretation_code: Option<String>,
    /// The time it is about.
    pub effective_at: Instant,
}

impl From<ResultObservation> for EarlierValue {
    fn from(row: ResultObservation) -> Self {
        Self {
            value_number: row.value_number,
            value_text: row.value_text,
            value_code: row.value_code,
            unit: row.unit,
            interpretation_code: row.interpretation_code,
            effective_at: row.effective_at,
        }
    }
}

/// Which version of a report somebody has read before they sign it off.
///
/// The laboratory corrects a report while somebody has it open. Without this their name would stand under values that
/// they have never seen.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    /// The `updatedAt` of the report as it was read. When it was changed since then, nothing is done.
    /// Without it nothing is compared.
    pub unchanged_since: Option<Instant>,
}

impl Seen {
    fn is_current(self, report: &DiagnosticReport) -> Result<(), Problem> {
        match self.unchanged_since {
            Some(at) if at != report.updated_at => {
                let why =
                    "Somebody has changed this report since it was read. Read it again first.";
                Err(Problem::conflict(why))
            }
            _ => Ok(()),
        }
    }
}

const RESULTS: Resource = Resource {
    path: path::RESULTS,
    one: "result report",
    many: "result reports",
    operation: "DiagnosticReport",
    tag: "results",
    read: Permission::ResultRead,
    write: Permission::ResultWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    let id = "The result report's id (UUIDv7).";
    vec![
        RESULTS.list(list).describe(
            "The sign-off queue is `reviewed=false`, usually with `abnormalFlag=CRITICAL` first. That is \
             what the laboratory says about the whole report, and one that says nothing can have a \
             critical value all the same: `flagged=true` finds it, and `mostAbnormal` is that value. A \
             create may carry its discrete analytes in `results`; they are written in the same \
             transaction and read back from `/results/{id}/observations`. A report that names an order \
             in `serviceRequestId` moves it to `RESULTED` when it is final and to `IN_PROGRESS` before \
             that, and an order whose only report is taken back waits for its result again.",
        ),
        RESULTS.create(record),
        RESULTS.read(read),
        RESULTS.update(correct),
        Route::new(
            Method::GET,
            path::analytes("{id}"),
            needs(RESULTS.read, analytes),
            About {
                operation: "listDiagnosticReportObservations",
                tag: RESULTS.tag,
                summary: "List a report's discrete analytes.",
                description: "Ordered by `sequence`, which is the order the report itself lists them \
                    in. The report is read first, so an unreachable id is a 404 rather than an empty \
                    page.",
                answers: &[(200, "One page of analytes.")],
            },
        )
        .id_is(id),
        Route::new(
            Method::POST,
            path::review_result("{id}"),
            needs(RESULTS.write, review),
            About {
                operation: "reviewDiagnosticReport",
                tag: RESULTS.tag,
                summary: "Sign off a result report.",
                description: "Stamps `reviewedAt` and `reviewedById` from the acting principal. \
                    Reviewing twice is refused, and only a signed-in user may review. A report that \
                    was changed after `unchangedSince` is not signed off either.",
                answers: &[(200, "The result report after the move.")],
            },
        )
        .id_is(id)
        .says(
            409,
            "The report has been reviewed already, or was changed after `unchangedSince`.",
        ),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<ReportQuery>,
) -> Result<Json<Page<ReportAnswer>>, Problem> {
    let filter = Filter::default()
        .given(query.ids, |filter, ids| filter.is_one_of("id", ids))
        .maybe_is("patientId", query.patient_id)
        .maybe_is("encounterId", query.encounter_id)
        .maybe_is("serviceRequestId", query.service_request_id)
        .maybe_is("status", query.status)
        .maybe_is("category", query.category)
        .maybe_is("abnormalFlag", query.abnormal_flag)
        .given(query.reviewed, |filter, reviewed| {
            filter.is_set("reviewedAt", reviewed.into())
        })
        .within("issuedAt", query.from, query.to);
    let filter = match query.flagged {
        Some(flagged) => as_flagged(caller, filter, flagged.into()).await?,
        None => filter,
    };
    let order = query.order.of(match query.sort {
        ReportSort::IssuedAt => "issuedAt",
        ReportSort::EffectiveAt => "effectiveAt",
        ReportSort::CreatedAt => "createdAt",
    });
    let Page {
        data,
        page,
        left_out,
    } = caller
        .list::<DiagnosticReport>(&filter, &[order], query.paging)
        .await?;
    let data = answers(caller, data).await?;
    Ok(Json(Page {
        data,
        page,
        left_out,
    }))
}

/// Of these reports those that [`ReportAnswer::flag`] calls normal, or with `true` the others.
async fn as_flagged(
    caller: &mut Caller,
    reports: Filter,
    flagged: bool,
) -> Result<Filter, Problem> {
    let normal = AbnormalFlag::Normal;
    let [known, unknown] = not_normal();
    let known = Filter::default().either([
        Filter::default().is_none_of("abnormalFlag", [normal]),
        caller.with_a_part::<DiagnosticReport, ResultObservation>(known),
    ]);
    let others = reports.clone().except(known.clone());
    let is_flagged = |value: &ResultObservation| distance(value).is_some_and(|flag| flag != normal);
    let read = caller
        .with_a_part_that::<DiagnosticReport, _>(others, unknown, is_flagged)
        .await?;
    let all = Filter::default().either([known, Filter::default().is_one_of("id", read)]);
    Ok(if flagged {
        reports.either([all])
    } else {
        reports.except(all)
    })
}

/// The values of which the database can tell by itself that they are not normal, and those of which it cannot tell and that
/// have to be read.
///
/// Together with [`distance`] for the second ones this is what `distance` says of all of them. A practice has years of
/// results, and what is read has to stay little. So the second ones are only those with a sign in their words, as in ">500",
/// that have reached a limit. What a laboratory has marked, or what is out of its limits without such words, is known.
fn not_normal() -> [Filter; 2] {
    let any = Filter::default;
    let coded = |codes: &[&'static str]| {
        any().is_one_of_trimmed("interpretationCode", codes.iter().copied())
    };
    let written = |sign| ["valueText", "valueCode"].map(|column| any().contains(column, sign));
    let is_below = |operator| any().beside("valueNumber", operator, "referenceLow");
    let is_above = |operator| any().beside("valueNumber", operator, "referenceHigh");

    let has_a_sign = any().either(["<", ">", "≤", "≥"].map(written).into_iter().flatten());
    let [abnormal, critical] = [AbnormalFlag::Abnormal, AbnormalFlag::Critical];
    let known = any().either([
        any().is_none_of("abnormalFlag", [AbnormalFlag::Normal]),
        coded(abnormal.codes()),
        coded(critical.codes()),
        // "<" stands for a value below the number, and such a one is never known to be too high.
        any().except(has_a_sign.clone()).either([
            is_below("<").except(coded(&[">"])),
            is_below("=").either([coded(&["<"])]),
            is_above(">").except(coded(&["<"])),
            is_above("=").either([coded(&[">"])]),
        ]),
    ]);
    let unknown = has_a_sign.either([
        is_below("<"),
        is_below("=").either(written("<").into_iter().chain([coded(&["<"])])),
        is_above(">"),
        is_above("=").either(written(">").into_iter().chain([coded(&[">"])])),
    ]);
    [known, unknown].map(|values| values.is_none_of("status", TAKEN_BACK))
}

/// Reports with what their analytes say, so that whoever has a list of them can tell which one cannot wait.
async fn answers(
    caller: &mut Caller,
    reports: Vec<DiagnosticReport>,
) -> Result<Vec<ReportAnswer>, Problem> {
    let order = [Order::Rising("sequence")];
    let analytes: Vec<ResultObservation> = caller.parts(&reports, &order).await?;
    let answers = reports.into_iter().map(|report| {
        let own = |analyte: &&ResultObservation| analyte.diagnostic_report_id == report.id;
        let own: Vec<_> = analytes.iter().filter(own).collect();
        ReportAnswer::of(report, &own)
    });
    Ok(answers.collect())
}

async fn answer(caller: &mut Caller, report: DiagnosticReport) -> Result<ReportAnswer, Problem> {
    let order = [Order::Rising("sequence")];
    let analytes: Vec<ResultObservation> = caller.parts([&report], &order).await?;
    Ok(ReportAnswer::of(
        report,
        &analytes.iter().collect::<Vec<_>>(),
    ))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<ReportAnswer>, Problem> {
    let report = caller.read::<DiagnosticReport>(id).await?;
    Ok(Json(answer(caller, report).await?))
}

async fn record(
    caller: &mut Caller,
    Body(mut new): Body<NewReport>,
) -> Result<Created<ReportAnswer>, Problem> {
    let results = new.results.take().unwrap_or_default();
    let report: DiagnosticReport = caller.insert(&new).await?;
    let mut analytes: Vec<ResultObservation> = caller.insert_parts(&report, results).await?;
    analytes.sort_unstable_by_key(|analyte| analyte.sequence);
    orders::follow(caller, &report, None).await?;
    let address = path::result(report.id);
    let analytes: Vec<_> = analytes.iter().collect();
    Ok(Created::at(address, ReportAnswer::of(report, &analytes)))
}

async fn correct(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<ReportChange>,
) -> Result<Json<ReportAnswer>, Problem> {
    let report = caller.hold::<DiagnosticReport>(id).await?;
    let before = report.status;
    let report = caller.update(report, &change).await?;
    orders::follow(caller, &report, Some(before)).await?;
    Ok(Json(answer(caller, report).await?))
}

async fn analytes(
    caller: &mut Caller,
    Id(id): Id,
    Query(query): Query<AnalyteQuery>,
) -> Result<Json<Page<AnalyteAnswer>>, Problem> {
    // An empty list would look like a report that nothing was measured for. So whoever asks for one that is
    // not there is told that.
    let report = caller.read::<DiagnosticReport>(id).await?;
    let order = [query.order.of(match query.sort {
        AnalyteSort::Sequence => "sequence",
        AnalyteSort::EffectiveAt => "effectiveAt",
        AnalyteSort::CreatedAt => "createdAt",
    })];
    let page = caller
        .page_of_parts::<_, ResultObservation>(&report, &order, query.paging)
        .await?;
    let mut earlier = Vec::new();
    for analyte in &*page {
        earlier.push(previous(caller, analyte).await?);
    }
    let mut earlier = earlier.into_iter();
    let page = page.map(|analyte| AnalyteAnswer::of(analyte, earlier.next().unwrap_or_default()));
    Ok(Json(page))
}

/// What came out the last times before this. A value that somebody has taken back is left out, and so is one in a
/// report that was: beside the value of today nobody could tell.
async fn previous(
    caller: &mut Caller,
    analyte: &ResultObservation,
) -> Result<Vec<EarlierValue>, Problem> {
    let standing = Filter::default().is_none_of(
        "status",
        [
            DiagnosticReportStatus::Cancelled,
            DiagnosticReportStatus::EnteredInError,
        ],
    );
    let before = Filter::default()
        .is("patientId", analyte.patient_id)
        .is("codeSystem", &analyte.code_system)
        .is("code", &analyte.code)
        .within("effectiveAt", None::<Instant>, Some(analyte.effective_at))
        .is_none_of("status", TAKEN_BACK)
        .whose::<DiagnosticReport>("diagnosticReportId", standing);
    let newest = [Order::Falling("effectiveAt")];
    let paging = Paging {
        page_size: 3,
        ..Paging::default()
    };
    let page: Page<ResultObservation> = caller.list(&before, &newest, paging).await?;
    Ok(page.map(EarlierValue::from).data)
}

async fn review(
    caller: &mut Caller,
    Id(id): Id,
    Query(seen): Query<Seen>,
    MaybeBody(review): MaybeBody<Review>,
) -> Result<Json<ReportAnswer>, Problem> {
    let user = caller.user().await?;
    let report = caller.hold::<DiagnosticReport>(id).await?;
    if report.reviewed_at.is_some() {
        // Somebody has acted on it already, and a second signature would take the place of their name.
        return Err(Problem::conflict("That result has already been reviewed."));
    }
    seen.is_current(&report)?;
    let signed = json!({
        "reviewedAt": caller.now(),
        "reviewedById": user,
        "narrative": review.note.filter(|note| !note.is_empty()),
    });
    let report = caller.update(report, &signed).await?;
    finish_tasks(caller, &report, user).await?;
    Ok(Json(answer(caller, report).await?))
}

/// Ends every task that asks for this report to be looked at, whoever has it. What is signed off should
/// not stay in the inbox of a colleague or of a team.
///
/// A task that is filed in the chart of somebody else is left alone. That is a mistake, and those who
/// look after that patient have to see it.
async fn finish_tasks(
    caller: &mut Caller,
    report: &DiagnosticReport,
    user: Uuid,
) -> Result<(), Problem> {
    let in_this_chart = Filter::default().is("patientId", report.patient_id);
    let in_no_chart = Filter::default().is_set("patientId", false);
    let waiting = [TaskStatus::Open, TaskStatus::InProgress, TaskStatus::OnHold];
    let tasks = Filter::default()
        .is("type", TaskType::Result)
        .is("subjectType", DiagnosticReport::NAME)
        .is("subjectId", report.id)
        .is_one_of("status", waiting)
        .either([in_this_chart, in_no_chart]);
    let done = json!({
        "status": TaskStatus::Done,
        "completedAt": caller.now(),
        "completedById": user,
        "outcome": "Reviewed and signed off",
    });
    for task in caller.hold_all::<Task>(&tasks).await? {
        caller.update(task, &done).await?;
    }
    Ok(())
}
