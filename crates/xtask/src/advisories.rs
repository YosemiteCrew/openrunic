//! `advisories`: every security advisory this repository names has to exist.
//!
//! An override, an accepted finding and a pinned image all rest on a comment, and the comment names
//! an advisory so that a later reader can look up what was accepted. One that leads nowhere reads
//! exactly as convincing as one that leads somewhere. This repository once justified an override with
//! an identifier that had the right prefix, the right lengths and the right letters, and was made up;
//! the one it meant is GHSA-3f6p-5ww8-9rcr. No pattern tells the two apart, only the register that
//! gives them out does. So this asks it, and a register that cannot be asked is an outcome of its own
//! and never a pass.

use crate::Failure;
use crate::blobs::{texts, tracked};
use crate::curl::{self, Answer};
use serde::Serialize;
use serde_json::json;
use std::env;
use std::path::Path;
use std::time::Duration;

/// How long a register has for each answer.
const LIMIT: Duration = Duration::from_secs(15);

/// The kinds of identifier that are named here, each looked up where it is given out.
///
/// Not in a database that repeats what others give out: the one of GitHub is arranged by package
/// ecosystem, so a flaw in an operating system can be entirely real and missing from it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    /// `GHSA-`, from GitHub.
    Ghsa,
    /// `CVE-`, from the CVE Program.
    Cve,
    /// `GO-`, from the Go project.
    Go,
}

/// Who gives out the identifiers of a scheme, and how they are written.
struct Register {
    name: &'static str,
    prefix: &'static str,
    /// What the groups after the prefix are made of to somebody reading. Nothing here says how long
    /// they are: a group that is one character short has to be a finding, and not a word that nobody
    /// takes for an identifier any more.
    in_group: fn(&char) -> bool,
    /// Whether it gives out groups of these lengths.
    lengths: fn(&[usize]) -> bool,
    /// The characters it has been seen to use, in lower case. It does not mind which case is asked for.
    alphabet: &'static str,
    address: fn(&str) -> String,
    /// Where a token for it may be, and none if it takes none. The first that is set counts.
    tokens: &'static [&'static str],
}

impl Scheme {
    const ALL: [Self; 3] = [Self::Ghsa, Self::Cve, Self::Go];

    fn register(self) -> Register {
        match self {
            Self::Ghsa => Register {
                name: "the GitHub advisory database",
                prefix: "GHSA-",
                in_group: char::is_ascii_alphanumeric,
                lengths: |lengths| lengths == [4, 4, 4],
                alphabet: "23456789cfghjmpqrvwx",
                address: |id| format!("https://api.github.com/advisories/{id}"),
                // Without one there are sixty answers an hour, and a busy day needs more.
                tokens: &["GITHUB_TOKEN", "GH_TOKEN"],
            },
            Self::Cve => Register {
                name: "the CVE Program record service",
                prefix: "CVE-",
                in_group: char::is_ascii_digit,
                lengths: |lengths| matches!(lengths, [4, 4..=usize::MAX]),
                alphabet: "0123456789",
                address: |id| format!("https://cveawg.mitre.org/api/cve/{id}"),
                tokens: &[],
            },
            Self::Go => Register {
                name: "the Go vulnerability database",
                prefix: "GO-",
                in_group: char::is_ascii_digit,
                lengths: |lengths| matches!(lengths, [4, 1..=usize::MAX]),
                alphabet: "0123456789",
                address: |id| format!("https://vuln.go.dev/ID/{id}.json"),
                tokens: &[],
            },
        }
    }

    /// How an identifier is spelt, seen from the register.
    pub fn spelling(self, id: &str) -> Spelling {
        let register = self.register();
        let groups = id.strip_prefix(register.prefix).unwrap_or_default();
        let lengths: Vec<_> = groups.split('-').map(str::len).collect();
        let letters = || groups.chars().filter(|letter| *letter != '-');
        if !(register.lengths)(&lengths) || !letters().all(|letter| (register.in_group)(&letter)) {
            Spelling::Impossible
        } else if letters().all(|letter| register.alphabet.contains(letter.to_ascii_lowercase())) {
            Spelling::Usual
        } else {
            Spelling::Unfamiliar
        }
    }
}

/// How an identifier is spelt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spelling {
    /// As all those the register gives out.
    Usual,
    /// In the right shape, with a letter the register has not been seen to use. Either somebody made
    /// it up or the register has begun to use more letters, and only the register knows which.
    Unfamiliar,
    /// As none the register could have given out, which needs no question.
    Impossible,
}

