use std::{
    fmt, io,
    path::{Path, PathBuf},
};

use crate::{
    environment::{APP_ROLE, BEFORE_IT_WAS_REQUIRED, OWNERS_PASSWORD, USUAL_APP_ROLE},
    installation::VOLUME,
};

/// Why a command stopped. What it says is for the person at the terminal, so it names what to do
/// next wherever there is something to do.
#[derive(Debug)]
pub enum Error {
    /// A file or a folder could not be read or written.
    File(PathBuf, io::Error),
    /// What the command has to say could not be written anywhere.
    Output(io::Error),
    /// A program could not be started.
    NotStarted(String, io::Error),
    /// A program ran and failed: what that means, and what it said about it, without its secrets.
    Failed(&'static str, String),
    /// This machine has neither form of Docker Compose.
    NoCompose,
    /// Neither the folder the command was typed in nor the one it was built in belongs to openrunic.
    NoInstallation,
    /// There is no backup in this folder.
    NoBackup(PathBuf),
    /// The command does not know what to do with this word.
    Unknown(String),
    /// The folder for backups is not there, and it is not one of the installation.
    NoBackupFolder(PathBuf),
    /// The backup with this manifest has the latest name, and that is after now.
    AfterNow(PathBuf),
    /// This file does not describe a backup, and why.
    Manifest(PathBuf, Vec<String>),
    /// This archive is not the one its manifest describes.
    ChangedArchive(PathBuf),
    /// A database cannot have this name.
    DatabaseName(String),
    /// The database in use has the name this needs for one of its own.
    ScratchInUse(&'static str),
    /// There is a database, and the file with the passwords it was made with is not there.
    LostEnvironment(PathBuf),
    /// There is a database, and this file does not say these passwords that it was made with.
    LostSettings(PathBuf, Vec<String>),
    /// The machine has no random numbers to make a secret of.
    Random(getrandom::Error),
}

impl Error {
    /// For `map_err`: what went wrong with this file or folder.
    pub(crate) fn file(path: &Path) -> impl FnOnce(io::Error) -> Self {
        let path = path.to_owned();
        |cause| Self::File(path, cause)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(path, cause) => write!(f, "{}: {cause}", path.display()),
            Self::Output(cause) => write!(f, "The output could not be written: {cause}"),
            Self::NotStarted(program, cause) if cause.kind() == io::ErrorKind::NotFound => {
                write!(f, "{program} is not installed, or is not on PATH.")
            }
            Self::NotStarted(program, cause) => write!(f, "{program}: {cause}"),
            Self::Failed(what, said) => write!(f, "{what}: {said}"),
            Self::NoCompose => f.write_str(
                "Docker Compose was not found.\n\
                 \n\
                 Install Docker Engine with the Compose plugin (docker compose), or the\n\
                 standalone docker-compose binary. On most Linux distributions:\n\
                 \n  sudo apt install docker-compose-plugin      # Debian, Ubuntu\
                 \n  sudo dnf install docker-compose-plugin      # Fedora, RHEL",
            ),
            Self::NoInstallation => f.write_str(
                "There is no openrunic here. Run this from the directory the repository was \
                 cloned into.",
            ),
            Self::NoBackup(folder) => write!(
                f,
                "No backup found in {}. Run `cargo ops backup` first.",
                folder.display()
            ),
            Self::Unknown(word) => write!(
                f,
                "This command does not know what to do with {word}, so nothing was done. What belongs \
                 to a flag stands after a blank, as in `--into <db>`. `cargo ops --help` lists them all."
            ),
            Self::NoBackupFolder(folder) => write!(
                f,
                "{} is not there, so no backup was taken. When that folder is on another disk, see \
                 whether the disk is mounted. When this is the first backup, make the folder and try \
                 again.",
                folder.display()
            ),
            Self::AfterNow(manifest) => write!(
                f,
                "By its name {} is the newest backup, and that is after now. So the clock of this \
                 computer is wrong, or it was. Set it right, and move that backup to another folder. \
                 As long as it is here, say which one is meant by naming its manifest.",
                manifest.display()
            ),
            Self::Manifest(path, problems) => {
                let path = path.display();
                let problems = problems.iter().map(|problem| format!("{path} {problem}"));
                f.write_str(&problems.collect::<Vec<_>>().join("\n"))
            }
            Self::ChangedArchive(archive) => write!(
                f,
                "{} has changed since its manifest was written, so nothing was restored from it. \
                 Use another backup.",
                archive.display()
            ),
            Self::DatabaseName(name) => write!(
                f,
                "database name must be a plain Postgres identifier (letters, digits and \
                 underscore, starting with a letter or underscore). Got: {name}"
            ),
            Self::ScratchInUse(name) => write!(
                f,
                "A backup is verified in a database called {name}, which is the one openrunic is \
                 using. Give it another name with POSTGRES_DB."
            ),
            Self::LostEnvironment(path) => write!(
                f,
                "There is a database already (the volume {VOLUME}), and {} is not there. That file \
                 has the passwords the database was made with, and new ones would lock everybody \
                 out.\n\
                 \n\
                 Put the file back. If nothing in that database is needed any more, \
                 `docker compose down`\n\
                 and `docker volume rm {VOLUME}` delete it, and the next `cargo ops setup` starts \
                 over.",
                path.display()
            ),
            Self::LostSettings(path, names) => {
                write!(
                    f,
                    "{} does not say {}, and there is a database that was made with what stood there \
                     (the volume {VOLUME}). It would not learn of anything new from that file, so \
                     nothing was changed and nothing was started.\n\
                     \n\
                     Put back what stood there. When nobody knows that any more, docs/self-hosting.md\n\
                     says under \"Security\" how to set a new password in both places.",
                    path.display(),
                    names.join(" and ")
                )?;
                if names.iter().any(|name| name == OWNERS_PASSWORD) {
                    write!(
                        f,
                        "\n\
                         \n\
                         An installation from before 0.6.0 may never have had a {OWNERS_PASSWORD}. Its\n\
                         database was made with a word that everybody can read, and this line says so\n\
                         until you change it:\n\
                         \n  {OWNERS_PASSWORD}={BEFORE_IT_WAS_REQUIRED}"
                    )?;
                }
                if names.iter().any(|name| name == APP_ROLE) {
                    write!(
                        f,
                        "\n\
                         \n\
                         {APP_ROLE} is the name that the API has in the database. Unless\n\
                         somebody has chosen another, it is this:\n\
                         \n  {APP_ROLE}={USUAL_APP_ROLE}"
                    )?;
                }
                Ok(())
            }
            Self::Random(cause) => {
                write!(f, "No random numbers to make a secret of: {cause}")
            }
        }
    }
}

impl std::error::Error for Error {}
