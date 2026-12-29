use openrunic_ccda::{
    Allergy, Code, CodedValue, Criticality, Document, Id, Medication, Observation, Panel, Problem,
    SectionStatus, Status, read,
};
use roxmltree::Node;

use crate::support::{
    all, allergy, at, attribute, day, document_with, import, look, medication, minimal, one,
    problem, sample, section, section_called, some, statements, uuid,
};

fn with_allergies(allergies: Vec<Allergy>) -> Document {
    Document {
        allergies,
        ..Document::default()
    }
}

fn with_medications(medications: Vec<Medication>) -> Document {
    Document {
        medications,
        ..Document::default()
    }
}

fn with_problems(problems: Vec<Problem>) -> Document {
    Document {
        problems,
        ..Document::default()
    }
}

/// When something was so, as `start..end`, with a mark for an end that is unknown and nothing for one
/// that is not there.
fn span(statement: Node<'_, '_>) -> String {
    let time = one(statement, "effectiveTime");
    let end = |name| {
        all(time, name).first().map_or("", |end| {
            attribute(*end, "value")
                .or_else(|| attribute(*end, "nullFlavor"))
                .unwrap()
        })
    };
    format!("{}..{}", end("low"), end("high"))
}

/// To a receiver an end means that it is over, whether or not the day is known. So one that goes on has
/// none, and one that is over has one even when nobody wrote down the day.
#[test]
fn only_what_is_over_has_an_end() {
    let concern = |document: &Document, title: &str| {
        look(&document.write(&[]), |root| {
            let act = statements(root, title)[0];
            let status = attribute(one(act, "statusCode"), "code")
                .unwrap()
                .to_owned();
            let observation = one(act, "entryRelationship/observation");
            (status, span(act), span(observation))
        })
    };
    let expect = |status: &str, concern: &str, observation: &str| {
        (status.into(), concern.into(), observation.into())
    };

    for (status, onset, expected) in [
        (
            Status::Active,
            day("2019-05-04"),
            expect("active", "UNK..", "20190504.."),
        ),
        (Status::Active, None, expect("active", "UNK..", "UNK..")),
        (
            Status::Suspended,
            None,
            expect("suspended", "UNK..", "UNK.."),
        ),
        (
            Status::Completed,
            day("2019-05-04"),
            expect("completed", "UNK..UNK", "20190504..UNK"),
        ),
        (
            Status::Aborted,
            None,
            expect("aborted", "UNK..UNK", "UNK..UNK"),
        ),
    ] {
        let given = with_allergies(vec![Allergy {
            status,
            onset,
            ..allergy("Latex")
        }]);
        assert_eq!(concern(&given, "Allergies and Intolerances"), expected);
        assert_eq!(read(&given.write(&[])).unwrap().document, given);

        let given = with_problems(vec![Problem {
            status,
            onset,
            ..problem("Asthma")
        }]);
        assert_eq!(concern(&given, "Problems"), expected);
        assert_eq!(read(&given.write(&[])).unwrap().document, given);
    }

    let resolved = with_problems(vec![Problem {
        status: Status::Completed,
        resolved: day("2024-03-15"),
        ..problem("Sprained ankle")
    }]);
    let expected = expect("completed", "UNK..UNK", "UNK..20240315");
    assert_eq!(concern(&resolved, "Problems"), expected);
}

#[test]
fn a_medicine_somebody_still_takes_has_no_end() {
    let written = |medication| {
        look(&with_medications(vec![medication]).write(&[]), |root| {
            let statement = statements(root, "Medications")[0];
            let time = one(statement, "effectiveTime");
            assert_eq!(attribute(time, "xsi:type"), Some("IVL_TS"));
            span(statement)
        })
    };
    let taken = |status, start, end| Medication {
        status,
        start,
        end,
        ..medication("Aspirin")
    };
    let (start, end) = (day("2026-02-01"), day("2026-02-11"));
    assert_eq!(written(taken(Status::Active, start, None)), "20260201..");
    assert_eq!(written(taken(Status::Active, None, None)), "UNK..");
    // It ends on a day that was planned when it began.
    assert_eq!(
        written(taken(Status::Active, start, end)),
        "20260201..20260211"
    );
    // The day it stops is the half the next prescriber needs, so it is there without the other.
    for status in [Status::Active, Status::Completed] {
        assert_eq!(written(taken(status, None, end)), "UNK..20260211");
    }
    assert_eq!(written(taken(Status::Completed, None, None)), "UNK..UNK");
}

/// The dose is in the sentence the patient got. An entry has to have a place for it all the same.
#[test]
fn a_medicine_says_that_its_dose_is_not_in_the_entry() {
    look(&sample().write(&[]), |root| {
        for medicine in statements(root, "Medications") {
            let dose = one(medicine, "doseQuantity");
            assert_eq!(attribute(dose, "nullFlavor"), Some("NI"));
        }
        assert!(all(statements(root, "Immunizations")[0], "doseQuantity").is_empty());
    });
}

