//! The `.env` file of an installation: what it is set to, and the secrets made for it.
//!
//! A secret goes into that file and nowhere else. A caller is told which settings got one and never
//! what it is, so what a first run prints can be shown to anybody.

use std::{
    fs::{self, File, Permissions},
    io::ErrorKind,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

use crate::{Error, is_name, tidy};

/// What `.env.example` has wherever an installation needs a secret of its own.
const TO_BE_MADE: &str = "generate-me";

/// What an installation is set to. What it leaves out is what docker-compose.yml has for it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Settings {
    /// The owner of the database.
    pub user: String,
    /// The database that is in use.
    pub database: String,
    /// The folder backups are kept in.
    pub backups: PathBuf,
    /// For how many days they are kept, or 0 for ever.
    pub keep_days: u32,
    /// Where the staff application answers.
    pub web_port: String,
    /// Where the API answers.
    pub api_port: String,
}

impl Settings {
    /// Reads them. An installation without the file has the defaults.
    ///
    /// # Errors
    ///
    /// When the file is there and cannot be read.
    pub fn read(installation: &Path) -> Result<Self, Error> {
        let contents = contents(&installation.join(".env"))?.unwrap_or_default();
        let contents = String::from_utf8_lossy(&contents);
        let read = |name: &str, default: &str| {
            let mut lines = contents.lines().filter_map(setting);
            // The last line wins, and one that sets nothing takes back the ones before it.
            let value = lines.rfind(|(other, _)| *other == name);
            let value = value.map(|(_, value)| without_quotes(value));
            let value = value.filter(|value| !value.is_empty());
            value.unwrap_or(default).to_owned()
        };
        let days = read("OPENRUNIC_BACKUP_RETAIN_DAYS", "30");
        let digits = days.split(|next: char| !next.is_ascii_digit()).next();
        Ok(Self {
            user: read("POSTGRES_USER", "openrunic"),
            database: read("POSTGRES_DB", "openrunic"),
            backups: tidy(&installation.join(read("OPENRUNIC_BACKUP_DIR", "./backups"))),
            // What cannot be read must not be the reason why a backup is deleted.
            keep_days: digits
                .and_then(|days| days.parse().ok())
                .unwrap_or_default(),
            web_port: read("WEB_PORT", "3000"),
            api_port: read("API_PORT", "4000"),
        })
    }
}

/// What was done to the file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Prepared {
    /// Whether there was none before.
    pub is_new: bool,
    /// The names of the settings a secret was made for.
    pub generated: Vec<String>,
    /// The names of the settings that `.env.example` has and this file does not.
    pub missing: Vec<String>,
}

/// Makes the file from `.env.example` when there is none, and a secret for every setting that waits
/// for one.
///
/// What is set already stays as it is, down to the comments and the blanks. So this can be run on an
/// installation in use: it adds a secret that a new release needs, and does not change the password
/// that the database knows.
///
/// # Errors
///
/// When one of the files cannot be read or written, or there are no random numbers.
pub fn prepare(installation: &Path) -> Result<Prepared, Error> {
    let example = installation.join(".env.example");
    let example = fs::read(&example).map_err(Error::file(&example))?;
    let path = installation.join(".env");
    let current = contents(&path)?;
    let is_new = current.is_none();
    let (filled, generated) = fill(current.as_deref().unwrap_or(&example))?;

    // For its owner alone, before the first secret is in it. An old file as well, because it holds
    // the password of the database whether or not this run adds anything.
    if is_new {
        let mut file = File::options();
        file.append(true).create(true).mode(0o600);
        file.open(&path).map_err(Error::file(&path))?;
    }
    fs::set_permissions(&path, Permissions::from_mode(0o600)).map_err(Error::file(&path))?;
    if is_new || !generated.is_empty() {
        fs::write(&path, &filled).map_err(Error::file(&path))?;
    }

    let example = String::from_utf8_lossy(&example);
    let filled = String::from_utf8_lossy(&filled);
    let has: Vec<_> = filled.lines().filter_map(setting).collect();
    let missing = example.lines().filter_map(setting).map(|(name, _)| name);
    let missing = missing.filter(|name| !has.iter().any(|(other, _)| other == name));
    Ok(Prepared {
        is_new,
        generated,
        missing: missing.map(str::to_owned).collect(),
    })
}

/// What is in a file, or nothing when there is none.
fn contents(path: &Path) -> Result<Option<Vec<u8>>, Error> {
    match fs::read(path) {
        Ok(contents) => Ok(Some(contents)),
        Err(cause) if cause.kind() == ErrorKind::NotFound => Ok(None),
        Err(cause) => Err(Error::file(path)(cause)),
    }
}

/// The same lines with a secret wherever one has to be made, and the names of those settings.
///
/// What is not UTF-8 is passed on as it is. The database knows a password by its bytes, and any other
/// ones would lock everybody out.
fn fill(contents: &[u8]) -> Result<(Vec<u8>, Vec<String>), Error> {
    let mut filled = Vec::new();
    let mut generated = Vec::new();
    for line in contents.split_inclusive(|&byte| byte == b'\n') {
        let text = String::from_utf8_lossy(line);
        match setting(&text) {
            Some((name, value)) if value.trim_matches(['"', '\'']) == TO_BE_MADE => {
                let start = text.find(value).unwrap_or_default();
                filled.extend(line.iter().take(start));
                filled.extend(secret()?.bytes());
                filled.extend(line.iter().skip(start + value.len()));
                generated.push(name.to_owned());
            }
            _ => filled.extend(line),
        }
    }
    Ok((filled, generated))
}

/// 43 characters from an alphabet of 64, which is 258 bits. None of them means anything in the
/// address of a database, where a password with a `/` or an `@` in it would stop working.
fn secret() -> Result<String, Error> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut random = [0; 43];
    getrandom::fill(&mut random).map_err(Error::Random)?;
    // A byte has 256 values, four for each character, so none is likelier than another.
    let characters = random
        .iter()
        .filter_map(|byte| ALPHABET.get(usize::from(byte % 64)));
    Ok(characters.map(|&character| char::from(character)).collect())
}

/// The name and the value on a line, the value with its quotes. It is read as Docker Compose reads
/// it, because the same file sets up the containers. Only a `$` and a `\` mean nothing special here.
fn setting(line: &str) -> Option<(&str, &str)> {
    let (name, value) = line.split_once('=')?;
    let name = trimmed(name);
    let name = trimmed(name.strip_prefix("export ").unwrap_or(name));
    let value = trimmed(value);
    let end = match value.chars().next() {
        Some(quote @ ('"' | '\'')) => {
            let mut quotes = value.match_indices(quote).skip(1);
            quotes.next().map(|(at, _)| at + 1)
        }
        _ => value.find(" #"),
    };
    let (value, _) = value.split_at(end.unwrap_or(value.len()));
    is_name(name).then_some((name, value.trim_end()))
}

fn without_quotes(value: &str) -> &str {
    let inside = |quote| value.strip_prefix(quote)?.strip_suffix(quote);
    inside('"').or_else(|| inside('\'')).unwrap_or(value)
}

/// Without the blanks around it, or the mark some editors put at the start of a file.
fn trimmed(text: &str) -> &str {
    text.trim_matches(|next: char| next.is_whitespace() || next == '\u{feff}')
}
