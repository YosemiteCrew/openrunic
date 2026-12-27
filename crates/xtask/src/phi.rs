//! No tracked file holds what looks like the details of a real person.
//!
//! Only invented patients belong here: in tests, fixtures, seeds, screenshots and logs. A pattern for
//! everything shaped like an identifier would fire all day over a medical codebase, and a check that
//! cries wolf is switched off within a week, which is worse than having none. So every rule asks what
//! tells real data from the invented data that belongs here.
//!
//! - A social security number counts when it could have been issued. A fixture is supposed to use one
//!   that never is.
//! - An NHS number counts when its check digit is right and it is outside the range reserved for
//!   invented ones.
//! - A card number counts when it passes the Luhn check, starts the way an issuer's numbers do, and
//!   is not one of those published for testing.
//! - An email address counts when its domain is not reserved for examples.
//! - A phone number counts when it could ring somebody in North America or the United Kingdom and is
//!   outside the ranges reserved for fiction.
//! - A name counts when it stands next to a date of birth and nothing in it says it is invented.
//!
//! The first three are looked for in every file, because no file has a use for one. The others are
//! looked for in seeds, fixtures, tests, stories and documentation. Application source is full of
//! code systems and canonical addresses, and a contact in it is configuration and not a patient's.

use crate::safe_path::resolve_within;
use crate::{Failure, repo};
use regex::Regex;
use serde::Serialize;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

/// Domains that belong to somebody and may still be written. Each was looked at by a person.
const ALLOWED_DOMAINS: &[&str] = &[
    // The project's own published addresses, in SECURITY.md and CODE_OF_CONDUCT.md. They stand for a
    // role and exist to be written to.
    // Revisit if the project moves to another domain, or ever publishes the mailbox of a person.
    "yosemitecrew.com",
    // What a field shows before anybody fills it in, in the stories of the Input component. It is
    // nobody's address.
    // Revisit when those stories use a reserved domain. Then this can go.
    "clinic.org",
];

/// Domains nobody can own, from RFC 2606 and RFC 6761. Everything under them is reserved with them.
const RESERVED_DOMAINS: &[&str] = &[
    "example.com",
    "example.net",
    "example.org",
    "example.edu",
    "example",
    "invalid",
    "local",
    "localhost",
    "test",
];

/// The card numbers that payment processors publish so that nobody needs a real one in a fixture.
/// They pass the Luhn check and start the way an issuer's numbers do, which is the point of them.
///
/// Revisit when a payment integration brings its own. They are added here, and the check stays as
/// it is.
const TEST_CARDS: &[&str] = &[
    "4242424242424242",
    "4111111111111111",
    "4012888888881881",
    "4000056655665556",
    "4222222222222",
    "5555555555554444",
    "5105105105105100",
    "5200828282828210",
    "2223003122003222",
    "378282246310005",
    "371449635398431",
    "6011111111111117",
    "6011000990139424",
    "3056930009020004",
    "3566002020360505",
    "6200000000000005",
];

/// The ranges Ofcom keeps for drama and documentation, by how their numbers start. All of them have
/// eleven digits.
const FICTIONAL_BRITISH: &[&str] = &[
    "07700900", "02079460", "01632960", "01134960", "01144960", "01154960", "01164960", "01174960",
    "01184960", "01214960", "08081570", "03069990", "0909879",
];

/// The pieces of a name that say it is invented.
///
/// Every identity in this repository has one of them in its given name or in its family name, like
/// Testina Patientsson, Placeholder Nullsson and Stubbert Cassidental. That is why the rule reads
/// the two together and not one at a time.
///
/// Hardly anybody has a surname with `patient` in it. None of the real surnames that sound like
/// `person` are spelled with it, as Persson is not.
const INVENTED: &[&str] = &[
    "anonym", "assert", "bar", "baselin", "baz", "blank", "canonic", "demo", "dumm", "empty",
    "exampl", "fake", "fictit", "fixtur", "foo", "ipsum", "lorem", "mock", "nemo", "nobody",
    "noone", "notreal", "null", "patient", "person", "placehol", "prototyp", "qux", "redact",
    "regress", "rehears", "sample", "sandbox", "seed", "simul", "specimen", "stub", "suite",
    "synth", "test", "trial", "unknown", "verif",
];

