//! What is so for every kind of resource there is.
//!
//! These tests go through [`RESOURCES`], so whoever adds a kind of resource to the list has them already
//! and changes nothing here. What a kind of resource has of its own is tested in a file of its own.

use std::collections::{BTreeMap, BTreeSet};

use openrunic_api_core::{Principal, limits::Chart, testing::Person};
use openrunic_api_fhir::{
    RESOURCES,
    parameter::{Kind, Parameter},
    path,
    resource::Served,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    practice::practice,
    support::{complaints, demo, found, get, ids, link, somebody_with_every_role, turned_away},
};

#[tokio::test]
async fn every_door_is_shut_to_whoever_has_no_business_there() {
    demo().await.check_gates().await.unwrap();
}

/// Where all of a kind is listed, so many on a page. Every request here is written into the audit trail as
/// well, so of that it is what the demo practice came with.
fn list(kind: &str, count: u8) -> String {
    let only = match kind {
        "Provenance" => "&recorded=lt2026-10-01",
        _ => "",
    };
    format!("{}?_count={count}{only}", path::resources(kind))
}

/// Everything there is of a kind.
async fn everything(person: &Person<'_>, kind: &str) -> Value {
    let all = get(person, &list(kind, 100)).await;
    let total = all["total"].as_u64().unwrap();
    assert!(
        (1..=100).contains(&total),
        "the practice has {total} of {kind}, and these tests need some and all on one page"
    );
    all
}

#[tokio::test]
async fn every_resource_is_found_and_read_as_what_it_is() {
    let demo = practice().await;
    let person = demo.signed_in(somebody_with_every_role(&demo));
    for Served { kind, .. } in RESOURCES {
        let all = everything(&person, kind).await;
        for resource in found(&all) {
            assert_eq!(resource["resourceType"], *kind);
            let id = resource["id"].as_str().unwrap();
            assert_eq!(get(&person, &path::resource(kind, id)).await, resource);
        }
    }
}

#[tokio::test]
async fn turning_the_pages_shows_every_resource_once() {
    let demo = practice().await;
    let person = demo.signed_in(somebody_with_every_role(&demo));
    for Served { kind, .. } in RESOURCES {
        let all = everything(&person, kind).await;
        let mut seen = Vec::new();
        let mut next = Some(list(kind, 3));
        while let Some(address) = next {
            let page = get(&person, &address).await;
            assert_eq!(page["total"], all["total"], "{address}");
            seen.extend(ids(&page));
            next = link(&page, "next");
        }
        assert_eq!(seen, ids(&all), "{kind}");
        let once: BTreeSet<_> = seen.iter().collect();
        assert_eq!(once.len(), seen.len(), "{kind}");
    }
}

/// Every text in a resource with the place it stands at, `code.coding.code`. Where it is a reference, what it
/// refers to is part of the place, because one list can hold a patient, a clinician and a room.
fn texts(value: &Value, place: &str, found: &mut Vec<(String, String)>) {
    match value {
        Value::String(text) => {
            let referred = text
                .split_once('/')
                .filter(|_| place.ends_with(".reference"));
            let kind = referred.map(|(kind, _)| kind).unwrap_or_default();
            found.push((format!("{place}{kind}"), text.clone()));
        }
        Value::Array(values) => values.iter().for_each(|value| texts(value, place, found)),
        Value::Object(fields) => {
            for (name, value) in fields {
                texts(value, &format!("{place}.{name}"), found);
            }
        }
        _ => {}
    }
}

