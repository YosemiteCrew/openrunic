//! The `.env` file of an installation: what it is set to, and the secrets made for it.
//!
//! A secret goes into that file and nowhere else. A caller is told which settings got one and never
//! what it is, so what a first run prints can be shown to anybody.

use std::{
    collections::BTreeSet,
    fs::{self, File, Permissions},
    io::ErrorKind,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

use crate::{Error, installation::COMPOSE_FILE, is_name, tidy};

/// What `.env.example` has wherever an installation needs a secret of its own.
const TO_BE_MADE: &str = "generate-me";

/// The setting with the password of the owner of the database.
pub(crate) const OWNERS_PASSWORD: &str = "POSTGRES_PASSWORD";

/// The setting with the name that the API has in the database, and what it is unless somebody has chosen another.
pub(crate) const APP_ROLE: &str = "OPENRUNIC_DB_APP_USER";
pub(crate) const USUAL_APP_ROLE: &str = "openrunic_app";

/// The settings that a database takes over when it is made. It does not learn of a value that is only
/// written into the file later on, and nobody could connect to it with that.
const KNOWN_TO_THE_DATABASE: [&str; 3] = [OWNERS_PASSWORD, APP_ROLE, "OPENRUNIC_DB_APP_PASSWORD"];

/// What the releases before 0.6.0 made a database with when nobody had set the password of its owner. Everybody can
/// read it.
pub(crate) const BEFORE_IT_WAS_REQUIRED: &str = "openrunic-evaluation-only";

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
    /// The sign-in server of the practice. Without one the API takes the tokens of the demo people.
    pub sign_in_server: Option<String>,
    /// Whether an empty database gets the demo practice.
    pub has_demo: bool,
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
            sign_in_server: Some(read("OIDC_ISSUER", "")).filter(|address| !address.is_empty()),
            has_demo: read("OPENRUNIC_SEED", "if-empty") != "never",
        })
    }
}

/// What was done to the file, as the names of settings.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Prepared {
    /// Whether there was none before.
    pub is_new: bool,
    /// Those that were added, because the containers do not start without them.
    pub added: Vec<String>,
    /// Those a secret was made for.
    pub generated: Vec<String>,
    /// Those that everybody can read and that did not get a secret, because the database knows them as they are.
    pub kept: Vec<String>,
    /// Those that `.env.example` has and this file does not.
    pub missing: Vec<String>,
}

/// What a file has to say.
struct Complete {
    contents: Vec<u8>,
    prepared: Prepared,
    /// The settings that the database knows and the file does not say. Nobody here can make them.
    lost: Vec<String>,
}

/// Makes the file from `.env.example` when there is none, adds what the containers need and it does not
/// have, and makes a secret for every setting that waits for one.
///
/// What is set already stays as it is, down to the comments and the blanks. So this can be run on an
/// installation in use: it adds a secret that a new release needs, and does not change a password
/// that the database knows.
///
/// # Errors
///
/// When there is a database and the file it was made with is gone or does not say what that knows, when one of the files
/// cannot be read or written, or when there are no random numbers. Nothing was changed then.
pub fn prepare(installation: &Path, has_database: bool) -> Result<Prepared, Error> {
    let path = installation.join(".env");
    let current = contents(&path)?;
    if has_database && current.is_none() {
        // A new one would have passwords in it that this database has never heard of.
        return Err(Error::LostEnvironment(path));
    }
    let Complete {
        contents: complete,
        prepared,
        lost,
    } = complete(installation, current.as_deref(), has_database)?;
    if !lost.is_empty() {
        return Err(Error::LostSettings(path, lost));
    }

    // For its owner alone, before the first secret is in it. An old file as well, because it holds
    // the password of the database whether or not this run adds anything.
    if prepared.is_new {
        let mut file = File::options();
        file.append(true).create(true).mode(0o600);
        file.open(&path).map_err(Error::file(&path))?;
    }
    fs::set_permissions(&path, Permissions::from_mode(0o600)).map_err(Error::file(&path))?;
    if current.as_ref() != Some(&complete) {
        fs::write(&path, &complete).map_err(Error::file(&path))?;
    }
    Ok(prepared)
}