/// A practice may call it what it likes. A receiver finds the blood pressure by the code.
#[test]
fn every_set_of_vital_signs_has_the_same_code() {
    let mut document = sample();
    document.vitals[0].panel = CodedValue::named("Obs");
    look(&document.write(&[]), |root| {
        let set = statements(root, "Vital Signs")[0];
        assert_eq!(attribute(set, "classCode"), Some("CLUSTER"));
        let code = one(set, "code");
        assert_eq!(attribute(code, "code"), Some("46680005"));
        let translation = one(code, "translation");
        assert_eq!(attribute(translation, "code"), Some("74728-7"));
        let row = one(section_called(root, "Vital Signs"), "text/table/tbody/tr");
        assert_eq!(all(row, "td")[0].text(), Some("Obs"));

        let panel = statements(root, "Results")[0];
        assert_eq!(attribute(panel, "classCode"), Some("BATTERY"));
    });
}

/// The standard knows a vital sign as a number with a unit. One in words goes out as a row to read, and the
/// numbers beside it still point at their own rows.
#[test]
fn a_vital_sign_in_words_is_a_row_to_read() {
    let mut document = sample();
    let pressure = document.vitals[0].observations.remove(0);
    let words = [("refused", None), ("128", None), ("72", some("per minute"))];
    document.vitals[0].observations = words
        .map(|(value, unit)| Observation {
            value: some(value),
            unit,
            ..pressure.clone()
        })
        .into();
    let results = |root: Node<'_, '_>| {
        let rows = all(section_called(root, "Vital Signs"), "text/table/tbody/tr");
        let result = |row: &Node<'_, '_>| all(*row, "td")[2].text().unwrap().to_owned();
        rows.iter().map(result).collect::<Vec<_>>()
    };
    let only_in_words = document.write(&[]);
    look(&only_in_words, |root| {
        assert_eq!(results(root), ["refused", "128", "72 per minute"]);
        assert!(statements(root, "Vital Signs").is_empty());
    });
    // Whoever receives it is told that there is something to read, and not that nothing was measured.
    let import = read(&only_in_words).unwrap();
    let vitals = import.sections.iter().find(|one| one.name == "vitals");
    let (status, text) = vitals.map(|one| (one.status, one.text.clone())).unwrap();
    assert_eq!(status, SectionStatus::Rejected);
    assert!(text.unwrap().contains("refused"));

    document.vitals[0].observations.push(pressure);
    look(&document.write(&[]), |root| {
        assert_eq!(results(root).len(), 4);
        let measured = all(statements(root, "Vital Signs")[0], "component/observation");
        assert_eq!(measured.len(), 1);
        let row = one(measured[0], "text/reference");
        assert_eq!(attribute(row, "value"), Some("#vital-4"));
        assert_eq!(attribute(one(measured[0], "value"), "unit"), Some("mm[Hg]"));
    });
}

/// A receiver looks for a question by the code that LOINC has for it. A practice can ask one that has none
/// there, or whose code nobody has looked up.
#[test]
fn a_question_with_another_code_says_that_the_one_of_loinc_is_not_known() {
    let mut document = sample();
    let asked = |code, system| CodedValue {
        code: Some(Code { code, system }),
        display: "Tobacco use".to_owned(),
    };
    let loinc = "2.16.840.1.113883.6.1".to_owned();
    let snomed = "2.16.840.1.113883.6.96".to_owned();
    for (question, says_so) in [
        (asked("72166-2".to_owned(), loinc.clone()), false),
        (asked("229819007".to_owned(), snomed), true),
        (asked(String::new(), loinc), true),
        (CodedValue::named("Tobacco use"), true),
    ] {
        document.social_history[0].observation = question;
        look(&document.write(&[]), |root| {
            let code = one(statements(root, "Social History")[0], "code");
            let others = all(code, "translation");
            assert_eq!(others.len(), usize::from(says_so));
            let known = |other: &Node<'_, '_>| attribute(*other, "nullFlavor") != Some("UNK");
            assert!(!others.iter().any(known));
        });
    }
}

