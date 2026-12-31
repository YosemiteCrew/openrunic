//! Checking a code system before a row of it is written. Every code here is invented: a real one
//! would put what is not allowed in this repository into it.

use std::{
    fs::{self, File},
    path::Path,
    process::Command,
};

use openrunic_database::Database as Openrunic;
use openrunic_ops::{Ended, Error, run};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::support::{Database, Folder, address, in_container};

const CONTENT: &str = r#"{"code":"1-1","display":"First invented concept"}
{"code":"2-2","display":"Second invented concept","isActive":false}
"#;

fn hash(content: &str) -> String {
    let hash = Sha256::digest(content);
    let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("sha256:{hash}")
}

/// A manifest for this content, with these fields instead of its own.
fn manifest(content: &str, fields: &Value) -> Value {
    let mut manifest = json!({
        "systemUri": "https://example.invalid/codes",
        "systemVersion": "1.0",
        "sourceName": "An invented publisher",
        "sourceReleaseDate": "2026-08-19",
        "contentHash": hash(content),
        "attestation": {
            "attestedBy": "A Person",
            "attestedAt": "2026-08-19T00:00:00+00:00",
            "licenceHeld": true,
            "licenceStatement": "This deployment holds a licence for the invented code system.",
        },
    });
    for (name, value) in fields.as_object().unwrap() {
        manifest[name] = value.clone();
    }
    manifest
}

/// Runs a command, and answers with whether it succeeded and what it said.
fn said(arguments: &[&str]) -> (bool, String) {
    let arguments: Vec<_> = arguments
        .iter()
        .map(|&argument| argument.to_owned())
        .collect();
    let mut output = Vec::new();
    let is_done = run(&arguments, &mut output).unwrap() == Ended::Done;
    (is_done, String::from_utf8(output).unwrap())
}

/// Checks a code system from these two files, and answers the same with `~` for their folder.
fn verified(manifest: &str, content: &str, more: &[&str]) -> (bool, String) {
    let folder = Folder::new();
    let manifest = folder.write("manifest.json", manifest);
    let content = folder.write("codes", content);
    let (manifest, content) = (manifest.to_str().unwrap(), content.to_str().unwrap());
    let arguments = [
        "terminology",
        "verify",
        "--manifest",
        manifest,
        "--content",
        content,
    ];
    let (is_done, said) = said(&[&arguments, more].concat());
    (is_done, said.replace(folder.path().to_str().unwrap(), "~"))
}

fn refused(manifest: &str, content: &str) -> String {
    let (is_done, said) = verified(manifest, content, &[]);
    assert!(!is_done, "{said}");
    said
}

#[test]
fn a_code_system_that_may_be_loaded_is_described() {
    let (is_done, said) = verified(&manifest(CONTENT, &json!({})).to_string(), CONTENT, &[]);
    // Who signed for it is what somebody asks years later, so it is on the screen too.
    let expected = format!(
        "\
Verified https://example.invalid/codes 1.0
  source        An invented publisher, released 2026-08-19
  rows          2
  content hash  {}
  attested by   A Person at 2026-08-19T00:00:00+00:00
  statement     This deployment holds a licence for the invented code system.
  Nothing written. Pass --emit <path> for the normalised rows.
",
        hash(CONTENT)
    );
    assert_eq!((is_done, said), (true, expected));
}

#[test]
fn a_reference_to_the_licence_is_shown_and_a_large_number_can_be_read() {
    for (count, shown) in [(999, "999"), (1000, "1,000"), (12_345, "12,345")] {
        let content: String = (0..count)
            .map(|code| format!("\t{code}\tInvented\t\t\t\n"))
            .collect();
        let mut manifest = manifest(&content, &json!({ "rowCount": count }));
        manifest["attestation"]["licenceReference"] = json!("Agreement 7");
        let (is_done, said) = verified(&manifest.to_string(), &content, &["--format", "tsv"]);
        assert!(is_done, "{said}");
        assert!(
            said.contains(&format!("\n  rows          {shown}\n")),
            "{said}"
        );
        assert!(
            said.contains("\n  reference     Agreement 7\n  Nothing written."),
            "{said}"
        );
    }
}

