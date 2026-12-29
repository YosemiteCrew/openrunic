//! The codes a practice has loaded, and which of them count as what.

use std::{env, fs, process::Command};

use openrunic_api_platform::{
    path,
    terminology::{LookupAnswer, TerminologyCodeAnswer},
    value_sets::ValueSetAnswer,
};
use openrunic_database::tables::records::TerminologyCode;
use openrunic_schema::json;
use openrunic_terminology::{Concept, ContentHash, Format, load};
use serde_json::{Value, json};
use tokio::task::spawn_blocking;
use uuid::Uuid;

use crate::support::{column, entries, only_entry_since, practice, refused, told};

/// A code system that nobody publishes.
const SYSTEM: &str = "https://example.invalid/codes";

/// The code sets of a practice are its own, and it is the administrator who has the licences.
#[tokio::test]
async fn a_code_is_loaded_with_all_that_is_known_about_it() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let new = json!({
        "system": SYSTEM,
        "code": "HTN",
        "display": "Raised blood pressure",
        "version": "2026",
        "parentCode": "CIRC",
        "isActive": false,
        "properties": { "chapter": 9 },
    });
    let before = entries(&demo).await;
    let answer = admin.post(path::TERMINOLOGY, &new).await;
    let added: Value = told(&answer, 201);
    let code: TerminologyCodeAnswer = answer.json().unwrap();
    assert_eq!(answer.header("location"), path::terminology_code(code.id));
    assert_eq!(
        added,
        json!({
            "id": code.id,
            "system": SYSTEM,
            "code": "HTN",
            "display": "Raised blood pressure",
            "version": "2026",
            "parentCode": "CIRC",
            "isActive": false,
            "properties": { "chapter": 9 },
            "createdAt": code.created_at,
            "updatedAt": code.updated_at,
        })
    );
    let entry = only_entry_since(&demo, before).await;
    assert_eq!(entry.action, "terminology.code.created");
    assert_eq!(entry.metadata.unwrap()["code"], "HTN");
    assert_eq!(
        refused(&admin.post(path::TERMINOLOGY, &new).await, 409),
        [format!("The code HTN is already loaded from {SYSTEM}.")]
    );

    let empty = json!({ "system": SYSTEM, "code": "", "display": "Raised blood pressure" });
    let answer = admin.post(path::TERMINOLOGY, &empty).await;
    let expected = "code: Too small: expected string to have >=1 characters";
    assert_eq!(refused(&answer, 422)[1..], [expected]);

    // The same code in another release is another one, and one without a release has an empty one.
    let bare = json!({ "system": SYSTEM, "code": "HTN", "display": "Raised blood pressure" });
    let bare: TerminologyCodeAnswer = told(&admin.post(path::TERMINOLOGY, &bare).await, 201);
    assert_eq!((bare.version.as_str(), bare.is_active), ("", true));
    assert_eq!((bare.parent_code, bare.properties), (None, None));

    let address = path::terminology_code(code.id);
    let change = json!({ "display": "Hypertension", "isActive": true, "properties": {} });
    let changed: TerminologyCodeAnswer = told(&admin.patch(&address, &change).await, 200);
    let expected = TerminologyCodeAnswer {
        display: "Hypertension".to_owned(),
        is_active: true,
        properties: Some(serde_json::Map::new()),
        updated_at: changed.updated_at,
        ..code
    };
    assert_eq!(changed, expected);
    let read = demo.signed_in_as("clinician").get(&address).await;
    assert_eq!(told::<TerminologyCodeAnswer>(&read, 200), changed);
    let answer = admin.patch(&address, &json!({ "code": "BP" })).await;
    assert_eq!(refused(&answer, 422)[1..], [": Unrecognized key: \"code\""]);
}

