//! Turning the file a deployer supplies into codes.

use std::{collections::HashSet, fmt};

use chrono::{DateTime, FixedOffset, NaiveDate};
use openrunic_schema::{Issue, Reader, read};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Concept, ContentHash, trimmed};

/// How many unusable rows are reported before reading stops.
///
/// A bad export usually has one problem repeated on every line. Fifty examples are enough to find
/// it, and a million are not kinder to whoever has to read them.
pub const MAX_REPORTED_ROWS: usize = 50;

/// The columns of [`Format::Tsv`], in the order they have to be in.
pub const COLUMNS: [&str; 6] = [
    "system",
    "code",
    "display",
    "version",
    "parentCode",
    "isActive",
];

/// How the file is written.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// One JSON object on each line.
    Ndjson,
    /// Six columns separated by tabs, with no quoting and no escaping, so `less` shows what will be
    /// loaded. The quotation marks some spreadsheets put around a name with a comma in it become
    /// part of the name. A name containing a tab cannot be written this way.
    Tsv,
}

/// What a file is, and who said this deployment may use it.
///
/// Every field answers something somebody asks later: which system and which release this is, where
/// it came from, whether this is really that file, whether it is all of it.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    /// The canonical URI of the code system.
    #[schemars(url)]
    pub system_uri: String,
    /// Its release. Required, because a load that cannot name its release can neither be repeated
    /// nor replaced by the next one; a publisher with no version scheme gets a date.
    #[schemars(length(min = 1))]
    pub system_version: String,
    /// Where the file came from.
    #[schemars(length(min = 1))]
    pub source_name: String,
    /// When its publisher released it.
    pub source_release_date: NaiveDate,
    /// The hash of the file.
    pub content_hash: ContentHash,
    /// How many codes it has, when the publisher says. It is how a truncated file is caught.
    pub row_count: Option<usize>,
    /// Who holds the licence, in their own words.
    pub attestation: Attestation,
}

/// The deployer's statement that this content may be used here.
///
/// It puts a name and a time against every piece of licensed content in the database, so that who
/// decided it could be loaded is a record and not an argument.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Attestation {
    /// A person and not a service account: somebody has to be answerable for it.
    #[schemars(length(min = 1))]
    pub attested_by: String,
    /// What they do.
    #[schemars(length(min = 1))]
    pub attested_role: Option<String>,
    /// When they said so.
    pub attested_at: DateTime<FixedOffset>,
    /// Nothing but `true` is accepted. There is no default and no missing field that means yes, so
    /// a template cannot fill it in without anybody noticing.
    #[schemars(extend("const" = true))]
    pub licence_held: bool,
    /// What they are asserting, readable years later.
    #[schemars(length(min = 1))]
    pub licence_statement: String,
    /// An agreement number, a contract or a link, when there is one to cite.
    #[schemars(length(min = 1))]
    pub licence_reference: Option<String>,
}

/// A file that was checked, and the codes in it.
#[derive(Clone, Debug, PartialEq)]
pub struct CodeSystem {
    /// What the file is. Its hash has been checked.
    pub manifest: Manifest,
    /// Every code, in the order of the file.
    pub concepts: Vec<Concept>,
}

/// Why nothing was loaded.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LoadError {
    /// The manifest is missing something or says something it cannot.
    InvalidManifest(Vec<Issue>),
    /// The manifest is filled in and not signed. It has a name of its own because what the
    /// deployer has to do next is different.
    MissingAttestation(Vec<Issue>),
    /// This is not the file the manifest describes.
    ContentHashMismatch {
        /// The hash in the manifest.
        expected: ContentHash,
        /// The hash of the file.
        actual: ContentHash,
    },
    /// The file is not UTF-8, so some of its names would be loaded misspelled.
    NotText {
        /// What the manifest calls the file.
        source_name: String,
        /// The first line that cannot be read, counting from 1.
        line: usize,
    },
    /// The file has no codes in it.
    EmptyContent {
        /// What the manifest calls the file.
        source_name: String,
    },
    /// Some rows cannot be used.
    InvalidRows {
        /// What the manifest calls the file.
        source_name: String,
        /// The first [`MAX_REPORTED_ROWS`] of them.
        problems: Vec<RowProblem>,
    },
    /// The file has more or fewer codes than the manifest promises.
    RowCountMismatch {
        /// How many the manifest promises.
        expected: usize,
        /// How many there are.
        actual: usize,
    },
}

/// One row that cannot be used.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RowProblem {
    /// The line to open the file at, counting from 1.
    pub line: usize,
    /// What sort of problem it is.
    pub kind: RowProblemKind,
    /// The problem itself.
    pub message: String,
}