#[test]
fn the_rows_are_written_as_the_api_takes_them() {
    let folder = Folder::new();
    folder.write("manifest.json", manifest(CONTENT, &json!({})).to_string());
    folder.write("in/codes.ndjson", CONTENT);
    let arguments = "terminology verify --emit in/rows.ndjson --content in/codes.ndjson --manifest manifest.json";
    let arguments: Vec<_> = arguments.split(' ').collect();

    // Every path is taken from where it was typed.
    let said = folder
        .run_from("", "bin/openrunic-ops", &arguments)
        .succeeded();

    assert!(
        said.ends_with("\n  Wrote normalised rows to in/rows.ndjson\n"),
        "{said}"
    );
    let expected = r#"{"system":"https://example.invalid/codes","code":"1-1","display":"First invented concept","version":"1.0","isActive":true}
{"system":"https://example.invalid/codes","code":"2-2","display":"Second invented concept","version":"1.0","isActive":false}
"#;
    assert_eq!(folder.read("in/rows.ndjson"), expected);

    // Nowhere to write to is an error and not a success with nothing written.
    let arguments: Vec<_> = arguments
        .iter()
        .map(|word| word.replace("in/rows", "out/rows"))
        .collect();
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    let error = folder
        .run_from("", "bin/openrunic-ops", &arguments)
        .stopped();
    assert_eq!(
        error,
        "~/out/rows.ndjson: No such file or directory (os error 2)\n"
    );
}

/// The guide for whoever loads a code system.
const GUIDE: &str = include_str!("../../../../docs/terminology-loading.md");

#[test]
fn the_rows_go_into_the_table_as_the_guide_says() {
    let content = r#"{"code":"1-1","display":"\"Quoted\", 5 µg \\ day\tor more","parentCode":"1","properties":{"of":["a \"b\"\n",{"c":null}]}}
{"code":"2-2","display":"Second, invented concept","isActive":false}
"#;
    let folder = Folder::new();
    folder.write("manifest.json", manifest(content, &json!({})).to_string());
    folder.write("codes.ndjson", content);
    let arguments =
        "terminology verify --manifest manifest.json --content codes.ndjson --emit rows.ndjson";
    let arguments: Vec<_> = arguments.split(' ').collect();
    folder
        .run_from("", "bin/openrunic-ops", &arguments)
        .succeeded();

    let database = Database::new("");
    let openrunic = Openrunic::at(&address(&database.0)).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(openrunic.migrate("nobody_yet")).unwrap();
    let practice = "0198f000-0000-7000-8000-000000000001";
    database.ask(&format!(
        r#"INSERT INTO "Organisation" ("id", "slug", "name", "updatedAt")
            VALUES ('{practice}', 'testville', 'Testville Clinic', now())"#
    ));
    // The tables have every moment in universal time, whatever the server counts in.
    let elsewhere = format!("ALTER DATABASE {} SET timezone = 'Asia/Tokyo'", database.0);
    database.ask(&elsewhere);

    let (_, sql) = GUIDE.split_once("```sql\n").unwrap();
    let (sql, _) = sql.split_once("```").unwrap();
    let sql = sql.replace("<id of the practice>", practice);
    let load = || {
        let mut command = Command::new("sh");
        let psql = in_container().replace("shift 6; ", "");
        command.args(["-c", &psql, "sh", "psql", "-U", "postgres"]);
        command.args(["-d", &database.0, "-v", "ON_ERROR_STOP=1", "-c", &sql]);
        command.stdin(File::open(folder.path().join("rows.ndjson")).unwrap());
        command.output().unwrap()
    };
    let loaded = load();
    let complaint = String::from_utf8(loaded.stderr).unwrap();
    assert!(loaded.status.success(), "{complaint}");
    let said = String::from_utf8(loaded.stdout).unwrap();
    assert!(said.ends_with("\nINSERT 0 2\nCOMMIT\n"), "{said}");

    let there = || {
        let rows = database.ask(
            r#"SELECT jsonb_strip_nulls(jsonb_build_object('system', "system", 'code', "code", 'display', "display",
                    'version', "version", 'parentCode', "parentCode", 'isActive', "isActive"))
                    || CASE WHEN "properties" IS NULL THEN '{}' ELSE jsonb_build_object('properties', "properties") END
                FROM "TerminologyCode" WHERE "tenantId" = '0198f000-0000-7000-8000-000000000001'
                    AND "createdAt" = "updatedAt" AND now() AT TIME ZONE 'UTC' - "createdAt"
                        BETWEEN interval '0' AND interval '1 hour'
                ORDER BY "code""#,
        );
        let rows = rows.lines().map(|row| serde_json::from_str(row).unwrap());
        rows.collect::<Vec<Value>>()
    };
    let rows = folder.read("rows.ndjson");
    let rows: Vec<Value> = rows
        .lines()
        .map(|row| serde_json::from_str(row).unwrap())
        .collect();
    assert_eq!(there(), rows);

    // A code that is there already ends it, and nothing is there twice.
    assert!(!load().status.success());
    assert_eq!(there(), rows);

    // The API looks a code up in the release that was loaded first, and goes by the id for that.
    let next = folder.read("rows.ndjson").replace(r#""1.0""#, r#""2.0""#);
    folder.write("rows.ndjson", next);
    assert!(load().status.success());
    let ids =
        r#"SELECT "version", uuid_extract_version("id") FROM "TerminologyCode" ORDER BY "id""#;
    assert_eq!(database.ask(ids).trim_end(), "1.0|7\n1.0|7\n2.0|7\n2.0|7");
}

