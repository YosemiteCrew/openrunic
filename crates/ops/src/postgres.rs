//! The database of an installation, reached through its container.
//!
//! Every program runs in the container. The port of the database is not open on the machine, and
//! nothing here needs it to be: a database full of patients is safest where nobody can reach it.
//!
//! They run without a terminal (`-T`). With one, a dump would come out subtly changed, and nobody
//! would notice before it is needed.

use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufRead, BufReader, PipeReader, PipeWriter, Read, Split, Write, pipe},
    path::Path,
    process::Command,
};

use uuid::Uuid;

use crate::{
    Error,
    installation::Installation,
    is_name,
    process::{failed, not_started, run, stream},
};

/// What ends an answer. No table is called this.
const END: &str = "-- end of answer --";

const UNREADABLE: &str = "psql gave an answer that cannot be read";

/// A conversation with a database, which lasts until it is dropped.
pub(crate) struct Session {
    questions: PipeWriter,
    answers: Split<BufReader<PipeReader>>,
    complaints: PipeReader,
}

impl Installation {
    /// Starts to talk to a database.
    pub(crate) fn session(&self, database: &str) -> Result<Session, Error> {
        let mut command = self.in_container(&["psql", "-U", &self.settings.user, "-d", database]);
        // Without the first, a statement that failed would look like one with nothing to say.
        command.args(["-v", "ON_ERROR_STOP=1", "--no-psqlrc", "--quiet"]);
        command.args(["--no-align", "--tuples-only", "--field-separator=\t"]);
        let started = pipe().and_then(|(input, questions)| {
            let ((answers, output), (complaints, errors)) = (pipe()?, pipe()?);
            command.stdin(input).stdout(output).stderr(errors);
            command.spawn()?;
            Ok(Session {
                questions,
                answers: BufReader::new(answers).split(b'\n'),
                complaints,
            })
        });
        started.map_err(not_started(&command))
    }

    /// Writes a database into a file: what is in it, without who owns it or may use it, so that it
    /// can be restored on a server where nobody has those names. `snapshot` is from
    /// [`Session::snapshot`].
    pub(crate) fn dump(&self, database: &str, snapshot: &str, archive: &Path) -> Result<(), Error> {
        let mut file = File::create(archive).map_err(Error::file(archive))?;
        let mut command = self.in_container(&["pg_dump", "-U", &self.settings.user]);
        command.args(["-d", database, "--snapshot", snapshot]);
        command.args([
            "--format=custom",
            "--compress=9",
            "--no-owner",
            "--no-privileges",
        ]);
        let mut complaints = Vec::new();
        // Through this program and not straight into the file, so that a full disk is noticed here.
        if stream(command, &mut file, &mut complaints, Error::file(archive))? {
            Ok(())
        } else {
            Err(failed("pg_dump failed", &complaints))
        }
    }

    /// How many things there are in an archive. Reading this list takes a moment, and an archive
    /// that is damaged at the start or is none at all fails here instead of an hour into a restore.
    pub(crate) fn objects(&self, archive: &Path) -> Result<usize, Error> {
        let file = File::open(archive).map_err(Error::file(archive))?;
        // A database that does not answer would otherwise look like an archive that cannot be read.
        self.session("postgres")?.version()?;
        let mut command = self.in_container(&["pg_restore", "--list"]);
        let meaning = "the archive is not a readable custom-format dump";
        let list = run(command.stdin(file), meaning)?;
        let is_object = |line: &&str| !line.is_empty() && !line.starts_with(';');
        Ok(list.lines().filter(is_object).count())
    }

    /// Makes a database of what is in an archive.
    ///
    /// One with this name is dropped first. Restoring on top of rows that are there gives something that
    /// is neither the backup nor what was there before.
    pub(crate) fn restore(&self, archive: &Path, database: &str) -> Result<(), Error> {
        checked(database)?;
        let file = File::open(archive).map_err(Error::file(archive))?;
        let mut server = self.session("postgres")?;
        server.ask(&dropping(database))?;
        server.ask(&format!("CREATE DATABASE \"{database}\""))?;
        let mut command = self.in_container(&["pg_restore", "-U", &self.settings.user]);
        command.args(["-d", database, "--no-owner", "--no-privileges"]);
        command.args(["--exit-on-error", "--single-transaction"]);
        // It is all in one transaction, so there is never a part of a backup in the database.
        let meaning = "pg_restore failed, so nothing was restored";
        run(command.stdin(file), meaning).map(drop)
    }

