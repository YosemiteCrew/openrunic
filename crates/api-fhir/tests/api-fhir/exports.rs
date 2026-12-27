//! Everything at once, for another program.

use std::{collections::BTreeSet, time::Duration};

use openrunic_api_core::{
    Page, Pages, Paging, Permission, Principal, Problem,
    axum::{body::Body, extract::Request, http::Method},
    limits::Chart,
    permission::ROLES,
    testing::{Answered, Demo, Person},
};
use openrunic_api_fhir::{
    RESOURCES,
    export::{self, File, Manifest},
    parameter::Parameter,
    path,
    resource::{Records, Resource, Served, Source},
};
use openrunic_database::{
    Filter, Order,
    tables::{
        financial::ClaimLine,
        practice::Facility,
        records::AuditEvent,
        registration::{Coverage, Patient},
    },
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    practice::practice,
    support::{
        complaints, copy, demo, get, ids, newcomer, sites, somebody_with_every_role, trail_since,
        turned_away, with,
    },
};

const NOT_THERE: &str = "not-found: No export by that id. A restarted server, and one that has run several \
                         exports since, both forget finished ones.";

/// Somebody who may see everything, and who looks after nobody and works at no site.
fn administrator(demo: &Demo) -> Principal {
    Principal {
        subject: Uuid::now_v7().to_string(),
        roles: vec!["admin".to_owned()],
        facilities: Vec::new(),
        ..demo.principal("clinician")
    }
}

/// Asks for an export the way a program does that goes on with something else until it is there.
async fn ask(person: &Person<'_>, address: &str) -> Answered {
    let request = Request::get(address).header("prefer", "respond-async");
    person.send(request.body(Body::empty()).unwrap()).await
}

/// Where the program is told to look for it.
async fn begin(person: &Person<'_>, address: &str) -> String {
    let answer = ask(person, address).await;
    assert_eq!(answer.status, 202, "{address}: {}", answer.text());
    assert_eq!(answer.text(), "");
    answer.header("content-location").to_owned()
}

async fn look_at(person: &Person<'_>, status: &str) -> Manifest {
    let answer = person.get(status).await;
    assert_eq!(answer.status, 200, "{status}: {}", answer.text());
    assert_eq!(answer.header("content-type"), "application/json");
    let manifest: Manifest = answer.json().unwrap();
    let sent: Value = answer.json().unwrap();
    assert_eq!(serde_json::to_value(&manifest).unwrap(), sent);
    manifest
}

async fn export(person: &Person<'_>, address: &str) -> Manifest {
    look_at(person, &begin(person, address).await).await
}

/// What is in a file.
async fn fetch(person: &Person<'_>, file: &File) -> Vec<Value> {
    let answer = person.get(&file.url).await;
    assert_eq!(answer.status, 200, "{}: {}", file.url, answer.text());
    assert_eq!(answer.header("content-type"), "application/fhir+ndjson");
    let text = answer.text();
    let lines = text
        .split('\n')
        .map(|line| serde_json::from_str(line).unwrap());
    let lines: Vec<Value> = lines.collect();
    assert_eq!(lines.len(), file.count, "{}", file.url);
    lines
}

/// The sites that are in an export, and of when it is.
async fn export_sites(person: &Person<'_>, query: &str) -> (Vec<Value>, Instant) {
    let manifest = export(person, &format!("/fhir/$export?_type=Location{query}")).await;
    assert_eq!(manifest.error, []);
    let mut sites = Vec::new();
    for file in &manifest.output {
        sites = fetch(person, file).await;
    }
    let sites = sites.into_iter().map(|site| site["id"].clone());
    (sites.collect(), manifest.transaction_time)
}

/// What the audit trail says is missing from the export that has been made since then.
async fn truncated(demo: &Demo, before: usize) -> Value {
    let written = trail_since(demo, before).await.into_iter();
    let mut made = written.filter(|entry| entry.action == "export.created");
    made.next().unwrap().metadata.unwrap()["truncated"].take()
}

/// Which kinds of resource there are files of, and how many are in each.
fn kinds(files: &[File]) -> Vec<(&str, usize)> {
    files
        .iter()
        .map(|file| (file.kind.as_str(), file.count))
        .collect()
}

fn id_of(status: &str) -> Uuid {
    status.rsplit('/').next().unwrap().parse().unwrap()
}

