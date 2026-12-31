//! What a request brings along, and what is refused before a route sees it.

use std::{convert::Infallible, sync::Arc, time::Duration};

use axum::{
    body::Body as Content,
    extract::{FromRequest, FromRequestParts, Path, RawQuery, Request},
    http::{HeaderMap, Uri},
};
use futures_util::{StreamExt, stream};
use openrunic_api_core::{
    About, AnyJson, Body, Caller, Change, Flag, Id, Ids, Json, Kind, MaybeBody, Method, Named,
    Nothing, Paging, Permission, Problem, Query, Route, Shared, Visitor, anyone, needs, openapi,
    signed_in,
    testing::{Answered, Demo, Person},
    with_query,
};
use openrunic_schema::{Broken, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::tables::told;

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Sought {
    #[serde(flatten)]
    paging: Paging,
    #[schemars(length(min = 1, max = 10))]
    family: Option<String>,
    active: Option<Flag>,
    #[schemars(range(min = 1))]
    cycle: Option<i32>,
    ids: Option<Ids>,
}

async fn search(_: &mut Caller, Query(sought): Query<Sought>) -> Result<Json<Value>, Problem> {
    told(sought)
}

async fn id(_: &mut Caller, Id(id): Id) -> Result<Json<Value>, Problem> {
    told(id)
}

/// What the path calls something that has a name and no identifier.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
struct Letter(#[schemars(regex(pattern = "^[a-z]$"))] String);

async fn letter(_: &mut Caller, Named(letter): Named<Letter>) -> Result<Json<Letter>, Problem> {
    Ok(Json(letter))
}

fn letters() -> Route {
    let about = About {
        operation: "readLetter",
        tag: "letters",
        summary: "One letter.",
        description: "Everybody may.",
        answers: &[(200, "The letter.")],
    };
    Route::new(Method::GET, "/letters/{id}", signed_in(letter), about)
}

/// Something with a rule that looks at two fields.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Dose {
    #[serde(skip_serializing_if = "Option::is_none")]
    amount: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 5))]
    unit: Option<String>,
}

impl Rules for Dose {
    fn check(&self, broken: &mut Broken<'_>) {
        let has_unit = self.amount.is_none() || self.unit.is_some();
        broken.unless(has_unit, "unit", "an amount needs a unit");
    }
}

async fn add(_: &mut Caller, Body(dose): Body<Dose>) -> Result<Json<Value>, Problem> {
    told(dose)
}

async fn change(
    _: &mut Caller,
    Id(id): Id,
    Query(sought): Query<Sought>,
    Change(dose): Change<Dose>,
) -> Result<Json<Value>, Problem> {
    told((id, sought.family, dose))
}

async fn maybe(_: &mut Caller, MaybeBody(dose): MaybeBody<Dose>) -> Result<Json<Value>, Problem> {
    told(dose)
}

async fn nothing(_: &mut Caller, _: MaybeBody<Nothing>) -> Result<Json<Value>, Problem> {
    told("done")
}

async fn any(_: &mut Caller, AnyJson(body): AnyJson) -> Result<Json<Value>, Problem> {
    told(body)
}

fn routes() -> Vec<Route> {
    vec![
        Route::unlisted(Method::GET, "/search", signed_in(search)),
        Route::unlisted(Method::GET, "/things/{id}", signed_in(id)),
        letters(),
        Route::unlisted(Method::POST, "/doses", signed_in(add)),
        Route::unlisted(Method::PATCH, "/doses/{id}", signed_in(change)),
        Route::unlisted(Method::POST, "/maybe", signed_in(maybe)),
        Route::unlisted(Method::POST, "/nothing", signed_in(nothing)),
        Route::unlisted(Method::POST, "/any", signed_in(any)),
        Route::unlisted(
            Method::POST,
            "/doses/write",
            needs(Permission::OrderWrite, add),
        ),
    ]
}

/// What is wrong, as `path: message`.
fn issues(answer: &Answered) -> Vec<String> {
    let issues = answer.problem().unwrap().errors.into_iter();
    issues
        .map(|issue| format!("{}: {}", issue.path, issue.message))
        .collect()
}

async fn sent(
    person: &Person<'_>,
    method: Method,
    path: &str,
    body: impl Into<Content>,
) -> Answered {
    let request = Request::builder().method(method).uri(path);
    person.send(request.body(body.into()).unwrap()).await
}

