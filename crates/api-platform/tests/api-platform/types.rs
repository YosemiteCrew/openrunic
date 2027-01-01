//! What the apps and the server say to each other, and what is published about it.

use openrunic_api_core::{
    openapi::document,
    testing::{query_there_and_back, there_and_back},
};
use openrunic_api_platform::{
    audit::AuditQuery,
    facilities::{FacilityChange, FacilityQuery, NewFacility, Seen},
    path,
    quality::ReportQuery,
    roles::{NewRole, NewRoleAssignment, RoleAssignmentQuery, RoleChange, RoleQuery},
    routes,
    terminology::{LookupQuery, NewTerminologyCode, TerminologyCodeChange, TerminologyCodeQuery},
    users::{NewUser, UserChange, UserFacilityQuery, UserQuery},
    value_sets::{NewValueSet, ValueSetChange, ValueSetQuery},
};
use serde_json::{Value, json};
use uuid::Uuid;

#[test]
fn the_server_reads_every_request_the_apps_write() {
    let id = Uuid::now_v7();
    let details = json!({
        "credential": "NP",
        "npi": "1999999992",
        "dea": "TN0000000",
        "taxonomyCode": "363L00000X",
        "isProvider": true,
        "locale": "es-US",
        "status": "ACTIVE",
        "givenName": "Testa",
        "familyName": "Newcomer",
    });
    there_and_back::<UserChange>(&details).unwrap();
    let mut new = details;
    new["email"] = json!("testa@example.org");
    there_and_back::<NewUser>(&new).unwrap();
    let words = json!({ "name": "Triage nurse", "description": "Decides who is seen first" });
    there_and_back::<RoleChange>(&words).unwrap();
    let mut new = words;
    new["key"] = json!("triage-nurse");
    new["isSystem"] = json!(true);
    there_and_back::<NewRole>(&new).unwrap();
    there_and_back::<NewRoleAssignment>(&json!({ "roleId": id, "facilityId": id })).unwrap();
    there_and_back::<NewRoleAssignment>(&json!({ "roleId": id })).unwrap();
    let details = json!({
        "name": "Example Annex",
        "npi": "1999999992",
        "posCode": "11",
        "timezone": "America/Chicago",
        "addressLine1": "1 Example Way",
        "addressLine2": "Floor 2",
        "city": "Testville",
        "state": "IL",
        "postalCode": "62701",
        "country": "US",
        "phone": "+1 555 0100",
        "active": true,
    });
    there_and_back::<FacilityChange>(&details).unwrap();
    let mut new = details;
    new["code"] = json!("ANX");
    there_and_back::<NewFacility>(&new).unwrap();
    let rule = json!({ "system": "https://example.invalid", "codes": ["A"], "version": "" });
    let set = json!({
        "name": "Hypertension",
        "description": "Raised blood pressure",
        "definition": { "url": "a", "include": [rule], "includeRetired": true },
    });
    there_and_back::<ValueSetChange>(&set).unwrap();
    let mut new = set;
    new["url"] = json!("https://example.invalid/set");
    there_and_back::<NewValueSet>(&new).unwrap();
    let code = json!({
        "display": "Hypertension",
        "parentCode": "CIRC",
        "isActive": false,
        "properties": { "chapter": 9 },
    });
    there_and_back::<TerminologyCodeChange>(&code).unwrap();
    let mut new = code;
    for (name, value) in [
        ("system", "https://example.invalid"),
        ("code", "HTN"),
        ("version", ""),
    ] {
        new[name] = json!(value);
    }
    there_and_back::<NewTerminologyCode>(&new).unwrap();
}