/// What a program that goes through every page of every search would have in the end, if it might see
/// everybody.
#[tokio::test]
async fn an_export_has_everything_that_searches_find() {
    let demo = practice().await;
    let person = demo.signed_in(administrator(&demo));
    let all = export(&person, path::EXPORT).await;
    assert_eq!(all.request, path::EXPORT);
    assert!(all.requires_access_token);
    assert_eq!(all.error, []);
    let served: Vec<_> = RESOURCES.iter().map(|served| served.kind).collect();
    let have: Vec<_> = all.output.iter().map(|file| file.kind.as_str()).collect();
    assert_eq!(have, served);

    let searching = demo.signed_in(somebody_with_every_role(&demo));
    for file in &all.output {
        let lines = fetch(&person, file).await;
        for resource in &lines {
            assert_eq!(resource["resourceType"], file.kind);
            // Without it the resource would be in every export, however little is asked for.
            let changed = resource["meta"]["lastUpdated"].as_str();
            changed.unwrap_or_default().parse::<Instant>().unwrap();
        }
        // Every request adds to the trail.
        if file.kind == "Provenance" {
            continue;
        }
        let search = format!("{}?_count=100", path::resources(&file.kind));
        let page = get(&searching, &search).await;
        assert_eq!(page["total"], file.count, "{}", file.kind);
        let exported = lines
            .iter()
            .map(|line| line["id"].as_str().unwrap().to_owned());
        assert_eq!(exported.collect::<Vec<_>>(), ids(&page), "{}", file.kind);
    }

    // What belongs to the practice and to no patient is not about the patients.
    let patients = export(&person, path::PATIENT_EXPORT).await;
    assert_eq!(patients.request, path::PATIENT_EXPORT);
    let outside = [
        "Practitioner",
        "PractitionerRole",
        "Organization",
        "Location",
        "Questionnaire",
    ];
    let inside: Vec<_> = served
        .iter()
        .filter(|kind| !outside.contains(kind))
        .collect();
    let have: Vec<_> = patients.output.iter().map(|file| &file.kind).collect();
    assert_eq!(have, inside);
    for kind in outside {
        let answer = ask(
            &person,
            &format!("{}?_type=Patient,{kind}", path::PATIENT_EXPORT),
        )
        .await;
        assert_eq!(answer.status, 403, "{kind}");
        let expected = format!("forbidden: This request may not export {kind}.");
        assert!(complaints(&answer)[0].starts_with(&expected), "{kind}");
    }
}

/// Somebody who moves all patients to another system has not seen all of them. Some have been seen by nobody.
#[tokio::test]
async fn an_export_has_the_charts_of_patients_whom_nobody_looks_after() {
    let demo = demo().await;
    let [site, _] = sites(&demo).await;
    let newcomer = newcomer(&demo, site).await;
    let coverage: Coverage = demo.rows(&Filter::default()).await.unwrap().remove(0);
    let coverage = copy(&demo, &coverage, json!({ "patientId": newcomer.id })).await;
    let id = coverage.id.to_string();
    let person = demo.signed_in(administrator(&demo));
    let answer = person.get(&path::resource("Coverage", &id)).await;
    assert_eq!(answer.status, 404);
    for entry in [path::EXPORT, path::PATIENT_EXPORT] {
        let manifest = export(&person, &format!("{entry}?_type=Coverage")).await;
        let lines = fetch(&person, &manifest.output[0]).await;
        assert!(lines.iter().any(|line| line["id"] == id), "{entry}");
    }
}

/// A program may be on another machine and know this server by a name that the server does not know.
#[tokio::test]
async fn an_export_is_where_the_program_asked() {
    let demo = demo().await;
    let person = demo.signed_in(administrator(&demo));
    let send = async |address: &str| {
        let request = Request::get(address)
            .header("host", "practice.example.org")
            .header("x-forwarded-proto", "https")
            .header("prefer", "respond-async");
        person.send(request.body(Body::empty()).unwrap()).await
    };
    let query = "_type=Location&_since=2026-01-01T00:00:00%2B02:00";
    let answer = send(&format!("/fhir/$export?{query}")).await;
    let status = answer.header("content-location");
    let id = id_of(status);
    let server = "https://practice.example.org";
    assert_eq!(status, format!("{server}/fhir/$export-status/{id}"));
    let manifest: Manifest = send(status.strip_prefix(server).unwrap())
        .await
        .json()
        .unwrap();
    assert_eq!(manifest.request, format!("{server}/fhir/$export?{query}"));
    let [file] = manifest.output.as_slice() else {
        panic!("{:?}", manifest.output)
    };
    assert_eq!(
        file.url,
        format!("{server}/fhir/$export-file/{id}/Location")
    );
}

