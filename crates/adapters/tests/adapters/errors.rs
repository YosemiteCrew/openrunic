//! A failure says what whoever gets it has to know, and nothing that must not be written down.

use openrunic_adapters::{
    AdapterError, Capability, Failure, Feature, ItemOutcome, MisconfiguredReason,
    UnauthorizedReason, issue_paths,
};
use openrunic_schema::Issue;

fn item(item_ref: &str, reason_code: Option<&str>) -> ItemOutcome {
    ItemOutcome {
        item_ref: item_ref.to_owned(),
        accepted: reason_code.is_none(),
        reason_code: reason_code.map(str::to_owned),
    }
}

#[test]
fn every_failure_has_a_sentence_and_says_whether_the_same_call_can_succeed_later() {
    let code = Some("invalid_identifier");
    let paths = || vec!["status".to_owned(), "items.0.amount".to_owned()];
    for (failure, retryable, sentence) in [
        (
            Failure::Timeout { after_ms: 15_000 },
            true,
            "timeout after 15000ms",
        ),
        (
            Failure::rejected("duplicate_submission"),
            false,
            "rejected (duplicate_submission)",
        ),
        (
            Failure::rejected("Testina Patientsson is not known"),
            false,
            "rejected (not_a_code)",
        ),
        (
            Failure::Partial {
                outcomes: vec![item("rx-1", None), item("rx-2", code), item("rx-3", code)],
            },
            false,
            "partial (1 accepted, 2 rejected)",
        ),
        (
            Failure::InvalidRequest {
                issue_paths: paths(),
            },
            false,
            "invalid_request (2 issues)",
        ),
        (
            Failure::MalformedResponse {
                issue_paths: paths(),
            },
            false,
            "malformed_response (2 issues)",
        ),
        (
            Failure::Unauthorized {
                reason: UnauthorizedReason::CredentialsRejected,
            },
            false,
            "unauthorized (credentials_rejected)",
        ),
        (
            Failure::Unauthorized {
                reason: UnauthorizedReason::ScopeMissing,
            },
            false,
            "unauthorized (scope_missing)",
        ),
        (
            Failure::UnsupportedOperation {
                feature: Feature::Cancel,
            },
            false,
            "unsupported_operation (cancel)",
        ),
        (
            Failure::Unavailable {
                retry_after_ms: Some(5000),
            },
            true,
            "unavailable",
        ),
        (
            Failure::Unavailable {
                retry_after_ms: None,
            },
            true,
            "unavailable",
        ),
        (
            Failure::Misconfigured {
                reason: MisconfiguredReason::Schema,
                issue_paths: vec!["timeoutMs".to_owned(), "baseUrl".to_owned()],
            },
            false,
            "misconfigured (schema: timeoutMs, baseUrl)",
        ),
        (
            Failure::Misconfigured {
                reason: MisconfiguredReason::Schema,
                issue_paths: vec![
                    "account of Testina Patientsson".to_owned(),
                    "baseUrl".to_owned(),
                ],
            },
            false,
            "misconfigured (schema: $, baseUrl)",
        ),
    ] {
        assert_eq!(failure.is_retryable(), retryable, "{sentence}");
        assert!(sentence.starts_with(failure.kind()));
        let error = AdapterError {
            capability: Capability::AddressVerify,
            operation: "verifyAddress",
            failure,
        };
        assert_eq!(
            error.to_string(),
            format!("address-verify.verifyAddress: {sentence}")
        );
    }
}

#[test]
fn a_problem_is_told_by_its_place_and_not_by_what_was_found_there() {
    let issue = |path: &str| Issue {
        path: path.to_owned(),
        message: "leaked-value is not one of these".to_owned(),
    };
    let issues = ["status", "items.0.amount", ""].map(issue);
    assert_eq!(issue_paths(&issues), ["status", "items.0.amount", "$"]);
}
