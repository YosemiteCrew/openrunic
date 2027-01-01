//! The file beside a backup that says what is in it.
//!
//! An archive alone shows that something was written. The manifest has the number of rows in every
//! table, the migrations that were applied and a digest of one patient's whole chart, all from the
//! same moment as the archive. A restore that brings back the same is one that worked.

use std::{collections::BTreeMap, fs, path::Path};

use openrunic_schema::{Broken, Instant, Issue, Reader, Rules, document_as_written};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::Error;

/// The version of the file that this release writes, and the only one it reads.
pub(crate) const FORMAT: u8 = 1;

/// What is in a backup.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    /// The version of this file.
    pub format_version: u8,
    /// When the backup was taken.
    pub created_at: Instant,
    /// The name of the archive, which is in the same folder.
    pub archive: String,
    /// How large the archive is.
    pub archive_bytes: u64,
    /// The SHA-256 hash of the archive.
    #[schemars(length(min = 1))]
    pub archive_sha256: String,
    /// The version of the server it came from.
    pub postgres_version: String,
    /// The database it was taken of.
    pub database: String,
    /// The migrations that database had, in the order they were applied.
    pub applied_migrations: Vec<String>,
    /// How many rows there were in each table.
    pub row_counts: BTreeMap<String, u64>,
    /// How many rows that is in all.
    pub total_rows: u64,
    /// The patient whose chart was taken as a sample, unless nobody had been seen yet.
    #[schemars(with = "Option<String>")]
    pub sample_patient_id: Option<Uuid>,
    /// A digest of what each table had about that patient.
    pub sample_chart_digests: BTreeMap<String, String>,
    /// The stores of files that are in the backup as well. There are none: the database has where the file
    /// of a document is and its checksum, and whoever runs it backs up the files. Without them a restore
    /// brings back charts with their attachments gone.
    pub object_stores: Vec<String>,
}

impl Rules for Manifest {
    fn check(&self, broken: &mut Broken<'_>) {
        // A backslash separates folders on another system, and a manifest may come from one.
        let is_file_name = !self.archive.is_empty()
            && !self.archive.contains(['/', '\\'])
            && !matches!(self.archive.as_str(), "." | "..");
        broken.unless(is_file_name, "archive", "is not the name of a file");
        broken.unless(!self.row_counts.is_empty(), "rowCounts", "is empty");
        broken.unless(
            self.sample_patient_id.is_none() || !self.sample_chart_digests.is_empty(),
            "",
            "names a sample patient but carries no chart digests for them, so the sample-chart \
             check would pass without comparing anything",
        );
    }
}

/// Reads a manifest, and treats it as a file from somewhere else.
///
/// Backups are copied to other disks and restored on machines that never took them, so this may have
/// been written, cut short or edited by anybody. Two things must not get past here: an archive that
/// is not beside the manifest, because a restore would read whatever it names, and a manifest with
/// nothing in it to compare, because a check without anything to check says that all is well.
///
/// # Errors
///
/// When it cannot be read, and with everything that is wrong with it.
pub fn read(path: &Path) -> Result<Manifest, Error> {
    let refused = |problems| Error::Manifest(path.to_owned(), problems);
    let contents = fs::read(path).map_err(Error::file(path))?;
    let manifest: Value = serde_json::from_slice(&contents)
        .map_err(|cause| refused(vec![format!("is not a backup manifest: {cause}")]))?;
    let Some(fields) = manifest.as_object() else {
        return Err(refused(vec!["is not a backup manifest".to_owned()]));
    };
    let format = fields.get("formatVersion").unwrap_or(&Value::Null);
    if *format != FORMAT {
        let problem = format!("declares backup format {format}; this build reads format {FORMAT}");
        return Err(refused(vec![problem]));
    }
    let archive = fields.get("archive").unwrap_or(&Value::Null).to_string();
    let problem = |issue: &Issue| match issue.path.split('.').next().unwrap_or_default() {
        "" => issue.message.clone(),
        "archive" => format!(
            "names its archive as {archive}. A manifest may only name a file beside itself."
        ),
        "archiveSha256" => "has no archive checksum, so its archive cannot be verified".to_owned(),
        "rowCounts" => "has no usable rowCounts, so a restore of it cannot be checked against \
                        anything"
            .to_owned(),
        "appliedMigrations" => "has no usable migration history".to_owned(),
        "sampleChartDigests" => "has malformed sampleChartDigests".to_owned(),
        field => format!("has a malformed {field}"),
    };
    // As it is written and not as it could be read: what is null must be there and say so.
    let reader = Reader::of(&document_as_written::<Manifest>());
    reader.read_with_rules(manifest.clone()).map_err(|issues| {
        let mut problems: Vec<_> = issues.iter().map(problem).collect();
        problems.dedup();
        refused(problems)
    })
}