/// An export takes long, and a program that waits for it would wait in vain.
#[tokio::test]
async fn whoever_does_not_come_back_for_an_export_gets_none() {
    let demo = demo().await;
    let person = demo.signed_in(administrator(&demo));
    let preferring = async |preferences: &[&str]| {
        let mut request = Request::get("/fhir/$export?_type=Location");
        for preference in preferences {
            request = request.header("prefer", *preference);
        }
        person.send(request.body(Body::empty()).unwrap()).await
    };
    for preferences in [&[][..], &["return=minimal"], &["wait=10"]] {
        let answer = preferring(preferences).await;
        assert_eq!(answer.status, 400, "{preferences:?}");
        let expected = ["required at Prefer: expected respond-async"];
        assert_eq!(complaints(&answer), expected, "{preferences:?}");
    }
    for preferences in [
        &["respond-async"][..],
        &["return=minimal, respond-async"],
        &["return=minimal", "respond-async"],
    ] {
        assert_eq!(preferring(preferences).await.status, 202, "{preferences:?}");
    }
}

/// The addresses of an export, with how each is asked.
fn doors(status: &str) -> [(Method, String); 5] {
    let id = id_of(status);
    [
        (Method::GET, path::EXPORT.to_owned()),
        (Method::GET, path::PATIENT_EXPORT.to_owned()),
        (Method::GET, path::export_status(id)),
        (Method::GET, path::export_file(id, "Patient")),
        (Method::DELETE, path::export_status(id)),
    ]
}

async fn knock(person: &Person<'_>, method: &Method, address: &str) -> Answered {
    let request = Request::builder().method(method).uri(address);
    let request = request.header("prefer", "respond-async");
    person.send(request.body(Body::empty()).unwrap()).await
}

/// Most who work here may see patients, at the sites they work at. An export has every patient of all sites.
#[tokio::test]
async fn an_export_takes_the_permission_for_all_sites() {
    let demo = demo().await;
    let administrator = demo.signed_in(administrator(&demo));
    let status = begin(&administrator, "/fhir/$export?_type=Patient").await;
    for role in ROLES.into_iter().filter(|role| *role != "admin") {
        let person = demo.signed_in_as(role);
        for (method, address) in doors(&status) {
            let answer = knock(&person, &method, &address).await;
            assert_eq!(answer.status, 403, "{role}: {method} {address}");
            let expected = "forbidden: This role does not hold the facility.all permission.";
            assert_eq!(complaints(&answer), [expected]);
        }
    }
    let answer = administrator.get(&status).await;
    assert_eq!(answer.status, 200, "it is still there");
}

/// Somebody with every permission may still use a program that was started for one patient.
#[tokio::test]
async fn a_token_for_less_than_all_patients_gets_no_export() {
    let demo = demo().await;
    let administrator = administrator(&demo);
    let person = demo.signed_in(administrator.clone());
    let status = begin(&person, "/fhir/$export?_type=Patient").await;
    let patient: Patient = demo.rows(&Filter::default()).await.unwrap().remove(0);

    let for_one = demo.signed_in(Principal {
        scopes: vec!["patient/*.read".to_owned(), "user/*.read".to_owned()],
        own_chart: Some(patient.id),
        ..administrator.clone()
    });
    for (method, address) in doors(&status) {
        let before = demo.trail().await.unwrap().len();
        let answer = knock(&for_one, &method, &address).await;
        assert_eq!(answer.status, 403, "{method} {address}");
        let expected = "forbidden: A patient-scoped token cannot run a bulk export. Read the chart through \
                        the Patient endpoints instead.";
        assert_eq!(complaints(&answer), [expected]);
        let why = json!({ "reason": "bulk export from a patient-scoped token" });
        assert_eq!(turned_away(&demo, before).await, [(address, why)]);
    }

    let without_patients = demo.signed_in(Principal {
        scopes: vec!["user/Observation.read".to_owned()],
        ..administrator
    });
    for (method, address) in doors(&status) {
        let before = demo.trail().await.unwrap().len();
        let answer = knock(&without_patients, &method, &address).await;
        assert_eq!(answer.status, 403, "{method} {address}");
        let expected = "forbidden: This token holds no scope permitting read on Patient.";
        assert_eq!(complaints(&answer), [expected]);
        let why = json!({ "reason": "scope", "type": "Patient", "interaction": "read" });
        assert_eq!(turned_away(&demo, before).await, [(address, why)]);
    }
    assert_eq!(person.get(&status).await.status, 200, "it is still there");
}

