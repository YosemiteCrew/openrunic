//! Taking backups, proving that they can be restored, and restoring them.

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{BufRead, BufReader, ErrorKind},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use jiff::{SignedDuration, Timestamp, civil::DateTime, tz::Offset};
use openrunic_schema::Instant as Moment;
use sha2::{Digest, Sha256};

use crate::{
    Arguments, Check, Ended, Error, Output,
    installation::{Installation, MIGRATIONS},
    manifest::{self, FORMAT, Manifest},
    megabytes, migrations,
    postgres::checked,
    seconds, typed_path,
    upgrade::Plan,
};

/// What a backup is called, after the moment it was taken. Sorted by name they are sorted by age.
const NAME: &str = "openrunic-%Y%m%dT%H%M%SZ";
const ARCHIVE: &str = ".dump";
const MANIFEST: &str = ".manifest.json";
/// Stands beside the two when `verify-backup` has said yes.
const VERIFIED: &str = ".verified";

/// How old the backup can be that somebody starts an upgrade with.
const FRESH: SignedDuration = SignedDuration::from_hours(24);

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
    /// The backup that this manifest describes.
    fn read(path: PathBuf) -> Result<Self, Error> {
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
    output.line("Taking a backup");
    let started = Instant::now();
    let installation = Installation::open()?;
    let settings = &installation.settings;
    let folder = &settings.backups;
    make(folder, &installation.root)?;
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
    let Pruned { files, doubtful } = prune(folder, settings.keep_days, &archive)?;

    let Manifest {
        row_counts,
        total_rows,
        ..
    } = &manifest;
    let size = megabytes(manifest.archive_bytes);
    output.line(format_args!(
        "  archive   {} ({size} MB)",
        archive.display()
    ));
    output.line(format_args!("  manifest  {}", path.display()));
    let tables = row_counts.len();
    output.line(format_args!(
        "  contents  {total_rows} rows across {tables} tables"
    ));
    output.line(format_args!("  took      {}", seconds(started.elapsed())));
    if files > 0 {
        output.line(format_args!(
            "  pruned    {files} file(s) past the retention window"
        ));
    }
    for (_, cause) in doubtful {
        output.line(format_args!(
            "  doubtful  nobody can tell now whether a verified backup is whole, so it stays: {cause}"
        ));
    }
    output.line("");
    output.line("A backup nobody has restored is a hypothesis. Run `cargo ops verify-backup`.");
    Ok(true)
}

/// Makes the folder for backups when it belongs to the installation. One elsewhere can be on a disk that is not mounted.
/// Made anew it would be on the disk of the database, and nobody would know until that one fails.
fn make(folder: &Path, installation: &Path) -> Result<(), Error> {
    if folder.starts_with(installation) {
        fs::create_dir_all(folder).map_err(Error::file(folder))?;
    }
    match fs::metadata(folder) {
        Ok(found) if found.is_dir() => Ok(()),
        // One that may not be looked at can be there.
        Err(cause) if cause.kind() != ErrorKind::NotFound => Err(Error::file(folder)(cause)),
        _ => Err(Error::NoBackupFolder(folder.to_owned())),
    }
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
    let path = chosen(arguments.positional(), &installation.settings.backups)?;
    // Neither of these says anything about a backup, so what is known of it stays.
    if installation.settings.database == SCRATCH {
        return Err(Error::ScratchInUse(SCRATCH));
    }
    installation.session("postgres")?.version()?;
    let started = Instant::now();
    let verified = marker(&path);
    let checks = try_out(&installation, path, output).inspect_err(|cause| {
        // It broke off at the backup, so nobody knows whether this one can be restored. It may have been good once.
        let verified = verified.as_deref().filter(|_| is_about_a_backup(cause));
        if let Some(Err(cause)) = verified.map(take_back) {
            output.line(format_args!(
                "\nThis backup was verified before. That could not be taken back: {cause}\n\
                 So `cargo ops upgrade` would still count on it."
            ));
        }
    })?;
    output.line("");
    for check in &checks {
        output.line(check.line("FAIL", 22));
    }
    output.line("");
    output.line(format_args!("  verified in {}", seconds(started.elapsed())));
    let is_good = checks.iter().all(|check| check.is_ok);
    if !is_good {
        output.line(
            "\nThis backup is NOT restorable. Do not rely on it. Take a new one and\n\
             verify that instead; if it fails too, the problem is the database, not\n\
             the backup.",
        );
    }
    let Some(verified) = verified else {
        return Ok(is_good);
    };
    // An upgrade asks for this, and it keeps the backup while there is no newer one like it.
    if is_good {
        if let Err(cause) = fs::write(&verified, format!("{}\n", Moment::now())) {
            output.line(format_args!(
                "\nThis backup is good. That could not be written down in {}: {cause}\n\
                 So `cargo ops upgrade` will not know of it.",
                verified.display()
            ));
        }
        return Ok(true);
    }
    take_back(&verified)?;
    Ok(false)
}

