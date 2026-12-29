//! What is published about the routes.

use std::collections::BTreeSet;

use axum::extract::Path;
use openrunic_api_core::{
    About, AnyJson, Body, Caller, Change, Created, Either, Id, Json, MaybeBody, Method, NoContent,
    Nothing, Paging, Permission, Problem, Query, Resource, Response, Route, Visitor, anyone,
    content, needs, openapi::document, signed_in, testing::Demo,
};
use openrunic_schema::{Day, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::reports;

/// A remark on all of them.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Colour {
    Black,
    /// A remark for whoever reads this file.
    DarkRed,
}

/// A remark on the whole of it.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
struct Sheet {
    /// A remark on one field.
    #[schemars(length(min = 1, max = 20))]
    title: String,
    printed_on: Day,
    lines: Vec<Line>,
    whatever: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    read_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    colour: Option<Colour>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 9))]
    copies: Option<u8>,
}

impl Rules for Sheet {}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
struct Line {
    number: i32,
    by: Uuid,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Sought {
    #[serde(flatten)]
    paging: Paging,
    printed_on: Day,
    colour: Option<Colour>,
}

async fn change(
    _: &mut Caller,
    Id(_): Id,
    Query(sought): Query<Sought>,
    Change(sheet): Change<Sheet>,
) -> Result<Either<Json<Sheet>, NoContent>, Problem> {
    let first = sought.paging.page == 1 && sought.printed_on == sheet.printed_on;
    let answer = first && sought.colour.is_none();
    Ok(if answer {
        Either::Left(Json(sheet))
    } else {
        Either::Right(NoContent)
    })
}

const CHANGE: About = About {
    operation: "changeSheet",
    tag: "sheets",
    summary: "Change a sheet.",
    description: "",
    answers: &[(200, "The sheet."), (204, "Nothing was changed.")],
};

fn schema_of_a_sheet() -> Value {
    json!({
        "type": "object",
        "properties": {
            "title": { "type": "string", "minLength": 1, "maxLength": 20 },
            "printedOn": { "type": "string", "format": "date" },
            "lines": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "number": { "type": "integer" },
                        "by": { "type": "string", "format": "uuid" },
                    },
                    "required": ["number", "by"],
                    "additionalProperties": false,
                },
            },
            "whatever": {},
            "readAt": { "type": "string", "format": "date-time" },
            "colour": { "type": "string", "enum": ["BLACK", "DARK_RED"] },
            "copies": { "type": "integer", "minimum": 1, "maximum": 9 },
        },
        "required": ["title", "printedOn", "lines", "whatever"],
        "additionalProperties": false,
    })
}

#[test]
fn everything_a_route_reads_and_answers_is_published() {
    let sheet = Route::new(
        Method::PATCH,
        "/sheets/{id}",
        needs(Permission::OrderWrite, change).and(Permission::OrderRead),
        CHANGE,
    );
    let document = document(&[sheet]).unwrap();
    let operation = &document["paths"]["/sheets/{id}"]["patch"];
    let answer = |text: &str| json!({ "description": text });
    let problem = operation["responses"]["401"]["content"].clone();
    let refused = |text: &str| json!({ "description": text, "content": problem });
    let parameter = |name: &str, required: bool, schema: Value| json!({ "name": name, "in": "query", "required": required, "schema": schema });
    let expected = json!({
        "operationId": "changeSheet",
        "summary": "Change a sheet.",
        "tags": ["sheets"],
        "x-openrunic-permission": "order.write",
        "x-openrunic-permissions": ["order.write", "order.read"],
        "parameters": [
            {
                "name": "id",
                "in": "path",
                "required": true,
                "description": "Which one (UUIDv7).",
                "schema": { "type": "string", "format": "uuid" },
            },
            parameter("page", false, json!({ "type": "integer", "minimum": 1, "default": 1 })),
            parameter(
                "pageSize",
                false,
                json!({ "type": "integer", "minimum": 1, "maximum": 100, "default": 25 }),
            ),
            parameter("leaveOutClosed", false, json!({ "type": "string", "enum": ["true", "false"] })),
            parameter("printedOn", true, json!({ "type": "string", "format": "date" })),
            parameter("colour", false, json!({ "type": "string", "enum": ["BLACK", "DARK_RED"] })),
        ],
        "requestBody": {
            "required": true,
            "content": { "application/json": { "schema": schema_of_a_sheet() } },
        },
        "responses": {
            "200": {
                "description": "The sheet.",
                "content": { "application/json": { "schema": schema_of_a_sheet() } },
            },
            "204": answer("Nothing was changed."),
            "400": refused(
                "The identifier is not valid, or the query string is not valid, or the body is not JSON."
            ),
            "401": refused("No usable bearer token."),
            "403": refused("The role lacks the permission, or the facility is not granted."),
            "404": refused("No such record in this organisation."),
            "409": refused("Somebody else is busy with the same record. It can be tried again."),
            "422": refused("The body failed validation."),
        },
    });
    let parts = |value: &Value| value["parameters"].as_array().unwrap().clone();
    let mut names: Vec<_> = parts(operation);
    let mut expected_names = parts(&expected);
    let by_name = |parameter: &Value| parameter["name"].to_string();
    names.sort_by_key(by_name);
    expected_names.sort_by_key(by_name);
    assert_eq!(names, expected_names);
    let without_parameters = |mut value: Value| {
        value.as_object_mut().unwrap().remove("parameters");
        value
    };
    assert_eq!(
        without_parameters(operation.clone()),
        without_parameters(expected)
    );

    // A problem has a description like everything else.
    let problem = &problem["application/json"]["schema"];
    let required = ["type", "title", "status", "detail", "instance", "requestId"];
    assert_eq!(problem["required"], json!(required));
    assert_eq!(
        problem["properties"]["errors"]["items"]["required"],
        json!(["path", "message"])
    );
}

