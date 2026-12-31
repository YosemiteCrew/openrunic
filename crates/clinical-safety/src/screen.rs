//! The two comparisons that need no licensed content.

use serde::Serialize;

/// How confident the match is. Ordered: an exact code match outranks a name match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MatchKind {
    /// The same code.
    Code,
    /// One name contains the other.
    Name,
    /// Two substances from a class where one is a reason to be careful with the other.
    CrossSensitivity,
}

/// How bad a reaction is expected to be, as the chart records it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Criticality {
    /// Not expected to be dangerous.
    Low,
    /// Potentially life-threatening.
    High,
    /// Nobody has established how bad it is.
    UnableToAssess,
}

/// What the prescriber must do about a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SafetyAction {
    /// Read it.
    Inform,
    /// Say they mean it.
    Acknowledge,
}

/// One recorded allergy, reduced to what screening needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedAllergy {
    /// The chart's id for it.
    pub id: String,
    /// `RxNorm` or `SNOMED CT` code for the substance, when the chart has one.
    pub substance_code: Option<String>,
    /// The substance, as the chart names it.
    pub substance_display: String,
    /// How bad a reaction is expected to be.
    pub criticality: Criticality,
    /// What happened last time.
    pub reaction_text: Option<String>,
}

/// The order being screened, or a medicine the patient already takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposedMedication {
    /// `RxNorm` code, when the order carries one.
    pub rxnorm_code: Option<String>,
    /// The medicine, as the order names it.
    pub display: String,
}

/// One thing the prescriber should see.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SafetyFinding {
    /// The allergy that matched. Empty for a duplicate, which matched a medicine instead.
    pub allergy_id: String,
    /// How it matched.
    pub kind: MatchKind,
    /// How bad a reaction is expected to be.
    pub criticality: Criticality,
    /// What the prescriber must do about it.
    pub action: SafetyAction,
    /// Written for the prescriber, naming both sides and the recorded reaction.
    pub message: String,
}

/// Everything a screening found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScreenResult {
    /// What it found, in the order of the chart.
    pub findings: Vec<SafetyFinding>,
}

impl ScreenResult {
    /// True when at least one finding needs an explicit acknowledgement.
    #[must_use]
    pub fn requires_acknowledgement(&self) -> bool {
        self.findings
            .iter()
            .any(|finding| finding.action == SafetyAction::Acknowledge)
    }
}

/// A medicine the patient already takes that the order would double up on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateFinding {
    /// How it matched.
    pub kind: MatchKind,
    /// The medicine already being taken.
    pub existing_display: String,
    /// What the prescriber must do about it.
    pub action: SafetyAction,
    /// Written for the prescriber, naming both medicines.
    pub message: String,
}

const SULFONAMIDES: &str = "sulfonamides";

/// Cross-sensitivity groups: substances where a documented allergy to one is a recognised reason to
/// be careful with another.
///
/// Deliberately small, and deliberately only the classes that are taught rather than the ones a
/// database would list. Each entry is a widely published relationship a prescriber would expect to be
/// reminded of, and the message says "may cross-react" rather than asserting a reaction, because that
/// is the strength of the claim this list can support.
///
/// This is not a substitute for a licensed classification. It is the subset that can be stated
/// without one, and a deployer with a real terminology service should screen through
/// [`MedicationSafetyPort`](crate::MedicationSafetyPort) instead.
///
/// Matching is on lowercase word stems, so "amoxicillin" matches the penicillin group through
/// "cillin" rather than through an exhaustive drug list nobody could maintain. A chart often names the
/// class and no member of it, so what the class is called is among its stems.
const CROSS_SENSITIVITY: [(&str, &[&str]); 6] = [
    ("penicillins and cephalosporins", &["cillin", "cef", "ceph"]),
    (SULFONAMIDES, &["sulfa", "sulfonamide"]),
    (
        "NSAIDs",
        &[
            "nsaid",
            "steroidal anti-inflammatory",
            "ibuprofen",
            "naproxen",
            "diclofenac",
            "ketorolac",
            "aspirin",
        ],
    ),
    (
        "macrolides",
        &[
            "macrolide",
            "erythromycin",
            "azithromycin",
            "clarithromycin",
        ],
    ),
    (
        "opioids",
        &[
            "opioid",
            "opiate",
            "codeine",
            "morphine",
            "oxycodone",
            "hydrocodone",
            "fentanyl",
        ],
    ),
    ("fluoroquinolones", &["quinolone", "floxacin"]),
];

/// How two substances relate, strongest first.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Match {
    Code,
    Name,
    /// The class they share.
    Class(&'static str),
}

impl Match {
    const fn kind(self) -> MatchKind {
        match self {
            Self::Code => MatchKind::Code,
            Self::Name => MatchKind::Name,
            Self::Class(_) => MatchKind::CrossSensitivity,
        }
    }
}

/// An order, or something on the chart, ready to be compared. The order is made ready once, however
/// much is on the chart.
struct Substance<'a> {
    /// Two blank codes are two things nobody coded, not the same drug.
    code: Option<&'a str>,
    name: String,
    classes: Vec<&'static str>,
}

impl<'a> Substance<'a> {
    fn new(code: Option<&'a str>, display: &str) -> Self {
        // A byte-order mark is not whitespace to Unicode, and a name copied out of a file can carry
        // one. It is invisible, so nobody at the chart could see why their patient's allergy did not
        // match.
        let invisible = |character: char| character.is_whitespace() || character == '\u{feff}';
        let name = display.trim_matches(invisible).to_lowercase();
        let belongs = |stems: &[&str]| stems.iter().any(|stem| mentions(&name, stem));
        let classes = CROSS_SENSITIVITY
            .iter()
            .filter_map(|(label, stems)| belongs(stems).then_some(*label))
            .collect();
        Self {
            code: code.filter(|code| !code.is_empty()),
            name,
            classes,
        }
    }