/// Files that are not read, because they are generated or come from elsewhere.
const SKIPPED: &str = r"(?x)
    (?: ^ | / ) (?: node_modules | dist | build | \.next | coverage | \.turbo | out ) /
  | (?: ^ pnpm-lock\.yaml $ )
  | (?: ^ packages/database/src/generated/ )
  | (?: ^ security/sbom/ )
    # These two hold everything this check looks for, and numbers that are valid on purpose.
    # Revisit when they are gone. Then this can go.
  | (?: ^ scripts/ci/phi-guard (?: \.test )? \.mjs $ )
";

/// Files that are not read, because there is no text in them.
const BINARY: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "avif", "ico", "pdf", "woff", "woff2", "ttf", "otf",
    "eot", "zip", "gz", "tgz", "mp4", "webm", "wasm",
];

/// Where invented patients live, and where the rules about contacts and names apply.
///
/// Source code is not here on purpose. It is full of LOINC, CPT, SNOMED and ICD-10 codes and of
/// canonical addresses, and those rules would find nothing in it and object to a great deal.
const FIXTURES: &str = r"(?x)
    (?: ^ | / ) (?: seeds? | __fixtures__ | fixtures? | __tests__ | tests | __mocks__ | mocks?
                  | __snapshots__ | test-?data | screenshots? ) /
  | (?: (?: \.test | \.spec | \.stories | fixtures? ) \. [cm]? [jt] sx? $ )
  | (?: \.snap $ )
  | (?: ^ docs/ )
  | (?: ^ [^/]+ \.md $ )
";

/// Files in which what stands behind the name of a field is the value of that field.
const STRUCTURED: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "json", "jsonl", "yaml", "yml", "csv", "md",
    "snap",
];

/// How the numbers of each card issuer start, and how long they are.
const CARD_ISSUERS: &str = r"(?x) ^ (?:
    4 [0-9]{12} (?: [0-9]{3} )? (?: [0-9]{3} )?  # Visa
  | 5 [1-5] [0-9]{14}                            # Mastercard, and below it from 2221 to 2720
  | 2 (?: 22 [1-9] | 2 [3-9] [0-9] | [3-6] [0-9]{2} | 7 [01] [0-9] | 720 ) [0-9]{12}
  | 3 [47] [0-9]{13}                             # American Express
  | 6 (?: 011 [0-9]{12} | 5 [0-9]{14} | 4 [4-9] [0-9]{13} )  # Discover
  | 3 (?: 0 [0-5] | [68] [0-9] ) [0-9]{11}       # Diners Club
  | (?: 2131 | 1800 | 35 [0-9]{3} ) [0-9]{11}    # JCB
  | 62 [0-9]{14,17}                              # UnionPay
) $";

