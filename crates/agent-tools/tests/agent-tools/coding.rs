//! `coding.suggest`.

use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
};

use openrunic_agent_tools::{
    Context, Error, Request,
    testing::{self, RecordedApi},
    tools::{self, CodingCitation, CodingLevelRules, SupportedLevel},
};
use serde_json::{Value, json};

use super::support::{OTHER_RECORD, RECORD, asked, clinician, effect, refusal, run, with, without};

/// Rules that look at what is cited and then say this about it.
struct Rules {
    verdict: SupportedLevel,
    about: Mutex<Vec<String>>,
}

impl CodingLevelRules for Rules {
    fn supported_level<'a>(
        &'a self,
        citation: CodingCitation<'a>,
        context: &'a Context,
    ) -> Pin<Box<dyn Future<Output = Result<SupportedLevel, Error>> + Send + 'a>> {
        let CodingCitation {
            system,
            code,
            resource_type,
            resource_id,
            field,
        } = citation;
        let about = format!("{system} {code} {resource_type}/{resource_id}/{field}");
        self.about.lock().unwrap().push(about);
        Box::pin(async move {
            let path = format!("/bff/v0/encounters/{resource_id}");
            context.call(Request::get(path, Vec::new())).await?;
            Ok(self.verdict.clone())
        })
    }
}

fn rules(verdict: SupportedLevel) -> Arc<Rules> {
    Arc::new(Rules {
        verdict,
        about: Mutex::default(),
    })
}

/// What the tool makes of these codes, with rules that say this about each.
async fn suggest(verdict: Option<SupportedLevel>, codes: Value) -> Result<Value, Error> {
    let rules = verdict.map(|verdict| rules(verdict) as Arc<dyn CodingLevelRules>);
    let sent = json!({ "claimId": RECORD, "suggestions": codes });
    let api = RecordedApi::empty();
    run(
        &tools::coding_suggest(rules),
        testing::principal(),
        &api,
        sent,
    )
    .await
}

fn visit() -> Value {
    json!({
        "system": "CPT",
        "code": "99214",
        "level": 4,
        "supportedLevel": 4,
        "source": { "resourceType": "Encounter", "resourceId": OTHER_RECORD, "field": "plan" }
    })
}

fn back_pain() -> Value {
    json!({
        "system": "ICD-10-CM",
        "code": "M54.5",
        "level": 0,
        "supportedLevel": 0,
        "source": { "resourceType": "Encounter", "resourceId": OTHER_RECORD, "field": "assessment" }
    })
}

#[tokio::test]
async fn codes_are_suggested_in_their_own_order_and_without_an_amount() {
    let draft = suggest(
        Some(SupportedLevel::Level(4)),
        json!([back_pain(), visit()]),
    )
    .await;
    let draft = draft.unwrap();
    // What the model said was supported is not kept.
    let stored = |code: Value| without(code, &["supportedLevel"]);
    assert_eq!(
        draft,
        json!({
            "status": "pending",
            "proposal": {
                "kind": "claim.codingSuggestion",
                "effect": [
                    { "label": "Claim", "value": RECORD },
                    { "label": "Codes suggested", "value": "2" },
                    { "label": "Codes", "value": "CPT 99214, ICD-10-CM M54.5" }
                ],
                "affects": [{ "type": "Claim", "id": RECORD }],
                "commit": {
                    "method": "PATCH",
                    "path": format!("/bff/v0/claims/{RECORD}"),
                    "body": { "suggestedCodes": [stored(visit()), stored(back_pain())] }
                },
                "derivedFromUntrusted": false
            }
        })
    );
    let text = draft.to_string().to_lowercase();
    for word in ["cents", "amount", "reimburse"] {
        assert!(!text.contains(word), "{word}");
    }
}

#[tokio::test]
async fn a_suggestion_that_contradicts_itself_is_refused() {
    let from = |kind: &str| {
        let source = json!({ "resourceType": kind, "resourceId": OTHER_RECORD, "field": "items" });
        with(back_pain(), json!({ "source": source }))
    };
    for wrong in [
        with(visit(), json!({ "level": 5 })),
        // That a problem is on a list does not say that anybody saw to it at this visit.
        from("ProblemList"),
        from("Condition"),
        from("History"),
    ] {
        // One of them is enough, wherever it stands.
        for codes in [json!([visit(), wrong]), json!([wrong, visit()])] {
            let draft = suggest(Some(SupportedLevel::Level(5)), codes).await;
            assert!(
                matches!(draft, Err(Error::Arguments("coding.suggest"))),
                "{wrong}"
            );
        }
    }
}