/// What can be wrong with a row.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RowProblemKind {
    /// It does not have six columns.
    WrongColumnCount,
    /// It is not JSON.
    MalformedJson,
    /// A field is missing, unknown or malformed.
    InvalidRow,
    /// It names another code system.
    SystemMismatch,
    /// It names another release.
    VersionMismatch,
    /// Its code was on an earlier line.
    DuplicateCode,
}

/// A row as it is written, before the manifest fills in what it leaves out.
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Row {
    #[schemars(length(min = 1))]
    system: Option<String>,
    #[schemars(length(min = 1))]
    code: String,
    #[schemars(length(min = 1))]
    display: String,
    #[schemars(length(min = 1))]
    version: Option<String>,
    #[schemars(length(min = 1), extend("x-null" = true))]
    parent_code: Option<String>,
    is_active: Option<bool>,
    #[schemars(extend("x-null" = true))]
    properties: Option<Map<String, Value>>,
}

type Problem = (RowProblemKind, String);

/// Checks a file against its manifest and reads the codes in it.
///
/// It decides nothing from anywhere but its arguments, so a load can be repeated and compared.
/// Writing the codes is for the caller, in one transaction with a record of the attestation.
///
/// The checks come in the order a sceptic would make them, and the first to fail ends the load.
/// Nothing is ever partly loaded: half a code system is worse than none.
///
/// # Errors
///
/// The first of these that is so: the manifest cannot be used, nobody signed it, the file is
/// another file, it is not text, a row cannot be used, it is empty, or it is not all there.
pub fn load(manifest: Value, content: &[u8], format: Format) -> Result<CodeSystem, LoadError> {
    let manifest: Manifest = read(manifest).map_err(|issues| {
        let unsigned = |issue: &Issue| issue.path.split('.').next() == Some("attestation");
        if issues.iter().all(unsigned) {
            LoadError::MissingAttestation(issues)
        } else {
            LoadError::InvalidManifest(issues)
        }
    })?;

    let actual = ContentHash::of(content);
    if actual != manifest.content_hash {
        return Err(LoadError::ContentHashMismatch {
            expected: manifest.content_hash,
            actual,
        });
    }

    let source_name = || manifest.source_name.clone();
    let text = str::from_utf8(content).map_err(|error| {
        let readable = content.iter().take(error.valid_up_to());
        LoadError::NotText {
            source_name: source_name(),
            line: readable.filter(|byte| **byte == b'\n').count() + 1,
        }
    })?;
    // Some spreadsheets mark their exports as UTF-8 with an invisible first character.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);

    let concepts =
        read_rows(&manifest, text, format).map_err(|problems| LoadError::InvalidRows {
            source_name: source_name(),
            problems,
        })?;
    if concepts.is_empty() {
        return Err(LoadError::EmptyContent {
            source_name: source_name(),
        });
    }
    match manifest.row_count {
        Some(expected) if expected != concepts.len() => Err(LoadError::RowCountMismatch {
            expected,
            actual: concepts.len(),
        }),
        _ => Ok(CodeSystem { manifest, concepts }),
    }
}

fn read_rows(
    manifest: &Manifest,
    text: &str,
    format: Format,
) -> Result<Vec<Concept>, Vec<RowProblem>> {
    let reader = Reader::default();
    let mut concepts = Vec::new();
    let mut problems = Vec::new();
    // The table refuses the same code twice as well, but it would do so halfway through an insert
    // and without a line number.
    let mut seen = HashSet::new();

    // Not `lines`, which leaves the carriage return on a last line that was cut off after it.
    let rows = text
        .split('\n')
        .map(|raw| raw.strip_suffix('\r').unwrap_or(raw))
        .zip(1..)
        .filter(|(raw, _)| !trimmed(raw).is_empty());
    for (index, (raw, line)) in rows.enumerate() {
        if index == 0 && format == Format::Tsv && raw == COLUMNS.join("\t") {
            continue;
        }
        let row = match format {
            Format::Ndjson => read_json(&reader, raw),
            Format::Tsv => read_columns(raw),
        };
        let concept = row
            .and_then(|row| complete(row, manifest))
            .and_then(|concept| {
                if seen.insert(concept.code.clone()) {
                    Ok(concept)
                } else {
                    let message = format!("code {} appears more than once", concept.code);
                    Err((RowProblemKind::DuplicateCode, message))
                }
            });
        match concept {
            Ok(concept) => concepts.push(concept),
            Err((kind, message)) => problems.push(RowProblem {
                line,
                kind,
                message,
            }),
        }
        if problems.len() == MAX_REPORTED_ROWS {
            break;
        }
    }
    if problems.is_empty() {
        Ok(concepts)
    } else {
        Err(problems)
    }
}

