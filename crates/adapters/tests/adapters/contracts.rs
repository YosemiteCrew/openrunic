//! What may be said at a seam is a promise to everybody who has written an adapter for it. So it is
//! written down in `contracts.txt`, and no part of it changes without somebody noticing.

use openrunic_adapters::{
    Failure, clearinghouse::SubmitClaim, erx::TransmitPrescription, issue_paths,
};
use openrunic_schema::read;
use serde_json::{Value, json};

use crate::support::{Contract, MOST, change, contracts, request};

/// What a schema says, in words.
fn told(schema: &Value) -> String {
    let words = |names: &mut dyn Iterator<Item = &Value>| {
        let names: Vec<_> = names.map(|name| name.as_str().unwrap()).collect();
        names.join("|")
    };
    if let Some(names) = schema["enum"].as_array() {
        return words(&mut names.iter());
    }
    if let Some(names) = schema["oneOf"].as_array() {
        return words(&mut names.iter().map(|name| &name["const"]));
    }
    let bound = |name: &str| match &schema[name] {
        Value::Null => String::new(),
        bound => bound.to_string(),
    };
    let range = |least: &str, most: &str| match (bound(least), bound(most)) {
        (least, most) if least == most => {
            let space = if least.is_empty() { "" } else { " " };
            format!("{space}{least}")
        }
        (least, most) => format!(" {least}..{most}"),
    };
    match schema["type"].as_str().unwrap() {
        "object" => {
            assert_eq!(schema["additionalProperties"], false, "{schema}");
            let required = schema["required"].as_array().unwrap();
            let field = |(name, field): (&String, &Value)| {
                let perhaps = if required.contains(&json!(name)) {
                    ""
                } else {
                    "?"
                };
                format!("{name}{perhaps}: {}", told(field))
            };
            let fields = schema["properties"].as_object().unwrap();
            let fields: Vec<_> = fields.iter().map(field).collect();
            format!("{{ {} }}", fields.join(", "))
        }
        "array" => format!("[{}]", told(&schema["items"])),
        "string" => match (&schema["format"], &schema["pattern"]) {
            (Value::String(form), _) | (_, Value::String(form)) => form.clone(),
            _ => format!("text{}", range("minLength", "maxLength")),
        },
        "integer" => format!("whole{}", range("minimum", "maximum")),
        "number" => match &schema["exclusiveMinimum"] {
            Value::Null => format!("number{}", range("minimum", "maximum")),
            floor => format!("number above {floor}"),
        },
        "boolean" => "yes or no".to_owned(),
        other => panic!("{other}"),
    }
}

/// A contract as it is written down.
fn lines(contract: &Contract) -> Vec<String> {
    let Contract {
        capability,
        version,
        features,
        config,
        operations,
    } = contract;
    let features: Vec<_> = features.iter().map(ToString::to_string).collect();
    let mut lines = vec![
        format!(
            "{capability} {version}, perhaps with {}",
            features.join(", ")
        ),
        format!("  is set up with {}", told(config)),
    ];
    for operation in operations {
        lines.push(format!("  {} {}", operation.name, told(&operation.request)));
        lines.push(format!("    gives {}", told(&operation.answer)));
    }
    lines
}

#[test]
fn the_contracts_are_the_ones_that_are_written_down() {
    let ours: Vec<_> = contracts().iter().flat_map(lines).collect();
    let written: Vec<_> = include_str!("contracts.txt").lines().collect();
    for (ours, written) in ours.iter().zip(&written) {
        assert_eq!(ours, written);
    }
    assert_eq!(ours.len(), written.len());
}

#[test]
fn an_answer_with_a_field_that_nobody_knows_is_refused_whatever_was_asked() {
    for operation in contracts().iter().flat_map(|contract| &contract.operations) {
        let complaint = (operation.complaint)(json!({ "corrupted": true }));
        let Some(Failure::MalformedResponse { issue_paths }) = complaint else {
            panic!("{}: {complaint:?}", operation.name);
        };
        assert_eq!(issue_paths.last().unwrap(), "$", "{}", operation.name);
    }
}

#[test]
fn an_amount_is_whole_and_a_reference_is_not_empty() {
    let problems = |changes| {
        let mut claim = request("submitClaim");
        change(&mut claim, json!({ "meta": changes }));
        issue_paths(&read::<SubmitClaim>(claim).err().unwrap_or_default())
    };
    let amount = |amount: Value| problems(json!({ "totalChargedMinorUnits": amount }));
    assert!(amount(json!(2450)).is_empty());
    assert!(amount(json!(0)).is_empty());
    assert_eq!(amount(json!(24.5)), ["meta.totalChargedMinorUnits"]);
    assert_eq!(amount(json!(-1)), ["meta.totalChargedMinorUnits"]);
    assert!(amount(json!(MOST)).is_empty());
    assert_eq!(amount(json!(MOST + 1)), ["meta.totalChargedMinorUnits"]);
    assert!(problems(json!({ "claimId": "clm_0a1b" })).is_empty());
    assert_eq!(problems(json!({ "claimId": "" })), ["meta.claimId"]);
}

#[test]
fn a_field_that_is_wrong_in_two_ways_is_named_once() {
    let mut claim = request("submitClaim");
    let meta = json!({ "claimId": "\0".repeat(200), "payerId": "" });
    change(&mut claim, json!({ "meta": meta }));
    let issues = read::<SubmitClaim>(claim).unwrap_err();
    assert_eq!(issues.len(), 3);
    assert_eq!(issue_paths(&issues), ["meta.claimId", "meta.payerId"]);
}

#[test]
fn a_time_has_a_zone_and_is_the_same_moment_in_ours() {
    let written = |at: &str| {
        let mut prescription = request("transmitPrescription");
        change(&mut prescription, json!({ "writtenAt": at }));
        read::<TransmitPrescription>(prescription)
    };
    let prescription = written("2026-01-01T00:00:00+02:00").unwrap();
    let at = prescription.written_at.to_string();
    assert_eq!(at, "2025-12-31T22:00:00.000Z");
    for wrong in ["2026-01-01", "2026-01-01T00:00:00"] {
        assert_eq!(issue_paths(&written(wrong).unwrap_err()), ["writtenAt"]);
    }
}
