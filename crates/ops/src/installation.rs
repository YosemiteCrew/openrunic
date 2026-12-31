//! Where openrunic is installed on this machine, and how its containers are reached.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use crate::{
    Error, Output,
    environment::Settings,
    process::{run, stream},
};

/// The file that describes the containers.
pub(crate) const COMPOSE_FILE: &str = "docker-compose.yml";

/// The volume the database is in, by the name that file gives it.
pub(crate) const VOLUME: &str = "openrunic-pgdata";

/// The migrations of the release that is checked out.
pub(crate) const MIGRATIONS: &str = "crates/database/migrations";

/// The setting that names the images. The stack has a name of its own for them, and the next `docker compose up` applies
/// every migration in the one that has it. So what is built before anybody knows whether it will do gets another.
const IMAGE_TAG: &str = "OPENRUNIC_IMAGE_TAG";

/// What the image is called that applies the migrations of an upgrade, until they are applied.
const FOR_UPGRADE: &str = "upgrade";

/// What the image is called that gives the API its rights after a restore.
const FOR_RESTORE: &str = "restore";

/// The two ways Docker Compose comes: as a part of `docker`, and as a program of its own.
const FORMS: [Form; 2] = [
    Form {
        name: "docker compose (plugin)",
        program: "docker",
        first: &["compose"],
    },
    Form {
        name: "docker-compose (standalone)",
        program: "docker-compose",
        first: &[],
    },
];

/// One way to run Docker Compose.
pub(crate) struct Form {
    /// What `doctor` calls it.
    pub name: &'static str,
    program: &'static str,
    first: &'static [&'static str],
}

impl Form {
    /// The form this machine has. Both are asked instead of looked for, because a part of `docker`
    /// can still be listed after the application it came with is gone.
    pub(crate) fn find() -> Result<&'static Self, Error> {
        let answers = |form: &&Self| run(form.command().arg("version"), "").is_ok();
        FORMS.iter().find(answers).ok_or(Error::NoCompose)
    }

    fn command(&self) -> Command {
        let mut command = Command::new(self.program);
        command.args(self.first);
        command
    }
}

/// An installation, and what is needed to work on it.
pub(crate) struct Installation {
    pub root: PathBuf,
    pub settings: Settings,
    form: &'static Form,
}

impl Installation {
    /// The installation this command is about.
    pub(crate) fn open() -> Result<Self, Error> {
        Self::at(find()?.ok_or(Error::NoInstallation)?)
    }

    pub(crate) fn at(root: PathBuf) -> Result<Self, Error> {
        Ok(Self {
            settings: Settings::read(&root)?,
            form: Form::find()?,
            root,
        })
    }

    /// Docker Compose for the containers of this installation, and of no other.
    pub(crate) fn compose(&self, arguments: &[&str]) -> Command {
        let mut command = self.form.command();
        command.arg("-f").arg(self.root.join(COMPOSE_FILE));
        command.args(arguments);
        command
    }

    /// Runs the step that every start of the stack begins with, and answers whether that worked. It
    /// brings the tables up to date and gives the role the API connects as its rights.
    ///
    /// It is built from what is checked out. The image that is there can be the one of another
    /// release, and would bring the tables to where that has them. While this has not worked, the stack still starts with
    /// that one, because the version that runs has to be able to go on.
    pub(crate) fn migrate(&self, output: &mut Output) -> Result<bool, Error> {
        let mut migrate =
            self.compose(&["up", "--build", "--exit-code-from", "migrate", "migrate"]);
        migrate.env(IMAGE_TAG, FOR_UPGRADE);
        shown(migrate, output)
    }

    /// Builds what [`grant`](Self::grant) runs, and answers whether that worked. It is built from what is
    /// checked out as well: the image of another release may not know how to do this alone. The one that the stack starts
    /// with stays as it is, because somebody can have checked out a release that they have not upgraded to yet.
    ///
    /// Docker may have thrown away what it kept of earlier builds. Then this takes as long as an installation,
    /// and needs the internet. So it comes before anything that people wait for.
    pub(crate) fn build_grant(&self, output: &mut Output) -> Result<bool, Error> {
        let mut build = self.compose(&["build", "migrate"]);
        build.env(IMAGE_TAG, FOR_RESTORE);
        shown(build, output)
    }

    /// Gives the role the API connects as its rights in this database, and answers whether that worked.
    /// Nothing else in it changes, whichever release its tables are from. It is what every migration ends with.
    pub(crate) fn grant(&self, database: &str, output: &mut Output) -> Result<bool, Error> {
        let mut grant = self.compose(&["run", "--rm", "--no-deps", "-T", "migrate", "grant"]);
        // This counts for more than the same line in `.env`. The container of the database has that line
        // as well, so without `--no-deps` Compose would make it anew for another name.
        grant.env("POSTGRES_DB", database);
        grant.env(IMAGE_TAG, FOR_RESTORE);
        shown(grant, output)
    }

    /// Starts containers and shows what they say. Answers whether that worked.
    pub(crate) fn up(&self, arguments: &[&str], output: &mut Output) -> Result<bool, Error> {
        let mut command = self.compose(&["up"]);
        command.args(arguments);
        shown(command, output)
    }
}

/// Runs a command and shows what it says. Answers whether it worked.
fn shown(command: Command, output: &mut Output) -> Result<bool, Error> {
    stream(command, output, &mut io::stderr(), Error::Output)
}

/// The folder openrunic is installed in: the one this program was built in or, when that is none,
/// the one it was called from. Either can be somewhere inside of it.
///
/// A folder only counts with openrunic's own compose file. Another application could have one too, and
/// a service in it that is called `postgres`.
pub(crate) fn find() -> Result<Option<PathBuf>, Error> {
    let program = env::current_exe().and_then(|program| program.canonicalize());
    let from = [program.ok(), Some(current_folder()?)];
    let mut folders = from.iter().flatten().flat_map(|path| path.ancestors());
    let installation = folders.find(|folder| {
        let compose = fs::read_to_string(folder.join(COMPOSE_FILE));
        compose.is_ok_and(|compose| compose.contains("OPENRUNIC_DB_APP_USER"))
    });
    Ok(installation.map(Path::to_owned))
}

/// Whether there is a database on this machine, running or not.
pub(crate) fn has_database() -> Result<bool, Error> {
    let mut command = Command::new("docker");
    command.args(["volume", "ls", "--quiet", "--filter"]);
    command.arg(format!("name={VOLUME}"));
    let volumes = run(&mut command, "docker volume ls failed")?;
    // The filter also finds a volume that only has this somewhere in its name.
    Ok(volumes.lines().any(|volume| volume == VOLUME))
}

pub(crate) fn current_folder() -> Result<PathBuf, Error> {
    env::current_dir().map_err(Error::file(Path::new(".")))
}