#[test]
fn what_was_begun_is_finished_when_nobody_can_read_about_it_any_more() {
    let folder = Folder::new();
    let manifest = folder.write("manifest.json", manifest(CONTENT, &json!({})).to_string());
    let content = folder.write("codes.ndjson", CONTENT);
    let rows = folder.path().join("rows.ndjson");
    let path = |path: &Path| path.to_str().unwrap().to_owned();
    let words = ["terminology", "verify", "--manifest", "--content", "--emit"];
    let [command, verify, by, of, to] = words.map(str::to_owned);
    let (manifest, content, rows) = (path(&manifest), path(&content), path(&rows));
    let arguments = [command, verify, by, manifest, of, content, to, rows];

    // It says what it read before it writes a row, and already that finds no room.
    let mut no_room: [u8; 0] = [];
    let error = run(&arguments, &mut no_room.as_mut_slice()).unwrap_err();

    assert!(matches!(error, Error::Output(_)), "{error}");
    assert_eq!(folder.read("rows.ndjson").lines().count(), 2);
}

#[test]
fn a_licence_nobody_signed_for_is_refused() {
    let mut unsigned = manifest(CONTENT, &json!({}));
    unsigned["attestation"]
        .as_object_mut()
        .unwrap()
        .remove("licenceHeld");
    let said = refused(&unsigned.to_string(), CONTENT);
    assert!(
        said.starts_with("Refused: ") && said.contains("\n  - attestation.licenceHeld: "),
        "{said}"
    );
}

#[test]
fn every_mistake_in_the_manifest_is_on_a_line_of_its_own() {
    let fields = json!({ "systemUri": "", "sourceReleaseDate": "last week" });
    let said = refused(&manifest(CONTENT, &fields).to_string(), CONTENT);
    let lines: Vec<_> = said.lines().collect();
    assert_eq!(lines.len(), 3, "{said}");
    assert!(lines[0].starts_with("Refused: "), "{said}");
    assert!(lines[1].starts_with("  - systemUri: "), "{said}");
    assert!(lines[2].starts_with("  - sourceReleaseDate: "), "{said}");
}

#[test]
fn a_file_that_is_not_the_one_described_is_refused_with_both_hashes() {
    let other = format!("sha256:{}", "0".repeat(64));
    let said = refused(
        &manifest(CONTENT, &json!({ "contentHash": other })).to_string(),
        CONTENT,
    );
    let expected = format!(
        "
  manifest says  {other}
  file is        {}
  The payload is not the file the manifest describes.
",
        hash(CONTENT)
    );
    assert!(
        said.starts_with("Refused: ") && said.ends_with(&expected),
        "{said}"
    );
}