/// Restores the backup with this manifest into the scratch database, and compares the two.
fn try_out(
    installation: &Installation,
    manifest: PathBuf,
    output: &mut Output,
) -> Result<Vec<Check>, Error> {
    let backup = Backup::read(manifest)?;
    output.line(format_args!("Verifying {}", backup.path.display()));
    output.line(format_args!("  taken {}", backup.manifest.created_at));
    output.line("");
    output.line("Restoring into a scratch database (the live one is not touched)");
    backup.verify(installation)
}

/// Whether a check that broke off with this has found something out about the backup. A file that cannot be read at the
/// moment may be whole all the same.
fn is_about_a_backup(cause: &Error) -> bool {
    match cause {
        Error::File(_, cause) => cause.kind() == ErrorKind::NotFound,
        _ => true,
    }
}

/// Takes back that somebody has verified a backup, when anybody ever has. An upgrade counts on what stands there.
fn take_back(marker: &Path) -> Result<(), Error> {
    match fs::remove_file(marker) {
        Err(cause) if cause.kind() != ErrorKind::NotFound => Err(Error::file(marker)(cause)),
        _ => Ok(()),
    }
}

/// Where it stands that somebody has verified the backup with this manifest. A backup with a name of
/// somebody else has none, because nothing here would ever look for it.
fn marker(manifest: &Path) -> Option<PathBuf> {
    let name = manifest.file_name()?.to_str()?.strip_suffix(MANIFEST)?;
    taken(name)?;
    Some(manifest.with_file_name(format!("{name}{VERIFIED}")))
}

