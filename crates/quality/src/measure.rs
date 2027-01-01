use jiff::Timestamp;

/// A coded fact about a patient, as a measure sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodedEvent {
    /// The code system.
    pub system: String,
    /// The code within it.
    pub code: String,
    /// When it happened or began, or when it was recorded where nobody knows. Measures care about
    /// order and about the period.
    pub at: Timestamp,
}

/// What is known of a value that somebody has measured.
///
/// A number is not always what came out. A test that can go no further says ">14.0", and whoever took
/// that for 14 would answer for a value nobody has seen. So a reading says what the value can have been,
/// and each measure decides whether that is enough for an answer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reading {
    /// It is this number.
    Exactly(f64),
    /// It is less than this number.
    Below(f64),
    /// It is this number or less.
    AtMost(f64),
    /// It is this number or more.
    AtLeast(f64),
    /// It is more than this number.
    Above(f64),
    /// There is a number, and something recorded beside it can take it back: "haemolysed", or a sign
    /// that contradicts it.
    Doubtful,
}

/// An observation that has a number, or should have one: a blood pressure or a lab result.
#[derive(Debug, Clone, PartialEq)]
pub struct NumericEvent {
    /// What was measured, and when.
    pub event: CodedEvent,
    /// What came out. `None` when the test was done and no number came of it.
    pub value: Option<Reading>,
    /// The unit of the number, as a code of UCUM or the way people write it.
    pub unit: Option<String>,
}

/// One patient, projected down to what measures actually read.
///
/// Deliberately small. A measure that could reach the whole chart would be a measure nobody could
/// review, and this shape is what makes each criterion checkable against the published specification
/// line by line.
#[derive(Debug, Clone, PartialEq)]
pub struct MeasureSubject {
    /// Identifies the patient.
    pub patient_id: String,
    /// `None` when it was never recorded.
    pub birth_date: Option<Timestamp>,
    /// `None` when the patient is alive. Several measures exclude the deceased.
    pub deceased_at: Option<Timestamp>,
    /// Diagnoses.
    pub conditions: Vec<CodedEvent>,
    /// Visits.
    pub encounters: Vec<CodedEvent>,
    /// Measurements and results.
    pub observations: Vec<NumericEvent>,
    /// Procedures.
    pub procedures: Vec<CodedEvent>,
    /// Immunisations.
    pub immunisations: Vec<CodedEvent>,
    /// Medications.
    pub medications: Vec<CodedEvent>,
}

/// The window a measure is computed over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeasurementPeriod {
    /// Inclusive.
    pub start: Timestamp,
    /// Exclusive.
    pub end: Timestamp,
}

impl MeasurementPeriod {
    /// Whether an instant falls inside the period.
    #[must_use]
    pub fn contains(&self, at: Timestamp) -> bool {
        (self.start..self.end).contains(&at)
    }
}

/// Whether a criterion was met, and the third answer that matters.
///
/// `Unknown` is not a failure and not a pass. It says the record does not contain what the measure
/// needs, which is a data-capture problem rather than a care problem, and a practice that cannot
/// tell them apart will work on the wrong one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CriterionResult {
    /// The record says yes.
    Met,
    /// The record says no.
    NotMet,
    /// The record does not say.
    Unknown,
}

/// A yes or no. Used only where absence genuinely means "no".
impl From<bool> for CriterionResult {
    fn from(met: bool) -> Self {
        if met { Self::Met } else { Self::NotMet }
    }
}

/// Everything a criterion is allowed to look at.
#[derive(Clone, Copy)]
pub struct CriterionContext<'a> {
    /// The patient.
    pub subject: &'a MeasureSubject,
    /// The window.
    pub period: MeasurementPeriod,
    /// Whether an event is in the named value set, per the deployment's terminology.
    pub in_value_set: &'a dyn Fn(&str, &CodedEvent) -> bool,
}

/// One question a measure asks about a patient.
pub type Criterion = fn(&CriterionContext<'_>) -> CriterionResult;

/// A measure, as its specification defines it.
#[derive(Debug, Clone, Copy)]
pub struct MeasureDefinition {
    /// CMS identifier, e.g. `CMS165`.
    pub id: &'static str,
    /// The published title.
    pub title: &'static str,
    /// Specification version this implementation was written against.
    pub version: &'static str,
    /// Whether a higher rate is better.
    ///
    /// Not decoration. Several measures are inverse - a lower rate is better quality - and a
    /// dashboard that sorts them all the same way tells a practice its worst measure is its best
    /// one.
    pub higher_is_better: bool,
    /// Canonical URLs of every value set this measure reads.
    pub value_sets: &'static [&'static str],
    /// Who is in scope at all.
    pub initial_population: Criterion,
    /// Who the measure is about, within the initial population.
    pub denominator: Criterion,
    /// Who is removed from the denominator entirely, because the measure does not apply to them.
    pub denominator_exclusion: Option<Criterion>,
    /// Who is removed because a clinician documented a valid reason not to act.
    ///
    /// Separate from an exclusion because they mean different things and are reported separately: an
    /// exclusion is "this measure was never about them", an exception is "it was, and there was a
    /// reason".
    pub denominator_exception: Option<Criterion>,
    /// Who met the quality criterion.
    pub numerator: Criterion,
    /// Whether a numerator that could not be evaluated counts as met.
    ///
    /// False almost everywhere, and that is the point of this crate: a patient with no blood pressure
    /// recorded is not a patient whose blood pressure was controlled.
    ///
    /// True for an inverse measure that counts failures, where the specification says an absent
    /// result IS the failure. CMS122 is the case: a year with no `HbA1c` is a year of unmonitored
    /// diabetes, and the measure refuses to let that look like a good result.
    ///
    /// Declared here rather than hidden inside a numerator answering `Met` for a missing value,
    /// because a numerator that did that would never report the patient as unknown, and the practice
    /// could not tell how much of its number is untested rather than uncontrolled. One of those means
    /// ordering a test, the other changing a treatment.
    pub unknown_counts_as_met: bool,
}
