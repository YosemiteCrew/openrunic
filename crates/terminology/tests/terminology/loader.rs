//! What a file has to be before a code in it is used.

use openrunic_terminology::{
    COLUMNS, CodeSystem, Concept, ContentHash, Format, LoadError, MAX_REPORTED_ROWS, RowProblem,
    RowProblemKind, load,
};
use serde_json::{Value, json};

const DEMO: &str = "http://example.invalid/fs/demo-codes";
const JSON: &str = r#"{"code":"DX-1","display":"Invented condition one"}
{"code":"DX-2","display":"Invented condition two","parentCode":"DX-1","isActive":false}"#;
const TSV: &str =
    "\tDX-1\tInvented condition one\t\t\t\n\tDX-2\tInvented condition two\t\tDX-1\tfalse";

fn manifest(content: impl AsRef<[u8]>) -> Value {
    json!({
        "systemUri": DEMO,
        "systemVersion": "2026-01",
        "sourceName": "demo-codes 2026-01 export",
        "sourceReleaseDate": "2026-01-15",
        "contentHash": ContentHash::of(content.as_ref()),
        "attestation": {
            "attestedBy": "Testina Patientsson",
            "attestedRole": "Practice manager",
            "attestedAt": "2026-08-13T09:00:00Z",
            "licenceHeld": true,
            "licenceStatement": "This practice holds a current licence for this content.",
            "licenceReference": "AGREEMENT-0001",
        },
    })
}

/// Loads a file whose manifest differs from a good one in one place.
fn load_with(content: &str, at: &str, value: Value) -> Result<CodeSystem, LoadError> {
    let mut manifest = manifest(content);
    let (parent, field) = at.rsplit_once('/').unwrap();
    manifest.pointer_mut(parent).unwrap()[field] = value;
    load(manifest, content.as_bytes(), Format::Ndjson)
}

fn read(content: &str, format: Format) -> Result<Vec<Concept>, LoadError> {
    load(manifest(content), content.as_bytes(), format).map(|loaded| loaded.concepts)
}

fn problems(content: &str, format: Format) -> Vec<RowProblem> {
    match read(content, format) {
        Err(LoadError::InvalidRows { problems, .. }) => problems,
        other => panic!("{other:?}"),
    }
}

/// The only problem a file has.
fn problem(content: &str, format: Format) -> (usize, RowProblemKind, String) {
    let mut problems = problems(content, format);
    let only = problems.pop().unwrap();
    assert_eq!(problems, []);
    (only.line, only.kind, only.message)
}

fn expected() -> Vec<Concept> {
    let first = Concept {
        system: DEMO.to_owned(),
        code: "DX-1".to_owned(),
        display: "Invented condition one".to_owned(),
        version: "2026-01".to_owned(),
        is_active: true,
        ..Concept::default()
    };
    let second = Concept {
        code: "DX-2".to_owned(),
        display: "Invented condition two".to_owned(),
        parent_code: Some("DX-1".to_owned()),
        is_active: false,
        ..first.clone()
    };
    vec![first, second]
}

mod reading {
    use super::*;

    #[test]
    fn both_formats_give_the_same_codes() {
        assert_eq!(read(JSON, Format::Ndjson), Ok(expected()));
        assert_eq!(read(TSV, Format::Tsv), Ok(expected()));
    }

    /// An operator chooses between these names.
    #[test]
    fn a_format_has_the_name_its_files_end_with() {
        let named = |name| serde_json::from_value::<Format>(json!(name));
        assert_eq!(named("ndjson").unwrap(), Format::Ndjson);
        assert_eq!(named("tsv").unwrap(), Format::Tsv);
        assert!(named("csv").is_err());
    }

    #[test]
    fn the_manifest_comes_back_with_the_codes() {
        let loaded = load(manifest(JSON), JSON.as_bytes(), Format::Ndjson).unwrap();
        assert_eq!(loaded.manifest.system_uri, DEMO);
        assert_eq!(
            loaded.manifest.content_hash,
            ContentHash::of(JSON.as_bytes())
        );
        assert_eq!(
            loaded.manifest.attestation.attested_by,
            "Testina Patientsson"
        );
        assert_eq!(
            loaded.manifest.attestation.attested_at.to_rfc3339(),
            "2026-08-13T09:00:00+00:00"
        );
    }

