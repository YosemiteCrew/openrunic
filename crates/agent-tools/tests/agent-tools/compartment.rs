//! Whose rows leave a tool, and how many.

use openrunic_agent_tools::{
    Definition, Error, Principal, Request, Surface, Tier, Tool,
    testing::{self, OTHER_PRACTICE, PATIENT, PRACTICE, RecordedApi},
};
use serde_json::{Value, json};

use super::support::{OTHER_PATIENT, asked, clinician, patient, run};

/// A tool that gives back what it is sent.
fn echo(definition: Definition) -> Tool {
    Tool::new(definition, |sent: Value, _| async {
        Ok::<Value, Error>(sent)
    })
}

const SAMPLE: Definition = Definition {
    id: "sample.read",
    tier: Tier::Read,
    surface: Surface::Staff,
    scopes: &["patient.read"],
    summary: "A sample.",
    activity: "Sampling",
    most_rows: 5,
    open_chart_only: false,
};

const OPEN_CHART: Definition = Definition {
    open_chart_only: true,
    ..SAMPLE
};

/// What a tool says when it gives this back to somebody, or nothing.
async fn refusal(definition: Definition, who: Principal, given: Value) -> Option<Error> {
    let result = run(&echo(definition), who, &RecordedApi::empty(), given).await;
    result.err()
}

#[tokio::test]
async fn a_row_of_another_practice_ends_the_turn_however_deep_it_is() {
    for given in [
        json!({ "tenantId": OTHER_PRACTICE }),
        json!([{ "tenantId": PRACTICE }, { "tenantId": OTHER_PRACTICE }]),
        json!({ "data": [{ "links": [{ "organisationId": OTHER_PRACTICE }] }] }),
    ] {
        let error = refusal(SAMPLE, clinician(), given).await.unwrap();
        assert!(error.ends_turn());
        assert_eq!(error.code(), "AGENT_COMPARTMENT_VIOLATION");
        assert_eq!(
            error.to_string(),
            "sample.read returned a row belonging to another organisation. The turn was aborted."
        );
    }
    let own = json!({ "tenantId": PRACTICE, "organisationId": PRACTICE });
    assert!(refusal(SAMPLE, clinician(), own).await.is_none());
}

#[tokio::test]
async fn a_tool_for_the_open_chart_shows_no_other() {
    let own = json!([{ "patientId": PATIENT }]);
    let other = json!([{ "patientId": PATIENT }, { "for": { "patientId": OTHER_PATIENT } }]);
    // On the portal that holds for every tool, whatever it says about itself.
    let bound = [(OPEN_CHART, clinician()), (SAMPLE, patient())];
    for (definition, who) in bound {
        assert!(
            refusal(definition, who.clone(), own.clone())
                .await
                .is_none()
        );
        let error = refusal(definition, who, other.clone()).await.unwrap();
        assert!(error.ends_turn());
        assert_eq!(error.code(), "AGENT_COMPARTMENT_VIOLATION");
        assert_eq!(
            error.to_string(),
            "sample.read returned a row outside the open chart. The turn was aborted."
        );
    }
    // A clinician reads many charts, and most tools are for that.
    assert!(refusal(SAMPLE, clinician(), other).await.is_none());
}

#[tokio::test]
async fn what_names_nobody_is_not_taken_for_somebody_else() {
    let given = json!({ "tenantId": null, "patientId": 42, "data": [{ "patientId": null }] });
    assert!(refusal(OPEN_CHART, clinician(), given).await.is_none());
}

#[tokio::test]
async fn nothing_is_read_while_there_is_no_chart_to_compare_with() {
    let without_chart = |who: Principal| Principal { chart: None, ..who };
    let bound = [
        (OPEN_CHART, without_chart(clinician())),
        (SAMPLE, without_chart(patient())),
    ];
    for (definition, who) in bound {
        let tool = Tool::new(definition, |_: Value, context| async move {
            let request = Request::get("/bff/v0/patients", Vec::new());
            context.call(request).await
        });
        let api = RecordedApi::empty();
        let error = run(&tool, who, &api, json!({})).await.unwrap_err();
        assert_eq!(asked(&api), [""; 0]);
        assert!(error.ends_turn());
        assert_eq!(error.code(), "AGENT_COMPARTMENT_VIOLATION");
        assert_eq!(
            error.to_string(),
            "sample.read was asked to read with no chart bound to the turn, so nothing it read \
             back could be checked. The turn was aborted."
        );
    }
    // A draft reads nothing. Whether it needs a chart is for the tool to say.
    let draft = Definition {
        tier: Tier::Draft,
        ..OPEN_CHART
    };
    let who = without_chart(clinician());
    assert!(refusal(draft, who, json!({})).await.is_none());
    // And one that shows any chart needs none open.
    assert!(
        refusal(SAMPLE, testing::principal(), json!({}))
            .await
            .is_none()
    );
}

#[tokio::test]
async fn too_many_rows_are_refused_and_never_cut_short() {
    let six = json!([1, 2, 3, 4, 5, 6]);
    for given in [
        six.clone(),
        json!({ "rows": six, "total": 6 }),
        json!({ "data": six, "page": { "total": 6 } }),
    ] {
        let error = refusal(SAMPLE, clinician(), given).await.unwrap();
        // Too much of the right chart is no reason to end the turn.
        assert!(!error.ends_turn());
        assert_eq!(error.code(), "AGENT_SCOPE_DENIED");
        assert_eq!(
            error.to_string(),
            "sample.read returned 6 rows against a declared maximum of 5."
        );
    }
    let five = json!([1, 2, 3, 4, 5]);
    for given in [five.clone(), json!({ "rows": five }), json!("one thing")] {
        assert!(refusal(SAMPLE, clinician(), given).await.is_none());
    }
    // Anything that is no list is one row.
    let single = Definition {
        most_rows: 1,
        ..SAMPLE
    };
    for given in [json!({ "status": "pending" }), json!("one thing")] {
        assert!(refusal(single, clinician(), given).await.is_none());
    }
}