/// Replaces a database with a backup.
pub(crate) fn restore(arguments: &Arguments, output: &mut Output) -> Result<Ended, Error> {
    let installation = Installation::open()?;
    let settings = &installation.settings;
    // Without a name after it, the flag must not come to mean the live database.
    let into = if arguments.has("--into") {
        arguments.value("--into").unwrap_or_default()
    } else {
        &settings.database
    };
    let is_live = into == settings.database;
    let backup = Backup::read(chosen(arguments.positional(), &settings.backups)?)?;
    if is_live && !arguments.has("--yes") {
        let taken = backup.manifest.created_at;
        output.line(format_args!(
            "This will replace the live database with the backup taken at {taken}.\n\
             What was written after that is not in it. The database of now is kept beside it\n\
             under another name, until somebody drops it.\n\
             \n\
             Re-run with --yes when that is what you want, or use --into <database>\n\
             to restore alongside the live one instead."
        ));
        return Ok(Ended::NotDone);
    }
    output.line(format_args!("Restoring {}", backup.archive.display()));
    output.line(format_args!("  into database {into}"));
    checked(into)?;
    // Whatever can be found out has to be found out before anybody is interrupted.
    if !backup.is_unchanged()? {
        return Err(Error::ChangedArchive(backup.archive));
    }
    installation.objects(&backup.archive)?;
    let release = if is_live {
        migrations::read(&installation.root.join(MIGRATIONS))?
    } else {
        Vec::new()
    };
    output.line("\nBuilding the image that gives the API its rights");
    if !installation.build_grant(output)? {
        output.line(
            "\nNothing was restored, and nothing replaced: that image could not be built.\n\
             The output above says why.",
        );
        return Ok(Ended::NotDone);
    }
    let started = Instant::now();
    let replaced = if is_live {
        replace(&installation, &backup.archive).inspect_err(|_| {
            output.line("\n  Nothing was replaced. The live database is as it was.");
        })?
    } else {
        installation.restore(&backup.archive, into)?;
        None
    };
    // To count what came back can take a while and break off. Whoever is left with that has to know this.
    if let Some(old) = replaced {
        let user = &settings.user;
        output.line(format_args!(
            "\nThe database that was replaced is still there, as {old}.\n\
             It takes up room. When nobody needs it any more:\n\
             `docker compose exec postgres dropdb -U {user} {old}`."
        ));
    }

    let mut session = installation.session(into)?;
    let restored: u64 = session.row_counts()?.values().sum();
    let recorded = backup.manifest.total_rows;
    let is_complete = restored == recorded;
    let took = seconds(started.elapsed());
    output.line(format_args!("\n  restored {restored} rows in {took}"));
    output.line(format_args!("  manifest recorded {recorded} rows"));
    if !is_complete {
        output.line(
            "\n  WARNING: the row count does not match the manifest. Find out what is missing before\n\
             \x20 anybody works with this, or restore another backup.",
        );
    }

    // A new database knows nothing of the role the API connects as, and an earlier release may not
    // give it its rights again. So whoever goes back to one needs them from here.
    output.line("\nGiving the API its rights in it");
    let is_usable = installation.grant(into, output)?;
    if !is_usable {
        output.line(format_args!(
            "\nThe data is back, but the API cannot use it yet: giving it its rights failed.\n\
             The output above says why. Then run\n\
             `OPENRUNIC_IMAGE_TAG=restore POSTGRES_DB={into} docker compose run --rm --no-deps migrate grant`."
        ));
    }
    let is_done = is_complete && is_usable;
    if !is_live {
        return Ok(is_done.into());
    }

    // Whoever goes back to a backup may be doing so because of a migration. So none is applied here,
    // and what comes next is for them to say.
    let applied = session.applied_migrations()?;
    let plan = Plan::new(&migrations::lint(&release), &applied);
    let (new, unknown) = (plan.pending.len(), plan.unknown.len());
    match (unknown, new) {
        (0, 0) => {}
        (0, _) => output.line(format_args!(
            "\nThis release has {new} migration(s) that the backup does not have, and none was applied."
        )),
        (_, 0) => output.line(format_args!(
            "\nThe backup has {unknown} migration(s) that this release does not know, so it is from a later one."
        )),
        _ => output.line(format_args!(
            "\nThe backup has {unknown} migration(s) that this release does not know, and lacks {new} that it has."
        )),
    }
    // One way to go on, and only when all of the data is there and the API may read it. Nobody here knows what the
    // migrations of another release have changed. So with those there is no command that starts this one or upgrades
    // to it.
    let (ended, next) = match (is_done, unknown, new) {
        (true, 0, 0) => (
            Ended::Done,
            "\nRestart the stack so the API reconnects: `docker compose restart api`.",
        ),
        (true, 0, _) => (
            Ended::Earlier,
            "To go back to the release that the backup is from, check that out and run\n\
             `docker compose up --detach --build`. To go on with this one, run `cargo ops upgrade`.",
        ),
        (true, _, 0) => (
            Ended::Later,
            "Go on with that one: check it out and run `docker compose up --detach --build`. This one\n\
             can only go on when that one has removed and narrowed nothing, which its notes say.",
        ),
        (true, ..) => (
            Ended::Later,
            "So neither of the two follows the other, and this one cannot go on with the backup. Check\n\
             out the release that it is from, and run `docker compose up --detach --build`.",
        ),
        (false, 0, 0) => return Ok(Ended::NotDone),
        (false, ..) => (
            Ended::NotDone,
            "See to what stands above first. How to go on after that is in docs/self-hosting.md.",
        ),
    };
    output.line(next);
    Ok(ended)
}

/// Restores an archive beside the live database, and only then gives it the name of that one. Answers what
/// the live one is called now, if there was one.
///
/// To drop the live one first would be quicker. But that an archive can be read to its end is known only
/// when it has been, and until then the live database is the best there is.
fn replace(installation: &Installation, archive: &Path) -> Result<Option<String>, Error> {
    let live = &installation.settings.database;
    let now = Moment::now();
    // A name can have 63 characters, and what follows has up to 25.
    let named = |what: &str| format!("{live:.38}_{what}_{}", now.strftime("%Y%m%d_%H%M%S"));
    let (next, old) = (named("restored"), named("replaced"));
    let restored = installation.restore(archive, &next);
    let replaced = restored.and_then(|()| installation.replace(live, &next, &old));
    if replaced.is_err() {
        // It would only take up room. What failed first is the reason to give.
        let _ = installation.drop_database(&next);
    }
    Ok(replaced?.then_some(old))
}