fn read_json(reader: &Reader<Row>, raw: &str) -> Result<Row, Problem> {
    let value = serde_json::from_str(raw).map_err(|error| {
        // The parser was given one line, so its own "at line 1" is wrong about the file. Its
        // columns are bytes, and whoever opens the file counts letters.
        let text = error.to_string();
        let what = text.split(" at line ").next().unwrap_or_default();
        let letters = raw
            .char_indices()
            .take_while(|(at, _)| *at < error.column());
        let message = format!("{what} at column {}", letters.count());
        (RowProblemKind::MalformedJson, message)
    })?;
    reader
        .read(value)
        .map_err(|issues| (RowProblemKind::InvalidRow, joined(&issues)))
}

fn read_columns(raw: &str) -> Result<Row, Problem> {
    let columns: Vec<_> = raw.split('\t').collect();
    let [system, code, display, version, parent_code, is_active] = columns.as_slice() else {
        let message = format!(
            "expected {} tab-separated columns ({}), found {}",
            COLUMNS.len(),
            COLUMNS.join(", "),
            columns.len()
        );
        return Err((RowProblemKind::WrongColumnCount, message));
    };
    if trimmed(code).is_empty() || trimmed(display).is_empty() {
        let message = "code and display are both required".to_owned();
        return Err((RowProblemKind::InvalidRow, message));
    }
    // What a spreadsheet might have written. An empty cell says nothing, and a code is in use
    // until somebody says that it is not.
    let is_active = match trimmed(is_active).to_lowercase().as_str() {
        "" | "true" | "1" => true,
        "false" | "0" => false,
        _ => {
            let message =
                format!("isActive must be true, false, 1, 0 or empty, found \"{is_active}\"");
            return Err((RowProblemKind::InvalidRow, message));
        }
    };
    let filled = |column: &str| (!column.is_empty()).then(|| column.to_owned());
    Ok(Row {
        system: filled(system),
        code: (*code).to_owned(),
        display: (*display).to_owned(),
        version: filled(version),
        parent_code: filled(parent_code),
        is_active: Some(is_active),
        properties: None,
    })
}

/// Fills in a row from the manifest, and refuses one that contradicts it.
///
/// One file is one release of one system. A row that says otherwise means that two exports were
/// joined, which would put half a system's codes under a name where nothing ever finds them.
fn complete(row: Row, manifest: &Manifest) -> Result<Concept, Problem> {
    let (uri, version) = (&manifest.system_uri, &manifest.system_version);
    if let Some(stated) = row.system.filter(|stated| stated != uri) {
        let message = format!("row states system {stated}, manifest states {uri}");
        return Err((RowProblemKind::SystemMismatch, message));
    }
    if let Some(stated) = row.version.filter(|stated| stated != version) {
        let message = format!("row states version {stated}, manifest states {version}");
        return Err((RowProblemKind::VersionMismatch, message));
    }
    Ok(Concept {
        system: uri.clone(),
        code: row.code,
        display: row.display,
        version: version.clone(),
        parent_code: row.parent_code,
        is_active: row.is_active.unwrap_or(true),
        properties: row.properties,
    })
}

fn joined(issues: &[Issue]) -> String {
    let issues: Vec<_> = issues.iter().map(ToString::to_string).collect();
    issues.join("; ")
}

impl fmt::Display for RowProblemKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.serialize(f)
    }
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Refusing to load: ")?;
        match self {
            Self::InvalidManifest(issues) => {
                write!(f, "the manifest is not usable ({}).", joined(issues))
            }
            Self::MissingAttestation(issues) => write!(
                f,
                "the manifest carries no complete licence attestation ({}).",
                joined(issues)
            ),
            Self::ContentHashMismatch { expected, actual } => write!(
                f,
                "the payload hashes to {actual}, the manifest expects {expected}."
            ),
            Self::NotText { source_name, line } => write!(
                f,
                "{source_name} is not UTF-8 text, first at line {line}. Export it again as UTF-8."
            ),
            Self::EmptyContent { source_name } => write!(f, "{source_name} contains no rows."),
            Self::InvalidRows {
                source_name,
                problems,
            } => write!(
                f,
                "{} row(s) of {source_name} could not be read.",
                problems.len()
            ),
            Self::RowCountMismatch { expected, actual } => write!(
                f,
                "the manifest promises {expected} rows, the payload has {actual}."
            ),
        }
    }
}

impl std::error::Error for LoadError {}