    /// Deletes a database, if there is one with this name.
    pub(crate) fn drop_database(&self, database: &str) -> Result<(), Error> {
        self.session("postgres")?.ask(&dropping(database)).map(drop)
    }

    /// Gives the database `next` the name `live`, and the one that had it the name `old`. Answers whether
    /// there was one.
    ///
    /// Either both names change or none does. After a failure everybody goes on with the database they had,
    /// and was only interrupted.
    pub(crate) fn replace(&self, live: &str, next: &str, old: &str) -> Result<bool, Error> {
        let mut server = self.session("postgres")?;
        let named = format!("SELECT count(*) FROM pg_database WHERE datname = '{live}'");
        let rename = |from, to| format!("ALTER DATABASE \"{from}\" RENAME TO \"{to}\"");
        if server.value(&named)? == "0" {
            server.ask(&rename(next, live))?;
            return Ok(false);
        }
        let connections = |database, are_allowed| {
            format!("ALTER DATABASE \"{database}\" WITH ALLOW_CONNECTIONS {are_allowed}")
        };
        // A database in use cannot get another name, and the API would be back in a moment.
        let steps = [
            connections(live, false),
            format!(
                "SELECT pg_terminate_backend(pid, 10000) FROM pg_stat_activity WHERE datname = '{live}'"
            ),
            "BEGIN".to_owned(),
            rename(live, old),
            rename(next, live),
            "COMMIT".to_owned(),
        ];
        let replaced = steps.iter().try_for_each(|step| server.ask(step).map(drop));
        // Whichever has been put aside can be opened again. When that fails as well, what failed before is
        // the reason to give, and when nothing did, the new one is in use and that is what counts.
        let aside = if replaced.is_ok() { old } else { live };
        let _ = self
            .session("postgres")
            .and_then(|mut server| server.ask(&connections(aside, true)));
        replaced.map(|()| true)
    }

    fn in_container(&self, program: &[&str]) -> Command {
        let mut command = self.compose(&["exec", "-T", "postgres"]);
        command.args(program);
        command
    }
}

/// Whoever is still connected would be in the way, and is about to lose the database anyway.
fn dropping(database: &str) -> String {
    format!("DROP DATABASE IF EXISTS \"{database}\" WITH (FORCE)")
}

/// Refuses a name that could be read as anything but a name. It becomes part of a statement, because
/// `CREATE DATABASE` takes it in no other way.
pub(crate) fn checked(database: &str) -> Result<(), Error> {
    if is_name(database) && database.len() <= 63 {
        Ok(())
    } else {
        Err(Error::DatabaseName(database.to_owned()))
    }
}

impl Session {
    /// Runs a statement and answers with what psql writes about it, line by line.
    fn ask(&mut self, statement: &str) -> Result<Vec<String>, Error> {
        // When psql has ended already this goes nowhere, and what it said about that is found below.
        let _ = writeln!(self.questions, "{statement};\n\\echo {END}");
        let mut lines = Vec::new();
        for line in self.answers.by_ref().map_while(Result::ok) {
            if line == END.as_bytes() {
                return Ok(lines);
            }
            lines.push(String::from_utf8_lossy(&line).into_owned());
        }
        let mut complaint = Vec::new();
        let _ = self.complaints.read_to_end(&mut complaint);
        Err(failed("psql failed", &complaint))
    }

    /// The rows of an answer, which all have this many columns. Something is in every one of them,
    /// because what the manifest records must not be the digest or the count of nothing.
    fn rows<const N: usize>(&mut self, statement: &str) -> Result<Vec<[String; N]>, Error> {
        let row = |line: String| {
            let columns: Vec<_> = line.split('\t').map(str::to_owned).collect();
            let is_complete = columns.iter().all(|column| !column.is_empty());
            let columns = columns.try_into().ok().filter(|_| is_complete);
            columns.ok_or_else(|| failed(UNREADABLE, line.as_bytes()))
        };
        self.ask(statement)?.into_iter().map(row).collect()
    }

