//! The licences of everything that is linked into the programs of the images, written into one file.
//!
//! Whoever wrote a package lets everybody pass it on and asks for little: that the text of the licence goes along, most
//! of them with the line that says whose work it is. A program does what its packages do and says nothing of that. So
//! every image has this file beside its program. It is written while the image is built, from the sources that were
//! just compiled, and two builds of the same commit write the same.
//!
//! `cargo tree` says what is linked into a program, and a package has its texts in its own folder. What has none there
//! has them in `crates/ci/licences`, copied from its repository. Nothing is passed over: whatever is not certain is an
//! error, and then there is no image.

use crate::Failure;
use crate::program::said;
use crate::runner::{given, needed};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{fs, io};

/// The texts of what has none in a folder of its own, each as `<name>.txt`.
const LICENCES: &str = "crates/ci/licences";

/// What is linked and is no package that `cargo tree` knows, with its terms. The texts are in [`LICENCES`].
const BESIDES: [(&str, &str); 2] = [
    // What Rust's library calculates where the processor cannot. Most of it was written for LLVM and for musl.
    (
        "compiler_builtins",
        "MIT AND Apache-2.0 WITH LLVM-exception AND (MIT OR Apache-2.0)",
    ),
    // The C library. Rust brings it for a program that is linked statically, as those in the images are.
    ("musl", "MIT"),
];

/// How the name of a file with terms begins, in any case.
const NAMES: [&str; 6] = [
    "LICENSE",
    "LICENCE",
    "COPYING",
    "COPYRIGHT",
    "NOTICE",
    "UNLICENSE",
];

/// A text of fewer bytes only names a licence, or is what became of a link to one. The shortest that `deny.toml`
/// allows, ISC, has over 700.
const SHORTEST: usize = 500;

/// What the file begins with. It says where the sources are because MPL-2.0 asks for that, which `deny.toml` allows.
const HEAD: &str = "\
What the programs of openrunic are made of besides its own code
===============================================================

Each of these is linked into one of the programs, or has written a part of one while it was compiled.
The terms are behind the name, as the authors put them. The texts of the licences follow below, each
of them once and under the names of all that it belongs to.

The source of a package is at https://crates.io/crates/<name>/<version>. Fonts, icons and other content
are in THIRD-PARTY-NOTICES.md.

";

/// What goes into the file. Both are sorted, so the order never depends on what was read first.
#[derive(Default)]
struct Notices {
    /// What is linked, and its terms.
    terms: BTreeMap<String, String>,
    /// Every text, and the names of all that it belongs to.
    texts: BTreeMap<String, BTreeSet<String>>,
}

impl Notices {
    fn add(&mut self, name: &str, terms: &str, texts: Vec<String>) {
        self.terms.insert(name.to_owned(), terms.to_owned());
        for text in texts {
            self.texts.entry(text).or_default().insert(name.to_owned());
        }
    }

    fn page(&self) -> String {
        let line = "-".repeat(80);
        let mut page = HEAD.to_owned();
        for (name, terms) in &self.terms {
            page += &format!("{name}: {terms}\n");
        }
        for (text, names) in &self.texts {
            let names: Vec<_> = names.iter().map(String::as_str).collect();
            let names = names.join("\n");
            page += &format!("\n{line}\n{names}\n{line}\n\n{text}\n");
        }
        page
    }
}

/// A package of somebody else that is linked into a program.
struct Package<'a> {
    name: &'a str,
    version: &'a str,
    terms: &'a str,
}

