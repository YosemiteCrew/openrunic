//! What the tests of every group of routes stand on. A helper that lets something through would let it
//! through everywhere, so each of them has to find what it is there for.

use openrunic_api_core::{
    Body, Caller, Id, Json, Method, NoContent, Paging, Permission, Principal, Problem, Query,
    Route, anyone, needs, signed_in,
    testing::{Demo, query_there_and_back, there_and_back},
};
use openrunic_database::{
    Filter,
    tables::{practice::Facility, registration::Patient},
};
use openrunic_schema::Rules;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::tables::told;

async fn nothing(_: &mut Caller) -> Result<NoContent, Problem> {
    Ok(NoContent)
}

/// Answers for somebody who is not there.
async fn whoever(_: &mut Caller, Id(id): Id) -> Result<Json<Uuid>, Problem> {
    Ok(Json(id))
}

/// Has to be told where to look.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
struct Somewhere {
    site: Uuid,
}

async fn whoever_there(
    _: &mut Caller,
    Id(id): Id,
    Query(_): Query<Somewhere>,
) -> Result<Json<Uuid>, Problem> {
    Ok(Json(id))
}

/// Takes whatever is sent.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
struct Anything {
    #[serde(flatten)]
    fields: serde_json::Map<String, Value>,
}

impl Rules for Anything {}

async fn asks(_: &mut Caller, Query(query): Query<Anything>) -> Result<Json<Value>, Problem> {
    told(query)
}

async fn takes(_: &mut Caller, Body(body): Body<Anything>) -> Result<Json<Value>, Problem> {
    told(body)
}

async fn paged(_: &mut Caller, Query(paging): Query<Paging>) -> Result<Json<Value>, Problem> {
    told(paging)
}