/// A place where an identifier is named.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Citation {
    /// The identifier as it is written there.
    pub id: String,
    /// What kind it is.
    #[serde(rename = "kind")]
    pub scheme: Scheme,
    /// The file, from the root.
    pub file: String,
    /// The line, counted from one.
    pub line: usize,
}

/// Every identifier in the text of one file.
///
/// It is a prefix and at least two groups after it. A prefix alone, or a word such as `GHSA-style`,
/// is prose about identifiers and not one of them.
pub fn citations(text: &str, file: &str) -> Vec<Citation> {
    let mut found = Vec::new();
    for scheme in Scheme::ALL {
        let register = scheme.register();
        let mut line = 1;
        let mut rest = text;
        while let Some((before, after)) = rest.split_once(register.prefix) {
            line += before.matches('\n').count();
            let ends = |letter: char| letter != '-' && !(register.in_group)(&letter);
            let run = after.split(ends).next().unwrap_or_default();
            let groups: Vec<_> = run
                .split('-')
                .take_while(|group| !group.is_empty())
                .collect();
            rest = after;
            if groups.len() > 1 {
                let groups = groups.join("-");
                rest = after.strip_prefix(&groups).unwrap_or(after);
                found.push(Citation {
                    id: format!("{}{groups}", register.prefix),
                    scheme,
                    file: file.to_owned(),
                    line,
                });
            }
        }
    }
    found.sort_by_key(|citation| citation.line);
    found
}

/// An identifier that a document names without claiming that it exists.
pub struct Placeholder {
    /// The identifier.
    pub id: &'static str,
    /// The documents that may name it. Anywhere else it is an ordinary citation: naming a made-up
    /// identifier to explain what one is differs from justifying an exception with it only in where
    /// it stands.
    pub documents: &'static [&'static str],
    /// What they name it for.
    pub why: &'static str,
}

/// The identifiers that are allowed not to exist.
pub struct Exemptions<'a> {
    /// How the names of files end whose identifiers are made up for a test.
    pub endings: &'a [&'a str],
    /// The ones that documents name.
    pub placeholders: &'a [Placeholder],
}

/// The exemptions of this repository. The placeholders are written in two pieces, because in one
/// piece they would be a citation in this file, and none could ever be found to be out of use.
pub const EXEMPTIONS: Exemptions<'_> = Exemptions {
    endings: &[".test.mjs"],
    placeholders: &[
        Placeholder {
            id: concat!("GHSA-", "xxxx-xxxx-xxxx"),
            documents: &[".grype.yaml"],
            why: "it shows how an exception is written",
        },
        Placeholder {
            id: concat!("GHSA-", "r8f6-24hv-cj3g"),
            documents: &[
                ".github/workflows/advisory-ids.yml",
                "scripts/ci/advisory-ids.mjs",
            ],
            why: "it is the made-up identifier this check exists because of",
        },
    ],
};

/// Every identifier the tracked files name.
#[derive(Debug, Default, PartialEq)]
pub struct Scan {
    /// The ones to look up.
    pub cited: Vec<Citation>,
    /// The ones in a file whose identifiers are made up for a test.
    pub excluded: Vec<Citation>,
    /// The ones that a document names without claiming that they exist.
    pub placeheld: Vec<Citation>,
}

/// Reads every tracked file, so that nobody who names an advisory in a new place has to know of a
/// list that has it.
pub fn scan(root: &Path, exemptions: &Exemptions<'_>) -> Result<Scan, Failure> {
    let files = tracked(root)?;
    let mut scan = Scan::default();
    for (file, text) in files.iter().zip(texts(root, &files)?) {
        let found = citations(&text.unwrap_or_default(), &file.path);
        let is_test = exemptions.endings.iter().any(|ending| {
            let stem = file.path.strip_suffix(ending).unwrap_or_default();
            !stem.is_empty() && !stem.ends_with('/')
        });
        for citation in found {
            // A placeholder that no register could have given out is not excused, because it is not
            // the name of anything.
            let is_placeholder = exemptions.placeholders.iter().any(|placeholder| {
                placeholder.id == citation.id
                    && placeholder.documents.contains(&file.path.as_str())
                    && citation.scheme.spelling(&citation.id) == Spelling::Usual
            });
            if is_test {
                scan.excluded.push(citation);
            } else if is_placeholder {
                scan.placeheld.push(citation);
            } else {
                scan.cited.push(citation);
            }
        }
    }
    Ok(scan)
}