    #[test]
    fn a_header_is_skipped_once_and_only_when_it_is_exact() {
        let header = COLUMNS.join("\t");
        assert_eq!(
            read(&format!("{header}\n{TSV}"), Format::Tsv),
            Ok(expected())
        );
        assert_eq!(
            read(&format!("\n{header}\r\n{TSV}"), Format::Tsv),
            Ok(expected())
        );
        let (line, kind, _) = problem(&format!("{header}\n{header}\n{TSV}"), Format::Tsv);
        assert_eq!((line, kind), (2, RowProblemKind::InvalidRow));
        let (line, ..) = problem(&format!("{}\n{TSV}", header.to_uppercase()), Format::Tsv);
        assert_eq!(line, 1);
    }

    #[test]
    fn a_row_may_repeat_the_system_and_release_of_its_manifest() {
        let row = format!("{DEMO}\tDX-1\tInvented condition one\t2026-01\t\ttrue");
        assert_eq!(read(&row, Format::Tsv).unwrap(), expected()[..1]);
    }

    #[test]
    fn a_status_is_read_the_way_spreadsheets_write_it() {
        for (cell, is_active) in [
            ("", true),
            (" ", true),
            ("1", true),
            ("TRUE", true),
            ("0", false),
            ("\u{feff}0", false),
            (" False ", false),
        ] {
            let row = format!("\tDX-1\tInvented condition one\t\t\t{cell}");
            assert_eq!(
                read(&row, Format::Tsv).unwrap()[0].is_active,
                is_active,
                "{cell:?}"
            );
        }
    }

    /// Without quoting, a quotation mark is a letter like any other.
    #[test]
    fn a_column_is_loaded_as_it_stands() {
        let row = "\tDX-1\t\"Invented condition, one\"\t\t\\N\t";
        let read = read(row, Format::Tsv).unwrap();
        assert_eq!(read[0].display, "\"Invented condition, one\"");
        assert_eq!(read[0].parent_code.as_deref(), Some("\\N"));
    }

    #[test]
    fn what_else_a_publisher_says_is_carried_through() {
        let row =
            r#"{"code":"DX-9","display":"Nine","properties":{"chapter":"IX"},"parentCode":null}"#;
        let read = read(row, Format::Ndjson).unwrap();
        assert_eq!(
            read[0].properties,
            json!({ "chapter": "IX" }).as_object().cloned()
        );
        assert_eq!(read[0].parent_code, None);
    }

    #[test]
    fn blank_lines_line_endings_and_a_byte_order_mark_do_not_matter() {
        let windows = format!("\u{feff}{}\r\n", JSON.replace('\n', "\r\n\r\n"));
        assert_eq!(read(&windows, Format::Ndjson), Ok(expected()));
        let marked = format!("\u{feff}{}\n{TSV}", COLUMNS.join("\t"));
        assert_eq!(read(&marked, Format::Tsv), Ok(expected()));
        // An empty export with a mark, joined on to the end.
        let joined = format!("{JSON}\n\u{feff}\n");
        assert_eq!(read(&joined, Format::Ndjson), Ok(expected()));
    }

    #[test]
    fn a_file_with_as_many_codes_as_promised_is_whole() {
        let loaded = load_with(JSON, "/rowCount", json!(2)).unwrap();
        assert_eq!(loaded.manifest.row_count, Some(2));
    }
}

mod manifests {
    use super::*;