/// Most allergies on a real chart have a name and no code. In the place of a code the name would claim
/// to be one, and the receiver would look it up.
#[test]
fn a_name_is_never_written_as_a_code() {
    look(&sample().write(&[]), |root| {
        let substances: Vec<_> = statements(root, "Allergies and Intolerances")
            .into_iter()
            .map(|act| {
                one(
                    act,
                    "entryRelationship/observation/participant/participantRole/playingEntity/code",
                )
            })
            .collect();
        let [penicillin, shellfish, _] = substances.as_slice() else {
            panic!("{} substances", substances.len());
        };
        assert_eq!(attribute(*penicillin, "code"), Some("7980"));
        assert_eq!(
            attribute(*penicillin, "codeSystem"),
            Some("2.16.840.1.113883.6.88")
        );
        assert_eq!(attribute(*penicillin, "codeSystemName"), Some("RxNorm"));
        assert_eq!(attribute(*penicillin, "displayName"), Some("Penicillin"));

        assert_eq!(attribute(*shellfish, "nullFlavor"), Some("OTH"));
        assert_eq!(attribute(*shellfish, "code"), None);
        assert_eq!(one(*shellfish, "originalText").text(), Some("Shellfish"));
    });
}

/// A code left blank on the chart is not one, and neither is one that does not say whose it is.
#[test]
fn a_blank_code_is_written_as_a_name() {
    for (code, system) in [("", "1.2.3.4"), ("X1", "")] {
        let mut local = medication("");
        local.medication = CodedValue::coded(code, system, "House mixture");
        look(&with_medications(vec![local]).write(&[]), |root| {
            let code = one(
                statements(root, "Medications")[0],
                "consumable/manufacturedProduct/manufacturedMaterial/code",
            );
            assert_eq!(attribute(code, "nullFlavor"), Some("OTH"));
            assert_eq!(attribute(code, "code"), None);
            assert_eq!(one(code, "originalText").text(), Some("House mixture"));
        });
    }
}

#[test]
fn a_code_system_it_does_not_know_is_left_without_a_name() {
    let mut local = medication("");
    local.medication = CodedValue::coded("X1", "1.2.3.4", "House mixture");
    look(&with_medications(vec![local]).write(&[]), |root| {
        let code = one(
            statements(root, "Medications")[0],
            "consumable/manufacturedProduct/manufacturedMaterial/code",
        );
        assert_eq!(attribute(code, "codeSystem"), Some("1.2.3.4"));
        assert_eq!(attribute(code, "codeSystemName"), None);
    });
}