const NAME_FIELD: &str = r#"(?x)
    (?i-u: \b (?: names? | given_?names? | family_?names? | first_?name | last_?name | full_?name
                | sur_?name | patient_?name | preferred_?name | middle_?name | given | family ) \b )
    \s* ["']? \s* [:=] \s*
"#;

/// What Rust has around the value of a field, as in `Some("...")`, `vec!["..."]` and `&["..."]`.
const INSIDE: &str = r"&? (?: [\w:]+ !? )?";

/// Fields that make the lines around them a search and not a patient. A search for patients has the
/// same `family`, `given` and `birthDate` as a patient has.
///
/// Revisit if a fixture ever has a patient next to one of these for a good reason. Then this has to
/// look at how the lines are built and not at the words in them.
const SEARCH: &str = r#"(?x)
    (?-u: \b (?: sort | order | orderBy | order_by | _sort | _count | page | pageSize | page_size
               | offset | limit ) \b )
    \s* ["']? \s* [:=]
"#;

/// How many lines on either side of a date of birth may belong to the same person.
const AROUND: usize = 6;

/// Files over this size are not read. Nobody writes a patient into one.
const MOST_BYTES: u64 = 2 * 1024 * 1024;

/// Something that looks like the details of a real person.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Finding {
    /// Which rule found it.
    pub rule: &'static str,
    /// The line, counting from 1.
    pub line: usize,
    /// What was found, with all but its ends hidden. A log is no place for the rest of it.
    pub evidence: String,
    /// What is wrong with it, and what to write in its place.
    pub message: String,
    /// The file, from the top of the repository.
    pub file: String,
}

/// Reads every tracked file, or the named ones, as they are on the disk.
///
/// `--json` prints the findings for a program to read.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let (options, named): (Vec<_>, Vec<_>) = arguments
        .iter()
        .partition(|argument| argument.starts_with("--"));
    if let Some(option) = options.iter().find(|option| **option != "--json") {
        return Err(Failure::CouldNotRun(format!(
            "there is no option {option}. The one there is, is --json, and anything else names a file"
        )));
    }
    let paths = match named.as_slice() {
        [] => repo::tracked_files(root)?,
        named => named
            .iter()
            .map(|path| place(root, path))
            .collect::<Result<_, _>>()?,
    };

    let guard = Guard::new()?;
    let mut findings = Vec::new();
    for path in paths {
        if guard.reads(&path)
            && let Some(text) = text(&root.join(&path))?
        {
            findings.extend(guard.scan(&text, &path));
        }
    }

    let is_clean = findings.is_empty();
    let mut report = format!("phi-guard: {} finding(s)", findings.len());
    if !options.is_empty() {
        println!("{:#}", serde_json::json!({ "findings": findings }));
    } else if is_clean {
        println!("phi-guard: clean - no PHI-shaped values found in scope.");
    } else {
        report += "\n\n";
        for found in findings {
            report += &format!(
                "  {}:{}  [{}]\n    {}\n    evidence (redacted): {}\n\n",
                found.file, found.line, found.rule, found.message, found.evidence
            );
        }
        report +=
            "Synthetic data only: see the \"Synthetic data only\" section of CONTRIBUTING.md.";
    }
    if is_clean {
        Ok(())
    } else {
        Err(Failure::Found(report))
    }
}

/// Where a file that somebody named is in the repository, because that decides which rules it has to
/// pass. A name that leads to no file is refused, and does not count as a clean one.
fn place(root: &Path, named: &str) -> Result<String, Failure> {
    resolve_within(root, named)
        .filter(|path| path.is_file())
        .and_then(|path| Some(path.strip_prefix(root).ok()?.to_str()?.to_owned()))
        .ok_or_else(|| {
            Failure::CouldNotRun(format!(
                "there is no file {named}, looking from the top of the repository"
            ))
        })
}

/// What a file says, or nothing when it has no text to read.
fn text(file: &Path) -> Result<Option<String>, Failure> {
    let refused = |error| Failure::CouldNotRun(format!("{}: {error}", file.display()));
    let about = match fs::metadata(file) {
        Ok(about) => about,
        // It was deleted, and nobody has told Git yet.
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return Ok(None);
        }
        Err(error) => return Err(refused(error)),
    };
    if !about.is_file() || about.len() > MOST_BYTES {
        return Ok(None);
    }
    let contents = fs::read(file).map_err(refused)?;
    // A null byte means that it is binary, whatever it is called.
    let is_text = !contents.contains(&0);
    Ok(is_text.then(|| String::from_utf8_lossy(&contents).into_owned()))
}

/// The rules, ready to be used.
pub struct Guard {
    skipped: Regex,
    fixtures: Regex,
    ssn: Regex,
    ssn_field: Regex,
    nhs: Regex,
    nhs_field: Regex,
    phone_word: Regex,
    card: Regex,
    card_in_row: Regex,
    card_issuers: Regex,
    email: Regex,
    phone_field: Regex,
    birth_field: Regex,
    name_field: Regex,
    search: Regex,
    quoted: Regex,
    person: Regex,
}

/// A file, and what was found in it so far.
struct Reading<'a> {
    path: &'a str,
    text: &'a str,
    lines: Vec<&'a str>,
    findings: Vec<Finding>,
}