/// The settings of an installation in use that [`prepare`] still has to see to. The containers of this
/// release would not start before that.
///
/// # Errors
///
/// When one of the files cannot be read, or there are no random numbers.
pub(crate) fn waiting(installation: &Path) -> Result<Vec<String>, Error> {
    let current = contents(&installation.join(".env"))?.unwrap_or_default();
    let Complete { prepared, lost, .. } = complete(installation, Some(&current), true)?;
    // What was added and got a secret is in both.
    let waiting: BTreeSet<_> = prepared
        .added
        .into_iter()
        .chain(prepared.generated)
        .chain(lost)
        .collect();
    Ok(waiting.into_iter().collect())
}

/// `current` is what the file says now.
fn complete(
    installation: &Path,
    current: Option<&[u8]>,
    has_database: bool,
) -> Result<Complete, Error> {
    let read = |name: &str| {
        let path = installation.join(name);
        fs::read(&path).map_err(Error::file(&path))
    };
    let (example, compose) = (read(".env.example")?, read(COMPOSE_FILE)?);
    let compose = String::from_utf8_lossy(&compose);
    let is_needed = |name: &str| compose.contains(&format!("${{{name}:?"));

    let mut lost = Vec::new();
    let (mut contents, mut prepared) = fill(current.unwrap_or(&example), has_database)?;
    prepared.is_new = current.is_none();
    let text = String::from_utf8_lossy(&contents).into_owned();
    let has: Vec<_> = text.lines().filter_map(setting).collect();
    for (name, value) in String::from_utf8_lossy(&example)
        .lines()
        .filter_map(setting)
    {
        // The last line wins, and one that says nothing is as good as none where the containers need a value.
        let there = has.iter().rfind(|(other, _)| *other == name);
        let is_needed = is_needed(name);
        if there.is_some_and(|(_, value)| !is_needed || !without_quotes(value).is_empty()) {
            continue;
        }
        if !is_needed {
            prepared.missing.push(name.to_owned());
            continue;
        }
        if has_database && KNOWN_TO_THE_DATABASE.contains(&name) {
            lost.push(name.to_owned());
            continue;
        }
        if prepared.added.is_empty() {
            let start = if text.ends_with('\n') { "" } else { "\n" };
            contents.extend(format!("{start}{ADDED}").bytes());
        }
        let mut value = value.to_owned();
        if waits(&value) {
            value = secret()?;
            prepared.generated.push(name.to_owned());
        }
        contents.extend(format!("{name}={value}\n").bytes());
        prepared.added.push(name.to_owned());
    }
    Ok(Complete {
        contents,
        prepared,
        lost,
    })
}

/// What stands above the settings that were added.
const ADDED: &str = "\n# Added by `cargo ops setup`. The containers do not start without these.\n";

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
fn fill(contents: &[u8], has_database: bool) -> Result<(Vec<u8>, Prepared), Error> {
    let mut filled = Vec::new();
    let mut prepared = Prepared::default();
    for line in contents.split_inclusive(|&byte| byte == b'\n') {
        let text = String::from_utf8_lossy(line);
        match setting(&text) {
            Some((name, value))
                if has_database
                    && KNOWN_TO_THE_DATABASE.contains(&name)
                    && (waits(value) || without_quotes(value) == BEFORE_IT_WAS_REQUIRED) =>
            {
                filled.extend(line);
                prepared.kept.push(name.to_owned());
            }
            Some((name, value)) if waits(value) => {
                let start = text.find(value).unwrap_or_default();
                filled.extend(line.iter().take(start));
                filled.extend(secret()?.bytes());
                filled.extend(line.iter().skip(start + value.len()));
                prepared.generated.push(name.to_owned());
            }
            _ => filled.extend(line),
        }
    }
    Ok((filled, prepared))
}

/// Whether a setting has no value of its own yet. Its quotes may be closed or not.
fn waits(value: &str) -> bool {
    value.trim_matches(['"', '\'']) == TO_BE_MADE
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
