//! No file holds a secret: a key, a token, or a password in an address.
//!
//! With nothing named, the working tree is read, whether Git tracks a file or not, so that a secret is
//! found before it is committed. What was installed or built is left out there, and so is `.env`.
//! `--tracked` reads what Git tracks. Anything else names the files and folders to read, which is how
//! a hook asks about what is being committed.
//!
//! What was found is never shown. More people read a log than the file it is about.

use crate::{Failure, repo};
use regex::bytes::{Captures, Regex, RegexBuilder};
use serde::de::IgnoredAny;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

/// What each secret is, and what it looks like.
///
/// A token is known by how its service begins it, and by being no shorter than the shortest one that
/// service gives out. One with a `\b` behind it has to end there as well, because a long name in code
/// can begin like it. Where a part has a name, [`EXAMPLES`] says what may stand there.
const SECRETS: &[(&str, &str)] = &[
    (
        // The shortest real one has 64 characters. In a string its lines end in `\n`, and one that
        // was copied from a web page can have spaces that are not ASCII.
        "a private key",
        r"-----BEGIN[A-Z ]*PRIVATE KEY(?: BLOCK)?-----(?:(?:[\s\x80-\xff]|\\[nr])*[A-Za-z0-9+/=]){64}",
    ),
    (
        "a password in the address of a database",
        r"(?i)(?:mongodb(?:\+srv)?|mysqlx?|postgres(?:ql)?)://(?<user>[^:/\s]+):(?<password>[^@/\s]+)@",
    ),
    (
        // A host without a dot in it is on somebody's own computer.
        "a password in a web address",
        r"(?:http|ftp)s?://(?<login>[\w-]+:[\w-]+)@[\w%.+~#=-]+?\.[\w()]",
    ),
    (
        "the secret key of a cloud account",
        r"(?i)secret_?access_?key\W+(?<key>[a-z0-9/+=]{40})",
    ),
    // These two have brackets around one character so that they do not find themselves here.
    (
        "a token in the address of a Git repository",
        r":x-oauth-basic[@]",
    ),
    (
        // A variable that is filled in later starts with a dollar sign.
        "a token for a package registry",
        r"_authToken[=][^$]",
    ),
    ("an npm token", r"npm_\w{36}\b"),
    ("a GitHub token", r"gh[oprsu]_\w{36}\b"),
    ("a GitHub token", r"github_pat_\w{82}\b"),
    ("a GitHub token", r"ghs_[0-9]+_[\w-]+\.[\w-]+\.[\w-]"),
    ("a code hosting token", r"glpat-[\w-]{20}"),
    (
        "a chat service token",
        r"(?:xox[abopr]|xapp)-[a-zA-Z0-9]+-[a-zA-Z0-9]",
    ),
    (
        "an address that posts to a chat service",
        r"(?i)https://hooks\.[a-z.]+/services/T[a-z0-9]+/B[a-z0-9]+/[a-z0-9]",
    ),
    ("a mail service key", r"SG\.[\w.-]{66}\b"),
    (
        "an online shop token",
        r"shp(?:at|ca|pa|ss)_[a-zA-Z0-9]{32}",
    ),
    (
        "a payment service key",
        r"[rs]k_(?:live|test)_[a-zA-Z0-9]{24}",
    ),
    ("a monitoring service token", r"glc_[A-Za-z0-9+/]{32}"),
    (
        "a monitoring service token",
        r"glsa_[A-Za-z0-9]{32}_[A-Fa-f0-9]{8}",
    ),
    ("a language model key", r"sk-[\w-]{20,}T3BlbkFJ[\w-]{20}"),
    ("a language model key", r"sk-ant-api0[0-9]-[\w-]{92}"),
    ("a language model key", r"gsk_[a-zA-Z0-9]{52}"),
    ("a language model key", r"hf_[a-zA-Z]{34}"),
    ("an issue tracker key", r"lin_api_\w{32}"),
    ("a notes service token", r"ntn_[0-9]{11}[A-Za-z0-9]{35}"),
    ("a password manager token", r"ops_ey[A-Za-z0-9+/=]{100}"),
    ("a secret store token", r"hv[brs]\.[\w-]{90}"),
    ("a web hosting token", r"vc[aikpr]_[A-Za-z0-9]{20}"),
    ("a data platform token", r"dapi[A-Fa-f0-9]{32}"),
    ("a container registry token", r"dckr_pat_[\w-]{27}"),
    ("a design tool token", r"figd_[\w-]{40}"),
    ("a content delivery token", r"cf(?:at|k|ut)_[A-Za-z0-9]{48}"),
    ("a private network key", r"tskey-[a-z]+-\w+-\w{16}"),
];