impl Guard {
    /// Gets the rules ready.
    pub fn new() -> Result<Self, Failure> {
        // One kind of quotes may have the other between them, as in "O'Hara". What is too short for a
        // name is read as well, because otherwise its last quote would be the first of the next.
        let quoted = r#"(?:"[^"\n]{0,60}"|'[^'\n]{0,60}'|["'][^"'\n]{0,60}["'])"#;
        // A row of a table of people: the given name, the family name and the date of birth.
        let name = r#"(?:"(\p{L}[\p{L}'’-]{1,24})"|'(\p{L}[\p{L}'’-]{1,24})')"#;
        let day = r#"(?:"[0-9]{4}-[0-9]{2}-[0-9]{2}"|'[0-9]{4}-[0-9]{2}-[0-9]{2}')"#;
        Ok(Self {
            skipped: Regex::new(SKIPPED)?,
            fixtures: Regex::new(FIXTURES)?,
            ssn: Regex::new(r"(?-u:\b([0-9]{3}[- ][0-9]{2}[- ][0-9]{4})\b)")?,
            ssn_field: Regex::new(
                r"(?x) (?-u: \b )
                  (?i: ssn | social [\s_-]? security (?: [\s_-]? (?: number | no ) )? )
                  (?-u: \b ) [^0-9]{0,12} ( [0-9]{9} ) (?-u: \b )",
            )?,
            nhs: Regex::new(r"(?-u:\b([0-9]{3} [0-9]{3} [0-9]{4})\b)")?,
            nhs_field: Regex::new(
                r"(?x) (?-u: \b ) (?i: nhs (?: [\s_-]? (?: number | no | num ) )? )
                  (?-u: \b ) [^0-9]{0,12} ( [0-9]{10} ) (?-u: \b )",
            )?,
            phone_word: Regex::new(r"(?i-u:phone|mobile|msisdn|fax|\btel\b|\bcell\b)")?,
            card: Regex::new(r"(?-u:\b(?:[0-9][ -]?){12,18}[0-9]\b)")?,
            card_in_row: Regex::new(
                r"(?-u:\b(?:[0-9]{13,19}|(?:[0-9]{4}[ -]){3}[0-9]{4}|[0-9]{4}[ -][0-9]{6}[ -][0-9]{4,5})\b)",
            )?,
            card_issuers: Regex::new(CARD_ISSUERS)?,
            email: Regex::new(r"(?-u:\b[A-Za-z0-9._%+-]+@((?:[A-Za-z0-9-]+\.)+[A-Za-z]{2,})\b)")?,
            phone_field: Regex::new(
                r#"(?x) (?i-u: \b (?: [a-z_]* (?: phone | mobile | msisdn | fax ) | tel | cell ) [a-z_]* \b )
                   ["']? \s* [:=] \s* (?: [\w:]+ \( )? ["'] ( [^"'\n]{6,25} ) ["']"#,
            )?,
            birth_field: Regex::new(
                r#"(?x) (?i-u: \b (?: birth_?date | date_?of_?birth | dob ) \b )
                   \s* ["']? \s* [:=]"#,
            )?,
            name_field: Regex::new(&format!(
                r"{NAME_FIELD} {INSIDE} ( \[ [^\]]{{0,200}} \] | \( [^)]{{0,200}} \) | {quoted} )"
            ))?,
            search: Regex::new(SEARCH)?,
            quoted: Regex::new(quoted)?,
            person: Regex::new(&format!(r"{name}\s*,\s*{name}\s*,\s*{day}"))?,
        })
    }

    /// Whether the file at this path, from the top of the repository, is read at all.
    fn reads(&self, path: &str) -> bool {
        !self.skipped.is_match(path) && !is_one_of(path, BINARY)
    }

    /// What is wrong with a file that says this, in the order of its lines.
    ///
    /// The path is from the top of the repository. It decides which rules apply.
    pub fn scan(&self, text: &str, path: &str) -> Vec<Finding> {
        // A byte-order mark is a space to whatever reads these files, so it is one here. It is a space
        // that does not break, because it does not stand inside a number as a plain one does.
        let text = text.replace('\u{feff}', "\u{a0}");
        let mut reading = Reading {
            path,
            text: &text,
            lines: text.split('\n').collect(),
            findings: Vec::new(),
        };
        self.identifiers(&mut reading);
        if self.fixtures.is_match(path) {
            self.contacts(&mut reading);
            if is_one_of(path, STRUCTURED) {
                self.people(&mut reading);
            }
        }
        reading.findings.sort_by_key(|finding| finding.line);
        reading.findings
    }

    /// What no file has a use for, wherever it is.
    fn identifiers(&self, reading: &mut Reading) {
        for (pattern, place) in [(&self.ssn, ""), (&self.ssn_field, " in an SSN-keyed field")] {
            for found in pattern.captures_iter(reading.text) {
                let (_, [number]) = found.extract();
                if could_be_issued(&digits(number)) {
                    let message = format!(
                        "structurally valid US Social Security number{place}. Fixtures must use the \
                         never-issued ranges: area 000, 666 or 900-999."
                    );
                    reading.found("us-ssn", found.get_match().start(), number, message);
                }
            }
        }
        for (pattern, place) in [(&self.nhs, ""), (&self.nhs_field, " in an NHS-keyed field")] {
            for found in pattern.captures_iter(reading.text) {
                let (_, [number]) = found.extract();
                let start = found.get_match().start();
                // An American phone number is written in the same groups. The word for a phone on the
                // line tells them apart, and it may stand inside another word, as in contactPhone.
                let is_phone = place.is_empty() && self.phone_word.is_match(reading.line(start));
                if is_nhs_number(&digits(number)) && !is_phone {
                    let message = format!(
                        "NHS number passing its mod-11 checksum{place}. Fixtures must use the \
                         reserved 999-prefixed synthetic range."
                    );
                    reading.found("nhs-number", start, number, message);
                }
            }
        }
        // The date when a card expires often stands right behind the number, and any row of digits is
        // read as one. So a number in its usual groups is looked for inside a row as well.
        let rows = self.card.find_iter(reading.text);
        let in_rows = self.card_in_row.find_iter(reading.text);
        let cards: BTreeSet<_> = rows
            .chain(in_rows)
            .map(|found| (found.start(), digits(found.as_str())))
            .collect();
        for (place, number) in cards {
            if self.card_issuers.is_match(&number)
                && passes_luhn(&number)
                && !TEST_CARDS.contains(&number.as_str())
            {
                let message = "payment card number passing the Luhn check with a real issuer \
                               prefix. Use a documented test card number instead.";
                reading.found("payment-card", place, &number, message.to_owned());
            }
        }
    }

    /// Ways to reach somebody.
    fn contacts(&self, reading: &mut Reading) {
        for found in self.email.captures_iter(reading.text) {
            let (address, [domain]) = found.extract();
            if !is_nobodys(domain) {
                let message = format!(
                    "email address on a non-reserved domain ({domain}). Use example.com, \
                     example.org or a .invalid address."
                );
                reading.found("real-email", found.get_match().start(), address, message);
            }
        }
        for found in self.phone_field.captures_iter(reading.text) {
            let (_, [number]) = found.extract();
            if could_ring(number) {
                let message = "phone number outside the reserved test ranges. Use NANP 555-0100 to \
                               555-0199, or the Ofcom drama ranges for UK numbers.";
                reading.found(
                    "real-phone",
                    found.get_match().start(),
                    number,
                    message.to_owned(),
                );
            }
        }
    }

    /// A name next to a date of birth.
    fn people(&self, reading: &mut Reading) {
        let advice = "carries no synthetic marker. Name fixture identities so they cannot be \
                      mistaken for a real person, the way Testina Patientsson is.";

        // In a file of JSON lines every line is somebody else.
        let around = if is_one_of(reading.path, &["jsonl"]) {
            0
        } else {
            AROUND
        };
        for birth in self.birth_field.find_iter(reading.text) {
            let record = reading.record(birth.start(), around);
            let mut names = Vec::new();
            for field in self.name_field.captures_iter(&record) {
                let (_, [value]) = field.extract();
                let quoted = self.quoted.find_iter(value);
                names.extend(quoted.map(|name| name.as_str().trim_matches(['"', '\'']).trim()));
            }
            names.retain(|name| is_name(name));
            let identity = names.join(" ");
            if is_somebody(&names) && !is_invented(&identity) && !self.search.is_match(&record) {
                let shown: String = identity.chars().take(60).collect();
                let message = format!("a name sits next to a date of birth and {advice}");
                reading.found("name-with-dob", birth.start(), &shown, message);
            }
        }
        for found in self.person.captures_iter(reading.text) {
            // Each name is in one of two groups, by the kind of quotes around it.
            let names: Vec<_> = found
                .iter()
                .skip(1)
                .flatten()
                .map(|name| name.as_str())
                .collect();
            let identity = names.join(" ");
            if !is_invented(&identity) {
                let message = format!("a name/name/date-of-birth tuple {advice}");
                reading.found(
                    "name-with-dob",
                    found.get_match().start(),
                    &identity,
                    message,
                );
            }
        }
    }
}

impl Reading<'_> {
    /// How many lines there are above this place.
    fn above(&self, place: usize) -> usize {
        self.text
            .bytes()
            .take(place)
            .filter(|byte| *byte == b'\n')
            .count()
    }