    /// The strongest match between an order and something on the chart, if there is one.
    fn matches(&self, recorded: &Self) -> Option<Match> {
        if self.code.is_some() && self.code == recorded.code {
            return Some(Match::Code);
        }
        // Substring both ways: a chart saying "penicillin" must match an order for "penicillin V
        // potassium", and a chart saying "amoxicillin-clavulanate" must match an order for
        // "amoxicillin".
        if !recorded.name.is_empty()
            && (mentions(&self.name, &recorded.name) || mentions(&recorded.name, &self.name))
        {
            return Some(Match::Name);
        }
        let mut classes = self.classes.iter().copied();
        classes
            .find(|class| recorded.classes.contains(class))
            .map(Match::Class)
    }

    /// People say sulfate and mean sulfa, and so do charts. So an allergy to a sulfate still counts
    /// against a sulfonamide, and one to "sulfates", without saying of what, against every sulfate as
    /// well.
    fn sulfate_or_sulfa(&self, recorded: &Self) -> Option<Match> {
        let unclear = recorded.name.starts_with("sulfate") || recorded.name.contains("sulfates");
        (recorded.name.contains("sulfate")
            && (self.classes.contains(&SULFONAMIDES) || unclear && self.name.contains("sulfate")))
        .then_some(Match::Class(SULFONAMIDES))
    }
}

/// Whether a name contains another name or a stem.
///
/// "Sulfate" begins with the letters of "sulfa" and is a salt, not a sulfonamide. Counting it would
/// warn a patient with a sulfa allergy off iron tablets and inhalers.
fn mentions(name: &str, part: &str) -> bool {
    if part == "sulfa" {
        name.split("sulfate").any(|rest| rest.contains(part))
    } else {
        name.contains(part)
    }
}

/// High criticality is the line for demanding an acknowledgement.
///
/// `UnableToAssess` deliberately does not demand one. It means nobody has established how bad the
/// reaction is, and treating unassessed as severe would make the acknowledgement routine - which is
/// exactly how a safety prompt stops being read.
const fn action_for(criticality: Criticality) -> SafetyAction {
    match criticality {
        Criticality::High => SafetyAction::Acknowledge,
        Criticality::Low | Criticality::UnableToAssess => SafetyAction::Inform,
    }
}

/// Screens one proposed medication against a patient's recorded allergies.
///
/// Only active medication allergies should reach this: filtering resolved or refuted entries is the
/// caller's job, because the caller is the one holding the repository and can do it in the query
/// rather than in memory.
///
/// At most one finding per allergy, taking the strongest match. A prescriber who sees the same
/// allergy listed three times with three confidences learns to skim the list, and skimming is the
/// failure this exists to prevent.
#[must_use]
pub fn screen_against_allergies(
    medication: &ProposedMedication,
    allergies: &[RecordedAllergy],
) -> ScreenResult {
    let ordered = &medication.display;
    let order = Substance::new(medication.rxnorm_code.as_deref(), ordered);
    let findings = allergies.iter().filter_map(|allergy| {
        let substance = &allergy.substance_display;
        let recorded = Substance::new(allergy.substance_code.as_deref(), substance);
        let matched = order
            .matches(&recorded)
            .or_else(|| order.sulfate_or_sulfa(&recorded))?;
        let mut message = match matched {
            Match::Class(class) => {
                format!(
                    "{ordered} may cross-react with a recorded allergy to {substance} ({class})."
                )
            }
            Match::Code | Match::Name => {
                format!("{ordered} matches a recorded allergy to {substance}.")
            }
        };
        if let Some(reaction) = allergy
            .reaction_text
            .as_deref()
            .filter(|text| !text.is_empty())
        {
            message.push_str(&format!(" Recorded reaction: {reaction}."));
        }
        Some(SafetyFinding {
            allergy_id: allergy.id.clone(),
            kind: matched.kind(),
            criticality: allergy.criticality,
            action: action_for(allergy.criticality),
            message,
        })
    });
    ScreenResult {
        findings: findings.collect(),
    }
}

/// Screens one proposed medication against what the patient already takes.
///
/// The second check that needs no licensed content: the patient is already on this drug, or on
/// another from the same class, and the new order would stack them. It is a common and quiet source
/// of harm - two prescribers, two names for the same molecule, twice the dose - and it is detectable
/// from what the practice itself knows.
///
/// Same evidence rules as the allergy screener: a code match is a duplicate, a name match is a
/// duplicate, and a shared class is a possible one. The class groups are the same short published
/// list, with the same caveat: this is not a therapeutic classification system, it is the part that
/// can be stated without one.
#[must_use]
pub fn screen_for_duplicates(
    medication: &ProposedMedication,
    current: &[ProposedMedication],
) -> Vec<DuplicateFinding> {
    let ordered = &medication.display;
    let order = Substance::new(medication.rxnorm_code.as_deref(), ordered);
    let findings = current.iter().filter_map(|existing| {
        let taking = &existing.display;
        let matched = order.matches(&Substance::new(existing.rxnorm_code.as_deref(), taking))?;
        // The same molecule twice is worth interrupting for. A shared class is often deliberate -
        // two antibiotics can be the plan - so it informs.
        let (action, relation) = match matched {
            Match::Class(_) => (SafetyAction::Inform, "is in the same class as"),
            Match::Code | Match::Name => (SafetyAction::Acknowledge, "duplicates"),
        };
        Some(DuplicateFinding {
            kind: matched.kind(),
            existing_display: taking.clone(),
            action,
            message: format!(
                "{ordered} {relation} {taking}, which this patient is already taking or has been \
                 prescribed."
            ),
        })
    });
    findings.collect()
}
