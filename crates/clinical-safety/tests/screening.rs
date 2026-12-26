//! The cases here are the ones that matter clinically, not the ones that are easy to write. Each is a
//! way a prescriber gets hurt: the allergy that is recorded but not coded, the drug that is the same
//! substance under a longer name, the class relationship nobody remembers at 5pm, and the prompt that
//! appears so often it stops being read.

use std::{
    future::ready,
    task::{Context, Poll, Waker},
};

use openrunic_clinical_safety::{
    BuiltInSafety, Criticality, MatchKind, MedicationSafetyPort, ProposedMedication,
    RecordedAllergy, SafetyAction, SafetyCapability, SafetyFinding, ScreenRequest, ScreenResult,
    Screening, screen_against_allergies, screen_for_duplicates,
};
use serde_json::json;

fn order(display: &str) -> ProposedMedication {
    ProposedMedication {
        rxnorm_code: None,
        display: display.into(),
    }
}

fn coded(code: &str, display: &str) -> ProposedMedication {
    ProposedMedication {
        rxnorm_code: Some(code.into()),
        ..order(display)
    }
}

fn allergy(id: &str, substance: &str, criticality: Criticality) -> RecordedAllergy {
    RecordedAllergy {
        id: id.into(),
        substance_code: None,
        substance_display: substance.into(),
        criticality,
        reaction_text: None,
    }
}

fn penicillin_anaphylaxis() -> RecordedAllergy {
    RecordedAllergy {
        substance_code: Some("7980".into()),
        reaction_text: Some("Anaphylaxis, 2019".into()),
        ..allergy("a-1", "Penicillin", Criticality::High)
    }
}

fn sulfa_rash() -> RecordedAllergy {
    RecordedAllergy {
        reaction_text: Some("Rash".into()),
        ..allergy("a-2", "Sulfamethoxazole", Criticality::Low)
    }
}

/// What each finding was, and what it asks for.
fn seen(result: &ScreenResult) -> Vec<(&str, MatchKind, SafetyAction, &str)> {
    let findings = result.findings.iter();
    findings
        .map(|found| {
            let message = found.message.as_str();
            (found.allergy_id.as_str(), found.kind, found.action, message)
        })
        .collect()
}

fn screen_with(port: &dyn MedicationSafetyPort, request: ScreenRequest) -> ScreenResult {
    let mut screening = port.screen(request);
    match screening
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(result) => result,
        Poll::Pending => unreachable!("nothing here waits"),
    }
}

#[test]
fn catches_the_exact_substance_by_code() {
    let mut chart = penicillin_anaphylaxis();
    chart.substance_display = "Recorded under another name".into();
    let result = screen_against_allergies(&coded("7980", "Penicillin G"), &[chart]);
    assert_eq!(
        seen(&result),
        [(
            "a-1",
            MatchKind::Code,
            SafetyAction::Acknowledge,
            "Penicillin G matches a recorded allergy to Recorded under another name. \
             Recorded reaction: Anaphylaxis, 2019."
        )]
    );
    assert!(result.requires_acknowledgement());
}

/// The chart says "Penicillin"; the order says "Penicillin V Potassium 500 mg". A comparison that
/// demanded equality would find nothing, and the patient with anaphylaxis would get the drug.
#[test]
fn catches_the_same_substance_recorded_under_a_shorter_name() {
    let result = screen_against_allergies(
        &order("Penicillin V Potassium 500 mg"),
        &[penicillin_anaphylaxis()],
    );
    assert_eq!(
        seen(&result),
        [(
            "a-1",
            MatchKind::Name,
            SafetyAction::Acknowledge,
            "Penicillin V Potassium 500 mg matches a recorded allergy to Penicillin. \
             Recorded reaction: Anaphylaxis, 2019."
        )]
    );
}

#[test]
fn catches_the_same_substance_recorded_under_a_longer_name() {
    let recorded = allergy("a-3", "Metformin hydrochloride", Criticality::Low);
    let result = screen_against_allergies(&order("Metformin"), &[recorded]);
    assert_eq!(result.findings[0].kind, MatchKind::Name);
}

/// Most charts have uncoded allergies. Low criticality informs rather than interrupts.
#[test]
fn catches_an_uncoded_allergy() {
    let result = screen_against_allergies(&coded("10180", "Sulfamethoxazole"), &[sulfa_rash()]);
    assert_eq!(result.findings.len(), 1);
    assert_eq!(result.findings[0].action, SafetyAction::Inform);
    assert!(!result.requires_acknowledgement());
}