    fn line(&self, place: usize) -> &str {
        self.lines
            .get(self.above(place))
            .copied()
            .unwrap_or_default()
    }

    /// The lines that belong to the same record as this place, up to so many either way.
    ///
    /// Records follow one another. With nothing to end them, the family name of one person stands
    /// next to the date of birth of the next, and that is an identity nobody wrote. So a line that
    /// closes a bracket is an end.
    fn record(&self, place: usize, around: usize) -> String {
        let goes_on = |line: &&&str| !line.trim_start().starts_with([')', ']', '}']);
        let here = self.above(place);
        let before = self
            .lines
            .iter()
            .take(here)
            .rev()
            .take(around)
            .take_while(goes_on)
            .count();
        let after = self
            .lines
            .iter()
            .skip(here + 1)
            .take(around)
            .take_while(goes_on)
            .count();
        let record = self
            .lines
            .iter()
            .skip(here - before)
            .take(before + 1 + after);
        record.copied().collect::<Vec<_>>().join("\n")
    }

    fn found(&mut self, rule: &'static str, place: usize, evidence: &str, message: String) {
        self.findings.push(Finding {
            rule,
            line: self.above(place) + 1,
            evidence: redacted(evidence),
            message,
            file: self.path.to_owned(),
        });
    }
}