    #[test]
    fn nothing_is_loaded_without_a_signature() {
        for (at, value) in [
            ("/attestation", json!(null)),
            ("/attestation/licenceHeld", json!(false)),
            ("/attestation/licenceHeld", json!("true")),
            ("/attestation/attestedBy", json!("")),
            ("/attestation/licenceStatement", json!(null)),
            ("/attestation/attestedAt", json!("last Tuesday")),
            ("/attestation/witness", json!("Nobody")),
        ] {
            let refused = load_with(JSON, at, value).unwrap_err();
            assert!(
                matches!(refused, LoadError::MissingAttestation(_)),
                "{at}: {refused}"
            );
        }
        let mut unsigned = manifest(JSON);
        unsigned.as_object_mut().unwrap().remove("attestation");
        assert_eq!(
            load(unsigned, JSON.as_bytes(), Format::Ndjson)
                .unwrap_err()
                .to_string(),
            "Refusing to load: the manifest carries no complete licence attestation (attestation: \
             Invalid input: expected object, received undefined)."
        );
    }

    #[test]
    fn a_manifest_that_is_wrong_elsewhere_is_told_so() {
        for (at, value, problem) in [
            ("/systemUri", json!("demo-codes"), "systemUri: Invalid URL"),
            (
                "/systemVersion",
                json!(""),
                "systemVersion: Too small: expected string to have >=1 characters",
            ),
            (
                "/sourceReleaseDate",
                json!("2026-02-30"),
                "sourceReleaseDate: expected YYYY-MM-DD",
            ),
            (
                "/notes",
                json!("loaded by hand"),
                "Unrecognized key: \"notes\"",
            ),
            (
                "/contentHash",
                json!("deadbeef"),
                "contentHash: Invalid string: must match pattern /^sha256:[0-9a-f]{64}$/",
            ),
            (
                "/rowCount",
                json!(-1),
                "rowCount: Too small: expected number to be >=0",
            ),
        ] {
            assert_eq!(
                load_with(JSON, at, value).unwrap_err().to_string(),
                format!("Refusing to load: the manifest is not usable ({problem}).")
            );
        }
        let refused = load(json!(null), JSON.as_bytes(), Format::Ndjson).unwrap_err();
        assert!(matches!(refused, LoadError::InvalidManifest(_)));
    }

    #[test]
    fn an_unsigned_manifest_with_another_problem_is_not_only_unsigned() {
        let mut manifest = manifest(JSON);
        manifest["systemVersion"] = json!("");
        manifest["attestation"]["licenceHeld"] = json!(false);
        let refused = load(manifest, JSON.as_bytes(), Format::Ndjson).unwrap_err();
        assert!(matches!(refused, LoadError::InvalidManifest(issues) if issues.len() == 2));
    }
}

mod files {
    use super::*;

    #[test]
    fn another_file_is_refused_with_both_hashes() {
        let refused = load(manifest("another export"), JSON.as_bytes(), Format::Ndjson);
        let (expected, actual) = (
            ContentHash::of(b"another export"),
            ContentHash::of(JSON.as_bytes()),
        );
        assert_eq!(
            refused.unwrap_err().to_string(),
            format!(
                "Refusing to load: the payload hashes to {actual}, the manifest expects {expected}."
            )
        );
    }

    #[test]
    fn the_hash_is_the_one_a_shell_prints() {
        assert_eq!(
            ContentHash::of(b"").to_string(),
            "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_ne!(ContentHash::of(b"one"), ContentHash::of(b"one "));
    }

    #[test]
    fn a_file_with_no_codes_is_empty() {
        for (content, format) in [
            (String::new(), Format::Ndjson),
            (" \n\r\n".to_owned(), Format::Ndjson),
            ("\u{feff}".to_owned(), Format::Tsv),
            (COLUMNS.join("\t"), Format::Tsv),
            // Cut off in the middle of the line ending.
            (format!("{}\r", COLUMNS.join("\t")), Format::Tsv),
        ] {
            assert_eq!(
                read(&content, format).unwrap_err().to_string(),
                "Refusing to load: demo-codes 2026-01 export contains no rows."
            );
        }
    }

    #[test]
    fn a_file_that_is_not_utf_8_is_told_so_and_where() {
        // "é" as a spreadsheet that does not write UTF-8 would save it.
        let content = b"\tDX-1\tOne\t\t\t\n\tDX-2\tTwo\t\t\t\n\tDX-3\tBless\xe9\t\t\t\n";
        let refused = load(manifest(content), content, Format::Tsv).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "Refusing to load: demo-codes 2026-01 export is not UTF-8 text, first at line 3. \
             Export it again as UTF-8."
        );
    }