#[test]
fn raises_cross_sensitivity_between_penicillins_and_cephalosporins() {
    let result = screen_against_allergies(&order("Cefalexin 500mg"), &[penicillin_anaphylaxis()]);
    assert_eq!(
        seen(&result),
        [(
            "a-1",
            MatchKind::CrossSensitivity,
            SafetyAction::Acknowledge,
            "Cefalexin 500mg may cross-react with a recorded allergy to Penicillin \
             (penicillins and cephalosporins). Recorded reaction: Anaphylaxis, 2019."
        )]
    );
}

/// Every class the list teaches, by two members whose names have nothing in common.
#[test]
fn knows_the_classes_that_are_taught() {
    for (class, ordered, recorded) in [
        ("penicillins and cephalosporins", "Cephradine", "Ampicillin"),
        (
            "sulfonamides",
            "Sulfasalazine",
            "Sulfadiazine silver (sulfa)",
        ),
        ("NSAIDs", "Ibuprofen", "Aspirin"),
        ("NSAIDs", "Naproxen", "Ketorolac"),
        ("NSAIDs", "Diclofenac", "Ibuprofen"),
        ("macrolides", "Azithromycin", "Erythromycin"),
        ("macrolides", "Clarithromycin", "Azithromycin"),
        ("opioids", "Morphine", "Codeine"),
        ("opioids", "Fentanyl", "Oxycodone"),
        ("opioids", "Hydrocodone", "Morphine"),
        ("fluoroquinolones", "Ciprofloxacin", "Levofloxacin"),
    ] {
        let chart = [allergy("a", recorded, Criticality::Low)];
        let result = screen_against_allergies(&order(ordered), &chart);
        assert_eq!(
            seen(&result),
            [(
                "a",
                MatchKind::CrossSensitivity,
                SafetyAction::Inform,
                format!(
                    "{ordered} may cross-react with a recorded allergy to {recorded} ({class})."
                )
                .as_str()
            )]
        );
    }
}

#[test]
fn says_nothing_about_an_unrelated_drug() {
    let chart = [penicillin_anaphylaxis(), sulfa_rash()];
    let result = screen_against_allergies(&order("Metformin 500mg"), &chart);
    assert_eq!(result, ScreenResult::default());
    assert!(!result.requires_acknowledgement());
}

/// One finding per allergy, taking the strongest match. Penicillin matches this order by code, by
/// name and by class; listing it three times teaches the prescriber that the list is padded, and a
/// padded list is a skimmed list.
#[test]
fn reports_each_allergy_once_at_its_strongest_match() {
    let result =
        screen_against_allergies(&coded("7980", "Penicillin G"), &[penicillin_anaphylaxis()]);
    assert_eq!(result.findings.len(), 1);
    assert_eq!(result.findings[0].kind, MatchKind::Code);
}

/// Unassessed is not severe. Treating it as severe would make the acknowledgement routine, and a
/// prompt that always appears is a prompt that is always dismissed.
#[test]
fn does_not_demand_an_acknowledgement_for_an_unassessed_allergy() {
    let chart = [RecordedAllergy {
        criticality: Criticality::UnableToAssess,
        ..penicillin_anaphylaxis()
    }];
    let result = screen_against_allergies(&order("Penicillin G"), &chart);
    assert_eq!(result.findings.len(), 1);
    assert!(!result.requires_acknowledgement());
}

#[test]
fn screens_against_every_recorded_allergy_not_just_the_first() {
    let chart = [penicillin_anaphylaxis(), sulfa_rash()];
    let result = screen_against_allergies(&order("Amoxicillin/Sulfamethoxazole"), &chart);
    let ids: Vec<_> = result
        .findings
        .iter()
        .map(|found| &found.allergy_id)
        .collect();
    assert_eq!(ids, ["a-1", "a-2"]);
}

#[test]
fn is_not_confused_by_casing_or_surrounding_whitespace() {
    let result = screen_against_allergies(&order("  PENICILLIN g  "), &[penicillin_anaphylaxis()]);
    assert_eq!(result.findings[0].kind, MatchKind::Name);
}

#[test]
fn says_nothing_of_a_reaction_the_chart_does_not_have() {
    for reaction_text in [None, Some(String::new())] {
        let chart = [RecordedAllergy {
            reaction_text,
            ..allergy("a-3", "Penicillin", Criticality::High)
        }];
        let result = screen_against_allergies(&order("Penicillin G"), &chart);
        assert_eq!(
            result.findings[0].message,
            "Penicillin G matches a recorded allergy to Penicillin."
        );
    }
}

#[test]
fn screens_against_nothing_when_the_patient_has_no_allergies_recorded() {
    let result = screen_against_allergies(&order("Penicillin G"), &[]);
    assert_eq!(result, ScreenResult::default());
}

