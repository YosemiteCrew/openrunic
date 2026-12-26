//! The file beside a backup. By the time it is read it may have been to another machine and back, so
//! these are the shapes that must not get past the reader.

use openrunic_ops::{Error, manifest::read};
use serde_json::{Value, json};

use crate::support::Folder;

fn manifest() -> Value {
    json!({
        "formatVersion": 1,
        "createdAt": "2026-08-13T12:15:00.000Z",
        "archive": "openrunic-20260813T121500Z.dump",
        "archiveBytes": 4096,
        "archiveSha256": "a".repeat(64),
        "postgresVersion": "17.2",
        "database": "openrunic",
        "appliedMigrations": ["20260101000000_init"],
        "rowCounts": { "Patient": 20 },
        "totalRows": 20,
        "samplePatientId": null,
        "sampleChartDigests": {},
        "objectStores": [],
    })
}

/// The manifest with these fields instead of its own.
fn with(fields: &Value) -> Value {
    let mut manifest = manifest();
    for (name, value) in fields.as_object().unwrap() {
        manifest[name] = value.clone();
    }
    manifest
}

/// What is wrong with a manifest, one thing on a line.
fn problems(contents: &str) -> String {
    let folder = Folder::new();
    let path = folder.write("backup.manifest.json", contents);
    let error = read(&path).unwrap_err();
    assert!(
        matches!(&error, Error::Manifest(file, _) if *file == path),
        "{error}"
    );
    let error = error.to_string();
    // Every line starts with the file, because an operator may have been given several.
    let start = format!("{} ", path.display());
    let problems = error.lines().map(|line| line.strip_prefix(&start).unwrap());
    problems.collect::<Vec<_>>().join("\n")
}

const NOT_BESIDE_IT: &str = "A manifest may only name a file beside itself.";

#[test]
fn a_manifest_of_an_earlier_release_is_read() {
    let folder = Folder::new();
    let path = folder.write("backup.manifest.json", manifest().to_string());
    let read = read(&path).unwrap();
    assert_eq!(read.archive, "openrunic-20260813T121500Z.dump");
    assert_eq!((read.total_rows, read.sample_patient_id), (20, None));
    assert_eq!(serde_json::to_value(&read).unwrap(), manifest());
}

#[test]
fn an_archive_that_is_not_beside_it_is_refused() {
    let elsewhere = [
        "../../etc/passwd",
        "/etc/shadow",
        "nested/openrunic.dump",
        "openrunic.dump/",
        "..\\..\\secrets.dump",
        "C:\\secrets.dump",
        "..",
        ".",
        "",
    ];
    for archive in elsewhere {
        let archive = Value::from(archive);
        let expected = format!("names its archive as {archive}. {NOT_BESIDE_IT}");
        assert_eq!(
            problems(&with(&json!({ "archive": archive })).to_string()),
            expected
        );
    }
    let number = with(&json!({ "archive": 42 })).to_string();
    assert_eq!(
        problems(&number),
        format!("names its archive as 42. {NOT_BESIDE_IT}")
    );
}