#[test]
fn a_download_that_was_cut_short_is_refused() {
    let said = refused(
        &manifest(CONTENT, &json!({ "rowCount": 999 })).to_string(),
        CONTENT,
    );
    let expected =
        "\n  A truncated download reads as a smaller code system rather than as an error.\n";
    assert!(
        said.starts_with("Refused: ") && said.ends_with(expected),
        "{said}"
    );
}

#[test]
fn a_bad_row_is_named_with_its_line() {
    let content = format!("{CONTENT}not json at all\n{CONTENT}");
    let said = refused(&manifest(&content, &json!({})).to_string(), &content);
    let lines: Vec<_> = said.lines().collect();
    assert!(lines[0].starts_with("Refused: "), "{said}");
    assert!(lines[1].starts_with("  line 3: "), "{said}");
    assert!(lines[1].contains(" - "), "{said}");
    assert!(lines[2].starts_with("  line 4: "), "{said}");
}

#[test]
fn a_file_without_rows_or_without_text_is_refused() {
    let said = refused(&manifest("", &json!({})).to_string(), "");
    assert!(
        said.starts_with("Refused: ") && said.lines().count() == 1,
        "{said}"
    );
}

#[test]
fn a_manifest_that_is_not_json_is_refused_before_anything_else() {
    let said = refused("{ not json", "");
    let expected = "Refused: the manifest is not JSON (key must be a string at line 1 column 3).\n";
    assert_eq!(said, expected);
}

#[test]
fn a_file_that_cannot_be_read_is_named_with_the_reason() {
    let folder = Folder::new();
    let manifest = folder.write("manifest.json", manifest(CONTENT, &json!({})).to_string());
    let codes = folder.write("codes", CONTENT);
    let missing = folder.path().join("missing");
    let inside = codes.join("inside");
    let refused = |manifest: &std::path::Path, content: &std::path::Path| {
        let (manifest, content) = (manifest.to_str().unwrap(), content.to_str().unwrap());
        let (is_done, said) = said(&[
            "terminology",
            "verify",
            "--manifest",
            manifest,
            "--content",
            content,
        ]);
        assert!(!is_done);
        said.replace(folder.path().to_str().unwrap(), "~")
    };
    let files = [
        (
            missing.as_path(),
            codes.as_path(),
            "no such file: ~/missing",
        ),
        (&manifest, &missing, "no such file: ~/missing"),
        (folder.path(), &codes, "not a regular file: ~"),
        (
            &manifest,
            &inside,
            "~/codes/inside: Not a directory (os error 20)",
        ),
    ];
    for (manifest, content, reason) in files {
        let expected = format!("Refused: could not read the input ({reason}).\n");
        assert_eq!(refused(manifest, content), expected);
    }
    folder.set_mode("codes", 0o000);
    let said = refused(&manifest, &codes);
    folder.set_mode("codes", 0o644);
    let expected =
        "Refused: could not read the input (~/codes: Permission denied (os error 13)).\n";
    assert_eq!(said, expected);
    assert_eq!(fs::read_to_string(codes).unwrap(), CONTENT);
}

#[test]
fn how_to_ask_is_said_to_whoever_does_not_know() {
    let usage = "\
cargo ops terminology verify --manifest <path> --content <path>
                                 [--format ndjson|tsv] [--emit <path>]
";
    assert_eq!(said(&["terminology"]), (true, usage.to_owned()));
    assert_eq!(said(&["terminology", "--help"]), (true, usage.to_owned()));
    assert_eq!(said(&["terminology", "load"]), (false, usage.to_owned()));

    let both = "Both --manifest and --content are required.\n";
    for arguments in [
        &[][..],
        &["--manifest", "a"],
        &["--content", "a"],
        &["--content", "a", "--manifest"],
    ] {
        assert_eq!(
            said(&[&["terminology", "verify"], arguments].concat()),
            (false, both.to_owned())
        );
    }
    for format in ["csv", "NDJSON", ""] {
        let said = verified("", "", &["--format", format]);
        assert_eq!(
            said,
            (
                false,
                format!("Unknown format {format}. Use ndjson or tsv.\n")
            )
        );
    }
}
