//! Three charts to write, and shorthand for looking into what came of them.
//!
//! The people and the numbers are invented. The values are awkward rather than tidy: an allergy without
//! a code, a medicine still being taken, a result in words next to one in numbers, a visit that has not
//! ended. Each of those is a branch somewhere in the codec.

use openrunic_ccda::{
    Address, Allergy, Author, CPT, CVX, CodeSystem, CodedValue, Confidentiality, Criticality,
    Document, Encounter, Gender, ICD_10_CM, Id, Immunisation, Import, LOINC, Medication,
    Observation, Organisation, Panel, Patient, Period, PlannedActivity, Problem, RXNORM, SNOMED_CT,
    SocialObservation, Status, Timestamp, read,
};
use roxmltree::Node;

/// The namespace of `xsi:type`.
pub const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

pub fn some(text: &str) -> Option<String> {
    Some(text.to_owned())
}

/// A UUID that ends in a number.
pub fn uuid(number: u32) -> Option<Id> {
    Some(Id::unique(format!("00000000-0000-4000-8000-{number:012}")))
}

pub fn day<T: std::str::FromStr<Err: std::fmt::Debug>>(value: &str) -> Option<T> {
    Some(value.parse().unwrap())
}

pub fn at(value: &str) -> Option<Timestamp> {
    // A time with an offset can be read as a day too, so the length has to tell.
    Some(if value.len() == "2026-08-14".len() {
        Timestamp::Date(value.parse().unwrap())
    } else {
        Timestamp::Instant(value.parse().unwrap())
    })
}

fn coded(code: &str, system: CodeSystem, display: &str) -> CodedValue {
    CodedValue::coded(code, system.oid, display)
}