#[test]
fn the_server_reads_every_question_the_apps_ask() {
    let id = Uuid::now_v7();
    let paged = "page=2&pageSize=50&order=desc";
    query_there_and_back::<UserQuery>(&format!(
        "{paged}&status=ACTIVE&isProvider=true&q=Testa&sort=email"
    ))
    .unwrap();
    query_there_and_back::<UserFacilityQuery>(&format!(
        "{paged}&userId={id}&facilityId={id}&sort=createdAt"
    ))
    .unwrap();
    query_there_and_back::<RoleQuery>(&format!("{paged}&isSystem=false&sort=name")).unwrap();
    query_there_and_back::<RoleAssignmentQuery>(&format!(
        "{paged}&roleId={id}&facilityId={id}&sort=createdAt"
    ))
    .unwrap();
    query_there_and_back::<FacilityQuery>(&format!("{paged}&active=true&q=annex&sort=code"))
        .unwrap();
    query_there_and_back::<Seen>("unchangedSince=2026-08-12T10:20:00.000Z").unwrap();
    query_there_and_back::<ValueSetQuery>(&format!("{paged}&url=a&sort=createdAt")).unwrap();
    query_there_and_back::<TerminologyCodeQuery>(&format!(
        "{paged}&system=a&code=b&isActive=true&q=c&sort=code"
    ))
    .unwrap();
    query_there_and_back::<LookupQuery>("system=a&code=b").unwrap();
    query_there_and_back::<AuditQuery>(&format!(
        "page=2&pageSize=50&order=asc&patientId={id}&actorId=a&action=b&targetType=c&targetId=d\
         &outcome=failure&breakglass=true&purposeOfUse=TREAT&from=2026-01-01T00:00:00.000Z\
         &to=2027-01-01T00:00:00.000Z&upToSeq=9007199254740993&sort=seq"
    ))
    .unwrap();
    query_there_and_back::<ReportQuery>(
        "periodStart=2026-01-01T00:00:00.000Z&periodEnd=2027-01-01T00:00:00.000Z",
    )
    .unwrap();
}

/// What a developer finds in the document who has never seen this code.
#[test]
fn the_document_says_what_somebody_has_to_know() {
    let document = document(&routes()).unwrap();
    let operation = |path: &str, method: &str| document["paths"][path][method].clone();
    let paths = document["paths"].as_object().unwrap();
    let operations = paths.values().map(|path| path.as_object().unwrap().len());
    assert_eq!(operations.sum::<usize>(), 31);

    let me = operation(path::ME, "get");
    assert_eq!(me["x-openrunic-authenticated"], json!(true));
    assert!(
        me["description"]
            .as_str()
            .unwrap()
            .contains("not a security boundary")
    );
    for (path, method) in [
        (path::ROLES.to_owned(), "get"),
        (path::ROLES.to_owned(), "post"),
        (path::user_roles("{id}"), "get"),
        (path::user_roles("{id}"), "post"),
    ] {
        let description = operation(&path, method)["description"].clone();
        let says = openrunic_api_core::permission::ROLES_ARE_NOT_ENFORCED;
        assert!(
            description.as_str().unwrap().ends_with(says),
            "{method} {path}"
        );
    }
    let report = operation(&path::measure_report("{id}"), "get");
    let name = &report["parameters"][0];
    assert_eq!(
        name["schema"],
        json!({ "type": "string", "pattern": r"^CMS\d{2,4}$" })
    );
    assert_eq!(name["description"], "Measure identifier, e.g. CMS165.");
    let of = |path: &str, name: &str| {
        let operation = operation(path, "get");
        let parameters = operation["parameters"].as_array().unwrap().clone();
        let parameter: Value = parameters
            .into_iter()
            .find(|one| one["name"] == name)
            .unwrap();
        parameter["schema"].clone()
    };
    assert_eq!(of(path::AUDIT, "order")["default"], "desc");
    assert_eq!(of(path::ROLES, "order")["default"], "asc");
    let outcome = json!({ "type": "string", "enum": ["success", "failure"] });
    assert_eq!(of(path::AUDIT, "outcome"), outcome);
    let body = &operation(path::VALUE_SETS, "post")["requestBody"]["content"];
    let definition = &body["application/json"]["schema"]["properties"]["definition"];
    assert_eq!(definition["additionalProperties"], json!(false));
    assert_eq!(definition["properties"]["include"]["minItems"], json!(1));
}