/// `cargo ops terminology verify --emit` writes what it has checked, one code to a line.
#[tokio::test]
async fn every_row_that_was_checked_for_loading_is_taken_as_it_was_written() {
    let content = r#"{"code":"CIRC","display":"Diseases of the circulation"}
{"code":"HTN","display":"Raised blood pressure","parentCode":"CIRC","isActive":false,"properties":{"chapter":9}}
"#;
    let manifest = json!({
        "systemUri": SYSTEM,
        "systemVersion": "2026",
        "sourceName": "An invented publisher",
        "sourceReleaseDate": "2026-08-19",
        "contentHash": ContentHash::of(content.as_bytes()),
        "attestation": {
            "attestedBy": "A Person",
            "attestedAt": "2026-08-19T00:00:00+00:00",
            "licenceHeld": true,
            "licenceStatement": "This deployment holds a licence for the invented code system.",
        },
    });
    let system = load(manifest, content.as_bytes(), Format::Ndjson).unwrap();
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    for concept in &system.concepts {
        let row = json::write(concept).unwrap();
        let row: Value = serde_json::from_slice(&row).unwrap();
        let answer = admin.post(path::TERMINOLOGY, &row).await;
        let code: TerminologyCodeAnswer = told(&answer, 201);
        let taken = Concept {
            system: code.system,
            code: code.code,
            display: code.display,
            version: code.version,
            parent_code: code.parent_code,
            is_active: code.is_active,
            properties: code.properties,
        };
        assert_eq!(&taken, concept);
    }
}

/// The guide for whoever loads a code system.
const GUIDE: &str = include_str!("../../../../docs/terminology-loading.md");

/// Whoever loads a thousand codes is stopped in the middle now and then, and has to be able to go on.
#[tokio::test(flavor = "multi_thread")]
async fn the_guide_sends_every_row_and_goes_on_where_it_was_stopped() {
    let demo = practice().await;
    let address = demo.serve().await.unwrap();
    let (_, commands) = GUIDE.split_once("```bash\nwhile").unwrap();
    let (commands, _) = commands.split_once("```").unwrap();
    let commands = format!("while{commands}").replace("http://localhost:4000", &address);
    let folder = env::temp_dir().join(Uuid::new_v4().to_string());
    fs::create_dir(&folder).unwrap();
    let send = async |role: &str, rows: &[Value]| {
        let rows: String = rows.iter().map(|row| format!("{row}\n")).collect();
        fs::write(folder.join("rows.ndjson"), rows).unwrap();
        let mut shell = Command::new("sh");
        shell.args(["-c", &commands]).current_dir(&folder);
        shell.env("TOKEN", format!("token-of-{role}"));
        // The API that it asks is in this program and has to go on meanwhile.
        let ran = spawn_blocking(move || shell.output()).await.unwrap();
        String::from_utf8(ran.unwrap().stdout).unwrap()
    };
    let admin = demo.signed_in_as("admin");
    let there = format!("{}?system={SYSTEM}&sort=code", path::TERMINOLOGY);
    let row =
        |code: &str, display: &str| json!({ "system": SYSTEM, "code": code, "display": display });
    let odd = "\"Quoted\", 5 µg \\ day\tor $HOME, `date` and %s";
    let mut rows = [row("1", odd), row("2", &"x".repeat(257)), row("3", "Third")];

    // Where it stops, it shows the row and why that was not taken. Those after it have to wait.
    for (role, stopped, status) in [("clinician", 0, " 403\n"), ("admin", 1, " 422\n")] {
        let said = send(role, &rows).await;
        assert!(said.starts_with(&rows[stopped].to_string()), "{said}");
        assert!(said.ends_with(status), "{said}");
    }
    assert_eq!(column(&admin, &there, "display").await, [odd]);

    rows[1] = row("2", "Second");

    // Somebody else is loading the same code and may still think better of it. So it is not there yet.
    let other = demo.open().await.unwrap();
    let theirs = json!({ "system": SYSTEM, "code": "2", "display": "Theirs", "version": "" });
    other.insert::<TerminologyCode>(&theirs).await.unwrap();
    let said = send("admin", &rows).await;
    assert!(said.starts_with(&rows[1].to_string()), "{said}");
    assert!(said.ends_with(" 409\n"), "{said}");
    drop(other);

    assert_eq!(send("admin", &rows).await, "");
    assert_eq!(
        column(&admin, &there, "display").await,
        [odd, "Second", "Third"]
    );
    fs::remove_dir_all(folder).unwrap();
}