#[tokio::test]
async fn an_export_is_of_what_the_token_could_search_for() {
    let demo = demo().await;
    let person = demo.signed_in(Principal {
        scopes: [
            "user/Patient.read",
            "user/Location.s",
            "user/Organization.r",
        ]
        .map(str::to_owned)
        .into(),
        ..administrator(&demo)
    });
    let manifest = export(&person, path::EXPORT).await;
    let kinds: Vec<_> = manifest
        .output
        .iter()
        .map(|file| file.kind.as_str())
        .collect();
    assert_eq!(kinds, ["Patient", "Location"]);
    // Whoever asks for more by name hears about it. A file less would look like one with nothing in it.
    let before = demo.trail().await.unwrap().len();
    let answer = ask(
        &person,
        "/fhir/$export?_type=Patient,Condition,Organization",
    )
    .await;
    assert_eq!(answer.status, 403);
    let expected = "forbidden: This request may not export Condition, Organization. A type is exportable \
                    only where the token holds a search scope for it, the role holds its permission, and \
                    - at the patient level - the type is in the Patient compartment.";
    assert_eq!(complaints(&answer), [expected]);
    let types = ["Condition", "Organization"];
    let why = json!({ "reason": "bulk export of a type without a grant", "types": types });
    let expected = [(path::EXPORT.to_owned(), why)];
    assert_eq!(turned_away(&demo, before).await, expected);
}

#[tokio::test]
async fn an_export_is_narrowed_to_the_kinds_that_were_asked_for() {
    let demo = demo().await;
    let person = demo.signed_in(administrator(&demo));
    for query in [
        "_type=Location,Patient",
        "_type=Location&_type=Patient",
        "_type=,Patient,%20Location%20,,",
        "_type=Patient,Location,Patient",
    ] {
        let manifest = export(&person, &format!("/fhir/$export?{query}")).await;
        let kinds: Vec<_> = manifest
            .output
            .iter()
            .map(|file| file.kind.as_str())
            .collect();
        assert_eq!(kinds, ["Patient", "Location"], "{query}");
    }
    for (query, expected) in [
        (
            "_type=Patient,Nothing&_type=patient",
            &[
                "not-supported at _type: unsupported type Nothing",
                "not-supported at _type: unsupported type patient",
            ][..],
        ),
        // Every kind there is would be more than anybody meant who wrote this.
        ("_type=", &["invalid at _type: present but empty"]),
        (
            "_type=Patient&_type=",
            &["invalid at _type: present but empty"],
        ),
        ("_type=,", &["invalid at _type: present but empty"]),
        ("_type=%20", &["invalid at _type: present but empty"]),
        (
            "_typeFilter=Patient%3Fgender%3Dfemale&_type=Nothing&_count=5",
            &[
                "not-supported at _typeFilter: not a supported search parameter",
                "not-supported at _count: not a supported search parameter",
            ],
        ),
    ] {
        let answer = ask(&person, &format!("/fhir/$export?{query}")).await;
        assert_eq!(answer.status, 400, "{query}");
        assert_eq!(complaints(&answer), expected, "{query}");
    }
}

/// A program that has been here before asks for what is new, and what is left out then is lost to it.
#[tokio::test]
async fn an_export_has_what_has_changed_since_then_and_that_moment_is_part_of_it() {
    let demo = demo().await;
    let row = json!({
        "name": "Demonstration annexe",
        "code": "ANX",
        "timezone": "UTC",
        "country": "US",
        "active": true,
        "updatedAt": "2099-08-17T08:00:00.500Z",
    });
    let annexe: Facility = demo.insert(&row).await.unwrap();
    let person = demo.signed_in(administrator(&demo));
    let sites = async |since: &str| export_sites(&person, &format!("&_since={since}")).await.0;
    let annexe = [Value::from(annexe.id.to_string())];
    assert_eq!(sites("2099-08-17T08:00:00.500Z").await, annexe);
    assert_eq!(sites("%202099-08-17T10:00:00.5%2B02:00%20").await, annexe);
    // A file without a line would say that there is one that says nothing.
    assert!(sites("2099-08-17T08:00:00.501Z").await.is_empty());
    assert!(sites("2000-01-01T00:00:00Z").await.len() > 1);

    let unreadable = |text: &str| format!("invalid at _since: could not read {text} as an instant");
    for (since, expected) in [
        ("yesterday", unreadable("yesterday")),
        ("2026-08-17", unreadable("2026-08-17")),
        ("2026-08-17T08:00Z", unreadable("2026-08-17T08:00Z")),
        ("2026-08-17T08:00:00", unreadable("2026-08-17T08:00:00")),
        ("2026-02-30T00:00:00Z", unreadable("2026-02-30T00:00:00Z")),
        ("2026-08-17T24:00:00Z", unreadable("2026-08-17T24:00:00Z")),
        ("%20", unreadable(" ")),
        ("", "invalid at _since: present but empty".to_owned()),
        (
            "2026-08-17T08:00:00Z&_since=2026-08-18T08:00:00Z",
            "not-supported at _since: sent more than once".to_owned(),
        ),
    ] {
        let answer = ask(&person, &format!("/fhir/$export?_since={since}")).await;
        assert_eq!(answer.status, 400, "{since}");
        assert_eq!(complaints(&answer), [expected], "{since}");
    }
}

