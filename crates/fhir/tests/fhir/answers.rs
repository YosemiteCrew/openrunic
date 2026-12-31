use openrunic_fhir::{
    FHIR_VERSION, Issue, IssueCode, Severity, kind_of, operation_outcome, searchset, tables_of,
};
use serde_json::{Value, json};

use crate::support::{ANOTHER_ROW, ROW};

fn an_issue() -> Issue {
    Issue {
        severity: Severity::Warning,
        code: IssueCode::Incomplete,
        diagnostics: "One of these cannot be shown.".to_owned(),
        expression: Vec::new(),
    }
}

fn found(kind: &str, id: &str) -> Value {
    json!({ "resourceType": kind, "id": id })
}

#[test]
fn a_page_says_what_was_found_and_where_the_next_one_is() {
    let links = [
        (
            "self",
            "https://ehr.example.org/fhir/Patient?_offset=0".to_owned(),
        ),
        (
            "next",
            "https://ehr.example.org/fhir/Patient?_offset=2".to_owned(),
        ),
    ];

    assert_eq!(
        searchset(
            "https://ehr.example.org/fhir/",
            5,
            &links,
            vec![found("Patient", ROW), found("Patient", ANOTHER_ROW)],
            &[]
        ),
        json!({
            "resourceType": "Bundle",
            "type": "searchset",
            "total": 5,
            "link": [
                { "relation": "self", "url": "https://ehr.example.org/fhir/Patient?_offset=0" },
                { "relation": "next", "url": "https://ehr.example.org/fhir/Patient?_offset=2" },
            ],
            "entry": [
                {
                    "fullUrl": format!("https://ehr.example.org/fhir/Patient/{ROW}"),
                    "resource": found("Patient", ROW),
                    "search": { "mode": "match" },
                },
                {
                    "fullUrl": format!("https://ehr.example.org/fhir/Patient/{ANOTHER_ROW}"),
                    "resource": found("Patient", ANOTHER_ROW),
                    "search": { "mode": "match" },
                },
            ],
        })
    );
}

#[test]
fn a_page_with_nothing_on_it_says_that_nothing_was_found() {
    assert_eq!(
        searchset("https://ehr.example.org/fhir", 0, &[], Vec::new(), &[]),
        json!({ "resourceType": "Bundle", "type": "searchset", "total": 0 })
    );
}

#[test]
fn what_has_no_id_has_no_address() {
    let somebody = json!({ "resourceType": "Patient" });
    let found = vec![somebody.clone()];

    assert_eq!(
        searchset("https://ehr.example.org/fhir", 1, &[], found, &[])["entry"],
        json!([{ "resource": somebody, "search": { "mode": "match" } }])
    );
}

#[test]
fn what_cannot_be_shown_is_said_after_what_can() {
    let page = searchset(
        "https://ehr.example.org/fhir",
        2,
        &[],
        vec![found("Claim", ROW)],
        &[an_issue()],
    );

    // Both were found, and that is what the total counts.
    assert_eq!(page["total"], 2);
    assert_eq!(page["entry"][0]["search"]["mode"], "match");
    assert_eq!(
        page["entry"][1],
        json!({
            "resource": {
                "resourceType": "OperationOutcome",
                "issue": [{
                    "severity": "warning",
                    "code": "incomplete",
                    "diagnostics": "One of these cannot be shown.",
                }],
            },
            "search": { "mode": "outcome" },
        })
    );
}

#[test]
fn an_outcome_names_what_it_is_about() {
    let issue = Issue {
        severity: Severity::Error,
        code: IssueCode::Invariant,
        diagnostics: "A birth date is needed.".to_owned(),
        expression: vec!["birthDate".to_owned()],
    };

    assert_eq!(
        operation_outcome(&[issue]),
        json!({
            "resourceType": "OperationOutcome",
            "issue": [{
                "severity": "error",
                "code": "invariant",
                "diagnostics": "A birth date is needed.",
                "expression": ["birthDate"],
            }],
        })
    );
}

#[test]
fn an_outcome_without_an_issue_says_that_nobody_knows_more() {
    assert_eq!(
        operation_outcome(&[]),
        json!({
            "resourceType": "OperationOutcome",
            "issue": [{
                "severity": "error",
                "code": "processing",
                "diagnostics": "Unspecified processing error.",
            }],
        })
    );
}

#[test]
fn every_severity_and_kind_of_issue_is_one_that_fhir_has() {
    for (severity, code) in [
        (Severity::Error, "error"),
        (Severity::Warning, "warning"),
        (Severity::Information, "information"),
    ] {
        assert_eq!(json!(severity), code);
    }
    for (issue, code) in [
        (IssueCode::Invalid, "invalid"),
        (IssueCode::Required, "required"),
        (IssueCode::Invariant, "invariant"),
        (IssueCode::Login, "login"),
        (IssueCode::Forbidden, "forbidden"),
        (IssueCode::NotFound, "not-found"),
        (IssueCode::Duplicate, "duplicate"),
        (IssueCode::BusinessRule, "business-rule"),
        (IssueCode::NotSupported, "not-supported"),
        (IssueCode::TooCostly, "too-costly"),
        (IssueCode::Incomplete, "incomplete"),
        (IssueCode::Transient, "transient"),
        (IssueCode::Exception, "exception"),
        (IssueCode::Processing, "processing"),
        (IssueCode::Informational, "informational"),
    ] {
        assert_eq!(json!(issue), code);
    }
}

#[test]
fn a_table_goes_by_the_name_that_fhir_has_for_it() {
    assert_eq!(kind_of("User"), Some("Practitioner"));
    assert_eq!(kind_of("Patient"), Some("Patient"));
    assert_eq!(kind_of("MessageThread"), None);
}

#[test]
fn one_kind_of_resource_can_be_kept_in_two_tables() {
    assert_eq!(
        tables_of("Observation").collect::<Vec<_>>(),
        ["Observation", "ResultObservation"]
    );
    assert_eq!(tables_of("Location").collect::<Vec<_>>(), ["Facility"]);
    assert_eq!(tables_of("Facility").count(), 0);
}

#[test]
fn this_is_r4() {
    assert_eq!(FHIR_VERSION, "4.0.1");
}
