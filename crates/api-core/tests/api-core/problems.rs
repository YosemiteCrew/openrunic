//! What an answer says when something is not as it was asked for.

use std::error::Error;

use axum::response::IntoResponse;
use openrunic_api_core::{Kind, Problem, ProblemDocument, transition};
use openrunic_database::tables::scheduling::AppointmentStatus::{
    self, Arrived, Booked, Cancelled, CheckedIn,
};
use openrunic_schema::{Issue, Reader, document};
use serde_json::{Value, json};

const KINDS: [(Kind, u16, &str, &str, &str); 10] = [
    (
        Kind::MalformedRequest,
        400,
        "malformed-request",
        "Malformed request",
        "invalid",
    ),
    (
        Kind::Unauthenticated,
        401,
        "unauthenticated",
        "Authentication required",
        "login",
    ),
    (
        Kind::Forbidden,
        403,
        "forbidden",
        "Not permitted",
        "forbidden",
    ),
    (Kind::NotFound, 404, "not-found", "Not found", "not-found"),
    (Kind::Conflict, 409, "conflict", "Conflict", "duplicate"),
    (
        Kind::InvalidTransition,
        409,
        "invalid-transition",
        "Invalid state transition",
        "business-rule",
    ),
    (
        Kind::ValidationFailed,
        422,
        "validation-failed",
        "Validation failed",
        "invariant",
    ),
    (
        Kind::NotImplemented,
        501,
        "not-implemented",
        "Not implemented",
        "not-supported",
    ),
    (
        Kind::UpstreamFailed,
        502,
        "upstream-failed",
        "A partner service failed",
        "transient",
    ),
    (
        Kind::InternalError,
        500,
        "internal-error",
        "Internal error",
        "exception",
    ),
];

#[test]
fn every_kind_has_a_name_a_status_a_title_and_a_code_in_fhir() {
    for (kind, status, name, title, code) in KINDS {
        assert_eq!(kind.status().as_u16(), status, "{name}");
        let problem = Problem::new(kind, "Something happened.");
        let document = serde_json::to_value(problem.document("/x/1", "number-1")).unwrap();
        let expected = json!({
            "type": format!("https://openrunic.org/problems/{name}"),
            "title": title,
            "status": status,
            "detail": "Something happened.",
            "instance": "/x/1",
            "requestId": "number-1",
        });
        assert_eq!(document, expected);
        // What is sent is what is published about it.
        let published = document_reader().read(document).unwrap();
        assert_eq!(published.kind, kind);

        let expected = json!({
            "resourceType": "OperationOutcome",
            "issue": [
                { "severity": "error", "code": code, "diagnostics": "Something happened." },
                {
                    "severity": "information",
                    "code": "informational",
                    "diagnostics": "requestId: number-1",
                },
            ],
        });
        assert_eq!(problem.operation_outcome("number-1"), expected);
        // Where nobody makes an answer of it, there is still the status.
        assert_eq!(problem.into_response().status(), status);
    }
}

fn document_reader() -> Reader<ProblemDocument> {
    Reader::of(&document::<ProblemDocument>())
}

#[test]
fn each_way_to_a_problem_leads_to_its_kind() {
    for (problem, kind) in [
        (Problem::malformed("x"), Kind::MalformedRequest),
        (Problem::unauthenticated("x"), Kind::Unauthenticated),
        (Problem::forbidden("x"), Kind::Forbidden),
        (Problem::not_found("x"), Kind::NotFound),
        (Problem::conflict("x"), Kind::Conflict),
        (Problem::validation("x", Vec::new()), Kind::ValidationFailed),
        (Problem::not_implemented("x"), Kind::NotImplemented),
        (Problem::upstream("x", "y"), Kind::UpstreamFailed),
    ] {
        assert_eq!((problem.kind, problem.to_string()), (kind, "x".to_owned()));
        let inside = problem.source().map(ToString::to_string);
        assert_eq!(
            inside,
            (kind == Kind::UpstreamFailed).then(|| "y".to_owned())
        );
    }
    let internal = Problem::internal("the disk is full");
    assert_eq!(internal.kind, Kind::InternalError);
    assert_eq!(internal.source().unwrap().to_string(), "the disk is full");
    let text = "The request could not be completed. Quote the request id when reporting it.";
    assert_eq!(internal.detail, text);
    // Something that cannot be written as JSON is a mistake of ours as well.
    let error = serde_json::from_str::<Value>("{").unwrap_err();
    assert_eq!(Problem::from(error).kind, Kind::InternalError);
}