/// Nobody sees a change before it is finished, and then it says that it was made when it began.
#[tokio::test]
async fn what_was_being_written_during_an_export_is_in_the_next_one() {
    let demo = demo().await;
    let person = demo.signed_in(administrator(&demo));
    let row = json!({
        "name": "Demonstration annexe",
        "code": "ANX",
        "timezone": "UTC",
        "country": "US",
        "active": true,
    });
    let practice = demo.open().await.unwrap();
    let annexe: Facility = practice.insert(&row).await.unwrap();
    let id = Value::from(annexe.id.to_string());
    let before = Instant::now();
    let (first, until) = export_sites(&person, "").await;
    let after = Instant::now();
    assert!(!first.is_empty() && !first.contains(&id));
    // A change may take five minutes. An instant as it is sent has no more than three places after the point.
    let earlier = |moment: Instant, by| Instant::from(moment.checked_sub(by).unwrap());
    let allowed = Duration::from_secs(5 * 60);
    let earliest = earlier(before, allowed + Duration::from_millis(1));
    assert!((earliest..=earlier(after, allowed)).contains(&until));
    let which = Filter::default().is("id", annexe.id);
    let change = json!({ "updatedAt": until });
    practice.update::<Facility>(&which, &change).await.unwrap();
    practice.commit().await.unwrap();
    let (next, _) = export_sites(&person, &format!("&_since={until}")).await;
    assert!(next.contains(&id));
}

/// The row of a claim stays as it is when one of its lines changes, and the claim that is sent does not.
#[tokio::test]
async fn an_export_has_what_has_changed_in_one_of_its_parts() {
    let demo = practice().await;
    let line: ClaimLine = demo.rows(&Filter::default()).await.unwrap().remove(0);
    let practice = demo.open().await.unwrap();
    let change = json!({ "updatedAt": "2099-08-17T08:00:00.000Z" });
    let which = Filter::default().is("id", line.id);
    practice.update::<ClaimLine>(&which, &change).await.unwrap();
    practice.commit().await.unwrap();
    let person = demo.signed_in(administrator(&demo));
    let manifest = export(&person, "/fhir/$export?_since=2099-08-17T08:00:00Z").await;
    assert_eq!(kinds(&manifest.output), [("Claim", 1)]);
    let claims = fetch(&person, &manifest.output[0]).await;
    assert_eq!(claims[0]["id"], line.claim_id.to_string());
}

