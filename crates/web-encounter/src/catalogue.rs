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

pub(crate) const CATALOGUE: [Entry; 16] = [
    Entry {
        code: "LAB-HBA1C",
        name: "HbA1c",
        category: Lab,
        specimen: "Blood, EDTA",
        destination: "Cedar Reference Lab",
        turnaround: "Next working day",
        is_favourite: true,
        problems: &["E11.9", "E11.22"],
        words: "a1c, glycated haemoglobin, diabetes",
    },
    Entry {
        code: "LAB-BMP",
        name: "Basic metabolic panel",
        category: Lab,
        specimen: "Blood, serum",
        destination: "Cedar Reference Lab",
        turnaround: "Same day",
        is_favourite: true,
        problems: &["I10", "N18.30"],
        words: "bmp, electrolytes, sodium, potassium",
    },
    Entry {
        code: "LAB-CMP",
        name: "Comprehensive metabolic panel",
        category: Lab,
        specimen: "Blood, serum",
        destination: "Cedar Reference Lab",
        turnaround: "Same day",
        is_favourite: false,
        problems: &["N18.30", "E11.22"],
        words: "cmp, liver, electrolytes",
    },
    Entry {
        code: "LAB-LIPID",
        name: "Lipid panel",
        category: Lab,
        specimen: "Blood, serum",
        destination: "Cedar Reference Lab",
        turnaround: "Next working day",
        is_favourite: true,
        problems: &["E78.5", "I10"],
        words: "cholesterol, ldl, hdl, triglycerides",
    },
    Entry {
        code: "LAB-CBC",
        name: "Full blood count with differential",
        category: Lab,
        specimen: "Blood, EDTA",
        destination: "Cedar Reference Lab",
        turnaround: "Same day",
        is_favourite: true,
        problems: &["D50.9"],
        words: "cbc, fbc, haemoglobin, white cells",
    },
    Entry {
        code: "LAB-TSH",
        name: "Thyroid panel",
        category: Lab,
        specimen: "Blood, serum",
        destination: "Cedar Reference Lab",
        turnaround: "Next working day",
        is_favourite: false,
        problems: &["E03.9"],
        words: "tsh, thyroid, free t4",
    },
    Entry {
        code: "LAB-CREAT",
        name: "Creatinine",
        category: Lab,
        specimen: "Blood, serum",
        destination: "Cedar Reference Lab",
        turnaround: "Same day",
        is_favourite: false,
        problems: &["N18.30", "E11.22"],
        words: "kidney, renal, egfr",
    },
    Entry {
        code: "LAB-FERRITIN",
        name: "Ferritin",
        category: Lab,
        specimen: "Blood, serum",
        destination: "Cedar Reference Lab",
        turnaround: "Next working day",
        is_favourite: false,
        problems: &["D50.9"],
        words: "iron, anaemia",
    },
    Entry {
        code: "LAB-URINE",
        name: "Urinalysis",
        category: Lab,
        specimen: "Urine, random",
        destination: "Cedar Clinic, in-house",
        turnaround: "Same visit",
        is_favourite: false,
        problems: &["E11.9", "N18.30"],
        words: "urine, dipstick, protein",
    },
    Entry {
        code: "LAB-INR",
        name: "INR",
        category: Lab,
        specimen: "Blood, citrate",
        destination: "Cedar Clinic, in-house",
        turnaround: "Same visit",
        is_favourite: false,
        problems: &[],
        words: "clotting, warfarin, prothrombin",
    },
    Entry {
        code: "IMG-CXR",
        name: "Chest X-ray, two views",
        category: Imaging,
        specimen: "",
        destination: "Birchwood Imaging",
        turnaround: "Same day",
        is_favourite: true,
        problems: &["J45.20", "J20.9"],
        words: "cxr, chest, radiograph",
    },
    Entry {
        code: "IMG-ANKLE",
        name: "Ankle X-ray, three views",
        category: Imaging,
        specimen: "",
        destination: "Birchwood Imaging",
        turnaround: "Same day",
        is_favourite: false,
        problems: &[],
        words: "ankle, fracture, radiograph",
    },
    Entry {
        code: "IMG-CT-ABDO",
        name: "CT abdomen with contrast",
        category: Imaging,
        specimen: "",
        destination: "Birchwood Imaging",
        turnaround: "Two working days",
        is_favourite: false,
        problems: &[],
        words: "ct, abdomen, contrast",
    },
    Entry {
        code: "IMG-THYROID-US",
        name: "Thyroid ultrasound",
        category: Imaging,
        specimen: "",
        destination: "Birchwood Imaging",
        turnaround: "Three working days",
        is_favourite: false,
        problems: &["E03.9"],
        words: "ultrasound, thyroid, neck",
    },
    Entry {
        code: "PRC-ECG",
        name: "ECG, 12-lead",
        category: Procedure,
        specimen: "",
        destination: "Cedar Clinic, in-house",
        turnaround: "Same visit",
        is_favourite: true,
        problems: &["I10"],
        words: "ecg, ekg, heart tracing",
    },
    Entry {
        code: "PRC-SPIRO",
        name: "Spirometry",
        category: Procedure,
        specimen: "",
        destination: "Cedar Clinic, in-house",
        turnaround: "Same visit",
        is_favourite: false,
        problems: &["J45.20"],
        words: "lung function, asthma, peak flow",
    },
];

impl Entry {
    /// Whether what somebody has typed stands anywhere in its name, its code or the other words for it.
    pub fn is_meant(&self, typed: &str) -> bool {
        let typed = typed.trim().to_lowercase();
        let category = match self.category {
            Lab => "lab",
            Imaging => "imaging",
            _ => "procedure",
        };
        [self.name, self.code, category, self.words]
            .join(" ")
            .to_lowercase()
            .contains(&typed)
    }

    /// The problem of the patient that it is most likely ordered for.
    pub fn reason<'a>(&self, problems: &'a [ProblemAnswer]) -> Option<&'a ProblemAnswer> {
        let is_reason = |problem: &&ProblemAnswer| self.problems.contains(&problem.code.as_str());
        problems.iter().find(is_reason)
    }

    fn rank(&self, typed: &str, problems: &[ProblemAnswer]) -> u8 {
        let typed = typed.trim().to_lowercase();
        let is_named = !typed.is_empty() && self.name.to_lowercase().starts_with(&typed);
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