#[test]
fn finds_a_medicine_the_patient_already_takes() {
    let taking = [
        coded("860975", "Glucophage"),
        order("Metformin"),
        order("Lisinopril 10mg"),
    ];
    let found = screen_for_duplicates(&coded("860975", "Metformin 500mg"), &taking);
    let seen: Vec<_> = found
        .iter()
        .map(|found| (found.kind, found.action, found.existing_display.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            (MatchKind::Code, SafetyAction::Acknowledge, "Glucophage"),
            (MatchKind::Name, SafetyAction::Acknowledge, "Metformin"),
        ]
    );
    assert_eq!(
        found[0].message,
        "Metformin 500mg duplicates Glucophage, which this patient is already taking."
    );
}

/// Two antibiotics can be the plan.
#[test]
fn reports_a_shared_class_as_information_rather_than_an_interruption() {
    let found = screen_for_duplicates(&order("Azithromycin 250mg"), &[order("Erythromycin 500mg")]);
    assert_eq!(found[0].kind, MatchKind::CrossSensitivity);
    assert_eq!(found[0].action, SafetyAction::Inform);
    assert_eq!(
        found[0].message,
        "Azithromycin 250mg is in the same class as Erythromycin 500mg, \
         which this patient is already taking."
    );
}

/// Neither an empty name nor two blank codes say anything about being the same drug.
#[test]
fn does_not_match_on_what_was_left_blank() {
    assert_eq!(screen_for_duplicates(&order("Metformin"), &[order("")]), []);
    let blank = [coded("", "Lisinopril")];
    assert_eq!(screen_for_duplicates(&coded("", "Metformin"), &blank), []);
}

/// The honesty test. A prescriber who sees a safety panel assumes it covers what safety panels
/// usually cover, so an unstated gap is worse than a stated one.
#[test]
fn claims_only_what_it_checks() {
    assert_eq!(
        json!(BuiltInSafety.capabilities()),
        json!(["allergy", "duplicate-therapy"])
    );
    assert_eq!(
        json!(BuiltInSafety.missing_capabilities()),
        json!(["drug-drug", "dose-range", "pregnancy"])
    );
}

#[test]
fn a_capability_reads_the_same_in_a_sentence_as_on_the_wire() {
    for capability in SafetyCapability::ALL {
        assert_eq!(json!(capability), capability.name());
    }
}

/// One list, because a prescriber does not care which check noticed.
#[test]
fn the_built_in_port_reports_allergies_and_duplicates_together() {
    let result = screen_with(
        &BuiltInSafety,
        ScreenRequest {
            medication: &order("Amoxicillin 500mg"),
            allergies: &[penicillin_anaphylaxis()],
            current_medications: &[order("Amoxicillin")],
        },
    );
    assert_eq!(
        json!(result.findings),
        json!([
            {
                "allergyId": "a-1",
                "kind": "cross-sensitivity",
                "criticality": "HIGH",
                "action": "acknowledge",
                "message": "Amoxicillin 500mg may cross-react with a recorded allergy to \
                            Penicillin (penicillins and cephalosporins). \
                            Recorded reaction: Anaphylaxis, 2019."
            },
            {
                "allergyId": "",
                "kind": "name",
                "criticality": "UNABLE_TO_ASSESS",
                "action": "acknowledge",
                "message": "Amoxicillin 500mg duplicates Amoxicillin, \
                            which this patient is already taking."
            }
        ])
    );
    assert!(result.requires_acknowledgement());
}

/// A licensed implementation is expected to arrive later and check more. The port has to accept one
/// without this crate changing, which is the whole reason it exists.
#[test]
fn accepts_an_implementation_that_checks_more_than_this_one() {
    struct Licensed;
    impl MedicationSafetyPort for Licensed {
        fn capabilities(&self) -> &[SafetyCapability] {
            &[SafetyCapability::Allergy, SafetyCapability::DrugDrug]
        }
        fn screen<'a>(&'a self, request: ScreenRequest<'a>) -> Screening<'a> {
            Box::pin(ready(ScreenResult {
                findings: vec![SafetyFinding {
                    allergy_id: String::new(),
                    kind: MatchKind::Code,
                    criticality: Criticality::High,
                    action: SafetyAction::Inform,
                    message: format!("{} interacts.", request.medication.display),
                }],
            }))
        }
    }
    let request = ScreenRequest {
        medication: &order("Warfarin"),
        allergies: &[],
        current_medications: &[],
    };
    let result = screen_with(&Licensed, request);
    assert_eq!(result.findings[0].message, "Warfarin interacts.");
    assert_eq!(
        Licensed.missing_capabilities(),
        [
            SafetyCapability::DuplicateTherapy,
            SafetyCapability::DoseRange,
            SafetyCapability::Pregnancy
        ]
    );
}
