//! Searching: the pages, the links, and what is asked for with the parameters that several resources have.

use openrunic_api_core::{
    axum::{body::Body, http::Request},
    testing::{Demo, Person},
};
use openrunic_api_fhir::path;
use openrunic_database::tables::clinical::Observation;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{complaints, demo, found, get, ids, link, newcomer, seen, sites};

/// Somebody new with these observations, whom the clinician looks after because she has seen them.
async fn chart(demo: &Demo, observations: &[Value]) -> Uuid {
    let [site, _] = sites(demo).await;
    let patient = newcomer(demo, site).await.id;
    seen(demo, patient, site, "2026-08-10").await;
    for changes in observations {
        let mut row = json!({
            "patientId": patient,
            "category": "VITAL_SIGNS",
            "status": "FINAL",
            "code": "8867-4",
            "display": "Heart rate",
            "effectiveAt": "2026-08-10T10:00:00.000Z",
        });
        let columns = row.as_object_mut().unwrap();
        columns.extend(changes.as_object().unwrap().clone());
        demo.insert::<Observation>(&row).await.unwrap();
    }
    patient
}

/// How many observations in this chart are found.
async fn count(person: &Person<'_>, patient: Uuid, query: &str) -> u64 {
    let list = path::resources("Observation");
    let bundle = get(person, &format!("{list}?patient={patient}&{query}")).await;
    assert_eq!(bundle["total"], found(&bundle).len());
    bundle["total"].as_u64().unwrap()
}

#[tokio::test]
async fn the_pages_of_a_search_have_addresses_of_their_own() {
    let demo = demo().await;
    let person = demo.signed_in_as("clinician");
    let page = get(&person, "/fhir/Patient?name=OR-&_offset=6&_count=3").await;
    assert_eq!(page["total"], 20);
    assert_eq!(found(&page).len(), 3);
    let address = |offset: u32| format!("/fhir/Patient?_count=3&_offset={offset}&name=OR-");
    assert_eq!(link(&page, "self"), Some(address(6)));
    assert_eq!(link(&page, "next"), Some(address(9)));
    assert_eq!(link(&page, "previous"), Some(address(3)));
    for entry in page["entry"].as_array().unwrap() {
        let id = entry["resource"]["id"].as_str().unwrap();
        assert_eq!(entry["fullUrl"], path::resource("Patient", id));
    }

    let first = get(&person, "/fhir/Patient").await;
    assert_eq!(found(&first).len(), 20);
    let address = "/fhir/Patient?_count=25&_offset=0".to_owned();
    assert_eq!(link(&first, "self"), Some(address));
    assert_eq!(
        (link(&first, "next"), link(&first, "previous")),
        (None, None)
    );

    // The last page has no next one, whether it is full or not.
    let last = get(&person, "/fhir/Patient?_count=10&_offset=10").await;
    assert_eq!((found(&last).len(), link(&last, "next")), (10, None));
    let beyond = get(&person, "/fhir/Patient?_count=10&_offset=90").await;
    assert_eq!(
        (&beyond["total"], &beyond["entry"]),
        (&json!(20), &Value::Null)
    );
    let furthest = get(&person, "/fhir/Patient?_count=1&_offset=9007199254740991").await;
    assert_eq!(found(&furthest), Vec::<Value>::new());
}

/// FHIR has no empty lists. A program that reads strictly would refuse the whole answer.
#[tokio::test]
async fn a_search_without_a_match_has_no_entries_at_all() {
    let demo = demo().await;
    let page = get(
        &demo.signed_in_as("clinician"),
        "/fhir/Patient?family=Nobodyson",
    )
    .await;
    assert_eq!(page["total"], 0);
    assert_eq!(page.get("entry"), None);
    assert_eq!(page["link"].as_array().unwrap().len(), 1);
}