#[tokio::test]
async fn a_level_is_measured_by_the_rules_as_the_person_who_asks() {
    let rules = rules(SupportedLevel::Level(4));
    let tool = tools::coding_suggest(Some(Arc::<Rules>::clone(&rules) as _));
    let api = RecordedApi::empty();
    let sent = json!({ "claimId": RECORD, "suggestions": [visit()] });
    let draft = run(&tool, clinician(), &api, sent).await.unwrap();
    assert_eq!(draft["status"], "pending");
    let about = rules.about.lock().unwrap();
    assert_eq!(*about, [format!("CPT 99214 Encounter/{OTHER_RECORD}/plan")]);
    assert_eq!(
        asked(&api),
        [format!("GET /bff/v0/encounters/{OTHER_RECORD}")]
    );
    assert_eq!(api.calls()[0].principal.chart, clinician().chart);
}

#[tokio::test]
async fn a_level_the_documentation_does_not_support_goes_to_a_coder() {
    use SupportedLevel::{Level, Unknown};
    let unreadable = "the cited encounter note was not readable";
    for (verdict, reason) in [
        // The model says 4 twice, and its own word is worth nothing.
        (
            Some(Level(2)),
            "CPT 99214 is claimed at level 4; the documentation supports level 2.".to_owned(),
        ),
        (
            Some(Level(0)),
            "CPT 99214 is claimed at level 4; the documentation supports level 0.".to_owned(),
        ),
        // That it was not there is not the same as that it supports nothing.
        (
            Some(Unknown(unreadable.to_owned())),
            format!("The level on CPT 99214 cannot be computed: {unreadable}."),
        ),
        (
            Some(Unknown("x".repeat(160))),
            format!(
                "The level on CPT 99214 cannot be computed: {}.",
                "x".repeat(160)
            ),
        ),
        (
            None,
            "No coding level rule set is loaded, so level 4 on CPT 99214 is unchecked.".to_owned(),
        ),
    ] {
        let draft = suggest(verdict, json!([visit()])).await.unwrap();
        let reason = format!("{reason} Send this to a coder.");
        assert_eq!(draft, json!({ "status": "deferred", "reason": reason }));
    }
    for supported in [4, 5] {
        let draft = suggest(Some(Level(supported)), json!([visit()])).await;
        assert_eq!(draft.unwrap()["status"], "pending");
    }
}

#[tokio::test]
async fn which_code_goes_to_a_coder_does_not_depend_on_how_they_were_listed() {
    let hcpcs = with(visit(), json!({ "system": "HCPCS", "code": "A0428" }));
    let first = with(visit(), json!({ "code": "99213" }));
    for codes in [
        json!([hcpcs, visit(), first]),
        json!([first, hcpcs, visit()]),
    ] {
        let draft = suggest(None, codes).await.unwrap();
        let reason = draft["reason"].as_str().unwrap();
        assert!(reason.contains("on CPT 99213 is unchecked"), "{reason}");
    }
}

#[tokio::test]
async fn a_code_that_has_no_level_needs_no_rules() {
    let draft = suggest(None, json!([back_pain()])).await.unwrap();
    assert_eq!(effect(&draft)[2], "Codes: ICD-10-CM M54.5");
    // And none are asked.
    let rules = rules(SupportedLevel::Level(5));
    let tool = tools::coding_suggest(Some(Arc::<Rules>::clone(&rules) as _));
    let sent = json!({ "claimId": RECORD, "suggestions": [back_pain()] });
    let draft = run(&tool, testing::principal(), &RecordedApi::empty(), sent).await;
    assert_eq!(draft.unwrap()["status"], "pending");
    assert_eq!(*rules.about.lock().unwrap(), [""; 0]);
}

#[tokio::test]
async fn rules_that_make_no_sense_let_nothing_through() {
    for nonsense in [
        SupportedLevel::Level(6),
        SupportedLevel::Unknown(String::new()),
        SupportedLevel::Unknown("x".repeat(161)),
    ] {
        let error = suggest(Some(nonsense), json!([visit()])).await.unwrap_err();
        assert_eq!(error.code(), "AGENT_TOOL_FAILED");
        assert_eq!(
            error.to_string(),
            "The coding level rule set answered in a shape this tool cannot read."
        );
    }
    // Nor do rules that could not read what was cited.
    let tool = tools::coding_suggest(Some(rules(SupportedLevel::Level(5))));
    let api = RecordedApi::new(|request| Err(refusal(request, 403)));
    let sent = json!({ "claimId": RECORD, "suggestions": [visit()] });
    let draft = run(&tool, testing::principal(), &api, sent).await;
    assert!(matches!(draft, Err(Error::Refused { status: 403, .. })));
}