/// The column takes any JSON, and the answer promises an object.
#[tokio::test]
async fn properties_that_are_no_object_are_left_out() {
    let demo = practice().await;
    let row = json!({
        "system": SYSTEM,
        "code": "LIST",
        "display": "Kept as a list",
        "properties": ["chapter", 9],
    });
    let row = demo.insert::<TerminologyCode>(&row).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let answer = clinician.get(&path::terminology_code(row.id)).await;
    let code: TerminologyCodeAnswer = told(&answer, 200);
    assert_eq!((code.code.as_str(), code.properties), ("LIST", None));
}

#[tokio::test]
async fn a_list_of_codes_is_searched_and_sorted() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let other = "https://example.invalid/other";
    for (system, code, display, is_active) in [
        (SYSTEM, "A1", "Zz third", true),
        (SYSTEM, "A2", "Zz first", false),
        (other, "A1", "Zz second", true),
    ] {
        let new =
            json!({ "system": system, "code": code, "display": display, "isActive": is_active });
        told::<TerminologyCodeAnswer>(&admin.post(path::TERMINOLOGY, &new).await, 201);
    }
    let clinician = demo.signed_in_as("clinician");
    let shown = async |query: &str| {
        let address = format!("{}?{query}", path::TERMINOLOGY);
        let names = column(&clinician, &address, "display").await.join(" ");
        names.replace("Zz ", "")
    };
    assert_eq!(shown("q=zz").await, "first second third");
    assert_eq!(shown("q=zz&order=desc").await, "third second first");
    assert_eq!(shown("q=zz&sort=createdAt").await, "third first second");
    assert!(
        shown("q=zz&sort=code&order=desc")
            .await
            .starts_with("first")
    );
    assert_eq!(shown(&format!("system={SYSTEM}")).await, "first third");
    assert_eq!(shown(&format!("system={SYSTEM}&code=A1")).await, "third");
    assert_eq!(shown("q=zz&isActive=true").await, "second third");
    assert_eq!(shown("q=zz&isActive=false").await, "first");
}

/// A chart keeps the code and its system whether or not anybody has loaded what it means.
#[tokio::test]
async fn a_code_is_looked_up() {
    let demo = practice().await;
    // The same letters mean something else in another system, and that one was loaded first.
    for (system, version, display) in [
        ("https://example.invalid/other", "2024", "Heat therapy"),
        (SYSTEM, "2025", "Raised blood pressure"),
        (SYSTEM, "2026", "Hypertension"),
    ] {
        let new =
            json!({ "system": system, "code": "HTN", "display": display, "version": version });
        demo.insert::<TerminologyCode>(&new).await.unwrap();
    }
    let clinician = demo.signed_in_as("clinician");
    let look_up = |code: &str| format!("{}?system={SYSTEM}&code={code}", path::LOOKUP);
    let found = clinician.get(&look_up("HTN")).await;
    let found: LookupAnswer = told(&found, 200);
    let expected = LookupAnswer {
        system: SYSTEM.to_owned(),
        code: "HTN".to_owned(),
        display: "Raised blood pressure".to_owned(),
        version: "2025".to_owned(),
        is_active: true,
    };
    assert_eq!(found, expected);
    assert_eq!(
        refused(&clinician.get(&look_up("DM")).await, 404),
        [format!(
            "The code DM from {SYSTEM} is not loaded in this deployment."
        )]
    );
    let without = clinician.get(&format!("{}?code=HTN", path::LOOKUP)).await;
    assert_eq!(
        refused(&without, 400),
        [
            "The query string is not valid.",
            "system: Invalid input: expected string, received undefined"
        ]
    );
}

fn hypertension() -> Value {
    json!({
        "url": "https://example.invalid/sets/hypertension",
        "name": "Hypertension",
        "description": "Who should have their blood pressure under control",
        "definition": {
            "url": "https://example.invalid/sets/hypertension",
            "include": [{ "system": SYSTEM, "parentCode": "CIRC" }],
            "exclude": [{ "system": SYSTEM, "codes": ["HYPO"] }],
        },
    })
}