/// Asks for something that nobody has, and then for what stands in the resources. A parameter is right when
/// there is a place in them for which it finds those that have it there and no other.
async fn narrows(person: &Person<'_>, kind: &str, parameter: &Parameter) -> Result<(), String> {
    let ask = async |sought: &str| {
        let sought = url::form_urlencoded::byte_serialize(sought.as_bytes()).collect::<String>();
        // Nothing can be asked for twice.
        let list = match parameter.name {
            "recorded" => format!("{}?_count=100", path::resources(kind)),
            _ => list(kind, 100),
        };
        person
            .get(&format!("{list}&{}={sought}", parameter.name))
            .await
    };
    let nobodys = match parameter.kind {
        Kind::Date => "1800-01-01".to_owned(),
        Kind::Reference => Uuid::now_v7().to_string(),
        Kind::String | Kind::Token => "nobody-has-this".to_owned(),
    };
    let answer = ask(&nobodys).await;
    let finds_nothing = answer.status == 200;
    if finds_nothing {
        let total = answer.json::<Value>().unwrap()["total"].clone();
        if total != 0 {
            return Err(format!("it finds {total} for {nobodys}, which nobody has"));
        }
    } else {
        // Whose records are asked for has to be somebody they look after.
        let refusal = match parameter.name {
            "patient" => 404,
            _ => 400,
        };
        if answer.status != refusal {
            return Err(format!("it answers {} for {nobodys}", answer.status));
        }
    }

    let all = found(&everything(person, kind).await);
    // Where, what, and which of the resources have it there.
    let mut places: BTreeMap<String, BTreeMap<String, BTreeSet<usize>>> = BTreeMap::new();
    for (index, resource) in all.iter().enumerate() {
        let mut found = Vec::new();
        texts(resource, "", &mut found);
        for (place, text) in found {
            let sought = match parameter.kind {
                // What is asked for is a day, and what stands there a moment of it.
                Kind::Date => text.get(..10).unwrap_or_default().to_owned(),
                Kind::Reference | Kind::String | Kind::Token => text,
            };
            let those = places.entry(place).or_default().entry(sought).or_default();
            those.insert(index);
        }
    }
    for texts in places.into_values() {
        let some = texts.iter().find(|(_, those)| those.len() < all.len());
        let Some((sought, those)) = some.or_else(|| texts.iter().next()) else {
            continue;
        };
        // When all have the same there, it shows only together with what nobody has that it is looked at.
        if those.len() == all.len() && !finds_nothing {
            continue;
        }
        let answer = ask(sought).await;
        if answer.status != 200 {
            continue;
        }
        let expected: BTreeSet<_> = those
            .iter()
            .map(|index| all[*index]["id"].as_str().unwrap().to_owned())
            .collect();
        let found: BTreeSet<_> = ids(&answer.json().unwrap()).into_iter().collect();
        if found == expected {
            return Ok(());
        }
    }
    let why = "nothing that stands in the resources finds those that have it, and no others. When it is the \
               same in all of them, practice.rs needs one that differs";
    Err(why.to_owned())
}