/// Whoever knows what an export is called may have it from a log.
#[tokio::test]
async fn an_export_is_there_for_whoever_asked_for_it_and_nobody_else() {
    let demo = demo().await;
    let administrator = administrator(&demo);
    let person = demo.signed_in(administrator.clone());
    let status = begin(&person, "/fhir/$export?_type=Patient,Location").await;
    let id = id_of(&status);
    let doors = &doors(&status)[2..];

    let colleague = demo.signed_in(Principal {
        subject: Uuid::now_v7().to_string(),
        ..administrator.clone()
    });
    let elsewhere = demo.signed_in(Principal {
        practice: Uuid::now_v7(),
        ..administrator.clone()
    });
    for stranger in [&colleague, &elsewhere] {
        for (method, address) in doors {
            let answer = knock(stranger, method, address).await;
            assert_eq!(answer.status, 404, "{method} {address}");
            assert_eq!(complaints(&answer), [NOT_THERE]);
        }
    }
    // The same as for one that nobody ever asked for.
    for other in [Uuid::now_v7().to_string(), "not-an-id".to_owned()] {
        for (method, address) in doors {
            let address = address.replace(&id.to_string(), &other);
            let answer = knock(&person, method, &address).await;
            assert_eq!(answer.status, 404, "{method} {address}");
            assert_eq!(complaints(&answer), [NOT_THERE]);
        }
    }

    // It is theirs, and they may have less now than when they asked for it.
    let with = |scopes: &[&str]| {
        demo.signed_in(Principal {
            scopes: scopes.iter().map(|scope| (*scope).to_owned()).collect(),
            ..administrator.clone()
        })
    };
    let less = with(&["user/Patient.read"]);
    for (method, address) in doors {
        let before = demo.trail().await.unwrap().len();
        let answer = knock(&less, method, address).await;
        assert_eq!(answer.status, 403, "{method} {address}");
        let expected = "forbidden: This export contains Location, which this token may not read. An export \
                        is retrievable only by an authorisation that could have created it.";
        assert_eq!(complaints(&answer), [expected]);
        let why = json!({
            "reason": "bulk export with a type without a grant",
            "types": ["Location"],
        });
        let expected = [(address.clone(), why)];
        assert_eq!(turned_away(&demo, before).await, expected);
    }
    let enough = with(&["user/Patient.read", "user/Location.s"]);
    let kept = look_at(&enough, &status).await;
    let have: Vec<_> = kept.output.iter().map(|file| file.kind.as_str()).collect();
    assert_eq!(have, ["Patient", "Location"]);
    fetch(&enough, &kept.output[1]).await;
}

#[tokio::test]
async fn an_export_is_kept_until_it_is_given_up_or_eight_others_have_come() {
    let demo = demo().await;
    let person = demo.signed_in(administrator(&demo));
    let address = "/fhir/$export?_type=Organization";
    let first = begin(&person, address).await;
    let missing = path::export_file(id_of(&first), "Patient");
    let answer = person.get(&missing).await;
    assert_eq!(answer.status, 404);
    assert_eq!(complaints(&answer), ["not-found: No such export file."]);
    let answer = knock(&person, &Method::DELETE, &first).await;
    assert_eq!((answer.status, answer.text().as_str()), (202, ""));
    for method in [Method::GET, Method::DELETE] {
        let answer = knock(&person, &method, &first).await;
        assert_eq!(answer.status, 404, "{method}");
        assert_eq!(complaints(&answer), [NOT_THERE]);
    }

    let mut kept = Vec::new();
    for _ in 0..9 {
        kept.push(begin(&person, address).await);
    }
    assert_eq!(person.get(&kept[0]).await.status, 404);
    for status in &kept[1..] {
        look_at(&person, status).await;
    }
}

/// Whoever has to say later what left the practice, and with whom, has nothing else to look at.
#[tokio::test]
async fn an_export_is_written_down_when_it_is_made_and_when_it_is_fetched() {
    let demo = demo().await;
    let person = demo.signed_in(administrator(&demo));
    let since = async |before: usize| -> Vec<AuditEvent> {
        let written = trail_since(&demo, before).await.into_iter();
        written
            .filter(|entry| entry.target_type == "Export")
            .collect()
    };
    let before = demo.trail().await.unwrap().len();
    let status = begin(&person, "/fhir/Patient/$export?_type=Patient,Coverage").await;
    let manifest = look_at(&person, &status).await;
    let written = since(before).await;
    let [made] = written.as_slice() else {
        panic!("{written:#?}")
    };
    assert_eq!(made.action, "export.created");
    assert_eq!(made.target_id, Some(id_of(&status).to_string()));
    assert_eq!(made.actor_id, person.user.to_string());
    let [patients, coverages] = manifest.output.as_slice() else {
        panic!("{:?}", manifest.output)
    };
    let metadata = made.metadata.as_ref().unwrap();
    assert_eq!(metadata["entry"], "/Patient/$export");
    let moment = manifest.transaction_time.to_string();
    assert_eq!(metadata["transactionTime"], moment);
    let expected = json!({ "Patient": patients.count, "Coverage": coverages.count });
    assert_eq!(metadata["exported"], expected);
    assert_eq!(metadata.get("truncated"), None);
    // Whoever asks later who has seen a patient finds this as well.
    let written = trail_since(&demo, before).await.into_iter();
    let mut read = written.filter(|entry| entry.action == "phi.read");
    let read = read.next().unwrap().metadata.unwrap();
    assert_eq!(read["targetCount"], patients.count + coverages.count);

    let before = demo.trail().await.unwrap().len();
    fetch(&person, coverages).await;
    let written = since(before).await;
    let [fetched] = written.as_slice() else {
        panic!("{written:#?}")
    };
    assert_eq!(fetched.action, "export.downloaded");
    assert_eq!(fetched.target_id, made.target_id);
    let metadata = fetched.metadata.as_ref().unwrap();
    assert_eq!(metadata["type"], "Coverage");
    assert_eq!(metadata["count"], coverages.count);
}