/// Whether the newest backup in a folder is one to begin an upgrade with, and what there is to say about it.
pub(crate) fn way_back(folder: &Path) -> Result<(bool, String), Error> {
    let Some(path) = newest(folder)? else {
        return Ok((false, format!("no backup in {}", folder.display())));
    };
    let age = age(&path);
    if age.is_negative() {
        let said = format!(
            "newest backup {}, and that is after now, so the clock is wrong or was. Once it is right, \
             move this one to another folder, because no other one counts as long as it is here",
            path.display()
        );
        return Ok((false, said));
    }
    let doubt = match doubt(&path, age) {
        Ok(doubt) => doubt.map(str::to_owned),
        // Whoever only looks wants to be told everything else as well.
        Err(cause) => {
            let cause = cause.to_string().replace('\n', "; ");
            Some(format!("but it cannot be read: {cause}"))
        }
    };
    let is_safe = doubt.is_none();
    let said = doubt.unwrap_or_else(|| "and verified".to_owned());
    let (path, hours) = (path.display(), age.as_hours());
    let said = format!("newest backup {path}, taken {hours} h ago {said}");
    Ok((is_safe, said))
}

/// Why nobody should begin an upgrade with the backup that has this manifest and is this old, when there is a reason.
///
/// That somebody has verified it says how it was then. A disk that was full, or a copy that broke off, can have left
/// only a part of it since. So the archive is compared with its manifest again.
fn doubt(manifest: &Path, age: SignedDuration) -> Result<Option<&'static str>, Error> {
    let backup = Backup::read(manifest.to_owned())?;
    Ok(if !backup.archive.exists() {
        Some("but its archive is gone")
    } else if !marker(manifest).is_some_and(|verified| verified.exists()) {
        Some("but nobody has verified it")
    } else if age > FRESH {
        Some("but that is more than a day ago")
    } else if !backup.is_unchanged()? {
        Some("but its archive has changed since it was written")
    } else {
        None
    })
}

/// The manifest that somebody has named, or that of the newest backup in a folder. Which one that is goes by the names,
/// so nobody can say when one of them is from after now.
fn chosen(manifest: Option<&str>, folder: &Path) -> Result<PathBuf, Error> {
    if let Some(path) = manifest {
        return typed_path(path);
    }
    let newest = newest(folder)?.ok_or_else(|| Error::NoBackup(folder.to_owned()))?;
    match age(&newest).is_negative() {
        true => Err(Error::AfterNow(newest)),
        false => Ok(newest),
    }
}

/// How long ago the backup with this manifest was taken, by its name.
fn age(manifest: &Path) -> SignedDuration {
    let name = manifest.file_name().unwrap_or_default().to_string_lossy();
    let taken = name.strip_suffix(MANIFEST).and_then(taken);
    taken.map_or(SignedDuration::MAX, |taken| {
        Moment::now().duration_since(taken)
    })
}

/// The manifest of the newest backup in a folder. There is none in a folder that does not exist.
fn newest(folder: &Path) -> Result<Option<PathBuf>, Error> {
    let entries = match fs::read_dir(folder) {
        Err(cause) if cause.kind() == ErrorKind::NotFound => return Ok(None),
        entries => entries.map_err(Error::file(folder))?,
    };
    let mut newest = None;
    for entry in entries {
        let name = entry.map_err(Error::file(folder))?.file_name();
        if name
            .to_string_lossy()
            .strip_suffix(MANIFEST)
            .and_then(taken)
            .is_some()
        {
            newest = newest.max(Some(name));
        }
    }
    Ok(newest.map(|name| folder.join(name)))
}

/// What became of the old backups.
#[derive(Default)]
struct Pruned {
    /// How many files were deleted.
    files: usize,
    /// The names of the verified ones that could not be read, and why.
    doubtful: Vec<(String, Error)>,
}

