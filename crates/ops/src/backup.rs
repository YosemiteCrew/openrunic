//! Taking backups, proving that they can be restored, and restoring them.

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{BufRead, BufReader, ErrorKind},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

use jiff::civil::DateTime;
use openrunic_schema::Instant as Moment;
use sha2::{Digest, Sha256};

use crate::{
    Arguments, Check, Error, Output,
    installation::{Installation, MIGRATIONS},
    manifest::{self, FORMAT, Manifest},
    megabytes, migrations, seconds, typed_path,
};

/// What a backup is called, after the moment it was taken. Sorted by name they are sorted by age.
const NAME: &str = "openrunic-%Y%m%dT%H%M%SZ";
const ARCHIVE: &str = ".dump";
const MANIFEST: &str = ".manifest.json";

/// The database a backup is restored into to see whether that works.
const SCRATCH: &str = "openrunic_verify";

/// A backup somebody wants to use.
struct Backup {
    /// Where its manifest is.
    path: PathBuf,
    archive: PathBuf,
    manifest: Manifest,
}

impl Backup {
    /// The backup with this manifest, or the newest there is.
    fn find(manifest: Option<&str>, folder: &Path) -> Result<Self, Error> {
        let path = match manifest {
            Some(path) => typed_path(path)?,
            None => newest(folder)?.ok_or_else(|| Error::NoBackup(folder.to_owned()))?,
        };
        let manifest = manifest::read(&path)?;
        Ok(Self {
            archive: path.with_file_name(&manifest.archive),
            path,
            manifest,
        })
    }

    /// Whether the archive still is the one the manifest was written for.
    fn is_unchanged(&self) -> Result<bool, Error> {
        Ok(sha256(&self.archive)? == self.manifest.archive_sha256)
    }

    /// Restores it into the scratch database, and compares what came back with the manifest.
    fn verify(&self, installation: &Installation) -> Result<Vec<Check>, Error> {
        let manifest = &self.manifest;
        let mut checks = Vec::new();
        let mut check = |name, is_ok, detail| {
            checks.push(Check {
                name,
                is_ok,
                detail,
                fix: None,
            });
        };

        let is_unchanged = self.is_unchanged()?;
        let detail = if is_unchanged {
            "matches the manifest"
        } else {
            "DOES NOT match the manifest - the archive has changed since it was written"
        };
        check("archive checksum", is_unchanged, detail.to_owned());

        let objects = installation.objects(&self.archive)?;
        let detail = format!("{objects} objects in the table of contents");
        check("archive readable", objects > 0, detail);

        installation.restore(&self.archive, SCRATCH)?;
        let mut session = installation.session(SCRATCH)?;

        let counts = session.row_counts()?;
        let mismatched = differing(&manifest.row_counts, &counts).map(|(table, expected)| {
            let got = counts.get(table).copied().unwrap_or_default();
            format!("{table} expected {expected} got {got}")
        });
        let mismatched: Vec<_> = mismatched.collect();
        let (tables, rows) = (manifest.row_counts.len(), manifest.total_rows);
        let detail = if mismatched.is_empty() {
            format!("{tables} tables, {rows} rows, all matching")
        } else {
            format!("mismatched: {}", mismatched.join("; "))
        };
        check("row counts", mismatched.is_empty(), detail);

        let applied = session.applied_migrations()?;
        let detail = format!("{} applied migration(s)", applied.len());
        let is_same = applied == manifest.applied_migrations;
        check("migration history", is_same, detail);

        if let Some(patient) = manifest.sample_patient_id {
            let digests = session.chart_digests(patient)?;
            let recorded = &manifest.sample_chart_digests;
            let different: Vec<_> = differing(recorded, &digests)
                .map(|(table, _)| table.as_str())
                .collect();
            let detail = if different.is_empty() {
                let tables = recorded.len();
                format!("{tables} tables digest-identical for patient {patient}")
            } else {
                format!("differing tables: {}", different.join(", "))
            };
            check("sample patient chart", different.is_empty(), detail);
        }
        Ok(checks)
    }
}

/// The tables that did not come back as they were recorded, with what was recorded.
fn differing<'a, T: PartialEq>(
    recorded: &'a BTreeMap<String, T>,
    restored: &BTreeMap<String, T>,
) -> impl Iterator<Item = (&'a String, &'a T)> {
    let differs = |(table, value): &(&String, &T)| restored.get(*table) != Some(*value);
    recorded.iter().filter(differs)
}

