//! Which codes a value set takes, and which definitions are taken at all.

use openrunic_schema::read;
use openrunic_terminology::{Concept, ValueSet};
use serde_json::{Value, json};

use crate::support::{PROBLEMS, PROCEDURES, children_of, listed, problem, rule};

fn elbow() -> Concept {
    problem("PB-110", "Aching left elbow", "2026-01", Some("PB-100"))
}

fn issues(definition: Value) -> Vec<String> {
    let refused = read::<ValueSet>(definition).unwrap_err();
    refused.iter().map(ToString::to_string).collect()
}

#[test]
fn a_definition_is_read_as_a_settings_screen_writes_it() {
    let read = read::<ValueSet>(json!({
        "url": "http://example.invalid/vs/intake-problems",
        "name": "Intake problems",
        "description": "Offered on the intake form",
        "include": [{ "system": PROBLEMS, "parentCode": "PB-100", "version": "" }],
        "exclude": [{ "system": PROBLEMS, "codes": ["PB-111"] }],
        "includeRetired": false,
    }))
    .unwrap();
    assert_eq!(read.include[0].parent_code.as_deref(), Some("PB-100"));
    assert_eq!(read.exclude, [listed(PROBLEMS, &["PB-111"])]);
    assert!(!read.include_retired);

    let least = json!({ "url": "x", "include": [{ "system": "y" }] });
    assert_eq!(
        openrunic_schema::read::<ValueSet>(least).unwrap(),
        ValueSet {
            url: "x".to_owned(),
            include: vec![rule("y")],
            ..ValueSet::default()
        }
    );
}

#[test]
fn a_definition_that_would_mean_something_else_is_refused() {
    assert_eq!(
        issues(json!({ "url": "x", "include": [] })),
        ["include: Too small: expected array to have >=1 items"]
    );
    assert_eq!(
        issues(json!({ "url": "x", "include": [{ "system": "y", "parentcode": "PB-100" }] })),
        ["include.0: Unrecognized key: \"parentcode\""]
    );
    assert_eq!(
        issues(json!({ "url": "", "include": [{ "system": "", "codes": [""] }] })),
        [
            "url: Too small: expected string to have >=1 characters",
            "include.0.system: Too small: expected string to have >=1 characters",
            "include.0.codes.0: Too small: expected string to have >=1 characters",
        ]
    );
    assert_eq!(
        issues(json!("not an object at all")),
        ["Invalid input: expected object, received string"]
    );
}

#[test]
fn a_rule_narrows_with_every_field_it_names() {
    assert!(rule(PROBLEMS).selects(&elbow()));
    assert!(!rule(PROCEDURES).selects(&elbow()));
    assert!(listed(PROBLEMS, &["PB-1", "PB-110"]).selects(&elbow()));
    assert!(!listed(PROBLEMS, &["PB-111"]).selects(&elbow()));
    assert!(children_of("PB-100").selects(&elbow()));
    assert!(!children_of("PB-200").selects(&elbow()));
    assert!(!children_of("PB-100").selects(&problem("PB-100", "Aching elbow", "2026-01", None)));

    let mut release = rule(PROBLEMS);
    release.version = Some("2026-01".to_owned());
    assert!(release.selects(&elbow()));
    release.version = Some("2025-01".to_owned());
    assert!(!release.selects(&elbow()));

    let retired = Concept {
        is_active: false,
        ..elbow()
    };
    assert!(rule(PROBLEMS).selects(&retired));
}

#[test]
fn a_code_is_in_when_included_and_not_excluded() {
    let mut set = ValueSet {
        include: vec![rule(PROCEDURES)],
        ..ValueSet::default()
    };
    assert!(!set.contains(&elbow()));
    set.include.push(rule(PROBLEMS));
    assert!(set.contains(&elbow()));
    set.exclude = vec![listed(PROBLEMS, &["PB-111"])];
    assert!(set.contains(&elbow()));
    set.exclude.push(listed(PROBLEMS, &["PB-110"]));
    assert!(!set.contains(&elbow()));
}