/// A parameter that is declared and does nothing would answer a question about one patient with the records
/// of all of them, and nobody who asked could tell.
#[tokio::test]
async fn every_parameter_finds_what_it_is_about_and_nothing_else() {
    let demo = practice().await;
    let person = demo.signed_in(somebody_with_every_role(&demo));
    let mut wrong = Vec::new();
    for served in RESOURCES {
        for parameter in served.parameters {
            if let Err(why) = narrows(&person, served.kind, parameter).await {
                wrong.push(format!("{}?{}: {why}", served.kind, parameter.name));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn every_resource_refuses_a_search_that_it_cannot_answer_as_a_whole() {
    let demo = demo().await;
    let person = demo.signed_in(somebody_with_every_role(&demo));
    for served in RESOURCES {
        let list = path::resources(served.kind);
        let refused = async |query: &str| {
            let answer = person.get(&format!("{list}?{query}")).await;
            assert_eq!(answer.status, 400, "{list}?{query}");
            complaints(&answer)
        };
        let names: Vec<_> = served.parameters.iter().map(|p| p.name).collect();
        let every = |message: &str| -> Vec<String> {
            let names = names.iter();
            names.map(|name| message.replace("{}", name)).collect()
        };
        let empty = every("{}=").join("&");
        let expected = every("invalid at {}: present but empty");
        assert_eq!(refused(&empty).await, expected, "{list}");
        let twice = every("{}=1&{}=2").join("&");
        let expected = every("not-supported at {}: sent more than once");
        assert_eq!(refused(&twice).await, expected, "{list}");
        let unknown = ["_has:Condition:patient:code", "_include", "patient.name"];
        let expected = unknown
            .map(|name| format!("not-supported at {name}: not a supported search parameter"));
        let query = unknown.map(|name| format!("{name}=1")).join("&");
        assert_eq!(refused(&query).await, expected, "{list}");
        if names.contains(&"patient") {
            let expected = ["invalid at patient: expected a UUID"];
            assert_eq!(refused("patient=does-not-exist").await, expected, "{list}");
        }
    }
}

fn is_in_a_chart(served: &Served) -> bool {
    !matches!(served.chart, Chart::Shared | Chart::Staff)
}

/// Whoever wrote the resource did not have to think of it.
#[tokio::test]
async fn no_chart_is_open_to_somebody_who_does_not_look_after_the_patient() {
    let demo = practice().await;
    let person = demo.signed_in(somebody_with_every_role(&demo));
    let stranger = demo.signed_in(Principal {
        subject: Uuid::now_v7().to_string(),
        roles: vec!["read-only".to_owned()],
        facilities: Vec::new(),
        ..demo.principal("clinician")
    });
    for served in RESOURCES.iter().filter(|served| is_in_a_chart(served)) {
        let kind = served.kind;
        let all = ids(&everything(&person, kind).await);
        for id in all.iter().take(5) {
            let answer = stranger.get(&path::resource(kind, id)).await;
            assert_eq!(answer.status, 404, "{kind}/{id}");
            let expected = [format!("not-found: No such {kind}.")];
            assert_eq!(complaints(&answer), expected);
        }
        // The index of the patients is there so that somebody can be found who has not been here.
        if kind != "Patient" {
            let answer = stranger.get(&path::resources(kind)).await;
            let shows_nothing = answer.status == 404
                || (answer.status == 200 && found(&answer.json().unwrap()).is_empty());
            assert!(shows_nothing, "{kind}: {}", answer.text());
        }
    }
}

#[tokio::test]
async fn a_patient_finds_only_what_is_in_their_own_chart() {
    let demo = practice().await;
    let person = demo.principal("patient-portal");
    let own = person.own_chart.unwrap();
    let theirs = person.permissions();
    let person = demo.signed_in(person);
    let staff = demo.signed_in(somebody_with_every_role(&demo));
    let is_theirs = |served: &&Served| is_in_a_chart(served) && theirs.contains(&served.needs);
    for served in RESOURCES.iter().filter(is_theirs) {
        let kind = served.kind;
        let is_own = |resource: &Value| {
            let mut stands = Vec::new();
            texts(resource, "", &mut stands);
            let reference = format!("Patient/{own}");
            let is_own = |(_, text): &(String, String)| *text == reference;
            (kind == "Patient" && resource["id"] == own.to_string()) || stands.iter().any(is_own)
        };
        let page = found(&get(&person, &format!("{}?_count=100", path::resources(kind))).await);
        assert!(
            !page.is_empty(),
            "nothing of {kind} is theirs, and this shows nothing"
        );
        assert!(page.iter().all(is_own), "{kind}");
        let of_others = found(&everything(&staff, kind).await);
        for resource in of_others
            .iter()
            .filter(|resource| !is_own(resource))
            .take(3)
        {
            let id = resource["id"].as_str().unwrap();
            let answer = person.get(&path::resource(kind, id)).await;
            assert_eq!(answer.status, 404, "{kind}/{id}");
        }
    }
}

#[tokio::test]
async fn a_program_does_only_what_its_token_was_given_for() {
    let demo = practice().await;
    let everything = somebody_with_every_role(&demo);
    let with = |scopes: &[&str]| {
        demo.signed_in(Principal {
            scopes: scopes.iter().map(|&scope| scope.to_owned()).collect(),
            ..everything.clone()
        })
    };
    let without = with(&[]);
    let for_another = with(&["user/Medication.read", "user/Medication.rs", "openid"]);
    let for_some = |kind: &str| with(&[&format!("user/{kind}.rs?_id=1")]);
    let before = demo.trail().await.unwrap().len();
    let mut refused = Vec::new();
    for Served { kind, .. } in RESOURCES {
        let list = path::resources(kind);
        let one = path::resource(kind, Uuid::now_v7());
        for person in [&without, &for_another, &for_some(kind)] {
            for (address, called) in [(&list, "search"), (&one, "read")] {
                let answer = person.get(address).await;
                assert_eq!(answer.status, 403, "{address}");
                let said = format!("This token holds no scope permitting {called} on {kind}.");
                assert_eq!(complaints(&answer), [format!("forbidden: {said}")]);
                let why = json!({ "reason": "scope", "type": kind, "interaction": called });
                refused.push((address.clone(), why));
            }
        }
        let theirs = with(&[&format!("user/{kind}.read")]);
        assert_eq!(theirs.get(&list).await.status, 200, "{list}");
        assert_eq!(theirs.get(&one).await.status, 404, "{one}");
    }
    // A program that asks for what it was not given is something that the practice wants to hear of.
    assert_eq!(turned_away(&demo, before).await, refused);
}
