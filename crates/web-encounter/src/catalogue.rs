//! What can be ordered from the list: the tests, scans and procedures that this practice asks for.

use openrunic_api_clinical::problems::ProblemAnswer;
use openrunic_database::tables::orders::ServiceRequestCategory::{self, Imaging, Lab, Procedure};

/// The list that the codes in [`CATALOGUE`] come from.
pub(crate) const CODES: &str = "http://example.invalid/fs/demo-orders";

/// One line of the list. Everything on it has a name of its own, which is the same in every language.
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Entry {
    pub code: &'static str,
    pub name: &'static str,
    pub category: ServiceRequestCategory,
    /// What is taken for it, or `""` when nothing is.
    pub specimen: &'static str,
    /// Who does it.
    pub destination: &'static str,
    pub turnaround: &'static str,
    /// Whether it is asked for so often that it has a button.
    pub is_favourite: bool,
    /// The diagnoses it is most often ordered for.
    pub problems: &'static [&'static str],
    /// What else people call it.
    pub words: &'static str,
}

/// What a laboratory takes.
pub(crate) const SPECIMENS: [&str; 5] = [
    "Blood, EDTA",
    "Blood, serum",
    "Blood, citrate",
    "Urine, random",
    "Swab",
];

/// The list from its lines: of what kind it is, its code and name, what is taken for it, who does it and how soon, whether
/// it has a button, the diagnoses, and what else people call it.
macro_rules! catalogue {
    ($(
        $category:ident $code:literal $name:literal $specimen:literal $destination:literal $turnaround:literal
        $is_favourite:literal [$($problem:literal)*] $words:literal
    )*) => {
        [$(Entry {
            code: $code,
            name: $name,
            category: $category,
            specimen: $specimen,
            destination: $destination,
            turnaround: $turnaround,
            is_favourite: $is_favourite,
            problems: &[$($problem),*],
            words: $words,
        }),*]
    };
}

pub(crate) const CATALOGUE: [Entry; 16] = catalogue! {
    Lab "LAB-HBA1C" "HbA1c" "Blood, EDTA" "Cedar Reference Lab" "Next working day" true
        ["E11.9" "E11.22"] "a1c, glycated haemoglobin, diabetes"
    Lab "LAB-BMP" "Basic metabolic panel" "Blood, serum" "Cedar Reference Lab" "Same day" true
        ["I10" "N18.30"] "bmp, electrolytes, sodium, potassium"
    Lab "LAB-CMP" "Comprehensive metabolic panel" "Blood, serum" "Cedar Reference Lab" "Same day" false
        ["N18.30" "E11.22"] "cmp, liver, electrolytes"
    Lab "LAB-LIPID" "Lipid panel" "Blood, serum" "Cedar Reference Lab" "Next working day" true
        ["E78.5" "I10"] "cholesterol, ldl, hdl, triglycerides"
    Lab "LAB-CBC" "Full blood count with differential" "Blood, EDTA" "Cedar Reference Lab" "Same day" true
        ["D50.9"] "cbc, fbc, haemoglobin, white cells"
    Lab "LAB-TSH" "Thyroid panel" "Blood, serum" "Cedar Reference Lab" "Next working day" false
        ["E03.9"] "tsh, thyroid, free t4"
    Lab "LAB-CREAT" "Creatinine" "Blood, serum" "Cedar Reference Lab" "Same day" false
        ["N18.30" "E11.22"] "kidney, renal, egfr"
    Lab "LAB-FERRITIN" "Ferritin" "Blood, serum" "Cedar Reference Lab" "Next working day" false
        ["D50.9"] "iron, anaemia"
    Lab "LAB-URINE" "Urinalysis" "Urine, random" "Cedar Clinic, in-house" "Same visit" false
        ["E11.9" "N18.30"] "urine, dipstick, protein"
    Lab "LAB-INR" "INR" "Blood, citrate" "Cedar Clinic, in-house" "Same visit" false
        [] "clotting, warfarin, prothrombin"
    Imaging "IMG-CXR" "Chest X-ray, two views" "" "Birchwood Imaging" "Same day" true
        ["J45.20" "J20.9"] "cxr, chest, radiograph"
    Imaging "IMG-ANKLE" "Ankle X-ray, three views" "" "Birchwood Imaging" "Same day" false
        [] "ankle, fracture, radiograph"
    Imaging "IMG-CT-ABDO" "CT abdomen with contrast" "" "Birchwood Imaging" "Two working days" false
        [] "ct, abdomen, contrast"
    Imaging "IMG-THYROID-US" "Thyroid ultrasound" "" "Birchwood Imaging" "Three working days" false
        ["E03.9"] "ultrasound, thyroid, neck"
    Procedure "PRC-ECG" "ECG, 12-lead" "" "Cedar Clinic, in-house" "Same visit" true
        ["I10"] "ecg, ekg, heart tracing"
    Procedure "PRC-SPIRO" "Spirometry" "" "Cedar Clinic, in-house" "Same visit" false
        ["J45.20"] "lung function, asthma, peak flow"
};

impl Entry {
    /// What it can be found by besides its name: its code, what kind of order it is, and the other words for it.
    pub fn other_words(&self) -> String {
        let category = match self.category {
            Lab => "lab",
            Imaging => "imaging",
            _ => "procedure",
        };
        [self.code, category, self.words].join(", ")
    }

    /// Whether what somebody has typed stands anywhere in its name or its other words. The program in the browser
    /// goes by the same words.
    pub fn is_meant(&self, typed: &str) -> bool {
        let typed = typed.trim().to_lowercase();
        let words = format!("{}, {}", self.name, self.other_words());
        words.to_lowercase().contains(&typed)
    }

    /// The problem of the patient that it is most likely ordered for.
    pub fn reason<'a>(&self, problems: &'a [ProblemAnswer]) -> Option<&'a ProblemAnswer> {
        let is_reason = |problem: &&ProblemAnswer| self.problems.contains(&problem.code.as_str());
        problems.iter().find(is_reason)
    }

    fn rank(&self, typed: &str, problems: &[ProblemAnswer]) -> u8 {
        // While nothing is typed every name begins with it, and the rest decides.
        let typed = typed.trim().to_lowercase();
        let is_named = self.name.to_lowercase().starts_with(&typed);
        let is_likely = self.reason(problems).is_some();
        8 * u8::from(is_named) + 4 * u8::from(is_likely) + 2 * u8::from(self.is_favourite)
    }
}

/// The line with this code.
pub(crate) fn entry(code: &str) -> Option<&'static Entry> {
    CATALOGUE.iter().find(|entry| entry.code == code)
}

/// The whole list, with what fits this patient best at the top: what begins with what was typed, then what the problems
/// of the patient make likely, then what is asked for most often.
pub(crate) fn ranked(typed: &str, problems: &[ProblemAnswer]) -> Vec<&'static Entry> {
    let mut entries: Vec<_> = CATALOGUE.iter().collect();
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.rank(typed, problems)));
    entries
}