/// A chart with something in every section.
pub fn sample() -> Document {
    Document {
        id: uuid(1),
        title: "Continuity of Care Document".into(),
        effective_at: at("2026-08-14T09:30:00Z"),
        confidentiality: Some(Confidentiality::Normal),
        patient: Patient {
            id: uuid(2),
            mrn: Some(Id::issued(
                "00000000-0000-4000-8000-000000000003",
                "OR-100482",
            )),
            given_name: "Testina".into(),
            family_name: "Patientsson".into(),
            birth_date: day("1994-03-02"),
            gender: Gender::Female,
            language: some("es"),
            address: Some(Address {
                line1: some("1 Example Street"),
                line2: some("Apartment 2"),
                city: some("Testville"),
                state: some("CA"),
                postal_code: some("90001"),
                country: some("US"),
            }),
            phone: some("+15550100"),
            email: some("testina@example.invalid"),
        },
        custodian: Organisation {
            id: uuid(3),
            name: "Example Family Practice".into(),
            phone: some("+15550111"),
            address: Some(Address {
                line1: some("2 Example Street"),
                city: some("Testville"),
                state: some("CA"),
                postal_code: some("90001"),
                ..Address::default()
            }),
        },
        author: Author {
            id: uuid(4),
            given_name: "Sam".into(),
            family_name: "Clinician".into(),
            npi: some("1234567893"),
        },
        covering_period: Some(Period {
            start: at("2026-01-01T00:00:00Z").unwrap(),
            end: at("2026-08-14T00:00:00Z"),
        }),
        allergies: vec![
            Allergy {
                id: uuid(10),
                substance: coded("7980", RXNORM, "Penicillin"),
                reaction: some("Anaphylaxis"),
                criticality: Some(Criticality::High),
                status: Status::Active,
                onset: day("2019-05-04"),
            },
            // The practice recorded a name and nothing else, as with most allergies on a real chart.
            Allergy {
                id: uuid(11),
                ..allergy("Shellfish")
            },
            Allergy {
                id: uuid(12),
                criticality: Some(Criticality::Low),
                status: Status::Completed,
                ..allergy("Cow's milk")
            },
        ],
        medications: vec![
            Medication {
                id: uuid(20),
                medication: coded("860975", RXNORM, "Metformin 500 mg oral tablet"),
                sig: some("One tablet twice daily with food"),
                status: Status::Active,
                start: day("2025-11-02"),
                end: None,
            },
            Medication {
                id: uuid(21),
                medication: CodedValue::named("Amoxicillin 500 mg"),
                sig: None,
                status: Status::Completed,
                start: day("2026-02-01"),
                end: day("2026-02-11"),
            },
        ],
        problems: vec![
            Problem {
                id: uuid(30),
                problem: coded(
                    "E11.9",
                    ICD_10_CM,
                    "Type 2 diabetes mellitus without complications",
                ),
                status: Status::Active,
                onset: day("2023-06-01"),
                resolved: None,
            },
            Problem {
                id: uuid(31),
                problem: CodedValue::named("Sprained ankle"),
                status: Status::Completed,
                onset: day("2024-02-01"),
                resolved: day("2024-03-15"),
            },
        ],
        results: vec![Panel {
            id: uuid(40),
            panel: coded("24323-8", LOINC, "Comprehensive metabolic panel"),
            effective_at: at("2026-07-01T10:00:00Z"),
            observations: vec![
                Observation {
                    id: uuid(41),
                    code: coded("2345-7", LOINC, "Glucose"),
                    value: some("6.2"),
                    unit: some("mmol/L"),
                    effective_at: at("2026-07-01T10:00:00Z"),
                    interpretation: some("H"),
                    reference_range: some("3.9 - 5.5 mmol/L"),
                },
                Observation {
                    id: uuid(42),
                    code: coded("5811-5", LOINC, "Ketones"),
                    value: some("negative"),
                    unit: None,
                    effective_at: at("2026-07-01T10:00:00Z"),
                    interpretation: None,
                    reference_range: None,
                },
            ],
        }],
        vitals: vec![Panel {
            id: uuid(50),
            panel: coded("46680005", SNOMED_CT, "Vital signs"),
            effective_at: at("2026-08-14T09:00:00Z"),
            observations: vec![Observation {
                id: uuid(51),
                code: coded("8480-6", LOINC, "Systolic blood pressure"),
                value: some("128"),
                unit: some("mm[Hg]"),
                effective_at: at("2026-08-14T09:00:00Z"),
                interpretation: None,
                reference_range: None,
            }],
        }],
        immunisations: vec![Immunisation {
            id: uuid(60),
            vaccine: coded("150", CVX, "Influenza, injectable"),
            administered_at: at("2025-10-12T00:00:00Z"),
            status: Status::Completed,
            lot_number: some("LOT-000A"),
        }],
        encounters: vec![Encounter {
            id: uuid(70),
            kind: coded("99213", CPT, "Office visit"),
            started_at: at("2026-08-14T09:00:00Z"),
            ended_at: None,
            facility: some("Example Family Practice"),
        }],
        plan: vec![PlannedActivity {
            id: uuid(80),
            activity: coded("73761001", SNOMED_CT, "Colonoscopy"),
            scheduled_for: at("2026-11-02T00:00:00Z"),
            status: Status::Active,
        }],
        social_history: vec![SocialObservation {
            id: uuid(90),
            observation: coded("72166-2", LOINC, "Tobacco smoking status"),
            value: coded("266919005", SNOMED_CT, "Never smoked tobacco"),
            effective_at: at("2026-08-14T09:00:00Z"),
        }],
    }
}

/// The same person and practice, and nothing recorded.
pub fn empty() -> Document {
    let sample = sample();
    Document {
        id: sample.id,
        title: sample.title,
        effective_at: sample.effective_at,
        confidentiality: sample.confidentiality,
        patient: sample.patient,
        custodian: sample.custodian,
        author: sample.author,
        covering_period: sample.covering_period,
        ..Document::default()
    }
}