/// What stands in an example and gives nothing away, each in the part of a secret with that name.
const EXAMPLES: &[(&str, &str)] = &[
    // The key in the provider's own documentation, in two pieces so that nobody reports it here.
    (
        "key",
        concat!("^wJalrXUtnFEMI/K7MDENG/", "bPxRfiCYEXAMPLEKEY$"),
    ),
    // Words that say what goes there, something too short to be a password, and one that is masked.
    (
        "login",
        r"(?i)localhost|password|myusername|your_username|replace_with_username",
    ),
    ("login", r":(?:.{1,3}|x+|X+)$"),
    (
        "password",
        r"(?ix) ^ (?: localhost | 127\.0\.0\.1 | example\.(?:com|org) | test\.com | root | admin
          | user | username | myusername | your_username | pass | password | mypassword
          | your_password | replace_with_password | secret ) $",
    ),
    ("password", r"^(?:.{1,3}|x+|X+|\*+|\.+)$"),
    // A variable that is filled in later.
    (
        "password",
        r"\{[^}]{1,50}\}|%[A-Z_]{1,30}%|\$[A-Z_]|\$\([^)]{1,50}\)",
    ),
];

/// Folders nobody writes in: what was installed, built or measured here. A folder is read without the
/// ones in it. A file that Git tracks, or that somebody names, is read wherever it is.
const GENERATED: &[&str] = &[
    ".git",
    "node_modules",
    "dist",
    "build",
    ".next",
    "coverage",
    ".turbo",
    "target",
];

/// Reads the working tree, what Git tracks, or the files and folders that are named.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let mut paths = match arguments {
        [] => vec![root.to_owned()],
        [option] if option == "--tracked" => {
            let tracked = repo::tracked_files(root)?;
            tracked.iter().map(|file| root.join(file)).collect()
        }
        named => named
            .iter()
            .map(|name| place(root, name))
            .collect::<Result<Vec<_>, _>>()?,
    };

    let scanner = Scanner::new()?;
    let mut files = 0;
    let mut found = BTreeSet::new();
    while let Some(path) = paths.pop() {
        let seen = if path.is_dir() {
            inside(&path).map(|more| paths.extend(more))
        } else if arguments.is_empty() && path.ends_with(".env") {
            // The README has everybody make this one, and fill in what nobody else may know.
            continue;
        } else {
            read(&path).map(|contents| {
                files += 1;
                let shown = path.strip_prefix(root).unwrap_or(&path);
                let mut secrets = scanner.scan(&path, &contents);
                if !arguments.is_empty() && is_settings(&path) {
                    secrets.insert((1, "the settings of somebody's own copy"));
                }
                found.extend(
                    secrets
                        .into_iter()
                        .map(|(line, what)| (shown.to_owned(), line, what)),
                );
            })
        };
        // Git lists a deleted file until it is told, and a build clears away what it made.
        let is_gone = |why| matches!(why, ErrorKind::NotFound | ErrorKind::NotADirectory);
        if let Err(error) = seen
            && !is_gone(error.kind())
        {
            let path = path.display();
            return Err(Failure::CouldNotRun(format!("{path}: {error}")));
        }
    }

    if files == 0 {
        return Err(Failure::CouldNotRun("there was no file to read".to_owned()));
    }
    if found.is_empty() {
        println!("secrets: none in {files} files.");
        return Ok(());
    }
    let found: Vec<_> = found
        .iter()
        .map(|(path, line, what)| format!("{}:{line}  {what}", path.display()))
        .collect();
    Err(Failure::Found(format!(
        "secrets: this is not to be committed, and it is not shown here:\n  {}\n\
         Take each one out. One that was committed before stays in the history, so have it replaced\n\
         and tell the maintainers. A test that needs one puts it together when it runs.",
        found.join("\n  ")
    )))
}

/// Where a file or folder is that somebody named. A name that leads nowhere is refused, and does not
/// count as a clean one.
fn place(root: &Path, name: &str) -> Result<PathBuf, Failure> {
    let path = root.join(name);
    path.exists().then_some(path).ok_or_else(|| {
        Failure::CouldNotRun(format!(
            "there is no file {name}, looking from the top of the repository. The only option is \
             --tracked, and it stands alone"
        ))
    })
}