/// Deletes the backups that were more than `days` old when the one with this archive was written. Nothing else in the
/// folder is touched, whatever it is called. One from after now neither counts nor goes: nobody can say how old it is.
///
/// Nobody has verified the new one yet. So the newest that somebody has verified and that is still whole stays, however
/// old it is, or the newest before this one when there is none like that. A verified one that cannot be read at the moment
/// may be whole all the same: a disk can fail to answer once. So it stays as well.
fn prune(folder: &Path, days: u32, archive: &Path) -> Result<Pruned, Error> {
    let written = |path: &Path| {
        let written = fs::metadata(path).and_then(|file| file.modified());
        written.map_err(Error::file(path))
    };
    let days = Duration::from_secs(u64::from(days) * 24 * 60 * 60);
    let oldest = written(archive)?.checked_sub(days);
    let Some(oldest) = oldest.filter(|_| !days.is_zero()) else {
        return Ok(Pruned::default());
    };
    // The files of each backup, which are in the order in which they were taken.
    let mut backups: BTreeMap<String, Vec<(&str, PathBuf)>> = BTreeMap::new();
    for entry in fs::read_dir(folder).map_err(Error::file(folder))? {
        let entry = entry.map_err(Error::file(folder))?;
        let file = entry.file_name().to_string_lossy().into_owned();
        for ending in [ARCHIVE, MANIFEST, VERIFIED] {
            let name = file
                .strip_suffix(ending)
                .filter(|name| taken(name).is_some_and(|at| at <= *Moment::now()));
            if let Some(name) = name {
                let files = backups.entry(name.to_owned()).or_default();
                files.push((ending, entry.path()));
            }
        }
    }
    let mut old = Vec::new();
    for (name, files) in &backups {
        // When it was verified says nothing about how old it is.
        let of_backup = files.iter().filter(|(ending, _)| *ending != VERIFIED);
        let mut is_old = true;
        for (_, path) in of_backup {
            is_old = is_old && written(path)? < oldest;
        }
        if is_old {
            old.push((name, files));
        }
    }
    if old.is_empty() {
        return Ok(Pruned::default());
    }

    let path = |files: &[(&str, PathBuf)], ending| {
        let file = files.iter().find(|(other, _)| *other == ending);
        file.map(|(_, path)| path.clone())
    };
    let earlier: Vec<_> = backups
        .iter()
        .filter(|(_, files)| path(files, ARCHIVE).is_some_and(|other| other != archive))
        .filter(|(_, files)| path(files, MANIFEST).is_some())
        .collect();
    let verified = earlier.iter().rev().filter_map(|(name, files)| {
        let manifest = path(files, MANIFEST).filter(|_| path(files, VERIFIED).is_some());
        Some((*name, manifest?))
    });
    let (good, doubtful) = first_whole(verified);
    let good = good.or(earlier.last().map(|(name, _)| *name));

    let mut deleted = 0;
    for (name, files) in old {
        let is_doubtful = doubtful.iter().any(|(doubtful, _)| doubtful == name);
        if good == Some(name) || is_doubtful {
            continue;
        }
        for (_, path) in files {
            fs::remove_file(path).map_err(Error::file(path))?;
            deleted += 1;
        }
    }
    Ok(Pruned {
        files: deleted,
        doubtful,
    })
}

/// The first of these backups that is as it was written, by its manifest, and those before it that could not be read, with
/// the reason.
fn first_whole<'a>(
    verified: impl Iterator<Item = (&'a String, PathBuf)>,
) -> (Option<&'a String>, Vec<(String, Error)>) {
    let mut doubtful = Vec::new();
    for (name, manifest) in verified {
        match Backup::read(manifest).and_then(|it| it.is_unchanged()) {
            Ok(true) => return (Some(name), doubtful),
            Err(cause @ Error::File(..)) => doubtful.push((name.clone(), cause)),
            // It has changed, or its manifest has, and that is certain.
            Ok(false) | Err(_) => {}
        }
    }
    (None, doubtful)
}

/// When a backup with this name was taken. There is no answer for a name that a backup does not get.
fn taken(name: &str) -> Option<Timestamp> {
    let at = DateTime::strptime(NAME, name).ok()?;
    // The library reads names that are a little different, too. Those are of somebody else.
    let is_ours = at.strftime(NAME).to_string() == name;
    Offset::UTC.to_timestamp(at).ok().filter(|_| is_ours)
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