#[tokio::test]
async fn the_gates_are_checked_by_trying_them() {
    let unlisted = Route::unlisted;
    for (route, expected) in [
        (unlisted(Method::GET, "/a", signed_in(nothing)), None),
        (
            unlisted(Method::GET, "/a", needs(Permission::OrderRead, paged)),
            None,
        ),
        // Nobody has to sign in here, so there is nothing to try.
        (
            unlisted(Method::GET, "/a", anyone(async |_: &mut _| Ok(NoContent))),
            None,
        ),
        (
            unlisted(Method::GET, "/a/{id}", signed_in(whoever)),
            Some("GET /a/{id} with an identifier that is nobody's answers 200 "),
        ),
        // It does not say where, so nothing is known about whoever is there.
        (
            unlisted(Method::GET, "/a/{id}", signed_in(whoever_there)),
            None,
        ),
        (
            unlisted(Method::GET, "/a", signed_in(asks)),
            Some("GET /a with an unknown parameter answers 200 "),
        ),
        (
            unlisted(Method::POST, "/a", signed_in(takes)),
            Some("POST /a with an unknown field answers 200 "),
        ),
    ] {
        let found = Demo::new(vec![route]).await.unwrap().check_gates().await;
        match (found, expected) {
            (Ok(()), None) => {}
            (Err(found), Some(expected)) => {
                assert!(found.to_string().starts_with(expected), "{found}");
            }
            (found, expected) => panic!("{found:?} and not {expected:?}"),
        }
    }
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Forgets {
    kept: Option<u8>,
    #[serde(skip_serializing)]
    lost: Option<u8>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
struct Holds {
    kept: Option<u8>,
}

async fn both(_: &mut Caller) -> Result<Json<Value>, Problem> {
    told(json!({ "kept": 1, "lost": 2 }))
}

#[tokio::test]
async fn a_type_that_loses_something_is_found() {
    let whole = json!({ "kept": 1, "lost": 2 });
    assert!(there_and_back::<Forgets>(&whole).is_err());
    assert!(
        there_and_back::<Holds>(&whole)
            .unwrap_err()
            .to_string()
            .contains("lost")
    );
    let kept = Holds { kept: Some(1) };
    assert_eq!(
        there_and_back::<Holds>(&json!({ "kept": 1 })).unwrap(),
        kept
    );
    assert!(there_and_back::<Holds>(&json!({ "kept": "1" })).is_err());

    assert!(query_there_and_back::<Forgets>("kept=1&lost=2").is_err());
    assert!(query_there_and_back::<Holds>("kept=1&lost=2").is_err());
    assert_eq!(query_there_and_back::<Holds>("kept=1").unwrap(), kept);

    let routes = vec![Route::unlisted(Method::GET, "/both", signed_in(both))];
    let demo = Demo::new(routes).await.unwrap();
    let answer = demo.signed_in_as("clinician").get("/both").await;
    assert_eq!(answer.json::<Value>().unwrap(), whole);
    let lost = answer.json::<Holds>().unwrap_err().to_string();
    assert!(
        lost.contains(r#"what was read of it is {"kept":1}"#),
        "{lost}"
    );
    assert!(answer.json::<Vec<u8>>().is_err());
    let refused = demo.stranger().get("/both").await;
    assert_eq!(refused.problem().unwrap().status, 401);
    assert!(answer.problem().is_err());
    assert_eq!(answer.header("x-there-is-no-such-header"), "");
    assert_eq!(refused.to_string(), format!("401 {}", refused.text()));
}

#[tokio::test]
async fn a_test_that_asks_wrongly_is_told_so() {
    let demo = Demo::new(Vec::new()).await.unwrap();
    let nobody = demo.stranger();
    assert_eq!(nobody.user, Uuid::nil());
    let answer = nobody.get("/with a space").await;
    assert_eq!(answer.status, 0);
    assert!(answer.text().contains("uri"), "{answer}");
    // JSON has no place for a key that is a list.
    let odd = std::collections::BTreeMap::from([(vec![1], 1)]);
    assert_eq!(nobody.post("/", &odd).await.status, 0);
    assert_eq!(nobody.patch("/", &odd).await.status, 0);

    let missing = demo
        .id_of::<Facility>("code", "NOWHERE")
        .await
        .unwrap_err()
        .to_string();
    assert_eq!(
        missing,
        "the practice has no Facility with the code NOWHERE"
    );
    let twice = |path| Route::unlisted(Method::GET, path, signed_in(nothing));
    assert!(Demo::new(vec![twice("/a"), twice("/a")]).await.is_err());
}

/// Somebody with a misspelt role may do nothing. A test that expects a refusal would pass for that reason.
#[tokio::test]
#[should_panic(expected = "there is no role patient")]
async fn a_role_that_does_not_exist_is_nobodys() {
    let _ = Demo::new(Vec::new()).await.unwrap().principal("patient");
}

#[tokio::test]
async fn everybody_who_is_needed_can_sign_in() {
    let routes = vec![Route::unlisted(
        Method::GET,
        "/",
        needs(Permission::PatientRead, nothing),
    )];
    let demo = Demo::new(routes).await.unwrap();
    let clinician = demo.principal("clinician");
    // Nobody in the demo practice runs it, so somebody else has to.
    let admin = demo.principal("admin");
    assert_eq!(
        (&admin.subject, admin.roles),
        (&clinician.subject, vec!["admin".to_owned()])
    );
    let testina = demo.principal("patient-portal");
    let patient = Filter::default().is("givenName", "Testina");
    let patients = demo.rows::<Patient>(&patient).await.unwrap();
    assert_eq!(
        (patients.len(), testina.own_chart),
        (1, Some(patients[0].id))
    );

    let nobody = Principal {
        roles: Vec::new(),
        ..clinician
    };
    assert_eq!(demo.signed_in(nobody).get("/").await.status, 403);
    assert_eq!(demo.signed_in_as("clinician").get("/").await.status, 204);
    // Every request is in the log.
    let log = demo.log();
    assert!(
        log.iter().any(|line| line.starts_with("GET / 403 ")),
        "{log:?}"
    );
}