/// A chart with nothing filled in that can be left out, which is most of what a small clinic holds.
pub fn minimal() -> Document {
    let measured = |panel, what: &str, value, unit| {
        vec![Panel {
            id: None,
            panel,
            effective_at: None,
            observations: vec![Observation {
                id: None,
                code: CodedValue::named(what),
                value,
                unit,
                effective_at: None,
                interpretation: None,
                reference_range: None,
            }],
        }]
    };
    Document {
        title: "Continuity of Care Document".into(),
        patient: Patient {
            given_name: "Placeholder".into(),
            family_name: "Nullsson".into(),
            ..Patient::default()
        },
        custodian: Organisation {
            name: "Example Clinic".into(),
            ..Organisation::default()
        },
        author: Author {
            given_name: "Ash".into(),
            family_name: "Nurse".into(),
            ..Author::default()
        },
        allergies: vec![allergy("Latex")],
        medications: vec![medication("Aspirin")],
        problems: vec![problem("Back pain")],
        results: measured(CodedValue::named("Urinalysis"), "Protein", None, None),
        vitals: measured(
            coded("46680005", SNOMED_CT, "Vital signs"),
            "Pulse",
            some("72"),
            some("/min"),
        ),
        immunisations: vec![Immunisation {
            id: None,
            vaccine: CodedValue::named("Tetanus"),
            administered_at: None,
            status: Status::Completed,
            lot_number: None,
        }],
        encounters: vec![Encounter {
            id: None,
            kind: CodedValue::named("Visit"),
            started_at: None,
            ended_at: None,
            facility: None,
        }],
        plan: vec![PlannedActivity {
            id: None,
            activity: CodedValue::named("Follow up"),
            scheduled_for: None,
            status: Status::Active,
        }],
        social_history: vec![SocialObservation {
            id: None,
            observation: CodedValue::named("Alcohol use"),
            value: CodedValue::named("None"),
            effective_at: None,
        }],
        ..Document::default()
    }
}

pub fn allergy(substance: &str) -> Allergy {
    Allergy {
        id: None,
        substance: CodedValue::named(substance),
        reaction: None,
        criticality: None,
        status: Status::Active,
        onset: None,
    }
}

pub fn medication(name: &str) -> Medication {
    Medication {
        id: None,
        medication: CodedValue::named(name),
        sig: None,
        status: Status::Active,
        start: None,
        end: None,
    }
}

pub fn problem(name: &str) -> Problem {
    Problem {
        id: None,
        problem: CodedValue::named(name),
        status: Status::Active,
        onset: None,
        resolved: None,
    }
}

/// The smallest document there is around these sections.
pub fn document_with(sections: &str) -> String {
    format!(
        r#"<ClinicalDocument xmlns="urn:hl7-org:v3" xmlns:xsi="{XSI}"><id root="1.2.3"/><component><structuredBody>{sections}</structuredBody></component></ClinicalDocument>"#
    )
}

/// A section known by its LOINC code.
pub fn section(code: &str, inside: &str) -> String {
    format!(r#"<component><section><code code="{code}"/>{inside}</section></component>"#)
}

/// What is read from a document with one section.
pub fn import(code: &str, inside: &str) -> Import {
    read(&document_with(&section(code, inside))).unwrap()
}

/// Looks at what was written.
pub fn look<T>(written: &str, look: impl FnOnce(Node<'_, '_>) -> T) -> T {
    let xml = roxmltree::Document::parse(written).unwrap();
    look(xml.root_element())
}

/// The elements at the end of a path of names.
pub fn all<'a, 'i>(node: Node<'a, 'i>, path: &str) -> Vec<Node<'a, 'i>> {
    path.split('/').fold(vec![node], |nodes, name| {
        nodes
            .iter()
            .flat_map(Node::children)
            .filter(|child| child.tag_name().name() == name)
            .collect()
    })
}

/// The only element at the end of a path of names.
pub fn one<'a, 'i>(node: Node<'a, 'i>, path: &str) -> Node<'a, 'i> {
    match all(node, path).as_slice() {
        [found] => *found,
        found => panic!("{} elements at {path}", found.len()),
    }
}

/// An attribute, by the name it is written with.
pub fn attribute<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    match name.strip_prefix("xsi:") {
        Some(name) => node.attribute((XSI, name)),
        None => node.attribute(name),
    }
}

/// The statements in the entries of a section, which is found by its title.
pub fn statements<'a, 'i>(root: Node<'a, 'i>, title: &str) -> Vec<Node<'a, 'i>> {
    all(section_called(root, title), "entry")
        .iter()
        .filter_map(Node::first_element_child)
        .collect()
}

pub fn section_called<'a, 'i>(root: Node<'a, 'i>, title: &str) -> Node<'a, 'i> {
    all(root, "component/structuredBody/component/section")
        .into_iter()
        .find(|section| one(*section, "title").text() == Some(title))
        .unwrap()
}