    /// Keeps seeing the rows that are there now, whatever others go on to write, and answers with
    /// the name `pg_dump` needs to see the same.
    pub(crate) fn snapshot(&mut self) -> Result<String, Error> {
        self.ask("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")?;
        self.value("SELECT pg_export_snapshot()")
    }

    /// The version of the server.
    pub(crate) fn version(&mut self) -> Result<String, Error> {
        self.value("SHOW server_version")
    }

    /// The migrations that were applied, in that order. A database nobody has set up has none.
    pub(crate) fn applied_migrations(&mut self) -> Result<Vec<String>, Error> {
        let has_been_set_up = r#"SELECT to_regclass('"_prisma_migrations"') IS NOT NULL"#;
        if self.value(has_been_set_up)? != "t" {
            return Ok(Vec::new());
        }
        let applied = self.rows(
            r#"SELECT migration_name FROM "_prisma_migrations"
                WHERE finished_at IS NOT NULL ORDER BY finished_at"#,
        )?;
        Ok(applied.into_iter().map(|[name]| name).collect())
    }

    /// How many rows each table has, counted one by one. The number the server keeps for itself is
    /// an estimate, and a restore is judged by this one.
    pub(crate) fn row_counts(&mut self) -> Result<BTreeMap<String, u64>, Error> {
        let counts = self.rows(
            "SELECT relname, (xpath('/row/c/text()', counted))[1]::text::bigint
               FROM (SELECT relname,
                            query_to_xml(format('SELECT count(*) AS c FROM %I.%I', schemaname, relname),
                                         false, true, '') AS counted
                       FROM pg_stat_user_tables
                      WHERE schemaname = 'public') tables
              ORDER BY relname",
        )?;
        let read = |[table, count]: [String; 2]| match count.parse() {
            Ok(count) => Ok((table, count)),
            Err(_) => Err(failed(UNREADABLE, count.as_bytes())),
        };
        counts.into_iter().map(read).collect()
    }

    /// The patient with the most visits, whose chart is a sample worth comparing. There is none in a
    /// practice that has not seen anybody yet.
    pub(crate) fn busiest_patient(&mut self) -> Result<Option<Uuid>, Error> {
        let patients = self.rows(
            r#"SELECT "patientId"::text FROM "Encounter" GROUP BY "patientId"
                ORDER BY count(*) DESC, "patientId"::text LIMIT 1"#,
        )?;
        let read = |[patient]: [String; 1]| {
            let cannot_be_read = "the identifier of a patient is not a UUID";
            Uuid::try_parse(&patient).map_err(|_| failed(cannot_be_read, patient.as_bytes()))
        };
        patients.into_iter().map(read).next().transpose()
    }

    /// A digest of everything each table has about a patient. The number of rows says nothing about
    /// what is in them; one changed letter in a note changes this.
    pub(crate) fn chart_digests(
        &mut self,
        patient: Uuid,
    ) -> Result<BTreeMap<String, String>, Error> {
        let digests = self.rows(&format!(
            r#"SELECT table_name,
                      (xpath('/row/d/text()', query_to_xml(
                          format('SELECT md5(coalesce(string_agg(t::text, %L ORDER BY t::text), %L)) AS d FROM %I t WHERE t."patientId" = %L',
                                 '|', 'empty', table_name, '{patient}'),
                          false, true, '')))[1]::text
                 FROM information_schema.columns
                WHERE table_schema = 'public' AND column_name = 'patientId'
                ORDER BY table_name"#
        ))?;
        Ok(digests
            .into_iter()
            .map(|[table, digest]| (table, digest))
            .collect())
    }

    /// The one value a statement answers with.
    fn value(&mut self, statement: &str) -> Result<String, Error> {
        let rows = self.rows(statement)?;
        let value = rows.into_iter().map(|[value]| value).next();
        value.ok_or_else(|| failed("psql gave no answer to", statement.as_bytes()))
    }
}