/// Whether the name of a file ends in one of these, whatever its case.
fn is_one_of(path: &str, extensions: &[&str]) -> bool {
    let extension = Path::new(path).extension().and_then(OsStr::to_str);
    extension.is_some_and(|extension| extensions.contains(&extension.to_ascii_lowercase().as_str()))
}

fn digits(written: &str) -> String {
    written.chars().filter(char::is_ascii_digit).collect()
}

/// The first two and the last two characters, and a star for each of the others. Nothing that a rule
/// finds has fewer than five.
fn redacted(value: &str) -> String {
    let length = value.chars().count();
    let is_shown = |place: usize| place < 2 || place + 2 >= length;
    let characters = value.chars().enumerate();
    characters
        .map(|(place, character)| if is_shown(place) { character } else { '*' })
        .collect()
}

/// Whether the Social Security Administration could have issued this number.
///
/// It never uses area 000, 666 or 900 to 999, group 00 or serial 0000, and that is why a fixture
/// should.
fn could_be_issued(number: &str) -> bool {
    number.parse::<u32>().is_ok_and(|number| {
        let (area, group, serial) = (number / 1_000_000, number / 10_000 % 100, number % 10_000);
        !matches!(area, 0 | 666 | 900..) && group != 0 && serial != 0
    })
}