/// Writes a file about the programs of these packages: `<file> <package>...`. One that is built for something else than
/// this computer says for what, as in `openrunic-client@wasm32-unknown-unknown`.
pub fn run(arguments: &[String]) -> Result<(), Failure> {
    let (file, programs) = match arguments {
        [file, programs @ ..] if !programs.is_empty() => (Path::new(file), programs),
        _ => {
            let usage = "usage: cargo ci notices <file> <package>[@<target>]...";
            return Err(Failure::CouldNotRun(usage.to_owned()));
        }
    };
    let mut notices = Notices::default();
    library(&mut notices)?;
    // Whose text was taken from the folder of ours.
    let mut taken = BTreeSet::new();
    for (name, terms) in BESIDES {
        notices.add(name, terms, vec![kept(name)?]);
        taken.insert(name.to_owned());
    }

    for program in programs {
        let tree = tree(program)?;
        // Not before cargo was asked, because it brings what was not there for its answer.
        let registries = registries()?;
        for line in tree.lines() {
            let Some(package) = package(line)? else {
                continue;
            };
            let mut texts = texts(&source(&registries, &package)?)?;
            if texts.iter().all(|text| text.len() < SHORTEST) {
                texts.push(kept(package.name)?);
                taken.insert(package.name.to_owned());
            }
            let name = format!("{} {}", package.name, package.version);
            notices.add(&name, package.terms, texts);
        }
    }

    for path in entries(Path::new(LICENCES))? {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        if !taken.contains(name.as_ref()) {
            let path = path.display();
            return Err(Failure::Found(format!(
                "{path} is not needed any more: {name} is not linked, or brings its licence itself. Remove it."
            )));
        }
    }
    about(file, fs::write(file, notices.page()))?;
    let (linked, texts) = (notices.terms.len(), notices.texts.len());
    println!("{}: {linked} names, {texts} texts.", file.display());
    Ok(())
}

/// Adds the standard library of Rust, which is linked into every program, with texts that came with the compiler.
///
/// Nearly every part of it may be taken under Apache-2.0, which asks a program for nothing but its text. There are
/// three others: the tables of Unicode have terms of their own, `compiler_builtins` is in [`BESIDES`], and `memchr` was
/// given to the public domain. A test knows all the parts, and fails when another version of Rust has a new one.
///
/// `COPYRIGHT-library.html` came with the compiler too and is not taken. It has 2.6 MB, nearly all of it about packages
/// that only build or test Rust itself, and it lacks one that is linked.
fn library(notices: &mut Notices) -> Result<(), Failure> {
    let version = said(Command::new("rustc").arg("--version"))?;
    let sysroot = said(Command::new("rustc").args(["--print", "sysroot"]))?;
    let folder = Path::new(sysroot.trim()).join("share/doc/rust/licenses");
    let texts = vec![
        text(&folder.join("Apache-2.0.txt"))?,
        text(&folder.join("Unicode-3.0.txt"))?,
    ];
    let name = format!("The standard library of {}", version.trim());
    notices.add(&name, "(MIT OR Apache-2.0) AND Unicode-3.0", texts);
    Ok(())
}

/// What is linked into the program of a package, one to a line, as in `bytes v1.11.0|MIT`.
///
/// What is below a package is only said the first time. To have it repeated would name nothing more, and take 87 MB
/// instead of 43 kB for the staff app.
fn tree(program: &str) -> Result<String, Failure> {
    let (package, target) = program.split_once('@').unwrap_or((program, ""));
    let mut cargo = Command::new("cargo");
    cargo.args(["tree", "--locked", "-p", package, "-e", "normal"]);
    cargo.args(["--prefix", "none", "--format", "{p}|{l}"]);
    if !target.is_empty() {
        cargo.args(["--target", target]);
    }
    let tree = said(&mut cargo)?;
    if tree.is_empty() {
        let why = format!("cargo tree has nothing to say about {package}.");
        return Err(Failure::CouldNotRun(why));
    }
    Ok(tree)
}