async fn nothing(_: &mut Caller) -> Result<NoContent, Problem> {
    Ok(NoContent)
}

async fn one(_: &mut Caller, Id(_): Id) -> Result<NoContent, Problem> {
    Ok(NoContent)
}

async fn start(_: &mut Caller, _: MaybeBody<Nothing>) -> Result<NoContent, Problem> {
    Ok(NoContent)
}

async fn add(_: &mut Caller, Body(sheet): Body<Sheet>) -> Result<Created<Sheet>, Problem> {
    Ok(Created::without_address(sheet))
}

async fn anything(_: &mut Caller, _: AnyJson) -> Result<Response, Problem> {
    Ok(content("text/plain", ""))
}

async fn list(_: &mut Caller, _: Query<Paging>) -> Result<Json<u8>, Problem> {
    Ok(Json(0))
}

async fn coded(_: &mut Caller, _: Path<String>) -> Result<NoContent, Problem> {
    Ok(NoContent)
}

async fn open(_: &mut Visitor) -> Result<NoContent, Problem> {
    Ok(NoContent)
}

const fn about(operation: &'static str, answers: &'static [(u16, &'static str)]) -> About {
    let description = "There is nothing to be seen here, so nobody needs a permission.";
    About {
        operation,
        tag: "things",
        summary: "Do something.",
        description,
        answers,
    }
}

const DONE: &[(u16, &str)] = &[(204, "Done.")];

#[test]
fn a_problem_is_named_where_it_can_happen() {
    let route = |path: &str, handler, about| Route::new(Method::POST, path, handler, about);
    let routes = [
        (route("/a", anyone(open), about("a", DONE)), vec!["204"]),
        (
            route("/b", signed_in(nothing), about("b", DONE)),
            vec!["204", "401", "409"],
        ),
        (
            route(
                "/c",
                needs(Permission::OrderRead, nothing),
                about("c", DONE),
            ),
            vec!["204", "401", "403", "409"],
        ),
        (
            route("/d/{id}", signed_in(one), about("d", DONE)),
            vec!["204", "400", "401", "404", "409"],
        ),
        (
            route("/e", signed_in(start), about("e", DONE)),
            vec!["204", "400", "401", "409", "422"],
        ),
        (
            route("/f", signed_in(list), about("f", &[(200, "Some.")])),
            vec!["200", "400", "401", "409"],
        ),
        (
            route("/g", signed_in(add), about("g", &[(201, "The sheet.")])).says(409, "Taken."),
            vec!["201", "400", "401", "409", "422"],
        ),
        // Whatever goes in or comes out here is not described, so the route says what happens.
        (
            route(
                "/h",
                signed_in(anything),
                about("h", &[(200, "A file."), (415, "No file.")]),
            ),
            vec!["200", "401", "409", "415"],
        ),
        // Only an identifier has a parameter of its own.
        (
            route("/i/{code}", signed_in(coded), about("i", DONE)),
            vec!["204", "401", "409"],
        ),
    ];
    let document = document(routes.iter().map(|(route, _)| route)).unwrap();
    for (route, statuses) in &routes {
        let operation = &document["paths"][route.path()]["post"];
        let responses = operation["responses"].as_object().unwrap();
        assert_eq!(
            responses.keys().collect::<Vec<_>>(),
            *statuses,
            "{}",
            route.path()
        );
        for (status, response) in responses {
            let has_content = status.as_str() >= "400" || ["/f", "/g"].contains(&route.path());
            assert_eq!(
                response.get("content").is_some(),
                has_content,
                "{} {status}",
                route.path()
            );
        }
        assert_eq!(operation.get("security"), None);
    }
    let of = |path: &str| &document["paths"][path]["post"];
    assert_eq!(of("/a").get("x-openrunic-authenticated"), None);
    assert_eq!(of("/b")["x-openrunic-authenticated"], json!(true));
    assert_eq!(of("/b").get("x-openrunic-permission"), None);
    assert_eq!(of("/c")["x-openrunic-permission"], "order.read");
    assert_eq!(of("/c").get("x-openrunic-permissions"), None);
    assert_eq!(of("/c").get("x-openrunic-authenticated"), None);
    assert_eq!(of("/g")["responses"]["409"]["description"], "Taken.");
    for (path, unreadable) in [
        ("/d/{id}", "The identifier is not valid."),
        ("/e", "The body is not JSON."),
        ("/f", "The query string is not valid."),
    ] {
        assert_eq!(of(path)["responses"]["400"]["description"], unreadable);
    }
    assert_eq!(
        of("/h")["responses"]["200"],
        json!({ "description": "A file." })
    );
    assert_eq!(of("/i/{code}").get("parameters"), None);
    assert_eq!(of("/h").get("requestBody"), None);
}

#[test]
fn a_route_cannot_say_something_that_it_does_not_do() {
    let said = |routes: Vec<Route>| document(&routes).unwrap_err();
    let route = |method, path: &str, handler, about| Route::new(method, path, handler, about);
    let twice = [Method::GET, Method::POST]
        .map(|method| route(method, "/a", signed_in(nothing), about("doIt", DONE)));
    assert_eq!(said(twice.into()), "two routes are called doIt");
    let silent = route(Method::GET, "/a", signed_in(nothing), about("a", &[]));
    assert_eq!(
        said(vec![silent]),
        "GET /a: nothing is said about its answer 204"
    );
    let never = route(Method::GET, "/a", signed_in(nothing), about("a", DONE)).says(200, "What?");
    assert_eq!(said(vec![never]), "GET /a: it never answers 200");
    let disagree = "the path and the inputs disagree about the identifier";
    let without = route(Method::PUT, "/a/{id}", signed_in(nothing), about("a", DONE));
    assert_eq!(said(vec![without]), format!("PUT /a/{{id}}: {disagree}"));
    let with = route(Method::PUT, "/a", signed_in(one), about("a", DONE));
    assert_eq!(said(vec![with]), format!("PUT /a: {disagree}"));

    // Whoever leaves out a permission on purpose says why.
    let silent = || About {
        description: "",
        ..about("a", DONE)
    };
    let why = "GET /a: it needs no permission and its description does not say why";
    for handler in [signed_in(nothing), anyone(open)] {
        assert_eq!(said(vec![route(Method::GET, "/a", handler, silent())]), why);
    }
    let guarded = route(
        Method::GET,
        "/a",
        needs(Permission::OrderRead, nothing),
        silent(),
    );
    assert!(document(&[guarded]).is_ok());
}

const SHEETS: Resource = Resource {
    path: "/sheets",
    one: "answer sheet",
    many: "answer sheets",
    operation: "AnswerSheet",
    tag: "sheets",
    read: Permission::OrderRead,
    write: Permission::OrderWrite,
};

async fn read(_: &mut Caller, Id(_): Id) -> Result<Json<u8>, Problem> {
    Ok(Json(0))
}

async fn update(_: &mut Caller, _: Id, _: Change<Sheet>) -> Result<Json<u8>, Problem> {
    Ok(Json(0))
}

#[test]
fn the_four_usual_routes_have_the_usual_words() {
    let routes = [
        SHEETS.list(list),
        SHEETS.create(add),
        SHEETS.read(read),
        SHEETS.update(update),
    ];
    let document = document(&routes).unwrap();
    for (path, method, name, summary, status, text, permission) in [
        (
            "/sheets",
            "get",
            "listAnswerSheets",
            "List answer sheets.",
            "200",
            "One page of answer sheets.",
            "order.read",
        ),
        (
            "/sheets",
            "post",
            "createAnswerSheet",
            "Record a answer sheet.",
            "201",
            "The recorded answer sheet.",
            "order.write",
        ),
        (
            "/sheets/{id}",
            "get",
            "readAnswerSheet",
            "Read one answer sheet.",
            "200",
            "The answer sheet.",
            "order.read",
        ),
        (
            "/sheets/{id}",
            "patch",
            "updateAnswerSheet",
            "Amend a answer sheet.",
            "200",
            "The amended answer sheet.",
            "order.write",
        ),
    ] {
        let operation = &document["paths"][path][method];
        assert_eq!(operation["operationId"], name);
        assert_eq!(operation["summary"], summary, "{name}");
        assert_eq!(
            operation["responses"][status]["description"], text,
            "{name}"
        );
        assert_eq!(operation["x-openrunic-permission"], permission, "{name}");
        assert_eq!(operation["tags"], json!(["sheets"]), "{name}");
        assert_eq!(operation.get("description"), None, "{name}");
        if path.ends_with("{id}") {
            let id = &operation["parameters"][0];
            assert_eq!(id["description"], "Answer sheet id (UUIDv7).", "{name}");
        }
    }
}

#[test]
fn whatever_is_usual_can_be_said_better() {
    let route = SHEETS
        .create(add)
        .titled("Record an answer sheet.")
        .describe("One sheet for each patient.")
        .says(201, "The sheet, with its lines.")
        .says(409, "There is one for this patient.")
        .says(422, "A line has no number.");
    let read = SHEETS.read(read).id_is("The number on the sheet.");
    let document = document(&[route, read]).unwrap();
    let add = &document["paths"]["/sheets"]["post"];
    assert_eq!(add["summary"], "Record an answer sheet.");
    assert_eq!(add["description"], "One sheet for each patient.");
    let responses = &add["responses"];
    assert_eq!(
        responses["201"]["description"],
        "The sheet, with its lines."
    );
    assert_eq!(
        responses["409"]["description"],
        "There is one for this patient."
    );
    assert_eq!(responses["422"]["description"], "A line has no number.");
    let id = &document["paths"]["/sheets/{id}"]["get"]["parameters"][0];
    assert_eq!(id["description"], "The number on the sheet.");

    // What is not published can be described too, and nothing comes of it.
    let quiet = Route::unlisted(Method::GET, "/quiet", signed_in(nothing)).titled("Nothing.");
    assert_eq!(
        openrunic_api_core::openapi::document(&[quiet]).unwrap()["paths"],
        json!({})
    );
}

#[test]
fn the_document_is_about_the_whole_api_and_has_its_headings_in_order() {
    let nobody = document(&[]).unwrap();
    assert_eq!(
        (&nobody["openapi"], &nobody["paths"]),
        (&json!("3.1.0"), &json!({}))
    );
    assert_eq!(nobody["tags"], json!([]));
    assert_eq!(nobody["info"]["title"], "openrunic internal API");
    assert_eq!(nobody["info"]["version"], env!("CARGO_PKG_VERSION"));
    let how =
        json!({ "bearerAuth": { "type": "http", "scheme": "bearer", "bearerFormat": "JWT" } });
    assert_eq!(nobody["components"]["securitySchemes"], how);
    assert_eq!(nobody["security"], json!([{ "bearerAuth": [] }]));

    // By their characters, which is the same order on every computer.
    let tags = [
        "orders.write",
        "orders.Write",
        "orders.audit",
        "orders.write",
    ];
    let operations = ["a", "b", "c", "d"];
    let routes: Vec<_> = tags
        .into_iter()
        .zip(operations)
        .map(|(tag, operation)| {
            let about = About {
                tag,
                ..about(operation, DONE)
            };
            Route::new(
                Method::GET,
                format!("/{operation}"),
                signed_in(nothing),
                about,
            )
        })
        .collect();
    let names = ["orders.Write", "orders.audit", "orders.write"];
    let expected: Vec<_> = names.iter().map(|name| json!({ "name": name })).collect();
    assert_eq!(document(&routes).unwrap()["tags"], json!(expected));
}

#[tokio::test]
async fn everybody_can_read_what_the_server_really_does() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let answer = demo.stranger().get("/openapi.json").await;
    assert_eq!(
        (answer.status, answer.header("content-type")),
        (200, "application/json")
    );
    let published: Value = answer.json().unwrap();
    assert_eq!(published, document(&reports::routes()).unwrap());
    let paths: Vec<_> = published["paths"].as_object().unwrap().keys().collect();
    let expected = [
        "/bff/v0/reports",
        "/bff/v0/reports/{id}",
        "/bff/v0/reports/{id}/release",
        "/bff/v0/reports/{id}/print",
        "/bff/v0/reports/{id}/letter",
        "/bff/v0/bell",
    ];
    assert_eq!(paths, expected);
    let of_reports = published["paths"]["/bff/v0/reports"].as_object().unwrap();
    let methods: BTreeSet<_> = of_reports.keys().map(String::as_str).collect();
    assert_eq!(methods, BTreeSet::from(["get", "post"]));
}