/// What is asked for goes into the links as it was meant, whatever is in it.
#[tokio::test]
async fn a_link_asks_for_the_same_again() {
    let demo = demo().await;
    let person = demo.signed_in_as("clinician");
    let sent = "/fhir/Observation?code=http%3A%2F%2Floinc.org%7C8867-4&_count=1&date=ge2020-01-01";
    let page = get(&person, sent).await;
    let own = link(&page, "self").unwrap();
    let expected = "/fhir/Observation?_count=1&_offset=0&code=http%3A%2F%2Floinc.org%7C8867-4\
                    &date=ge2020-01-01";
    assert_eq!(own, expected);
    assert_eq!(get(&person, &own).await, page);

    let patient = chart(&demo, &[json!({}), json!({ "code": "DEMO,2" })]).await;
    let sent = format!(r"/fhir/Observation?patient={patient}&_count=1&code=8867-4,DEMO\,2");
    let page = get(&person, &sent).await;
    let rest = get(&person, &link(&page, "next").unwrap()).await;
    assert_eq!(page["total"], 2);
    assert_ne!(ids(&page), ids(&rest));
}

#[tokio::test]
async fn links_begin_where_the_program_asked() {
    let demo = demo().await;
    let person = demo.signed_in_as("clinician");
    let own = async |headers: &[(&str, &str)]| {
        let mut request = Request::get("/fhir/Patient?_count=1");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let answer = person.send(request.body(Body::empty()).unwrap()).await;
        let page: Value = answer.json().unwrap();
        let entry = page["entry"][0]["fullUrl"].as_str().unwrap().to_owned();
        let own = link(&page, "self").unwrap();
        let base = own.strip_suffix("/Patient?_count=1&_offset=0").unwrap();
        assert!(entry.starts_with(&format!("{base}/Patient/")), "{entry}");
        base.to_owned()
    };
    let host = ("host", "fhir.example.org:8443");
    assert_eq!(own(&[]).await, "/fhir");
    assert_eq!(own(&[host]).await, "http://fhir.example.org:8443/fhir");
    let encrypted = [host, ("x-forwarded-proto", "https")];
    assert_eq!(own(&encrypted).await, "https://fhir.example.org:8443/fhir");
    let several = [host, ("x-forwarded-proto", "https,http")];
    assert_eq!(own(&several).await, "https://fhir.example.org:8443/fhir");
    let open = [host, ("x-forwarded-proto", "http")];
    assert_eq!(own(&open).await, "http://fhir.example.org:8443/fhir");
}

#[tokio::test]
async fn a_patient_is_named_with_and_without_the_kind() {
    let demo = demo().await;
    let patient = chart(&demo, &[json!({}), json!({})]).await;
    let person = demo.signed_in_as("clinician");
    for reference in [
        patient.to_string(),
        format!("Patient/{patient}"),
        patient.to_string().to_uppercase(),
    ] {
        let page = get(&person, &format!("/fhir/Observation?patient={reference}")).await;
        assert_eq!(page["total"], 2, "{reference}");
    }
    let nobody = format!("/fhir/Observation?patient={}", Uuid::now_v7());
    let nobody = person.get(&nobody).await;
    assert_eq!(nobody.status, 404);
    assert_eq!(complaints(&nobody), ["not-found: No such patient."]);
}