/// Reads a line of the tree, and gives nothing for a crate of ours.
///
/// Behind the version it says whether this is a macro, and where it is from when that is not crates.io. A crate of ours
/// is from a folder. The star at the end is for one that stood further up already.
fn package(line: &str) -> Result<Option<Package<'_>>, Failure> {
    let unclear =
        || Failure::CouldNotRun(format!("cargo tree says `{line}`, which is no package."));
    let line = line.strip_suffix(" (*)").unwrap_or(line);
    let (package, terms) = line.split_once('|').ok_or_else(unclear)?;
    let (name, version) = package.split_once(" v").ok_or_else(unclear)?;
    let (version, origin) = version.split_once(' ').unwrap_or((version, ""));
    let origin = origin.trim_start_matches("(proc-macro)").trim_start();
    if origin.starts_with("(/") {
        return Ok(None);
    }
    if !origin.is_empty() {
        return Err(Failure::Found(format!(
            "{name} {version} is not from crates.io but {origin}, and no licence is looked for there. Take one from \
             crates.io."
        )));
    }
    // One that has only a file with terms names no licence.
    let terms = if terms.is_empty() { "see below" } else { terms };
    Ok(Some(Package {
        name,
        version,
        terms,
    }))
}

/// Where cargo has the sources of packages, a folder for each registry.
fn registries() -> Result<Vec<PathBuf>, Failure> {
    let home = match given("CARGO_HOME") {
        Some(home) => PathBuf::from(home),
        None => Path::new(&needed("HOME")?).join(".cargo"),
    };
    entries(&home.join("registry/src"))
}

/// The folder of a package.
fn source(registries: &[PathBuf], package: &Package) -> Result<PathBuf, Failure> {
    let folder = format!("{}-{}", package.name, package.version);
    let mut places = registries.iter().map(|registry| registry.join(&folder));
    places.find(|place| place.is_dir()).ok_or_else(|| {
        Failure::CouldNotRun(format!(
            "cargo has no folder {folder}. `cargo fetch --locked` brings it."
        ))
    })
}

/// Every text about terms in the folder of a package, and in those within it. What a package has taken over from
/// somebody else has its terms beside it, further down than the package has its own.
fn texts(folder: &Path) -> Result<Vec<String>, Failure> {
    let manifest = text(&folder.join("Cargo.toml"))?;
    let named = manifest
        .lines()
        .find_map(|line| line.strip_prefix("license-file = \"")?.strip_suffix('"'));
    let named = named.map(|name| folder.join(name));
    let name = |path: &Path| {
        let name = path.file_name().unwrap_or_default();
        name.to_string_lossy().to_uppercase()
    };
    let (mut texts, mut folders) = (Vec::new(), vec![folder.to_owned()]);
    while let Some(folder) = folders.pop() {
        let is_all = name(&folder) == "LICENSES";
        for path in entries(&folder)? {
            let name = name(&path);
            let is_terms = NAMES.iter().any(|begins| name.starts_with(begins));
            // The source of a program that has to do with licences is none.
            let is_terms = is_terms && !name.ends_with(".RS");
            if path.is_dir() {
                folders.push(path);
            } else if is_all || is_terms || named.as_ref() == Some(&path) {
                texts.push(text(&path)?);
            }
        }
    }
    Ok(texts)
}

/// The text of something that has none in a folder of its own.
fn kept(name: &str) -> Result<String, Failure> {
    let path = Path::new(LICENCES).join(format!("{name}.txt"));
    if !path.exists() {
        return Err(Failure::Found(format!(
            "{name} brings no text of its licence. Copy it from the repository of {name} to {}.",
            path.display()
        )));
    }
    text(&path)
}

/// What a file says. One that is not in UTF-8 is an old one in Latin-1, and the name in it stays readable.
fn text(path: &Path) -> Result<String, Failure> {
    let bytes = about(path, fs::read(path))?;
    let text = String::from_utf8(bytes)
        .unwrap_or_else(|error| error.into_bytes().into_iter().map(char::from).collect());
    Ok(text.trim().to_owned())
}

/// What is in a folder.
fn entries(folder: &Path) -> Result<Vec<PathBuf>, Failure> {
    let entries =
        fs::read_dir(folder).and_then(|entries| entries.map(|entry| Ok(entry?.path())).collect());
    about(folder, entries)
}

/// Says which file it was that something could not be done with.
fn about<T>(path: &Path, done: io::Result<T>) -> Result<T, Failure> {
    done.map_err(|error| Failure::CouldNotRun(format!("{}: {error}", path.display())))
}