#[test]
fn a_problem_names_the_fields_it_is_about() {
    let issue = |path: &str, message: &str| Issue {
        path: path.into(),
        message: message.into(),
    };
    let problem = Problem::invalid("telecom.0.system", "expected one of phone, email")
        .at("", "the patch must change at least one field")
        .titled("Not quite");
    let document = problem.document("/x", "number-1");
    let issues = [
        issue("telecom.0.system", "expected one of phone, email"),
        issue("", "the patch must change at least one field"),
    ];
    assert_eq!(
        (document.title.as_str(), document.errors.as_slice()),
        ("Not quite", issues.as_slice())
    );
    assert_eq!(document.detail, "The request body failed validation.");
    let written = serde_json::to_value(&document).unwrap();
    assert_eq!(written["errors"][0]["path"], "telecom.0.system");

    // FHIR has one issue for each of them, and names a place only where there is one.
    let expected = json!([
        {
            "severity": "error",
            "code": "invariant",
            "diagnostics": "expected one of phone, email",
            "expression": ["telecom.0.system"],
        },
        {
            "severity": "error",
            "code": "invariant",
            "diagnostics": "the patch must change at least one field",
        },
        {
            "severity": "information",
            "code": "informational",
            "diagnostics": "requestId: number-1",
        },
    ]);
    assert_eq!(problem.operation_outcome("number-1")["issue"], expected);

    let replaced = problem.with(vec![issue("name", "is missing")]);
    assert_eq!(
        replaced.document("/x", "1").errors,
        [issue("name", "is missing")]
    );
}

#[test]
fn a_problem_says_which_reason_it_has_only_when_it_was_given_one() {
    let plain = Problem::forbidden("Not here.");
    let named = Problem::forbidden("Not here.").for_reason("facility");
    let written = |problem: &Problem| serde_json::to_value(problem.document("/x", "1")).unwrap();
    assert_eq!(written(&plain).get("reason"), None);
    assert_eq!(written(&named)["reason"], "facility");
    // Everything else stays as it is, so a client that knows nothing of reasons goes on as before.
    let mut without = written(&named);
    without.as_object_mut().unwrap().remove("reason");
    assert_eq!(without, written(&plain));
    assert_eq!(
        named.operation_outcome("1").to_string(),
        plain.operation_outcome("1").to_string()
    );
}

#[test]
fn a_fhir_client_can_be_told_more_exactly_what_it_is() {
    let unknown = Problem::malformed("Nobody can search by shoe size.").coded("not-supported");
    let outcome = unknown.operation_outcome("number-1");
    assert_eq!(outcome["issue"][0]["code"], "not-supported");
    // Everybody else decides by the kind, which stays the same.
    assert_eq!(unknown.document("/x", "1").kind, Kind::MalformedRequest);
}

fn next(status: AppointmentStatus) -> &'static [AppointmentStatus] {
    match status {
        Booked => &[CheckedIn, Arrived, Cancelled],
        _ => &[],
    }
}

#[test]
fn something_moves_only_to_where_it_can_go_from_here() {
    transition("booking", Booked, CheckedIn, next(Booked)).unwrap();
    let refused = transition("booking", Booked, Booked, next(Booked)).unwrap_err();
    assert_eq!(
        (refused.kind, refused.kind.status().as_u16()),
        (Kind::InvalidTransition, 409)
    );
    // In the order of the alphabet, whatever the order in the program is.
    let there = "ARRIVED, CANCELLED, CHECKED_IN";
    let detail = format!("A booking in BOOKED cannot move to BOOKED. It can move to: {there}.");
    assert_eq!(refused.detail, detail);
    let expected = Issue {
        path: "status".into(),
        message: format!("expected one of {there}"),
    };
    assert_eq!(refused.issues, [expected]);

    let refused = transition("booking", Cancelled, Booked, next(Cancelled)).unwrap_err();
    let detail = "A booking in CANCELLED cannot move to BOOKED. It can move to: nothing.";
    assert_eq!(refused.detail, detail);
    // A state can also be something that has no name.
    let refused = transition("cycle", 3, 1, &[4]).unwrap_err();
    assert_eq!(
        refused.detail,
        "A cycle in 3 cannot move to 1. It can move to: 4."
    );
}