#[test]
fn a_coded_value_is_read_from_whatever_it_has() {
    let read = |inside: &str| {
        let entry = format!(
            "<entry><act><entryRelationship><observation>{inside}</observation></entryRelationship></act></entry>"
        );
        import("11450-4", &entry).document.problems[0]
            .problem
            .clone()
    };
    let coded = CodedValue::coded;
    assert_eq!(
        read(r#"<value code="X" codeSystem="1.2.3" displayName="Asthma"/>"#),
        coded("X", "1.2.3", "Asthma")
    );
    assert_eq!(
        read(r#"<value code="X" codeSystem="1.2.3"><originalText>Asthma</originalText></value>"#),
        coded("X", "1.2.3", "Asthma")
    );
    assert_eq!(
        read(r#"<value code="X" codeSystem="1.2.3"/>"#),
        coded("X", "1.2.3", "X")
    );
    assert_eq!(
        read(r#"<value nullFlavor="OTH"><originalText> Asthma </originalText></value>"#),
        CodedValue::named("Asthma")
    );
    // A code means something only in its system.
    assert_eq!(
        read(r#"<value code="X" displayName="Asthma"/>"#),
        CodedValue::named("Asthma")
    );
    for nothing in [
        "",
        "<value/>",
        r#"<value code="X"/>"#,
        r#"<value codeSystem="1.2.3"/>"#,
    ] {
        assert_eq!(read(nothing), CodedValue::named("Unknown problem"));
    }
}

/// How the API answers with one. A value without a code has no fields for it.
#[test]
fn a_coded_value_serialises_flat() {
    let coded = CodedValue::coded("7980", "1.2.3", "Penicillin");
    assert_eq!(
        serde_json::to_string(&coded).unwrap(),
        r#"{"code":"7980","codeSystem":"1.2.3","display":"Penicillin"}"#
    );
    assert_eq!(
        coded.code,
        Some(Code {
            code: "7980".into(),
            system: "1.2.3".into()
        })
    );
    assert_eq!(
        serde_json::to_string(&CodedValue::named("Latex")).unwrap(),
        r#"{"display":"Latex"}"#
    );
    assert_eq!(
        serde_json::to_string(&Status::Aborted).unwrap(),
        r#""aborted""#
    );
}

/// The parts of something on the chart have no identifiers of their own, and what is made up for them has
/// to be one a receiver accepts.
#[test]
fn a_part_is_identified_within_the_whole() {
    let ids = |id: Option<Id>| {
        let given = Allergy {
            id,
            reaction: some("Hives"),
            ..allergy("Latex")
        };
        look(&with_allergies(vec![given]).write(&[]), |root| {
            let act = statements(root, "Allergies and Intolerances")[0];
            let observation = one(act, "entryRelationship/observation");
            let reaction = one(observation, "entryRelationship/observation");
            [act, observation, reaction].map(|node| {
                let id = one(node, "id");
                let part = |name| attribute(id, name).unwrap_or("-").to_owned();
                [part("root"), part("extension"), part("nullFlavor")].join(" ")
            })
        })
    };
    assert_eq!(
        ids(Some(Id::unique("1.2.3"))),
        ["1.2.3 - -", "1.2.3 observation -", "1.2.3 reaction -"]
    );
    assert_eq!(
        ids(Some(Id::issued("1.2.3", "42"))),
        [
            "1.2.3 42 -",
            "1.2.3 42-observation -",
            "1.2.3 42-reaction -"
        ]
    );
    assert_eq!(ids(None), ["- - UNK", "- - UNK", "- - UNK"]);
}

#[test]
fn how_bad_a_reaction_could_get_is_written_in_the_standard_s_codes() {
    for (criticality, code) in [
        (Criticality::Low, "CRITL"),
        (Criticality::High, "CRITH"),
        (Criticality::UnableToAssess, "CRITU"),
    ] {
        let document = with_allergies(vec![Allergy {
            criticality: Some(criticality),
            ..allergy("Latex")
        }]);
        let xml = document.write(&[]);
        assert_eq!(read(&xml).unwrap().document, document);
        look(&xml, |root| {
            let inner = one(
                statements(root, "Allergies and Intolerances")[0],
                "entryRelationship/observation/entryRelationship",
            );
            assert_eq!(attribute(inner, "typeCode"), Some("SUBJ"));
            assert_eq!(attribute(inner, "inversionInd"), Some("true"));
            let value = one(inner, "observation/value");
            assert_eq!(attribute(value, "code"), Some(code));
            assert_eq!(
                attribute(value, "codeSystem"),
                Some("2.16.840.1.113883.5.1063")
            );
        });
    }
}

/// Documents from before the codes were right are still about, some of them ours.
#[test]
fn reads_the_criticality_earlier_versions_wrote() {
    let read = |template: &str, code: &str| {
        let entry = format!(
            r#"<entry><act><entryRelationship><observation><entryRelationship><observation><templateId root="{template}"/><value code="{code}"/></observation></entryRelationship></observation></entryRelationship></act></entry>"#
        );
        import("48765-2", &entry).document.allergies[0].criticality
    };
    let template = "2.16.840.1.113883.10.20.22.4.145";
    assert_eq!(read(template, "62482003"), Some(Criticality::Low));
    assert_eq!(read(template, "75540009"), Some(Criticality::High));
    assert_eq!(
        read(template, "260245000"),
        Some(Criticality::UnableToAssess)
    );
    assert_eq!(read(template, "CRITH"), Some(Criticality::High));
    assert_eq!(read(template, "nonsense"), None);
    assert_eq!(read("1.2.3", "CRITH"), None);
}

#[test]
fn every_reaction_is_kept() {
    let reaction = |inside: &str, denied: &str| {
        format!(
            r#"<entryRelationship typeCode="MFST"><observation{denied}><value{inside}</observation></entryRelationship>"#
        )
    };
    let read = |reactions: &[String]| {
        let entry = format!(
            "<entry><act><entryRelationship><observation>{}</observation></entryRelationship></act></entry>",
            reactions.concat()
        );
        import("48765-2", &entry).document.allergies[0]
            .reaction
            .clone()
    };
    let hives = reaction(r#" displayName="Hives"/>"#, "");
    let nausea = reaction("><originalText>Nausea</originalText></value>", "");
    for left_out in [r#" negationInd="true""#, r#" negationInd="1""#] {
        let not_so = reaction(r#" displayName="Rash"/>"#, left_out);
        assert_eq!(
            read(&[hives.clone(), nausea.clone(), not_so]),
            some("Hives, Nausea")
        );
    }
    assert_eq!(read(&[reaction("/>", "")]), None);
    assert_eq!(read(&[hives]), some("Hives"));
    assert_eq!(read(&[]), None);

    // One that was left blank on the chart is not one.
    let blank = with_allergies(vec![Allergy {
        reaction: some(""),
        ..allergy("Latex")
    }]);
    look(&blank.write(&[]), |root| {
        let observation = one(
            statements(root, "Allergies and Intolerances")[0],
            "entryRelationship/observation",
        );
        assert!(all(observation, "entryRelationship").is_empty());
    });
}

/// Putting a quantity where words belong gives a graph of nothing, and the reverse gives none at all.
#[test]
fn a_number_is_a_quantity_and_words_are_words() {
    let written = |value: Option<&str>, unit: Option<&str>| {
        let mut document = minimal();
        document.results[0].observations[0].value = value.map(str::to_owned);
        document.results[0].observations[0].unit = unit.map(str::to_owned);
        look(&document.write(&[]), |root| {
            let value = one(
                statements(root, "Results")[0],
                "component/observation/value",
            );
            let part = |name| attribute(value, name).unwrap_or("-").to_owned();
            [
                part("xsi:type"),
                part("value"),
                part("unit"),
                part("nullFlavor"),
                value.text().unwrap_or("-").to_owned(),
            ]
            .join("|")
        })
    };
    let quantity = |value: &str, unit: &str| written(Some(value), Some(unit));
    assert_eq!(quantity("6.2", "mmol/L"), "PQ|6.2|mmol/L|-|-");
    assert_eq!(quantity("-1", "Cel"), "PQ|-1|Cel|-|-");
    assert_eq!(quantity(" 7", "% "), "PQ|7|%|-|-");
    assert_eq!(quantity("<0.5", "mg/dL"), "ST|-|-|-|<0.5 mg/dL");
    assert_eq!(quantity("inf", "mg/dL"), "ST|-|-|-|inf mg/dL");
    assert_eq!(quantity("NaN", "mg/dL"), "ST|-|-|-|NaN mg/dL");
    // A unit has no spaces in it, so this is one only by name.
    assert_eq!(
        quantity("6", "per high power field"),
        "ST|-|-|-|6 per high power field"
    );
    assert_eq!(quantity("6", ""), "ST|-|-|-|6");
    assert_eq!(written(Some("6"), None), "ST|-|-|-|6");
    assert_eq!(written(Some("negative"), None), "ST|-|-|-|negative");
    // A unit without a number is not a result, and a blank one is not either.
    assert_eq!(written(None, Some("mg/dL")), "ST|-|-|UNK|-");
    assert_eq!(quantity("", "mg/dL"), "ST|-|-|UNK|-");
    assert_eq!(written(Some(" "), None), "ST|-|-|UNK|-");
    assert_eq!(written(None, None), "ST|-|-|UNK|-");
}

#[test]
fn a_result_is_read_in_whichever_form_it_came() {
    let read = |inside: &str| {
        let entry = format!(
            "<entry><organizer><component><observation>{inside}</observation></component></organizer></entry>"
        );
        import("30954-2", &entry).document.results[0].observations[0].clone()
    };
    let value = |inside: &str| {
        let observation = read(inside);
        (observation.value, observation.unit)
    };
    assert_eq!(
        value(r#"<value value="6.2" unit="mmol/L"/>"#),
        (some("6.2"), some("mmol/L"))
    );
    assert_eq!(value("<value>negative</value>"), (some("negative"), None));
    assert_eq!(
        value(r#"<value code="X" displayName="Detected"/>"#),
        (some("Detected"), None)
    );
    assert_eq!(value(r#"<value nullFlavor="UNK"/>"#), (None, None));
    assert_eq!(value(""), (None, None));

    let range = |inside: &str| {
        read(&format!(
            "<referenceRange><observationRange>{inside}</observationRange></referenceRange>"
        ))
        .reference_range
    };
    assert_eq!(
        range("<text>3.9 - 5.5</text><value>other</value>"),
        some("3.9 - 5.5")
    );
    assert_eq!(range("<value>3.9 - 5.5</value>"), some("3.9 - 5.5"));
    assert_eq!(range(""), None);

    let flagged = read(r#"<interpretationCode code="H"/><effectiveTime value="20260701"/>"#);
    assert_eq!(flagged.interpretation, some("H"));
    assert_eq!(flagged.effective_at, at("2026-07-01"));
}

#[test]
fn a_measurement_says_when_what_was_normal_and_how_it_stands() {
    look(&sample().write(&[]), |root| {
        let panel = statements(root, "Results")[0];
        assert_eq!(span(panel), "20260701100000+0000..20260701100000+0000");
        let measured = all(panel, "component/observation");
        let [glucose, ketones] = measured.as_slice() else {
            panic!("{} measurements", measured.len());
        };
        let time = one(*glucose, "effectiveTime");
        assert_eq!(attribute(time, "value"), Some("20260701100000+0000"));
        let flag = one(*glucose, "interpretationCode");
        assert_eq!(attribute(flag, "code"), Some("H"));
        assert_eq!(
            attribute(flag, "codeSystem"),
            Some("2.16.840.1.113883.5.83")
        );
        let range = one(*glucose, "referenceRange/observationRange");
        assert_eq!(one(range, "text").text(), Some("3.9 - 5.5 mmol/L"));
        assert_eq!(one(range, "value").text(), Some("3.9 - 5.5 mmol/L"));
        assert_eq!(attribute(one(range, "value"), "xsi:type"), Some("ST"));

        assert!(all(*ketones, "interpretationCode").is_empty());
        assert!(all(*ketones, "referenceRange").is_empty());
    });

    // Blank on the chart, so not in the document.
    let mut document = sample();
    document.results[0].observations[0].interpretation = some("");
    document.results[0].observations[0].reference_range = some("");
    look(&document.write(&[]), |root| {
        let glucose = all(statements(root, "Results")[0], "component/observation")[0];
        assert!(all(glucose, "interpretationCode").is_empty());
        assert!(all(glucose, "referenceRange").is_empty());
    });
}

/// A panel used to be one row, and the ranges of its measurements were in that row and in no entry.
#[test]
fn reads_the_ranges_earlier_versions_wrote() {
    let read = |cell: &str, measurements: &[&str]| {
        let entry = format!(
            r##"<text><table><thead><tr><th>Panel</th><th>Reference range</th></tr></thead><tbody><tr ID="result-1"><td>Metabolic panel</td><td>{cell}</td></tr></tbody></table></text><entry><organizer><text><reference value="#result-1"/></text>{}</organizer></entry>"##,
            measurements.concat()
        );
        let panels = import("30954-2", &entry).document.results;
        let ranges = panels[0].observations.iter();
        ranges
            .map(|one| one.reference_range.clone().unwrap_or("-".into()))
            .collect::<Vec<_>>()
    };
    let one = "<component><observation/></component>";
    let denied = r#"<component><observation negationInd="true"/></component>"#;
    let own = "<component><observation><referenceRange><observationRange><text>1 - 2</text></observationRange></referenceRange></observation></component>";
    let cell = "3.9 - 5.5 mmol/L; ; &lt; 7";
    assert_eq!(read(cell, &[one; 3]), ["3.9 - 5.5 mmol/L", "-", "< 7"]);
    assert_eq!(
        read(cell, &[one, own, own]),
        ["3.9 - 5.5 mmol/L", "1 - 2", "1 - 2"]
    );
    assert_eq!(read(cell, &[denied, one, one]), ["-", "< 7"]);
    assert_eq!(read("; ;", &[one; 3]), ["-"; 3]);
    assert_eq!(read("—", &[one]), ["-"]);
    // The semicolon is part of the range when there is only one, and of one of them when there are more
    // than there are measurements. Whose that is, nobody can say.
    let men_and_women = "Men: 13 - 17; women: 12 - 15";
    assert_eq!(read(men_and_women, &[one]), [men_and_women]);
    assert_eq!(read(cell, &[one; 2]), ["-"; 2]);
    assert_eq!(read(cell, &[one; 4]), ["-"; 4]);
}

/// One arrives now and then. The standard has no place for it, so it goes out as a row to read and not as
/// an entry that would have the whole document turned away.
#[test]
fn a_panel_may_have_no_measurements() {
    let import = import(
        "30954-2",
        r#"<entry><organizer><id root="1.2"/></organizer></entry>"#,
    );
    let panel = Panel {
        id: Some(Id::unique("1.2")),
        panel: CodedValue::named("Unknown panel"),
        effective_at: None,
        observations: Vec::<Observation>::new(),
    };
    assert_eq!(import.document.results, std::slice::from_ref(&panel));

    let mut document = sample();
    document.results.insert(0, panel.clone());
    document.vitals = vec![panel];
    look(&document.write(&[]), |root| {
        assert_eq!(statements(root, "Results").len(), 1);
        assert!(statements(root, "Vital Signs").is_empty());
        for (title, coded) in [("Results", None), ("Vital Signs", Some("NI"))] {
            let section = section_called(root, title);
            assert_eq!(attribute(section, "nullFlavor"), coded);
            let row = all(section, "text/table/tbody/tr")[0];
            assert_eq!(all(row, "td")[0].text(), Some("Unknown panel"));
        }
        // Each measurement still points at its own row, which is one further down.
        let glucose = "component/observation/text/reference";
        let reference = all(statements(root, "Results")[0], glucose)[0];
        assert_eq!(attribute(reference, "value"), Some("#result-2"));
    });
}

/// The mood is all the difference between having done something and meaning to. In the other one the next
/// clinician would read that the colonoscopy has taken place.
#[test]
fn a_plan_is_an_intent() {
    look(&sample().write(&[]), |root| {
        let planned = statements(root, "Plan of Treatment")[0];
        assert_eq!(attribute(planned, "moodCode"), Some("INT"));
        let given = statements(root, "Immunizations")[0];
        assert_eq!(attribute(given, "moodCode"), Some("EVN"));
        assert_eq!(attribute(given, "negationInd"), Some("false"));
    });
}

#[test]
fn a_time_is_read_as_a_moment_or_from_the_start_of_a_span() {
    let started = |time: &str| {
        let entry = format!("<entry><encounter>{time}</encounter></entry>");
        let visit = import("46240-8", &entry).document.encounters.remove(0);
        (visit.started_at, visit.ended_at)
    };
    let (start, end) = (at("2026-08-14T09:00:00Z"), at("2026-08-14T09:20:00Z"));
    assert_eq!(
        started(r#"<effectiveTime value="20260814090000+0000"/>"#),
        (start, None)
    );
    assert_eq!(
        started(
            r#"<effectiveTime><low value="20260814110000+0200"/><high value="20260814092000Z"/></effectiveTime>"#
        ),
        (start, end)
    );
    assert_eq!(
        started(r#"<effectiveTime><low nullFlavor="UNK"/></effectiveTime>"#),
        (None, None)
    );
    assert_eq!(started(""), (None, None));

    // The same for a panel, a dose, a plan and a question about how somebody lives.
    let low = r#"<effectiveTime><low value="20260814090000+0000"/></effectiveTime>"#;
    let first = |code, statement: &str| {
        let entry = format!("<entry><{statement}>{low}</{statement}></entry>");
        import(code, &entry).document
    };
    assert_eq!(first("30954-2", "organizer").results[0].effective_at, start);
    assert_eq!(first("8716-3", "organizer").vitals[0].effective_at, start);
    let dose = first("11369-6", "substanceAdministration");
    assert_eq!(dose.immunisations[0].administered_at, start);
    assert_eq!(first("18776-5", "act").plan[0].scheduled_for, start);
    let asked = first("29762-2", "observation");
    assert_eq!(asked.social_history[0].effective_at, start);
}

/// The day somebody wrote down, whatever the clock said in another time zone.
#[test]
fn a_day_on_the_chart_is_the_day_it_was_there() {
    let entry = r#"<entry><substanceAdministration><effectiveTime><low value="20260201233000-0500"/><high value="20260211003000+0530"/></effectiveTime></substanceAdministration></entry>"#;
    let taken = import("10160-0", entry).document.medications.remove(0);
    assert_eq!(
        (taken.start, taken.end),
        (day("2026-02-01"), day("2026-02-11"))
    );

    let entry = r#"<entry><substanceAdministration><effectiveTime value="20260201"/></substanceAdministration></entry>"#;
    let taken = import("10160-0", entry).document.medications.remove(0);
    assert_eq!((taken.start, taken.end), (day("2026-02-01"), None));
}

/// Many write that a medicine is taken because it was when it was prescribed, and leave it at that. The
/// day it ended says that it is not taken any more, as far as that day and the one of the document are
/// known.
#[test]
fn a_medicine_that_has_ended_is_not_one_that_is_taken() {
    let taken = |written: &str, status: &str, high: &str| {
        let entry = format!(
            r#"<entry><substanceAdministration><statusCode code="{status}"/><effectiveTime><low value="2023"/><high {high}/></effectiveTime></substanceAdministration></entry>"#
        );
        let document = document_with(&section("10160-0", &entry));
        let id = r#"<id root="1.2.3"/>"#;
        let written = format!(r#"{id}<effectiveTime value="{written}"/>"#);
        let import = read(&document.replace(id, &written)).unwrap();
        import.document.medications[0].status
    };
    let today = "20260814093000+0000";
    for (written, end, expected) in [
        (today, "20240110", Status::Completed),
        (today, "20260813235900+0000", Status::Completed),
        (today, "202607", Status::Completed),
        (today, "2025", Status::Completed),
        ("2026", "202512", Status::Completed),
        // It is taken on its last day, and until an end that is still to come.
        (today, "20260814", Status::Active),
        (today, "20260815", Status::Active),
        (today, "2027", Status::Active),
        // Some day in the month or the year that is not over yet.
        (today, "202608", Status::Active),
        (today, "2026", Status::Active),
        ("2026", "20260110", Status::Active),
        // Nobody knows how old the document is.
        ("", "20240110", Status::Active),
    ] {
        let high = format!(r#"value="{end}""#);
        assert_eq!(taken(written, "active", &high), expected, "{end}");
        assert_eq!(taken(written, "", &high), expected, "{end}");
        for status in [Status::Suspended, Status::Aborted, Status::Completed] {
            let word = format!("{status:?}").to_lowercase();
            assert_eq!(taken(written, &word, &high), status, "{end}");
        }
    }
    assert_eq!(
        taken(today, "active", r#"nullFlavor="UNK""#),
        Status::Active
    );
}

/// How often a medicine is taken goes in the same element as from when until when, and in some documents it
/// comes first.
#[test]
fn how_often_a_medicine_is_taken_does_not_hide_when_it_ended() {
    let twice_a_day = r#"<effectiveTime><period value="12" unit="h"/></effectiveTime>"#;
    let at_breakfast = r#"<effectiveTime><event code="ACM"/></effectiveTime>"#;
    let (first, last) = (r#"<low value="20230101"/>"#, r#"<high value="20240110"/>"#);
    for (span, start, end) in [
        ([first, last], day("2023-01-01"), day("2024-01-10")),
        (
            [r#"<low nullFlavor="UNK"/>"#, last],
            None,
            day("2024-01-10"),
        ),
        (
            [first, r#"<high nullFlavor="UNK"/>"#],
            day("2023-01-01"),
            None,
        ),
    ] {
        let span = format!("<effectiveTime>{}</effectiveTime>", span.concat());
        for times in [
            [&span, twice_a_day],
            [twice_a_day, &span],
            [at_breakfast, &span],
        ] {
            let times = times.concat();
            let entry = format!(
                "<entry><substanceAdministration>{times}</substanceAdministration></entry>"
            );
            let medicine = &import("10160-0", &entry).document.medications[0];
            assert_eq!((medicine.start, medicine.end), (start, end), "{times}");
        }
    }
}

#[test]
fn a_visit_is_where_it_says_it_was() {
    let read = |participants: &str| {
        let entry = format!("<entry><encounter>{participants}</encounter></entry>");
        import("46240-8", &entry).document.encounters[0]
            .facility
            .clone()
    };
    let there = |how: &str, name: &str| {
        format!(
            r#"<participant typeCode="{how}"><participantRole><playingEntity><name>{name}</name></playingEntity></participantRole></participant>"#
        )
    };
    assert_eq!(
        read(&there("LOC", "Example Clinic")),
        some("Example Clinic")
    );
    // The device that was used is not where it was.
    assert_eq!(read(&there("DEV", "Scanner")), None);
    let both = [there("DEV", "Scanner"), there("LOC", "Example Clinic")].concat();
    assert_eq!(read(&both), some("Example Clinic"));

    let mut document = sample();
    document.encounters[0].facility = some("");
    look(&document.write(&[]), |root| {
        assert!(all(statements(root, "Encounters")[0], "participant").is_empty());
    });
}

#[test]
fn a_dose_without_a_lot_has_no_lot() {
    let mut document = sample();
    document.immunisations[0].lot_number = some("");
    look(&document.write(&[]), |root| {
        let material = one(
            statements(root, "Immunizations")[0],
            "consumable/manufacturedProduct/manufacturedMaterial",
        );
        assert!(all(material, "lotNumberText").is_empty());
    });
}

/// A status that is missing or that nobody has heard of is taken for the usual one: a dose on the chart
/// was given, and anything else is still going on.
#[test]
fn a_status_it_does_not_know_is_the_usual_one() {
    let status = |code: &str, statement: &str, status: &str| {
        let entry = format!("<entry><{statement}>{status}</{statement}></entry>");
        let document = import(code, &entry).document;
        [
            document.allergies.first().map(|one| one.status),
            document.medications.first().map(|one| one.status),
            document.problems.first().map(|one| one.status),
            document.immunisations.first().map(|one| one.status),
            document.plan.first().map(|one| one.status),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
    };
    let administration = "substanceAdministration";
    for (code, statement, usual) in [
        ("48765-2", "act", Status::Active),
        ("10160-0", administration, Status::Active),
        ("11450-4", "act", Status::Active),
        ("11369-6", administration, Status::Completed),
        ("18776-5", "act", Status::Active),
    ] {
        assert_eq!(status(code, statement, ""), [usual]);
        assert_eq!(status(code, statement, "<statusCode/>"), [usual]);
        assert_eq!(
            status(code, statement, r#"<statusCode code="new"/>"#),
            [usual]
        );
        for (word, known) in [
            ("active", Status::Active),
            ("completed", Status::Completed),
            ("aborted", Status::Aborted),
            ("suspended", Status::Suspended),
            // The standard has a word of its own for what was put aside before it had begun.
            ("held", Status::Suspended),
        ] {
            let given = format!(r#"<statusCode code="{word}"/>"#);
            assert_eq!(status(code, statement, &given), [known]);
        }
    }
}

/// Text that is not there is marked, not written as nothing.
#[test]
fn a_name_nobody_recorded_is_marked_unknown() {
    look(&Document::default().write(&[]), |root| {
        let name = one(root, "recordTarget/patientRole/patient/name");
        for part in [one(root, "title"), one(name, "given"), one(name, "family")] {
            assert_eq!(attribute(part, "nullFlavor"), Some("UNK"));
            assert_eq!(part.text(), None);
        }
    });
    let nobody = read(&Document::default().write(&[])).unwrap().document;
    assert_eq!(nobody, Document::default());
    assert_eq!(
        uuid(1),
        Some(Id::unique("00000000-0000-4000-8000-000000000001"))
    );
}