#[test]
fn a_manifest_that_leaves_nothing_to_compare_is_refused() {
    let no_counts =
        "has no usable rowCounts, so a restore of it cannot be checked against anything";
    let no_history = "has no usable migration history";
    let no_digests = "names a sample patient but carries no chart digests for them, so the \
                      sample-chart check would pass without comparing anything";
    let malformed_digests = "has malformed sampleChartDigests";
    let patient = "0198f000-0000-7000-8000-000000000001";
    let manifests = [
        (
            json!({ "archiveSha256": "" }),
            "has no archive checksum, so its archive cannot be verified",
        ),
        (
            json!({ "archiveSha256": 7 }),
            "has no archive checksum, so its archive cannot be verified",
        ),
        (json!({ "rowCounts": {} }), no_counts),
        (json!({ "rowCounts": [] }), no_counts),
        (json!({ "rowCounts": null }), no_counts),
        (json!({ "rowCounts": { "Patient": "twenty" } }), no_counts),
        (
            json!({ "rowCounts": { "Patient": -1, "Encounter": 1.5 } }),
            no_counts,
        ),
        (
            json!({ "appliedMigrations": "20260101000000_init" }),
            no_history,
        ),
        (json!({ "appliedMigrations": [7, 8] }), no_history),
        (json!({ "samplePatientId": patient }), no_digests),
        (
            json!({ "samplePatientId": patient, "sampleChartDigests": { "Encounter": 7 } }),
            malformed_digests,
        ),
        (json!({ "sampleChartDigests": null }), malformed_digests),
        (
            json!({ "samplePatientId": 7 }),
            "has a malformed samplePatientId",
        ),
        (
            json!({ "samplePatientId": "' OR true", "sampleChartDigests": { "Encounter": "7" } }),
            "has a malformed samplePatientId",
        ),
        (
            json!({ "createdAt": "yesterday" }),
            "has a malformed createdAt",
        ),
        (json!({ "totalRows": -1 }), "has a malformed totalRows"),
        (
            json!({ "objectStores": "none" }),
            "has a malformed objectStores",
        ),
    ];
    for (fields, expected) in manifests {
        assert_eq!(problems(&with(&fields).to_string()), expected, "{fields}");
    }
}

#[test]
fn a_field_that_is_not_there_is_missed() {
    // The words for a field that has some of its own, or how every other is named.
    let words = [
        (
            "archive",
            "names its archive as null. A manifest may only name a file beside itself.",
        ),
        (
            "archiveSha256",
            "has no archive checksum, so its archive cannot be verified",
        ),
        (
            "rowCounts",
            "has no usable rowCounts, so a restore of it cannot be checked against anything",
        ),
        ("appliedMigrations", "has no usable migration history"),
        ("sampleChartDigests", "has malformed sampleChartDigests"),
    ];
    for name in manifest()
        .as_object()
        .unwrap()
        .keys()
        .filter(|name| *name != "formatVersion")
    {
        let mut manifest = manifest();
        manifest.as_object_mut().unwrap().remove(name);
        let expected = words.iter().find(|(field, _)| field == name);
        let expected = expected.map(|(_, words)| (*words).to_owned());
        let expected = expected.unwrap_or(format!("has a malformed {name}"));
        assert_eq!(problems(&manifest.to_string()), expected);
    }
}

#[test]
fn everything_that_is_wrong_is_said_at_once() {
    let manifest = with(&json!({ "archive": "../a", "archiveSha256": "", "rowCounts": {} }));
    let expected = "has no archive checksum, so its archive cannot be verified\n\
                    names its archive as \"../a\". A manifest may only name a file beside itself.\n\
                    has no usable rowCounts, so a restore of it cannot be checked against anything";
    assert_eq!(problems(&manifest.to_string()), expected);
}

#[test]
fn another_format_is_named_before_anything_else() {
    // The rest of it may well mean something else there.
    let formats = [json!(2), json!("1"), json!(null), json!(1.5), json!([1])];
    for format in formats {
        let manifest = with(&json!({ "formatVersion": format, "archive": 42 })).to_string();
        let expected = format!("declares backup format {format}; this build reads format 1");
        assert_eq!(problems(&manifest), expected);
    }
    let expected = "declares backup format null; this build reads format 1";
    assert_eq!(problems("{}"), expected);
}

#[test]
fn what_is_no_manifest_at_all_is_called_that() {
    for contents in [json!([manifest()]), json!("backup"), json!(7), json!(null)] {
        assert_eq!(problems(&contents.to_string()), "is not a backup manifest");
    }
    // Where it stops being readable is what somebody who edited it wants to know.
    let cut = &manifest().to_string()[..60];
    let problem = problems(cut);
    assert!(
        problem.starts_with("is not a backup manifest: EOF"),
        "{problem}"
    );
    assert!(problem.ends_with("at line 1 column 60"), "{problem}");
    assert!(problems("").starts_with("is not a backup manifest: EOF"));
}

#[test]
fn a_manifest_that_cannot_be_opened_is_named() {
    let folder = Folder::new();
    let path = folder.path().join("gone.manifest.json");
    let error = read(&path).unwrap_err();
    assert!(
        matches!(&error, Error::File(file, _) if *file == path),
        "{error}"
    );
}