/// Writes a backup and deletes the ones that are too old.
pub(crate) fn take(output: &mut Output) -> Result<bool, Error> {
    output.line("Taking a backup")?;
    let started = Instant::now();
    let installation = Installation::open()?;
    let settings = &installation.settings;
    let folder = &settings.backups;
    fs::create_dir_all(folder).map_err(Error::file(folder))?;
    let created_at = Moment::now();
    let file = |ending: &str| folder.join(format!("{}{ending}", created_at.strftime(NAME)));
    let (archive, path) = (file(ARCHIVE), file(MANIFEST));

    // When there is one from the same second, that one stays as it is.
    File::create_new(&archive).map_err(Error::file(&archive))?;
    let manifest = write(&installation, created_at, &archive, &path).inspect_err(|_| {
        // Half a backup looks like a whole one to somebody who needs one, and it takes up room on a
        // disk that may be full. When it cannot be deleted either, the first reason is the one to say.
        for file in [&archive, &path] {
            let _ = fs::remove_file(file);
        }
    })?;

    // Only ever after a backup that worked, so that weeks of failures cannot delete the last good one.
    let taken = fs::metadata(&archive).and_then(|file| file.modified());
    let taken = taken.map_err(Error::file(&archive))?;
    let pruned = prune(folder, settings.keep_days, taken)?;

    let Manifest {
        row_counts,
        total_rows,
        ..
    } = &manifest;
    let size = megabytes(manifest.archive_bytes);
    output.line(format_args!(
        "  archive   {} ({size} MB)",
        archive.display()
    ))?;
    output.line(format_args!("  manifest  {}", path.display()))?;
    let tables = row_counts.len();
    output.line(format_args!(
        "  contents  {total_rows} rows across {tables} tables"
    ))?;
    output.line(format_args!("  took      {}", seconds(started.elapsed())))?;
    if pruned > 0 {
        output.line(format_args!(
            "  pruned    {pruned} file(s) past the retention window"
        ))?;
    }
    output.line("")?;
    output
        .line("A backup nobody has restored is a hypothesis. Run `openrunic-ops verify-backup`.")?;
    Ok(true)
}

/// Writes both files of a backup, and answers with what is in the manifest.
///
/// The archive and what the manifest says about it have to be from the same moment. Nobody stops
/// working for a backup, and a good one would be called a bad one for having a row more than was
/// counted.
fn write(
    installation: &Installation,
    created_at: Moment,
    archive: &Path,
    path: &Path,
) -> Result<Manifest, Error> {
    let database = &installation.settings.database;
    let mut session = installation.session(database)?;
    let snapshot = session.snapshot()?;
    let postgres_version = session.version()?;
    let applied_migrations = session.applied_migrations()?;
    let row_counts = session.row_counts()?;
    let sample_patient_id = session.busiest_patient()?;
    let sample_chart_digests = match sample_patient_id {
        Some(patient) => session.chart_digests(patient)?,
        None => BTreeMap::new(),
    };
    // Everything has been asked by now. This can take an hour, and a server may have ended the
    // conversation after it.
    installation.dump(database, &snapshot, archive)?;

    let written = fs::metadata(archive).map_err(Error::file(archive))?;
    let manifest = Manifest {
        format_version: FORMAT,
        created_at,
        archive: format!("{}{ARCHIVE}", created_at.strftime(NAME)),
        archive_bytes: written.len(),
        archive_sha256: sha256(archive)?,
        postgres_version,
        database: database.clone(),
        applied_migrations,
        total_rows: row_counts.values().sum(),
        row_counts,
        sample_patient_id,
        sample_chart_digests,
        object_stores: Vec::new(),
    };
    let contents = serde_json::to_string_pretty(&manifest)
        .map_err(|cause| Error::File(path.to_owned(), cause.into()))?;
    fs::write(path, contents + "\n").map_err(Error::file(path))?;
    Ok(manifest)
}

/// Restores a backup next to the live database and says whether everything came back.
pub(crate) fn verify(arguments: &Arguments, output: &mut Output) -> Result<bool, Error> {
    let installation = Installation::open()?;
    let settings = &installation.settings;
    let backup = Backup::find(arguments.positional(), &settings.backups)?;
    if settings.database == SCRATCH {
        return Err(Error::ScratchInUse(SCRATCH));
    }
    output.line(format_args!("Verifying {}", backup.path.display()))?;
    output.line(format_args!("  taken {}", backup.manifest.created_at))?;
    output.line("")?;
    output.line("Restoring into a scratch database (the live one is not touched)")?;
    let started = Instant::now();
    let checks = backup.verify(&installation)?;
    output.line("")?;
    for check in &checks {
        output.line(check.line("FAIL", 22))?;
    }
    output.line("")?;
    output.line(format_args!("  verified in {}", seconds(started.elapsed())))?;
    if checks.iter().all(|check| check.is_ok) {
        return Ok(true);
    }
    output.line(
        "\nThis backup is NOT restorable. Do not rely on it. Take a new one and\n\
         verify that instead; if it fails too, the problem is the database, not\n\
         the backup.",
    )?;
    Ok(false)
}

