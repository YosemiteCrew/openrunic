//! The cases here are the ones that matter clinically, not the ones that are easy to write. Each is a
//! way a prescriber gets hurt: the allergy that is recorded but not coded, the drug that is the same
//! substance under a longer name, the class relationship nobody remembers at 5pm, and the prompt that
//! appears so often it stops being read.

use std::{
    future::ready,
    task::{Context, Poll, Waker},
    time::Instant,
};

use openrunic_clinical_safety::{
    BuiltInSafety, Criticality, MatchKind, MedicationSafetyPort, ProposedMedication,
    RecordedAllergy, SafetyAction, SafetyCapability, SafetyFinding, ScreenRequest, ScreenResult,
    Screening, is_same_medicine, screen_against_allergies, screen_for_duplicates,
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

/// Many charts say "NSAIDs" and nothing else. Whoever orders ibuprofen for that patient expects to be
/// told, and to hear nothing of the other classes.
#[test]
fn takes_an_allergy_to_a_class_as_one_to_its_members_and_no_others() {
    let chart = [
        "Penicillins",
        "Cephalosporins",
        "Sulfonamide antibiotics",
        "NSAIDs",
        "Nonsteroidal Anti-inflammatory Drug",
        "Macrolides",
        "Opioids",
        "Opiates",
        "Quinolones",
        "Fluoroquinolones",
        "Latex",
    ]
    .map(|name| allergy(name, name, Criticality::High));

    for (ordered, expected) in [
        ("Amoxicillin 500mg", &["Penicillins", "Cephalosporins"][..]),
        ("Sulfamethoxazole", &["Sulfonamide antibiotics"]),
        (
            "Ibuprofen 400mg",
            &["NSAIDs", "Nonsteroidal Anti-inflammatory Drug"],
        ),
        ("Clarithromycin", &["Macrolides"]),
        ("Codeine", &["Opioids", "Opiates"]),
        ("Ciprofloxacin", &["Quinolones", "Fluoroquinolones"]),
        ("Metformin 500mg", &[]),
    ] {
        let result = screen_against_allergies(&order(ordered), &chart);
        let found = result.findings.iter();
        let found: Vec<_> = found.map(|finding| finding.allergy_id.as_str()).collect();
        assert_eq!(found, expected, "{ordered}");
    }
}

/// A sulfate is a salt. A patient with a sulfa allergy can take iron and use an inhaler, and a prompt
/// about either is one more prompt that is dismissed unread.
#[test]
fn does_not_take_a_sulfate_for_a_sulfonamide() {
    for recorded in ["Sulfa", "Sulfa drugs", "Sulfamethoxazole"] {
        let chart = [allergy("a", recorded, Criticality::High)];
        for ordered in ["Ferrous sulfate 325 mg", "Clopidogrel bisulfate"] {
            let result = screen_against_allergies(&order(ordered), &chart);
            assert_eq!(result, ScreenResult::default(), "{ordered}, {recorded}");
        }
        for ordered in ["Sulfadiazine", "Ferrous sulfate with sulfadiazine"] {
            let result = screen_against_allergies(&order(ordered), &chart);
            assert!(result.requires_acknowledgement(), "{ordered}, {recorded}");
        }
    }
}

/// What it is a sulfate of still counts, and a chart that abbreviates the salt still matches.
#[test]
fn still_matches_two_sulfates_by_what_they_are_sulfates_of() {
    let chart = [allergy("a", "Codeine sulfate", Criticality::Low)];
    let result = screen_against_allergies(&order("Morphine sulfate"), &chart);
    assert_eq!(
        result.findings[0].message,
        "Morphine sulfate may cross-react with a recorded allergy to Codeine sulfate (opioids)."
    );

    for recorded in ["Ferrous sulf", "Sulfate", "Ferrous sulfate"] {
        let chart = [allergy("a", recorded, Criticality::Low)];
        let result = screen_against_allergies(&order("Ferrous sulfate 325 mg"), &chart);
        assert_eq!(result.findings[0].kind, MatchKind::Name, "{recorded}");
    }
}

/// People say sulfate and mean sulfa. Nobody loses a warning about a sulfonamide because their chart
/// has the other word, and nobody is warned that iron tablets are one.
#[test]
fn warns_about_a_sulfonamide_whichever_sulfate_the_chart_names() {
    for recorded in ["Allergic to sulfate antibiotics", "Morphine sulfate"] {
        let chart = [allergy("a", recorded, Criticality::High)];
        let result = screen_against_allergies(&order("Sulfamethoxazole"), &chart);
        assert_eq!(
            result.findings[0].message,
            format!(
                "Sulfamethoxazole may cross-react with a recorded allergy to {recorded} \
                 (sulfonamides)."
            )
        );
        let result = screen_against_allergies(&order("Ferrous sulfate"), &chart);
        assert_eq!(result, ScreenResult::default(), "{recorded}");
    }

    // In a list of medicines it is never the other word.
    let taking = [order("Ferrous sulfate")];
    assert_eq!(
        screen_for_duplicates(&order("Sulfamethoxazole"), &taking),
        []
    );
}

/// Where the chart does not say of what it is a sulfate, either may be meant, and it warns about both.
#[test]
fn stays_careful_when_the_chart_says_sulfates_and_not_of_what() {
    for recorded in ["Sulfate allergy", "Sulfates", "All sulfates"] {
        let chart = [allergy("a", recorded, Criticality::High)];
        for ordered in ["Sulfamethoxazole", "Ferrous sulfate 325 mg"] {
            let result = screen_against_allergies(&order(ordered), &chart);
            assert!(result.requires_acknowledgement(), "{ordered}, {recorded}");
        }
    }
}

/// A name can come from another EMR and be of any length. The order is made ready once: two hundred
/// entries on the chart take a few times as long as one of them, and not two hundred times.
#[test]
fn a_very_long_name_does_not_hold_up_the_screening() {
    let endless = order(&"İ".repeat(100_000));
    let time = |entries| {
        let chart = vec![allergy("a", "Latex", Criticality::Low); entries];
        let taking = vec![order("Metformin"); entries];
        let started = Instant::now();
        let result = screen_against_allergies(&endless, &chart);
        assert_eq!(result, ScreenResult::default());
        assert_eq!(screen_for_duplicates(&endless, &taking), []);
        started.elapsed()
    };
    assert!(time(200) < time(1) * 50);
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

/// It cannot be seen, so nobody could tell why the chart and the order did not match.
#[test]
fn is_not_confused_by_a_byte_order_mark() {
    for (ordered, recorded) in [
        ("\u{feff}Metformin", "Metformin 500mg"),
        ("Metformin 500mg", "Metformin \u{feff}"),
    ] {
        let chart = [allergy("a", recorded, Criticality::Low)];
        let result = screen_against_allergies(&order(ordered), &chart);
        assert_eq!(result.findings.len(), 1, "{ordered:?}");
        let found = screen_for_duplicates(&order(ordered), &[order(recorded)]);
        assert_eq!(found.len(), 1, "{ordered:?}");
    }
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
        "Metformin 500mg duplicates Glucophage, which this patient is already taking or has been \
         prescribed."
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
         which this patient is already taking or has been prescribed."
    );
}

/// Neither an empty name nor two blank codes say anything about being the same drug.
#[test]
fn does_not_match_on_what_was_left_blank() {
    for nothing in ["", " ", "\u{feff}"] {
        let taking = [order(nothing)];
        assert_eq!(screen_for_duplicates(&order("Metformin"), &taking), []);
    }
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
                            which this patient is already taking or has been prescribed."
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

/// One name can stand for several strengths, and one medicine can have several names.
#[test]
fn two_entries_are_about_one_medicine_by_their_codes_and_without_one_by_their_names() {
    let coded = (Some("855332"), "Warfarin 5 mg");
    for (other, is_same) in [
        ((Some("855332"), "Coumadin 5 mg"), true),
        ((Some("855296"), "Warfarin 5 mg"), false),
        ((None, " WARFARIN 5 mg "), true),
        ((Some(" "), "Warfarin 5 mg"), true),
        ((None, "Warfarin"), false),
    ] {
        assert_eq!(is_same_medicine(coded, other), is_same, "{other:?}");
        assert_eq!(is_same_medicine(other, coded), is_same, "{other:?}");
    }
}