/// A list that ends too early looks like a complete one.
#[tokio::test]
async fn an_export_goes_on_to_the_last_page() {
    let pages_of_two = export::routes(RESOURCES, 2, export::AT_MOST);
    let demo = with(pages_of_two).await;
    let patients: Vec<Patient> = demo.rows(&Filter::default()).await.unwrap();
    let odd = !patients.len().is_multiple_of(2);
    let person = demo.signed_in(administrator(&demo));
    let mut expected: BTreeSet<_> = patients
        .iter()
        .map(|patient| patient.id.to_string())
        .collect();
    // Once the last page is full, and once it is not.
    for is_odd in [odd, !odd] {
        let manifest = export(&person, "/fhir/$export?_type=Patient").await;
        assert_eq!(kinds(&manifest.output), [("Patient", expected.len())]);
        assert_eq!(manifest.error, []);
        assert_eq!(expected.len() % 2 == 1, is_odd);
        let lines = fetch(&person, &manifest.output[0]).await;
        let have = lines
            .iter()
            .map(|line| line["id"].as_str().unwrap().to_owned());
        assert_eq!(have.collect::<BTreeSet<_>>(), expected);
        let site = patients[0].primary_facility_id.unwrap();
        let newcomer = newcomer(&demo, site).await;
        expected.insert(newcomer.id.to_string());
    }
}

/// There is a limit, and whoever gets less than there is has to know.
#[tokio::test]
async fn an_export_that_has_not_everything_says_so() {
    let demo = with(export::routes(RESOURCES, 1, 1)).await;
    let administrator = administrator(&demo);
    let person = demo.signed_in(administrator.clone());
    let sites = demo
        .rows::<Facility>(&Filter::default())
        .await
        .unwrap()
        .len();
    assert!(sites > 1);
    let before = demo.trail().await.unwrap().len();
    // There is one practice, which is as many as there may be.
    let manifest = export(&person, "/fhir/$export?_type=Organization,Location").await;
    assert_eq!(
        kinds(&manifest.output),
        [("Organization", 1), ("Location", 1)]
    );
    let [error] = manifest.error.as_slice() else {
        panic!("{:?}", manifest.error)
    };
    let said = format!(
        "This server exports at most 1 resources of a type in one job, and there are {sites} of Location. \
         None of the others is in this export, whether it has changed or not."
    );
    let expected = json!({
        "resourceType": "OperationOutcome",
        "issue": [{
            "severity": "warning",
            "code": "too-costly",
            "diagnostics": said,
            "expression": ["Location"],
        }],
    });
    assert_eq!(fetch(&person, error).await, [expected]);
    let expected = json!([{ "type": "Location", "exported": 1, "total": sites }]);
    assert_eq!(truncated(&demo, before).await, expected);

    // None of them has changed since then, and it still says how many the practice has.
    let address = "/fhir/$export?_type=Location&_since=2099-01-01T00:00:00Z";
    let before = demo.trail().await.unwrap().len();
    let status = begin(&person, address).await;
    let expected = json!([{ "type": "Location", "exported": 0, "total": sites }]);
    assert_eq!(truncated(&demo, before).await, expected);
    let manifest = look_at(&person, &status).await;
    assert_eq!(manifest.output, []);
    assert_eq!(kinds(&manifest.error), [("OperationOutcome", 1)]);
    let less = demo.signed_in(Principal {
        scopes: vec!["user/Patient.read".to_owned()],
        ..administrator
    });
    assert_eq!(less.get(&status).await.status, 403);
}

/// A resource as a test needs it. Those of the practice are never without a date, and nobody else is
/// writing while a test reads them.
struct Odd {
    name: &'static str,
    changed: Value,
    is_none: bool,
}

const fn odd(name: &'static str, changed: Value) -> Odd {
    Odd {
        name,
        changed,
        is_none: false,
    }
}

impl Source for Odd {
    const CHART: Chart = Chart::Shared;