#[tokio::test]
async fn a_date_is_a_day_a_moment_or_everything_on_one_side_of_it() {
    let demo = demo().await;
    let at = |moment: &str| json!({ "effectiveAt": moment });
    let patient = chart(
        &demo,
        &[
            at("2026-08-09T23:59:59.999Z"),
            at("2026-08-10T00:00:00.000Z"),
            at("2026-08-10T10:00:00.000Z"),
            at("2026-08-10T23:59:59.999Z"),
            at("2026-08-11T00:00:00.000Z"),
        ],
    )
    .await;
    let person = demo.signed_in_as("clinician");
    for (date, expected) in [
        ("2026-08-10", 3),
        ("eq2026-08-10", 3),
        ("ge2026-08-10", 4),
        ("gt2026-08-10", 1),
        ("le2026-08-10", 4),
        ("lt2026-08-10", 1),
        ("2026-08-12", 0),
        ("2026-08-10T10:00:00Z", 1),
        ("2026-08-10T10:00:00.000Z", 1),
        ("2026-08-10T10:00:00.001Z", 0),
        // The same moment, as a clock says it two hours further east. The plus is written as FHIR
        // programs have to write it.
        ("2026-08-10T12:00:00%2B02:00", 1),
        ("ge2026-08-10T10:00:00Z", 3),
        ("gt2026-08-10T10:00:00Z", 2),
        ("le2026-08-10T10:00:00Z", 3),
        ("lt2026-08-10T10:00:00Z", 2),
        // The first and the last day that there are.
        ("ge0001-01-01", 5),
        ("lt0001-01-01", 0),
        ("0001-01-01", 0),
        ("le9999-12-31", 5),
        ("gt9999-12-31", 0),
        ("9999-12-31", 0),
        ("le9999-12-31T23:59:59.999Z", 5),
        ("gt9999-12-31T23:59:59.999Z", 0),
    ] {
        let found = count(&person, patient, &format!("date={date}")).await;
        assert_eq!(found, expected, "{date}");
    }
    let day = "date=2026-08-10&status=final&code=8867-4";
    assert_eq!(count(&person, patient, day).await, 3);
}

#[tokio::test]
async fn a_date_that_there_is_not_is_refused() {
    let demo = demo().await;
    let person = demo.signed_in_as("clinician");
    let expected = "invalid at date: expected YYYY-MM-DD or an ISO 8601 instant";
    for date in [
        "2026-02-30",
        "2026-13-01",
        "2026",
        "2026-08",
        "10-08-2026",
        "0000-01-01",
        "0000-12-31T23:59:59Z",
        // Here they are days before the first and after the last, although they do not look like it.
        "0001-01-01T00:00:00%2B02:00",
        "9999-12-31T23:59:59-10:00",
        "12026-01-01",
        "2026-08-10T10:00",
        "2026-08-10T10:00:00",
        "2026-08-10%2010:00:00Z",
        "GE2026-08-10",
        "sa2026-08-10",
        "ap2026-08-10",
        "ge",
        "ge%202026-08-10",
        "2026-08-10,2026-08-11",
        "yesterday",
        "%C3%A92026-08-10",
        "%E2%82%AC",
    ] {
        let answer = person.get(&format!("/fhir/Observation?date={date}")).await;
        assert_eq!(answer.status, 400, "{date}: {}", answer.text());
        assert_eq!(complaints(&answer), [expected], "{date}");
    }
    let not = person.get("/fhir/Observation?date=ne2026-08-10").await;
    let expected = "not-supported at date: use a range instead of a negation";
    assert_eq!(complaints(&not), [expected]);
}

#[tokio::test]
async fn a_code_is_found_in_the_system_it_is_from() {
    let demo = demo().await;
    let patient = chart(
        &demo,
        &[
            json!({ "code": "8867-4" }),
            json!({ "code": "8867-4", "codeSystem": "http://example.org/codes" }),
            json!({ "code": "DEMO-1", "codeSystem": "http://example.org/codes" }),
            json!({ "code": "DEMO,2" }),
            json!({ "code": r"DEMO\3|4$" }),
        ],
    )
    .await;
    let person = demo.signed_in_as("clinician");
    for (code, expected) in [
        ("8867-4", 2),
        ("8867", 0),
        ("http://loinc.org|8867-4", 1),
        ("http://example.org/codes|8867-4", 1),
        ("http://example.org/codes|DEMO-1", 1),
        ("http://example.org/codes|", 2),
        ("http://example.org/others|8867-4", 0),
        // No system at all, which no code here has.
        ("|8867-4", 0),
        ("|", 0),
        // Any of several is enough, and each is of the system that it is given with.
        ("8867-4,DEMO-1", 3),
        ("http://loinc.org|8867-4,http://example.org/codes|DEMO-1", 2),
        ("http://loinc.org|8867-4,DEMO-1", 2),
        ("http://loinc.org|DEMO-1,8867-4", 2),
        ("http://example.org/codes|,8867-4", 3),
        ("8867-4,8867-4", 2),
        ("8867,DEMO-2", 0),
        // Behind a backslash it is part of the code, and so is everything else that has a meaning of its own.
        (r"DEMO\,2", 1),
        (r"http://loinc.org|DEMO\,2,DEMO-1", 2),
        ("DEMO,2", 0),
        // One behind another is part of the code, and the comma after them is none.
        (r"DEMO\\,DEMO-1", 1),
        (r"DEMO\\3\|4\$", 1),
        (r"DEMO\3\|4$", 1),
        (r"DEMO\\3|4$", 0),
    ] {
        let found = count(&person, patient, &format!("code={code}")).await;
        assert_eq!(found, expected, "{code}");
    }
}

