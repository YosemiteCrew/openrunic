//! Checking a licensed code system before a row of it is written anywhere.
//!
//! What is worth having in front of a load are the refusals: a licence nobody signed for, a file
//! that is not the one described, an export that was cut short. Writing the rows is an ordinary
//! insert afterwards. So this answers whether they may be loaded, and hands them over in the form
//! the API takes. It needs neither a database nor a practice for that.

use std::{fs, io::ErrorKind};

use jiff::tz::Offset;
use openrunic_schema::json;
use openrunic_terminology::{CodeSystem, Format, LoadError, load};
use serde::Deserialize;
use serde_json::Value;

use crate::{Arguments, Error, Output, typed_path};

const USAGE: &str = "cargo ops terminology verify --manifest <path> --content <path>
                                 [--format ndjson|tsv] [--emit <path>]";

/// Checks a code system, and writes its rows when asked to.
pub(crate) fn terminology(arguments: &Arguments, output: &mut Output) -> Result<bool, Error> {
    match arguments.first() {
        Some("verify") => {}
        first => {
            output.line(USAGE);
            return Ok(matches!(first, None | Some("--help")));
        }
    }
    let (manifest, content) = (arguments.value("--manifest"), arguments.value("--content"));
    let (Some(manifest), Some(content)) = (manifest, content) else {
        output.line("Both --manifest and --content are required.");
        return Ok(false);
    };
    let name = arguments.value("--format").unwrap_or("ndjson");
    let Ok(format) = Format::deserialize(Value::from(name)) else {
        output.line(format_args!("Unknown format {name}. Use ndjson or tsv."));
        return Ok(false);
    };
    let emit = arguments.value("--emit");
    match verified(manifest, content, format) {
        Ok(system) => {
            if let Some(path) = emit {
                write(&system, path)?;
            }
            output.line(description(&system, emit));
            Ok(true)
        }
        Err(refusal) => {
            output.line(format_args!("Refused: {refusal}"));
            Ok(false)
        }
    }
}

/// The code system in these files, or why it may not be loaded.
fn verified(manifest: &str, content: &str, format: Format) -> Result<CodeSystem, String> {
    let unreadable = |reason| format!("could not read the input ({reason}).");
    let manifest = read(manifest).map_err(unreadable)?;
    let content = read(content).map_err(unreadable)?;
    let manifest = serde_json::from_slice(&manifest)
        .map_err(|reason| format!("the manifest is not JSON ({reason})."))?;
    load(manifest, &content, format).map_err(|refusal| {
        let mut text = refusal.to_string();
        // One line for each, because whoever corrects a file works through a list.
        for detail in details(&refusal) {
            text.push_str("\n  ");
            text.push_str(&detail);
        }
        text
    })
}

/// Reads a file the operator named, wherever that is: licensed content is often kept outside of the
/// repository. A folder or a device is refused by name, instead of being read as if it had something to
/// say.
fn read(path: &str) -> Result<Vec<u8>, String> {
    let path = typed_path(path).map_err(|reason| reason.to_string())?;
    let shown = path.display();
    match fs::metadata(&path) {
        Err(reason) if reason.kind() == ErrorKind::NotFound => {
            Err(format!("no such file: {shown}"))
        }
        Ok(file) if !file.is_file() => Err(format!("not a regular file: {shown}")),
        _ => fs::read(&path).map_err(|reason| format!("{shown}: {reason}")),
    }
}

/// What to look at to put it right.
fn details(refusal: &LoadError) -> Vec<String> {
    match refusal {
        LoadError::InvalidManifest(issues) | LoadError::MissingAttestation(issues) => {
            issues.iter().map(|issue| format!("- {issue}")).collect()
        }
        LoadError::ContentHashMismatch { expected, actual } => vec![
            format!("manifest says  {expected}"),
            format!("file is        {actual}"),
            "The payload is not the file the manifest describes.".to_owned(),
        ],
        LoadError::InvalidRows { problems, .. } => problems
            .iter()
            .map(|row| format!("line {}: {} - {}", row.line, row.kind, row.message))
            .collect(),
        LoadError::RowCountMismatch { .. } => vec![
            "A truncated download reads as a smaller code system rather than as an error."
                .to_owned(),
        ],
        LoadError::NotText { .. } | LoadError::EmptyContent { .. } => Vec::new(),
    }
}

/// Writes the rows as the API takes them: the system and its release on every one, what the file left
/// out filled in, and nothing for what nobody knows.
fn write(system: &CodeSystem, path: &str) -> Result<(), Error> {
    let path = typed_path(path)?;
    let mut rows = Vec::new();
    for concept in &system.concepts {
        let row = json::write(concept).map_err(|cause| Error::File(path.clone(), cause.into()))?;
        rows.extend(row);
        rows.push(b'\n');
    }
    fs::write(&path, rows).map_err(Error::file(&path))
}

/// What was checked, and who said that it may be used here. Who that was is the question somebody
/// has years later.
fn description(system: &CodeSystem, emit: Option<&str>) -> String {
    let CodeSystem { manifest, concepts } = system;
    let attestation = &manifest.attestation;
    let mut lines = vec![
        format!(
            "Verified {} {}",
            manifest.system_uri, manifest.system_version
        ),
        format!(
            "  source        {}, released {}",
            manifest.source_name, manifest.source_release_date
        ),
        format!("  rows          {}", grouped(concepts.len())),
        format!("  content hash  {}", manifest.content_hash),
        format!(
            "  attested by   {} at {}",
            attestation.attested_by,
            attestation.attested_at.display_with_offset(Offset::UTC)
        ),
        format!("  statement     {}", attestation.licence_statement),
    ];
    if let Some(reference) = &attestation.licence_reference {
        lines.push(format!("  reference     {reference}"));
    }
    lines.push(match emit {
        Some(path) => format!("  Wrote normalised rows to {path}"),
        None => "  Nothing written. Pass --emit <path> for the normalised rows.".to_owned(),
    });
    lines.join("\n")
}

/// A number with a comma before every three digits. `112,405` can be read at a glance.
fn grouped(number: usize) -> String {
    let digits = number.to_string();
    let groups = digits.as_bytes().rchunks(3).rev();
    groups
        .map(String::from_utf8_lossy)
        .collect::<Vec<_>>()
        .join(",")
}