/// What is wrong before anything is looked up.
///
/// Most of it is about this check and not about the files: a check that read nothing looks the same
/// as one that read everything and found it clean, and an exemption nobody needs any more would
/// excuse the next thing it happens to cover.
pub fn problems(scan: &Scan, exemptions: &Exemptions<'_>) -> Vec<String> {
    let mut problems = Vec::new();
    if scan.cited.is_empty() {
        problems.push(
            "no advisory identifier was found in any tracked file: this check read nothing"
                .to_owned(),
        );
    }
    if !exemptions.endings.is_empty() && scan.excluded.is_empty() {
        problems.push(format!(
            "no identifier was found in a file whose name ends in {}: delete the exemption rather \
             than leaving one that nobody uses",
            exemptions.endings.join(" or ")
        ));
    }
    for Placeholder { id, why, .. } in exemptions.placeholders {
        let is_usual = |scheme: Scheme| scheme.spelling(id) == Spelling::Usual;
        if !Scheme::ALL.into_iter().any(is_usual) {
            problems.push(format!(
                "{id} is declared as a placeholder ({why}), and no register could have issued it: an \
                 exemption is for an identifier a document names, not for a spelling"
            ));
        } else if !scan.placeheld.iter().any(|citation| citation.id == *id) {
            problems.push(format!(
                "{id} is declared as a placeholder ({why}) but it appears nowhere: delete the entry"
            ));
        }
    }
    problems
}

/// What became of an identifier.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    /// The register has it.
    Exists,
    /// The register does not have it, or could never have given it out.
    Missing,
    /// The register has it, although [`Scheme::spelling`] finds it unfamiliar. The citation is right
    /// and the alphabet above is out of date.
    StaleSyntax,
    /// The register could not be asked, which says nothing about the identifier. Taking a rate limit
    /// or an outage for [`State::Missing`] would accuse a comment that is right.
    Unavailable,
}

/// An identifier, what became of it, and everywhere it is named.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Lookup {
    /// The identifier.
    pub id: String,
    /// What became of it.
    pub state: State,
    /// Who would have given it out, when it is not simply there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registry: Option<&'static str>,
    /// More about it. A missing one has it only when it was never asked for, because then nobody may
    /// be told that the register was looked at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// What kind it is.
    #[serde(rename = "kind")]
    pub scheme: Scheme,
    /// Where it is named.
    pub sites: Vec<Citation>,
}

/// Asks the register of a scheme whether it has an identifier. `ask` is given the address.
pub fn look_up(
    scheme: Scheme,
    id: &str,
    ask: impl Fn(Scheme, &str) -> Result<Answer, String>,
) -> Lookup {
    let register = scheme.register();
    let lookup = |state, registry, detail| Lookup {
        id: id.to_owned(),
        state,
        registry,
        detail,
        scheme,
        sites: Vec::new(),
    };
    let named = Some(register.name);
    let spelling = scheme.spelling(id);
    if spelling == Spelling::Impossible {
        let why = format!(
            "not spelt the way {} issues identifiers, so it was never asked for",
            register.name
        );
        return lookup(State::Missing, named, Some(why));
    }
    let address = (register.address)(id);
    // Twice, because otherwise a single hiccup says that the check could not run, and teaches
    // everybody to start it again without reading why.
    let answer = curl::persist(
        2,
        Duration::ZERO,
        |answer| matches!(answer.status, 200 | 404),
        || ask(scheme, &address),
    );
    match answer {
        Ok(Answer { status: 200, .. }) if spelling == Spelling::Unfamiliar => {
            let why = "exists, but has a letter that crates/xtask/src/advisories.rs does not know";
            lookup(State::StaleSyntax, named, Some(why.to_owned()))
        }
        Ok(Answer { status: 200, .. }) => lookup(State::Exists, None, None),
        Ok(Answer { status: 404, .. }) => lookup(State::Missing, named, None),
        Ok(Answer { status, .. }) => {
            let why = format!("HTTP {status} from {}", register.name);
            lookup(State::Unavailable, None, Some(why))
        }
        Err(why) => lookup(State::Unavailable, None, Some(why)),
    }
}

/// Looks up each identifier once, however often it is named.
pub fn look_up_all(
    cited: &[Citation],
    ask: impl Fn(Scheme, &str) -> Result<Answer, String>,
) -> Vec<Lookup> {
    let mut lookups: Vec<Lookup> = Vec::new();
    for citation in cited {
        let known = lookups.iter_mut().find(|lookup| lookup.id == citation.id);
        if let Some(known) = known {
            known.sites.push(citation.clone());
        } else {
            let mut lookup = look_up(citation.scheme, &citation.id, &ask);
            lookup.sites.push(citation.clone());
            lookups.push(lookup);
        }
    }
    lookups
}