/// Replaces a database with a backup.
pub(crate) fn restore(arguments: &Arguments, output: &mut Output) -> Result<bool, Error> {
    let installation = Installation::open()?;
    let settings = &installation.settings;
    // Without a name after it, the flag must not come to mean the live database.
    let into = if arguments.has("--into") {
        arguments.value("--into").unwrap_or_default()
    } else {
        &settings.database
    };
    let is_live = into == settings.database;
    let backup = Backup::find(arguments.positional(), &settings.backups)?;
    if is_live && !arguments.has("--yes") {
        let taken = backup.manifest.created_at;
        output.line(format_args!(
            "This will DESTROY the current contents of the live database and replace\n\
             them with the backup taken at {taken}.\n\
             \n\
             Re-run with --yes when that is what you want, or use --into <database>\n\
             to restore alongside the live one instead."
        ))?;
        return Ok(false);
    }
    output.line(format_args!("Restoring {}", backup.archive.display()))?;
    output.line(format_args!("  into database {into}"))?;
    let started = Instant::now();
    // Whatever can be found out has to be found out before the data that is there now is gone.
    if !backup.is_unchanged()? {
        return Err(Error::ChangedArchive(backup.archive));
    }
    installation.objects(&backup.archive)?;
    let release = if is_live {
        migrations::read(&installation.root.join(MIGRATIONS))?
    } else {
        Vec::new()
    };
    installation.restore(&backup.archive, into)?;

    let mut session = installation.session(into)?;
    let restored: u64 = session.row_counts()?.values().sum();
    let recorded = backup.manifest.total_rows;
    let is_complete = restored == recorded;
    let took = seconds(started.elapsed());
    output.line(format_args!("\n  restored {restored} rows in {took}"))?;
    output.line(format_args!("  manifest recorded {recorded} rows"))?;
    if !is_complete {
        output.line("\n  WARNING: the row count does not match the manifest.")?;
    }
    if !is_live {
        return Ok(is_complete);
    }

    // A new database knows nothing of the role the API connects as. The step that gives it its
    // rights also applies every migration the database does not have. Whoever goes back to a backup
    // may be doing so because of one of them, so then what comes next is for them to say.
    let applied = session.applied_migrations()?;
    let names = release.iter().map(|migration| &migration.name);
    let new = names.filter(|name| !applied.contains(name)).count();
    if new > 0 {
        output.line(format_args!(
            "\nThe data is back, but the API cannot use it yet. This release has {new} migration(s)\n\
             that the backup does not have, and none was applied. To go on with this release,\n\
             run `openrunic-ops upgrade`. To go back to an earlier one, check that out and run\n\
             `docker compose up --detach --build`."
        ))?;
        return Ok(false);
    }
    output.line("\nPreparing the database for the API")?;
    if !installation.migrate(output)? {
        output.line(
            "\nThe data is back, but the API cannot use it yet: preparing the database\n\
             failed. The output above says why. Then run `docker compose up --build migrate`.",
        )?;
        return Ok(false);
    }
    output.line("\nRestart the stack so the API reconnects: `docker compose restart api`.")?;
    Ok(is_complete)
}

/// The manifest of the newest backup in a folder. There is none in a folder that does not exist.
pub(crate) fn newest(folder: &Path) -> Result<Option<PathBuf>, Error> {
    let entries = match fs::read_dir(folder) {
        Err(cause) if cause.kind() == ErrorKind::NotFound => return Ok(None),
        entries => entries.map_err(Error::file(folder))?,
    };
    let mut newest = None;
    for entry in entries {
        let name = entry.map_err(Error::file(folder))?.file_name();
        if is_backup(&name.to_string_lossy(), MANIFEST) {
            newest = newest.max(Some(name));
        }
    }
    Ok(newest.map(|name| folder.join(name)))
}

/// Deletes the backups that were more than `days` old when the newest was written, and answers how
/// many files those were. Nothing else in the folder is touched, whatever it is called.
fn prune(folder: &Path, days: u32, newest: SystemTime) -> Result<usize, Error> {
    let days = Duration::from_secs(u64::from(days) * 24 * 60 * 60);
    let Some(oldest) = newest.checked_sub(days).filter(|_| !days.is_zero()) else {
        return Ok(0);
    };
    let mut pruned = 0;
    for entry in fs::read_dir(folder).map_err(Error::file(folder))? {
        let entry = entry.map_err(Error::file(folder))?;
        let (path, name) = (entry.path(), entry.file_name());
        let is_ours = [ARCHIVE, MANIFEST]
            .iter()
            .any(|kind| is_backup(&name.to_string_lossy(), kind));
        let written = entry.metadata().and_then(|file| file.modified());
        if is_ours && written.map_err(Error::file(&path))? < oldest {
            fs::remove_file(&path).map_err(Error::file(&path))?;
            pruned += 1;
        }
    }
    Ok(pruned)
}

/// Whether a file has the name that a backup gets, with this ending.
fn is_backup(name: &str, ending: &str) -> bool {
    let name = name.strip_suffix(ending);
    name.is_some_and(|name| {
        // The library reads names that are a little different, too. Those are of somebody else.
        DateTime::strptime(NAME, name).is_ok_and(|at| at.strftime(NAME).to_string() == name)
    })
}

/// The SHA-256 hash of a file, which can be larger than the memory of the machine.
fn sha256(path: &Path) -> Result<String, Error> {
    let mut file = BufReader::with_capacity(1 << 16, File::open(path).map_err(Error::file(path))?);
    let mut hash = Sha256::new();
    loop {
        let part = file.fill_buf().map_err(Error::file(path))?;
        if part.is_empty() {
            break;
        }
        hash.update(part);
        let length = part.len();
        file.consume(length);
    }
    Ok(hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}