    #[test]
    fn a_file_with_fewer_codes_than_promised_was_cut_short() {
        assert_eq!(
            load_with(JSON, "/rowCount", json!(5))
                .unwrap_err()
                .to_string(),
            "Refusing to load: the manifest promises 5 rows, the payload has 2."
        );
    }
}

mod rows {
    use super::*;

    #[test]
    fn a_problem_names_its_line_and_what_is_wrong() {
        for (row, kind, message) in [
            (
                r#"{"code":"DX-1","display":"Again"}"#,
                RowProblemKind::DuplicateCode,
                "code DX-1 appears more than once",
            ),
            (
                r#"{"code":"DX-3","#,
                RowProblemKind::MalformedJson,
                "EOF while parsing a value at column 15",
            ),
            (
                r#"{"code":"DX-3","display":"Größe",,"isActive":true}"#,
                RowProblemKind::MalformedJson,
                "key must be a string at column 34",
            ),
            (
                r#"{"code":"DX-3","weight":3}"#,
                RowProblemKind::InvalidRow,
                "display: Invalid input: expected string, received undefined; Unrecognized key: \
                 \"weight\"",
            ),
            (
                r#"{"code":"DX-3","display":"Three","version":null}"#,
                RowProblemKind::InvalidRow,
                "version: Invalid input: expected string, received null",
            ),
            (
                r#"{"code":"DX-3","display":"Three","system":"http://example.invalid/other"}"#,
                RowProblemKind::SystemMismatch,
                "row states system http://example.invalid/other, manifest states \
                 http://example.invalid/fs/demo-codes",
            ),
            (
                r#"{"code":"DX-3","display":"Three","version":"2019-04"}"#,
                RowProblemKind::VersionMismatch,
                "row states version 2019-04, manifest states 2026-01",
            ),
        ] {
            let content = format!("{JSON}\n\n{row}\n");
            assert_eq!(
                problem(&content, Format::Ndjson),
                (4, kind, message.to_owned())
            );
        }
    }

    #[test]
    fn a_row_of_columns_has_all_six_and_the_two_that_matter() {
        for (row, kind, message) in [
            (
                "\tDX-2\tToo few",
                RowProblemKind::WrongColumnCount,
                "expected 6 tab-separated columns (system, code, display, version, parentCode, \
                 isActive), found 3",
            ),
            (
                "\t \tInvented\t\t\t",
                RowProblemKind::InvalidRow,
                "code and display are both required",
            ),
            (
                "\tDX-2\t \t\t\t",
                RowProblemKind::InvalidRow,
                "code and display are both required",
            ),
            // Nobody could find this code, or see that it is there.
            (
                "\t\u{feff}\tInvented\t\t\t",
                RowProblemKind::InvalidRow,
                "code and display are both required",
            ),
            (
                "\tDX-2\tInvented\t\t\tperhaps",
                RowProblemKind::InvalidRow,
                "isActive must be true, false, 1, 0 or empty, found \"perhaps\"",
            ),
        ] {
            assert_eq!(problem(row, Format::Tsv), (1, kind, message.to_owned()));
        }
    }

    #[test]
    fn enough_examples_are_enough() {
        let broken = |count| vec!["broken"; count].join("\n");
        assert_eq!(problems(&broken(60), Format::Tsv).len(), MAX_REPORTED_ROWS);
        assert_eq!(problems(&broken(49), Format::Tsv).len(), 49);
    }

    #[test]
    fn one_bad_row_loads_nothing() {
        let content = format!("{JSON}\nnot json");
        assert_eq!(
            read(&content, Format::Ndjson).unwrap_err().to_string(),
            "Refusing to load: 1 row(s) of demo-codes 2026-01 export could not be read."
        );
    }

    #[test]
    fn a_kind_of_problem_has_a_name_to_print() {
        assert_eq!(
            RowProblemKind::WrongColumnCount.to_string(),
            "wrong_column_count"
        );
        assert_eq!(RowProblemKind::DuplicateCode.to_string(), "duplicate_code");
    }
}