/// What the lookups come to: a line for when all is well, or what is wrong.
///
/// Whatever could not be looked up is said in every case. When something is missing as well, that
/// decides, because it can be acted on now and an outage cannot.
pub fn judge(lookups: &[Lookup]) -> Result<String, Failure> {
    let having = |state| lookups.iter().filter(move |lookup| lookup.state == state);
    let detail = |lookup: &Lookup| {
        let registry = lookup.registry.unwrap_or_default();
        let detail = lookup.detail.clone();
        detail.unwrap_or_else(|| format!("not found in {registry}"))
    };
    let listed = |state| -> String {
        having(state)
            .map(|lookup| {
                let sites = lookup.sites.iter();
                let sites: Vec<_> = sites
                    .map(|site| format!("{}:{}", site.file, site.line))
                    .collect();
                let (id, why, sites) = (&lookup.id, detail(lookup), sites.join(", "));
                format!("  {id}  {why}\n    cited at {sites}\n\n")
            })
            .collect()
    };
    let unavailable: String = having(State::Unavailable)
        .map(|lookup| format!("could not check {} - {}\n", lookup.id, detail(lookup)))
        .collect();
    let mut said = Vec::new();
    if !unavailable.is_empty() {
        said.push(format!(
            "{unavailable}This is a check that could not run, not a check that passed. Nothing is \
             being\nclaimed about the identifiers above."
        ));
    }
    let unavailable = said.len();
    let (stale, missing) = (
        having(State::StaleSyntax).count(),
        having(State::Missing).count(),
    );
    if stale > 0 {
        said.push(format!(
            "advisories: {stale} real identifier(s) outgrew the local syntax\n\n{}\
             The citation is real. Add the letter to the alphabet of its scheme and the identifier to\n\
             the tests; do not replace or delete the citation.",
            listed(State::StaleSyntax)
        ));
    }
    if missing > 0 {
        said.push(format!(
            "advisories: {missing} identifier(s) do not exist\n\n{}\
             The comment is probably describing a real advisory under the wrong id. Find the\n\
             one it means and correct the identifier - deleting the reference instead leaves\n\
             the exception with nothing a later reader can check it against.",
            listed(State::Missing)
        ));
    }
    if said.len() > unavailable {
        return Err(Failure::Found(said.join("\n\n")));
    }
    if unavailable > 0 {
        return Err(Failure::CouldNotRun(said.join("\n\n")));
    }
    let citations: usize = lookups.iter().map(|lookup| lookup.sites.len()).sum();
    Ok(format!(
        "advisories: {} identifier(s) across {citations} citation(s), all resolve.",
        lookups.len()
    ))
}

/// The task. `--offline` lists the citations and looks none up, and `--json` prints for a program.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let has = |name: &str| arguments.iter().any(|argument| argument == name);
    let json = has("--json");
    let scan = scan(root, &EXEMPTIONS)?;
    let problems = problems(&scan, &EXEMPTIONS);
    if !problems.is_empty() {
        if json {
            let problems: Vec<_> = problems
                .iter()
                .map(|reason| json!({ "reason": reason }))
                .collect();
            println!("{:#}", json!({ "problems": problems }));
        }
        let problems: Vec<_> = problems
            .iter()
            .map(|reason| format!("advisories: {reason}"))
            .collect();
        return Err(Failure::Found(problems.join("\n")));
    }
    if has("--offline") {
        if json {
            println!(
                "{:#}",
                json!({ "cited": scan.cited, "exempt": scan.excluded.len() })
            );
        } else {
            for citation in &scan.cited {
                println!("  {}:{}  {}", citation.file, citation.line, citation.id);
            }
        }
        return Ok(());
    }
    let lookups = look_up_all(&scan.cited, ask);
    if json {
        println!("{:#}", json!({ "results": lookups }));
    }
    let said = judge(&lookups)?;
    if !json {
        println!("{said}");
    }
    Ok(())
}

/// Asks a register, with the token it takes, if there is one.
fn ask(scheme: Scheme, address: &str) -> Result<Answer, String> {
    let tokens = scheme.register().tokens;
    let token = tokens.iter().find_map(|name| env::var(name).ok());
    let authorization = format!(
        "authorization: Bearer {}",
        token.as_deref().unwrap_or_default()
    );
    let mut settings = vec![
        ("header", "accept: application/json"),
        ("header", "user-agent: openrunic-advisory-ids"),
    ];
    if token.is_some_and(|token| !token.trim().is_empty()) {
        settings.push(("header", &authorization));
    }
    curl::get(address, &settings, LIMIT)
}