/// Whether this is an NHS number a patient could have.
///
/// The digits weighed 10 to 1 come to a multiple of 11, the last of them being there to see to it.
/// NHS England keeps the numbers from 999 000 0000 upwards for invented patients.
fn is_nhs_number(number: &str) -> bool {
    let digits = number.chars().rev().filter_map(|digit| digit.to_digit(10));
    let weighed: u32 = digits.zip(1..).map(|(digit, weight)| digit * weight).sum();
    weighed.is_multiple_of(11) && !number.starts_with("999")
}

/// Whether the last digit of a card number is the one the others call for.
fn passes_luhn(number: &str) -> bool {
    let digits = number.chars().rev().filter_map(|digit| digit.to_digit(10));
    let sum: u32 = digits
        .enumerate()
        .map(|(place, digit)| match digit {
            digit if place % 2 == 0 => digit,
            0..=4 => digit * 2,
            _ => digit * 2 - 9,
        })
        .sum();
    sum.is_multiple_of(10)
}

/// Whether an address at this domain could not reach anybody it should not.
fn is_nobodys(domain: &str) -> bool {
    let domain = domain.to_ascii_lowercase();
    let is_reserved = |reserved: &&str| {
        let under = domain.strip_suffix(reserved);
        under.is_some_and(|under| under.is_empty() || under.ends_with('.'))
    };
    ALLOWED_DOMAINS.contains(&domain.as_str()) || RESERVED_DOMAINS.iter().any(is_reserved)
}

/// Whether a phone number could ring somebody.
///
/// Only numbers in North America and the United Kingdom are judged. A number from anywhere else is
/// left alone and not guessed at, because guessing is how a check starts to cry wolf.
fn could_ring(written: &str) -> bool {
    let written = written.trim();
    let digits = digits(written);

    let american = match digits.len() {
        10 if !written.starts_with('+') => Some(digits.as_str()),
        11 => digits.strip_prefix('1'),
        _ => None,
    };
    if let Some(number) = american.and_then(|number| number.parse::<u64>().ok()) {
        let area = number / 10_000_000;
        let (exchange, line) = (number / 10_000 % 1_000, number % 10_000);
        // Both start with 2 or more. No area code has a 9 in the middle or ends in 11.
        let is_assigned = area >= 200 && area / 10 % 10 != 9 && area % 100 != 11 && exchange >= 200;
        // Nobody has area code 555, and 555-0100 to 555-0199 are kept for fiction.
        let is_fiction = area == 555 || exchange == 555 && (100..200).contains(&line);
        return is_assigned && !is_fiction;
    }

    let british = match digits.strip_prefix("44") {
        Some(rest) => format!("0{rest}"),
        None if written.starts_with('0') => digits,
        None => return false,
    };
    let is_mobile = british.starts_with("07") && british.len() == 11;
    let is_landline = ["01", "02", "03"]
        .iter()
        .any(|area| british.starts_with(area))
        && matches!(british.len(), 10 | 11);
    let is_fiction = british.len() == 11
        && FICTIONAL_BRITISH
            .iter()
            .any(|range| british.starts_with(range));
    (is_mobile || is_landline) && !is_fiction
}

/// Whether this is written the way a name is: a capital first, then letters, with a small one among
/// them. The `asc` and the `SAM` of a search are not.
fn is_name(value: &str) -> bool {
    let is_part = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|letter| letter.is_alphabetic() || matches!(letter, '\'' | '’'))
    };
    value.starts_with(char::is_uppercase)
        && value.contains(char::is_lowercase)
        && value.split([' ', '-']).all(is_part)
}

/// Whether these names are a person and not a piece of one: two of them, or one with a space in it.
///
/// One has to have four letters. Two of three letters are far more often the start of a search than
/// somebody's name.
fn is_somebody(names: &[&str]) -> bool {
    let letters = |name: &str| name.chars().filter(|letter| letter.is_alphabetic()).count();
    let is_whole = names.len() >= 2 || names.iter().any(|name| name.contains(' '));
    is_whole && names.iter().any(|name| letters(name) >= 4)
}

fn is_invented(identity: &str) -> bool {
    let identity = identity.to_ascii_lowercase();
    INVENTED.iter().any(|mark| identity.contains(mark))
}