/// What is not there cannot be what was meant, and a list without an end is no question.
#[tokio::test]
async fn between_two_commas_there_is_a_code() {
    let demo = demo().await;
    let person = demo.signed_in_as("clinician");
    let refused = async |codes: &str| {
        let answer = person.get(&format!("/fhir/Observation?code={codes}")).await;
        assert_eq!(answer.status, 400, "{codes}: {}", answer.text());
        complaints(&answer)
    };
    let expected = "invalid at code: expected a value on each side of a comma";
    for codes in [",", "8867-4,", ",8867-4", "8867-4,,DEMO-1", r"8867-4\,,"] {
        assert_eq!(refused(codes).await, [expected], "{codes}");
    }
    let many = |codes: usize| vec!["8867-4"; codes].join(",");
    let expected = "invalid at code: expected at most 100 values";
    assert_eq!(refused(&many(101)).await, [expected]);
    get(&person, &format!("/fhir/Observation?code={}", many(100))).await;
}

#[tokio::test]
async fn a_state_is_found_by_its_code() {
    let demo = demo().await;
    let states = ["FINAL", "FINAL", "AMENDED", "CORRECTED", "ENTERED_IN_ERROR"];
    let states = states.map(|state| json!({ "status": state }));
    let patient = chart(&demo, &states).await;
    let person = demo.signed_in_as("clinician");
    for (code, expected) in [
        ("final", 2),
        ("amended", 1),
        ("corrected", 1),
        ("entered-in-error", 1),
        ("preliminary", 0),
        ("http://hl7.org/fhir/observation-status|final", 2),
        ("|final", 2),
    ] {
        let found = count(&person, patient, &format!("status={code}")).await;
        assert_eq!(found, expected, "{code}");
    }
    for unknown in [
        "FINAL",
        "Final",
        "unknown",
        "nope",
        "final|",
        "final,amended",
    ] {
        let answer = person
            .get(&format!("/fhir/Observation?status={unknown}"))
            .await;
        let expected = "invalid at status: not a value from the resource status value set";
        assert_eq!(complaints(&answer), [expected], "{unknown}");
    }
}

/// The newest comes first, and what is as new as another always in the same order.
#[tokio::test]
async fn what_is_found_has_an_order() {
    let demo = demo().await;
    let at = |moment: &str| json!({ "effectiveAt": moment });
    let days = [
        "2026-08-09T10:00:00.000Z",
        "2026-08-11T10:00:00.000Z",
        "2026-08-10T10:00:00.000Z",
        "2026-08-10T10:00:00.000Z",
    ];
    let patient = chart(&demo, &days.map(at)).await;
    let page = get(
        &demo.signed_in_as("clinician"),
        &format!("/fhir/Observation?patient={patient}"),
    )
    .await;
    let order: Vec<_> = found(&page)
        .iter()
        .map(|resource| resource["effectiveDateTime"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(order, [days[1], days[2], days[3], days[0]]);
    let [_, second, third, _] = ids(&page).try_into().unwrap();
    assert!(second < third);
}