/// What is in a file. A link can lead to a device, which may never come to an end.
fn read(path: &Path) -> io::Result<Vec<u8>> {
    if fs::metadata(path)?.is_file() {
        fs::read(path)
    } else {
        Err(io::Error::other("this is neither a file nor a folder"))
    }
}

/// What is in a folder, without what was generated. A link is not followed: what it leads to is read
/// where it is, or is not part of this repository.
fn inside(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        let is_other = |kind: fs::FileType| !kind.is_dir() && !kind.is_file();
        let is_generated = GENERATED.iter().any(|name| path.ends_with(name)) && path.is_dir();
        if !is_generated && !entry.file_type().is_ok_and(is_other) {
            paths.push(path);
        }
    }
    Ok(paths)
}

/// The patterns, ready to be used.
pub struct Scanner {
    secrets: Vec<(&'static str, Regex)>,
    examples: Vec<(&'static str, Regex)>,
}

impl Scanner {
    /// Gets the patterns ready.
    pub fn new() -> Result<Self, Failure> {
        // A file is read as the bytes it has. One that is not UTF-8 can hold a secret as well.
        let ready = |table: &[(&'static str, &str)]| {
            table
                .iter()
                .map(|(name, pattern)| {
                    let pattern = RegexBuilder::new(pattern).unicode(false).build()?;
                    Ok((*name, pattern))
                })
                .collect::<Result<_, regex::Error>>()
        };
        Ok(Self {
            secrets: ready(SECRETS)?,
            examples: ready(EXAMPLES)?,
        })
    }

    /// The lines of a file that hold a secret, counted from 1, and what the secret is. Settings are
    /// refused by [`run`], because it knows whether this is a file that a working tree may hold.
    pub fn scan(&self, file: &Path, contents: &[u8]) -> BTreeSet<(usize, &'static str)> {
        let mut found = BTreeSet::new();
        found.extend(secret_file(file, contents).map(|what| (1, what)));
        for (what, pattern) in &self.secrets {
            // The lines are counted on from one to the next. Counted from the top each time, a long file
            // that is full of them would take longer than anybody waits.
            let (mut line, mut counted, mut from) = (1, 0, 0);
            while let Some(secret) = pattern.captures_at(contents, from) {
                let whole = secret.get_match();
                let since = contents.iter().take(whole.start()).skip(counted);
                line += since.filter(|byte| **byte == b'\n').count();
                counted = whole.start();
                if self.is_example(&secret) {
                    // The last letter of an example can be the first of a real one.
                    from = whole.start() + 1;
                } else {
                    found.insert((line, *what));
                    from = whole.end();
                }
            }
        }
        found
    }

    /// Whether this only looks like a secret, and gives nothing away.
    fn is_example(&self, secret: &Captures<'_>) -> bool {
        let part = |name| secret.name(name).map(|part| part.as_bytes());
        // For a database, an example often has the name of the user as the password.
        part("user").is_some() && part("user") == part("password")
            || self
                .examples
                .iter()
                .any(|(name, example)| part(name).is_some_and(|part| example.is_match(part)))
    }
}

/// Whether these are the settings of somebody's own copy: `.env`, or one for `production` and the like.
///
/// Git may not have them. A password has no shape that would give it away, so they are refused for
/// their name, whatever they say. `.env.example` is for everybody, and says what there is to fill in.
fn is_settings(file: &Path) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    name == ".env" || name.starts_with(".env.") && name != ".env.example"
}

/// What a file is, when it is a secret as a whole.
fn secret_file(file: &Path, contents: &[u8]) -> Option<&'static str> {
    let is_a = |extension| file.extension().is_some_and(|its| its == extension);
    if is_a("p12") {
        Some("a store of private keys")
    } else if is_a("json") && is_key_file(contents) {
        Some("the key file of a cloud account")
    } else {
        None
    }
}

/// Whether a JSON file names a key and holds it, which is how a cloud provider hands one out.
///
/// What is no JSON is no such file. A key in it is still found by what the key looks like.
fn is_key_file(contents: &[u8]) -> bool {
    // Some editors begin a file with a byte-order mark, and some programs write one half of a
    // character that takes two. `serde_json` stops at either, and neither says anything about a key.
    let json = String::from_utf8_lossy(contents)
        .trim_start_matches('\u{feff}')
        .replace(r"\ud", r"\u0")
        .replace(r"\uD", r"\u0");
    let fields: BTreeMap<String, IgnoredAny> = serde_json::from_str(&json).unwrap_or_default();
    fields.contains_key("private_key_id") && fields.contains_key("private_key")
}