#[tokio::test]
async fn a_query_is_read_from_its_text() {
    let demo = Demo::new(routes()).await.unwrap();
    let person = demo.signed_in_as("clinician");
    let usual = json!({
        "page": 1, "pageSize": 25, "family": null, "active": null, "cycle": null, "ids": null,
    });
    assert_eq!(person.get("/search").await.json::<Value>().unwrap(), usual);

    let sought = Sought {
        paging: Paging {
            page: 2,
            page_size: 100,
            ..Paging::default()
        },
        family: Some("Ü & 1+1".to_owned()),
        active: Some(Flag::False),
        cycle: Some(3),
        ids: Some(Ids(vec![Uuid::now_v7(), Uuid::now_v7()])),
    };
    let path = with_query("/search", &sought).unwrap();
    assert_eq!(person.get(&path).await.json::<Sought>().unwrap(), sought);
    // Text that looks like a number stays text, and an empty query is none.
    let number = person
        .get("/search?family=007&")
        .await
        .json::<Sought>()
        .unwrap();
    assert_eq!(number.family.as_deref(), Some("007"));
    assert_eq!(person.get("/search?").await.status, 200);
}

#[tokio::test]
async fn a_query_that_is_not_what_it_should_be_is_refused_as_a_whole() {
    let demo = Demo::new(routes()).await.unwrap();
    let person = demo.signed_in_as("clinician");
    let id = Uuid::now_v7();
    let many = vec![id.to_string(); 101].join(",");
    for (query, expected) in [
        // A misspelt filter would otherwise show everybody, and nobody would notice.
        ("famliy=Lee", r#": Unrecognized key: "famliy""#),
        ("page=0", "page: "),
        ("page=first", "page: "),
        ("page=1.5", "page: "),
        ("pageSize=101", "pageSize: "),
        ("active=maybe", "active: "),
        ("active=TRUE", "active: "),
        ("family=", "family: "),
        ("family=Longer-than-ten", "family: "),
        ("cycle=0", "cycle: "),
        ("cycle=", "cycle: "),
        ("ids=", "ids: Invalid UUID at place 1"),
        (&format!("ids={id},"), "ids: Invalid UUID at place 2"),
        (&format!("ids={id},x,y"), "ids: Invalid UUID at place 2"),
        (
            &format!("ids={many}"),
            "ids: Too big: expected array to have <=100 items",
        ),
    ] {
        let answer = person.get(&format!("/search?{query}")).await;
        assert_eq!(answer.status, 400, "{query}: {answer}");
        assert_eq!(
            answer.problem().unwrap().detail,
            "The query string is not valid.",
            "{query}"
        );
        let issues = issues(&answer);
        assert!(
            issues.len() == 1 && issues[0].starts_with(expected),
            "{query}: {issues:?}"
        );
    }
    // Everything that is wrong is said at once.
    let answer = person.get("/search?page=0&pageSize=0&nobody=1").await;
    assert_eq!(issues(&answer).len(), 3, "{answer}");
    let enough = vec![id.to_string(); 100].join(",");
    let answer = person.get(&format!("/search?ids={enough}")).await;
    assert_eq!(answer.status, 200, "{answer}");
}

#[tokio::test]
async fn a_parameter_that_was_sent_twice_is_named() {
    let demo = Demo::new(routes()).await.unwrap();
    let person = demo.signed_in_as("clinician");
    for query in [
        "family=Lee&family=Li",
        "family=&page=x&family=Li",
        "family=Lee&f%61mily=Lee",
    ] {
        let answer = person.get(&format!("/search?{query}")).await;
        assert_eq!(answer.status, 400, "{query}");
        let detail = "Repeated query parameter: family. Send each parameter once; this server does \
                      not combine two values for the same parameter.";
        assert_eq!(answer.problem().unwrap().detail, detail, "{query}");
        assert_eq!(issues(&answer), ["family: sent more than once"], "{query}");
    }
    let answer = person
        .get("/search?page=1&page=2&family=a&family=b&page=3")
        .await;
    assert!(
        answer
            .text()
            .contains("Repeated query parameters: page, family."),
        "{answer}"
    );
    assert_eq!(issues(&answer).len(), 2);
}

#[tokio::test]
async fn an_identifier_in_the_path_is_one_or_the_address_is_wrong() {
    let demo = Demo::new(routes()).await.unwrap();
    let person = demo.signed_in_as("clinician");
    let id = Uuid::now_v7();
    let answer = person.get(&format!("/things/{id}")).await;
    assert_eq!(answer.json::<Uuid>().unwrap(), id);
    for text in [
        "me",
        "1",
        &id.simple().to_string(),
        &format!("{{{id}}}"),
        &format!("{id}0"),
    ] {
        let answer = person.get(&format!("/things/{text}")).await;
        assert_eq!(answer.status, 400, "{text}");
        assert_eq!(
            answer.problem().unwrap().detail,
            "The id path parameter is not valid."
        );
        assert_eq!(issues(&answer), ["id: Invalid UUID"], "{text}");
    }
}

/// Some things have a name that everybody knows and no identifier of ours. What such a name looks like is
/// published, and that is what it is checked against.
#[tokio::test]
async fn a_name_in_the_path_is_what_it_is_said_to_be() {
    let demo = Demo::new(routes()).await.unwrap();
    let person = demo.signed_in_as("clinician");
    let answer = person.get("/letters/a").await;
    assert_eq!(answer.json::<Letter>().unwrap(), Letter("a".to_owned()));
    for text in ["A", "ab", "1", "%20"] {
        let answer = person.get(&format!("/letters/{text}")).await;
        assert_eq!(answer.status, 400, "{text}");
        assert_eq!(
            answer.problem().unwrap().detail,
            "The id path parameter is not valid."
        );
        let expected = "id: Invalid string: must match pattern /^[a-z]$/";
        assert_eq!(issues(&answer), [expected], "{text}");
    }
    let document = openapi::document(&[letters()]).unwrap();
    let parameter = &document["paths"]["/letters/{id}"]["get"]["parameters"][0];
    let expected = json!({ "type": "string", "pattern": "^[a-z]$" });
    assert_eq!(
        (&parameter["name"], &parameter["schema"]),
        (&json!("id"), &expected)
    );
}

#[tokio::test]
async fn a_body_is_checked_before_a_route_sees_it() {
    let demo = Demo::new(routes()).await.unwrap();
    let person = demo.signed_in_as("clinician");
    let dose = json!({ "amount": 2.5, "unit": "mg" });
    let answer = person.post("/doses", &dose).await;
    assert_eq!(answer.json::<Value>().unwrap(), dose);
    assert_eq!(person.post("/doses", &json!({})).await.status, 200);

    for (body, expected) in [
        (json!({ "amount": "2.5" }), "amount: "),
        (json!({ "unit": "" }), "unit: "),
        (json!({ "unit": "drops of it" }), "unit: "),
        (
            json!({ "colour": "red" }),
            r#": Unrecognized key: "colour""#,
        ),
        (json!([]), ": "),
        (json!("2.5 mg"), ": "),
        (json!({ "amount": 1 }), "unit: an amount needs a unit"),
    ] {
        let answer = person.post("/doses", &body).await;
        assert_eq!(answer.status, 422, "{body}: {answer}");
        assert_eq!(
            answer.problem().unwrap().detail,
            "The request body failed validation."
        );
        let issues = issues(&answer);
        assert!(
            issues.len() == 1 && issues[0].starts_with(expected),
            "{body}: {issues:?}"
        );
    }
    for body in ["", " ", "{", "{\"amount\":1", "amount=1", "\u{feff}{}"] {
        let answer = sent(&person, Method::POST, "/doses", body).await;
        assert_eq!(answer.status, 400, "{body:?}: {answer}");
        let detail = "The request body is not valid JSON.";
        assert_eq!(answer.problem().unwrap().detail, detail, "{body:?}");
    }
}

#[tokio::test]
async fn a_change_has_to_change_something() {
    let demo = Demo::new(routes()).await.unwrap();
    let person = demo.signed_in_as("clinician");
    let id = Uuid::now_v7();
    let path = format!("/doses/{id}");
    let change = json!({ "unit": "mg" });
    let answer = person.patch(&format!("{path}?family=Lee"), &change).await;
    assert_eq!(answer.json::<Value>().unwrap(), json!([id, "Lee", change]));
    let answer = person.patch(&path, &json!({})).await;
    assert_eq!(answer.status, 422);
    assert_eq!(
        issues(&answer),
        [": the patch must change at least one field"]
    );
    // What comes first in the request is looked at first.
    let answer = person.patch(&format!("{path}?nobody=1"), &json!({})).await;
    assert_eq!(answer.status, 400);
    assert_eq!(
        person.patch("/doses/x?nobody=1", &json!({})).await.status,
        400
    );
}

#[tokio::test]
async fn a_body_that_is_not_needed_can_be_left_out() {
    let demo = Demo::new(routes()).await.unwrap();
    let person = demo.signed_in_as("clinician");
    for body in ["", " \n", "{}"] {
        for path in ["/maybe", "/nothing"] {
            assert_eq!(
                sent(&person, Method::POST, path, body).await.status,
                200,
                "{path} {body:?}"
            );
        }
    }
    let dose = person.post("/maybe", &json!({ "unit": "mg" })).await;
    assert_eq!(dose.json::<Value>().unwrap(), json!({ "unit": "mg" }));
    // One that is there has to be right all the same.
    assert_eq!(
        person.post("/maybe", &json!({ "amount": 1 })).await.status,
        422
    );
    assert_eq!(
        person
            .post("/nothing", &json!({ "unit": "mg" }))
            .await
            .status,
        422
    );
    assert_eq!(
        sent(&person, Method::POST, "/nothing", "nothing")
            .await
            .status,
        400
    );

    let anything = json!(["whatever", { "it": null }]);
    let answer = person.post("/any", &anything).await;
    assert_eq!(answer.json::<Value>().unwrap(), anything);
    assert_eq!(sent(&person, Method::POST, "/any", "").await.status, 400);
}

#[tokio::test]
async fn a_body_can_be_a_chart_and_not_a_library() {
    let demo = Demo::new(routes()).await.unwrap();
    let person = demo.signed_in_as("clinician");
    let largest = 16 * 1024 * 1024;
    let text = |length: usize| format!("\"{}\"", "a".repeat(length - 2));
    assert_eq!(
        sent(&person, Method::POST, "/any", text(largest))
            .await
            .status,
        200
    );
    let answer = sent(&person, Method::POST, "/any", text(largest + 1)).await;
    assert_eq!(answer.status, 400);
    let detail = "The request body did not arrive, or is larger than 16 MiB.";
    assert_eq!(answer.problem().unwrap().detail, detail);
}

/// `"half"` in two halves, and a line that takes this long between them.
fn in_two_halves(pause: Duration) -> Content {
    let halves = stream::iter(["\"ha", "lf\""]).enumerate();
    Content::from_stream(halves.then(move |(number, half)| async move {
        if number == 1 {
            // From here on time passes as soon as nobody has anything to do.
            tokio::time::pause();
            tokio::time::sleep(pause).await;
            tokio::time::resume();
        }
        Ok::<_, Infallible>(half)
    }))
}

#[tokio::test]
async fn a_body_may_take_longer_to_arrive_than_the_work_with_it() {
    let demo = Demo::new(routes()).await.unwrap();
    let person = demo.signed_in_as("clinician");
    let slow = in_two_halves(Duration::from_secs(290));
    let answer = sent(&person, Method::POST, "/any", slow).await;
    assert_eq!(answer.json::<Value>().unwrap(), "half");

    let never = in_two_halves(Duration::MAX);
    let answer = sent(&person, Method::POST, "/any", never).await;
    tokio::time::resume();
    assert_eq!(answer.status, 400);
    let detail = "The request body did not arrive, or is larger than 16 MiB.";
    assert_eq!(answer.problem().unwrap().detail, detail);
}

#[tokio::test]
async fn who_may_comes_before_what_they_say() {
    let demo = Demo::new(routes()).await.unwrap();
    let nonsense = json!({ "colour": "red" });
    let path = "/doses/write";
    assert_eq!(demo.stranger().post(path, &nonsense).await.status, 401);
    assert_eq!(
        demo.signed_in_as("biller")
            .post(path, &nonsense)
            .await
            .status,
        403
    );
    assert_eq!(
        demo.signed_in_as("clinician")
            .post(path, &nonsense)
            .await
            .status,
        422
    );
}

/// What one group of routes has for itself, or the whole server for all of them.
struct Greeting(&'static str);

async fn greet(_: &mut Caller, greeting: Shared<Greeting>) -> Result<Json<String>, Problem> {
    Ok(Json(greeting.0.0.to_owned()))
}

#[tokio::test]
async fn the_server_or_a_route_can_have_something_for_its_functions() {
    let own = Route::unlisted(Method::GET, "/own", signed_in(greet));
    let routes = vec![
        own.with(Arc::new(Greeting("Good morning"))),
        Route::unlisted(Method::GET, "/usual", signed_in(greet)),
    ];
    let greets = |server: openrunic_api_core::Server| server.with(Arc::new(Greeting("Hello")));
    let demo = Demo::with(routes, greets).await.unwrap();
    let person = demo.signed_in_as("clinician");
    // What a route has itself counts more than what everybody has.
    assert_eq!(
        person.get("/own").await.json::<String>().unwrap(),
        "Good morning"
    );
    assert_eq!(
        person.get("/usual").await.json::<String>().unwrap(),
        "Hello"
    );

    let demo = Demo::new(vec![Route::unlisted(
        Method::GET,
        "/usual",
        signed_in(greet),
    )])
    .await;
    let demo = demo.unwrap();
    assert_eq!(
        demo.signed_in_as("clinician").get("/usual").await.status,
        500
    );
    let why = |line: &String| {
        line.contains("the server was started without ") && line.ends_with("Greeting")
    };
    assert!(demo.log().iter().any(why), "{:?}", demo.log());
}

async fn as_it_came(
    visitor: &mut Visitor,
    headers: HeaderMap,
    uri: Uri,
    RawQuery(query): RawQuery,
) -> Result<Json<Value>, Problem> {
    let kind = headers.get("accept").and_then(|kind| kind.to_str().ok());
    told((kind, uri.path(), query, visitor.request_id.len()))
}

async fn number(_: &mut Visitor, Path(number): Path<u8>) -> Result<Json<Value>, Problem> {
    told(number)
}

async fn which(caller: &mut Caller) -> Result<Json<Value>, Problem> {
    told(caller.request_id())
}

#[tokio::test]
async fn a_route_that_is_not_published_can_read_whatever_axum_reads() {
    let demo = Demo::new(vec![
        Route::unlisted(Method::GET, "/as-it-came", anyone(as_it_came)),
        Route::unlisted(Method::GET, "/numbers/{number}", anyone(number)),
        Route::unlisted(Method::GET, "/which", signed_in(which)),
    ])
    .await
    .unwrap();
    let request = Request::builder()
        .uri("/as-it-came?a=1&a=2")
        .header("accept", "text/html");
    let answer = demo
        .stranger()
        .send(request.body(Content::empty()).unwrap())
        .await;
    let length = answer.header("x-request-id").len();
    let expected = json!(["text/html", "/as-it-came", "a=1&a=2", length]);
    assert_eq!(answer.json::<Value>().unwrap(), expected);
    let answer = demo.signed_in_as("clinician").get("/which").await;
    let number: String = answer.json().unwrap();
    assert_eq!(number, answer.header("x-request-id"));

    assert_eq!(
        demo.stranger()
            .get("/numbers/7")
            .await
            .json::<u8>()
            .unwrap(),
        7
    );
    let answer = demo.stranger().get("/numbers/seven").await;
    let problem = answer.problem().unwrap();
    assert_eq!(
        (problem.status, &*problem.detail),
        (400, "The address is not valid.")
    );
}

/// Nobody can get there with a route, because describing it is what puts the reader at hand.
#[tokio::test]
async fn an_input_that_nobody_has_described_is_a_mistake_of_ours() {
    let request = || Request::new(Content::from("{}"));
    let (mut parts, _) = request().into_parts();
    let query = Query::<Sought>::from_request_parts(&mut parts, &())
        .await
        .unwrap_err();
    let body = Body::<Dose>::from_request(request(), &())
        .await
        .unwrap_err();
    let change = Change::<Dose>::from_request(request(), &())
        .await
        .unwrap_err();
    let maybe = MaybeBody::<Dose>::from_request(request(), &())
        .await
        .unwrap_err();
    for problem in [query, body, change, maybe] {
        assert_eq!(problem.kind, Kind::InternalError);
        let inside = std::error::Error::source(&problem).unwrap().to_string();
        assert_eq!(inside, "a route is served that nobody has described");
    }
    let (mut parts, _) = request().into_parts();
    let id = Id::from_request_parts(&mut parts, &()).await.unwrap_err();
    assert_eq!(id.kind, Kind::MalformedRequest);
}

#[test]
fn an_address_has_what_is_asked_for_and_nothing_else() {
    let nothing = Sought {
        paging: Paging::default(),
        family: None,
        active: None,
        cycle: None,
        ids: None,
    };
    assert_eq!(
        with_query("/search", &nothing).unwrap(),
        "/search?page=1&pageSize=25"
    );
    assert_eq!(
        with_query("/search", &json!({ "family": null })).unwrap(),
        "/search"
    );
    assert!(with_query("/search", &"family=Lee").is_err());
    let sought = schemars::schema_for!(Sought);
    let ids = sought.pointer("/properties/ids").unwrap();
    assert_eq!(*ids, json!({ "type": ["string", "null"] }));
    let ids = Ids(vec![Uuid::nil(), Uuid::max()]);
    assert_eq!(
        ids.into_iter().collect::<Vec<_>>(),
        [Uuid::nil(), Uuid::max()]
    );
}