#[tokio::test]
async fn a_value_set_is_loaded_and_kept_as_it_was_sent() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let new = hypertension();
    let before = entries(&demo).await;
    let answer = admin.post(path::VALUE_SETS, &new).await;
    let added: Value = told(&answer, 201);
    let set: ValueSetAnswer = answer.json().unwrap();
    assert_eq!(answer.header("location"), path::value_set(set.id));
    assert_eq!(
        added,
        json!({
            "id": set.id,
            "url": new["url"],
            "name": new["name"],
            "description": new["description"],
            "definition": new["definition"],
            "createdAt": set.created_at,
            "updatedAt": set.updated_at,
        })
    );
    assert_eq!(
        only_entry_since(&demo, before).await.action,
        "terminology.created"
    );
    let twice = admin.post(path::VALUE_SETS, &new).await;
    let url = "https://example.invalid/sets/hypertension";
    assert_eq!(
        refused(&twice, 409),
        [format!("A value set with the URL {url} already exists.")]
    );

    let address = path::value_set(set.id);
    let definition = json!({ "url": "other", "include": [{ "system": SYSTEM }] });
    let change = json!({ "name": "Raised blood pressure", "definition": definition });
    let changed: ValueSetAnswer = told(&admin.patch(&address, &change).await, 200);
    let expected = ValueSetAnswer {
        name: Some("Raised blood pressure".to_owned()),
        definition,
        updated_at: changed.updated_at,
        ..set
    };
    assert_eq!(changed, expected);
    let read = demo.signed_in_as("read-only").get(&address).await;
    assert_eq!(told::<ValueSetAnswer>(&read, 200), changed);
    let answer = admin
        .patch(&address, &json!({ "url": "https://example.invalid" }))
        .await;
    assert_eq!(refused(&answer, 422)[1..], [": Unrecognized key: \"url\""]);
    assert_eq!(
        refused(&admin.patch(&address, &json!({})).await, 422).len(),
        2
    );
}

/// A misspelled rule that is quietly left out makes a set wider than anybody meant, and the first to
/// notice would be whoever reads a report made of it.
#[tokio::test]
async fn rules_that_nobody_can_follow_are_refused() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let set: ValueSetAnswer = told(&admin.post(path::VALUE_SETS, &hypertension()).await, 201);
    for (definition, expected) in [
        (
            json!({ "url": "a", "include": [{ "system": SYSTEM, "parentcode": "CIRC" }] }),
            "definition.include.0: Unrecognized key: \"parentcode\"",
        ),
        (
            json!({ "url": "a", "include": [] }),
            "definition.include: Too small: expected array to have >=1 items",
        ),
        (
            json!({ "include": [{ "system": SYSTEM }] }),
            "definition.url: Invalid input: expected string, received undefined",
        ),
    ] {
        let mut new = hypertension();
        new["url"] = json!("https://example.invalid/sets/other");
        new["definition"] = definition.clone();
        for answer in [
            admin.post(path::VALUE_SETS, &new).await,
            admin
                .patch(
                    &path::value_set(set.id),
                    &json!({ "definition": definition }),
                )
                .await,
        ] {
            assert_eq!(
                refused(&answer, 422),
                ["The request body failed validation.", expected]
            );
        }
    }
}

#[tokio::test]
async fn a_list_of_value_sets_finds_the_one_with_an_address() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    for name in ["b", "c", "a"] {
        let mut new = hypertension();
        new["url"] = json!(format!("https://example.invalid/sets/{name}"));
        told::<ValueSetAnswer>(&admin.post(path::VALUE_SETS, &new).await, 201);
    }
    let urls = async |query: &str| {
        let address = format!("{}?{query}", path::VALUE_SETS);
        let urls = column(&admin, &address, "url").await.join(" ");
        urls.replace("https://example.invalid/sets/", "")
    };
    assert_eq!(urls("").await, "a b c");
    assert_eq!(urls("order=desc").await, "c b a");
    assert_eq!(urls("sort=createdAt").await, "b c a");
    assert_eq!(urls("url=https://example.invalid/sets/c").await, "c");
    assert_eq!(urls("url=https://example.invalid/sets").await, "");
}