    /// After each page somebody adds a row that comes before all others. So the last row of a page is the
    /// first of the next one as well.
    async fn page(
        _: &mut Records<'_>,
        _: &Filter,
        _: &[Order],
        paging: Paging,
    ) -> Result<Page<Self>, Problem> {
        let rows = [
            odd("old", json!("2026-01-01T00:00:00.000Z")),
            Self {
                is_none: true,
                ..odd("none", Value::Null)
            },
            odd("undated", Value::Null),
            odd("unreadable", json!("some time ago")),
            odd("new", json!("2026-08-01T00:00:00.000Z")),
        ];
        let Paging { page, page_size } = paging;
        let added = page - 1;
        let total = rows.len() as u64 + added;
        let rows = rows
            .into_iter()
            .skip((added * u64::from(page_size - 1)) as usize);
        let data = rows.take(page_size as usize).collect();
        let page = Pages {
            page,
            page_size,
            total,
            total_pages: total.div_ceil(page_size.into()),
        };
        Ok(Page { data, page })
    }

    async fn one(_: &mut Records<'_>, _: Uuid, _: Filter) -> Result<Self, Problem> {
        Err(Problem::not_found("Nobody reads one."))
    }
}

impl Resource for Odd {
    const KIND: &'static str = "Basic";
    const PROFILE: Option<&'static str> = None;
    const NEEDS: Permission = Permission::PatientRead;
    const PARAMETERS: &'static [Parameter] = &[];
    const ORDER: &'static [Order] = &[];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        if self.is_none {
            return Err("Basic/none is none.".to_owned());
        }
        let meta = json!({ "lastUpdated": self.changed });
        Ok(json!({ "resourceType": "Basic", "id": self.name, "meta": meta }))
    }
}

const ODD: &[Served] = &[Served::of::<Odd>()];

/// A program that gets something twice is better off than one that never gets it, and one that gets less than there
/// is has to know.
#[tokio::test]
async fn an_export_loses_nothing_without_a_word() {
    let demo = with(export::routes(ODD, 2, 4)).await;
    let person = demo.signed_in(administrator(&demo));
    let names = async |manifest: &Manifest| {
        let lines = fetch(&person, &manifest.output[0]).await.into_iter();
        lines
            .map(|line| line["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    // All but the first and the last are on two pages. The one that is no resource shortens both.
    let all = export(&person, path::EXPORT).await;
    assert_eq!(names(&all).await, ["old", "undated", "unreadable", "new"]);
    let withheld = json!({
        "severity": "warning",
        "code": "incomplete",
        "diagnostics": "Basic/none is none.",
        "expression": ["Basic"],
    });
    let outcome = json!({ "resourceType": "OperationOutcome", "issue": [withheld] });
    assert_eq!(fetch(&person, &all.error[0]).await, [outcome]);

    let new = export(&person, "/fhir/$export?_since=2026-08-01T00:00:00Z").await;
    assert_eq!(names(&new).await, ["undated", "unreadable", "new"]);
}

/// Both can be so at once, on the same page even, and only one of them is about how much there is.
#[tokio::test]
async fn an_export_gives_every_reason_why_something_is_missing() {
    let demo = with(export::routes(ODD, 3, 1)).await;
    let person = demo.signed_in(administrator(&demo));
    let before = demo.trail().await.unwrap().len();
    let manifest = export(&person, path::EXPORT).await;
    assert_eq!(kinds(&manifest.output), [("Basic", 1)]);
    assert_eq!(kinds(&manifest.error), [("OperationOutcome", 1)]);
    let outcome = fetch(&person, &manifest.error[0]).await.remove(0);
    let issues = outcome["issue"].as_array().unwrap().iter();
    let codes: Vec<_> = issues.map(|issue| &issue["code"]).collect();
    assert_eq!(codes, ["too-costly", "incomplete"]);
    let expected = json!([{
        "type": "Basic",
        "exported": 1,
        "total": 5,
        "withheld": ["Basic/none is none."],
    }]);
    assert_eq!(truncated(&demo, before).await, expected);
}

/// A program looks into the statement to find out where to ask.
#[tokio::test]
async fn the_statement_says_where_an_export_is_asked_for() {
    let demo = demo().await;
    let statement = get(&demo.stranger(), path::METADATA).await;
    let rest = &statement["rest"][0];
    let operation = |level: &str| {
        let definition = format!("http://hl7.org/fhir/uv/bulkdata/OperationDefinition/{level}");
        json!([{ "name": "export", "definition": definition }])
    };
    assert_eq!(rest["operation"], operation("export"));
    for resource in rest["resource"].as_array().unwrap() {
        let expected = (resource["type"] == "Patient").then(|| operation("patient-export"));
        assert_eq!(
            resource.get("operation"),
            expected.as_ref(),
            "{}",
            resource["type"]
        );
    }
}
