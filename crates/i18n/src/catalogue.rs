//! Reads the files in `languages/`, says what is wrong with them, and writes them as Rust.
//!
//! This is the work of `build.rs`, which brings the files and saves the result. The program has no
//! use for it. Nothing in here touches a disk, so the tests can show what is refused.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::{placeholder, plural};

/// The language all others are translated from, and the one that is shown where a text is missing.
///
/// It is written down and not taken for granted. Whoever keeps a copy of openrunic whose texts are
/// written in Spanish wants to fall back to Spanish, and not to a language nobody there wrote.
const SOURCE: &str = "en";

/// A file of a language.
pub struct File {
    /// The folder it is in, which is the tag of the language: `es`, or `es-MX`.
    pub language: String,
    /// Its name. `nav.properties` has the texts of an area of the apps, whose names begin with
    /// `nav.`. The other two are `formats.properties` and `currencies.properties`.
    pub name: String,
    /// What it says.
    pub content: String,
}

/// What stands in every language: by its tag and the name of the line, the text.
type Lines<'files> = BTreeMap<(&'files str, &'files str), String>;

/// What a line of `formats.properties` has to be.
#[derive(Clone, Copy)]
enum Shape {
    Text,
    WholeNumber,
    TenDigits,
    PluralRule,
    /// So many names, with commas between them.
    Names(usize),
    /// A text into which exactly these are filled, in alphabetical order.
    With(&'static [&'static str]),
}

const FORMATS: [(&str, Shape); 25] = [
    ("digits", Shape::TenDigits),
    ("decimal", Shape::Text),
    ("group", Shape::Text),
    ("minus", Shape::Text),
    ("grouped_from", Shape::WholeNumber),
    ("group_size", Shape::WholeNumber),
    ("one", Shape::PluralRule),
    ("short_months", Shape::Names(12)),
    ("months", Shape::Names(12)),
    ("weekdays", Shape::Names(7)),
    ("long_date", Shape::With(&["day", "month", "year"])),
    (
        "long_date_with_weekday",
        Shape::With(&["day", "month", "weekday", "year"]),
    ),
    ("time", Shape::With(&["hour", "minute"])),
    ("money", Shape::With(&["amount", "symbol"])),
    ("money_in_words", Shape::With(&["amount", "currency"])),
    ("byte", Shape::With(&["count"])),
    ("bytes", Shape::With(&["count"])),
    ("kilobytes", Shape::With(&["count"])),
    ("megabytes", Shape::With(&["count"])),
    ("gigabytes", Shape::With(&["count"])),
    ("and", Shape::Text),
    ("and_before_i", Shape::Text),
    ("two", Shape::With(&["and", "before", "next"])),
    ("more", Shape::With(&["before", "next"])),
    ("last", Shape::With(&["and", "before", "next"])),
];

impl Shape {
    /// The text as a value in Rust, or nothing if it has another shape.
    fn in_rust(self, text: &str) -> Option<String> {
        let is_right = match self {
            Self::WholeNumber => return Some(text.parse::<usize>().ok()?.to_string()),
            Self::Names(count) => {
                let names: Vec<_> = text.split(", ").collect();
                // With two months of one name, or one without any, nobody can tell the date.
                let different: BTreeSet<_> = names.iter().filter(|name| !is_blank(name)).collect();
                let is_right = names.len() == count && different.len() == count;
                return is_right.then(|| format!("{names:?}"));
            }
            Self::Text => !text.is_empty(),
            // Unicode has the digits of every script in this order. With two of them the wrong way
            // round every dose would be another one.
            Self::TenDigits => text.chars().eq((text.chars().next()?..).take(10)),
            Self::PluralRule => plural::holds(text, "1", "").is_some(),
            Self::With(wanted) => places(text) == wanted,
        };
        is_right.then(|| format!("{text:?}"))
    }
}

impl fmt::Display for Shape {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text => write!(formatter, "a text"),
            Self::WholeNumber => write!(formatter, "a whole number"),
            Self::TenDigits => write!(formatter, "the ten digits from nought to nine"),
            Self::PluralRule => write!(formatter, "a plural rule of the CLDR, or `never`"),
            Self::Names(count) => write!(formatter, "{count} different names, separated by commas"),
            Self::With(names) => write!(formatter, "a text with {}", in_braces(names)),
        }
    }
}

/// The code for everything the files say, or a line about each mistake in them.
pub fn as_rust(files: &[File]) -> Result<String, Vec<String>> {
    let mut problems = Vec::new();
    let mut lines = Lines::new();
    // The source comes first, because every other language is compared with it.
    let (source, others): (Vec<_>, Vec<_>) = files.iter().partition(|file| file.language == SOURCE);
    for file in source.into_iter().chain(others) {
        let (language, name) = (&file.language, &file.name);
        if !is_tag(language) {
            problems.push(format!(
                "{language}: a folder has the tag of a language as its name"
            ));
            continue;
        }
        let Some(area) = name.strip_suffix(".properties") else {
            problems.push(format!(
                "{language}/{name}: nothing reads it, it is no .properties file"
            ));
            continue;
        };
        for (number, line) in (1..).zip(file.content.lines()) {
            let is_note = is_blank(line) || line.starts_with('#');
            if !is_note && let Err(why) = read(language, area, line, &mut lines) {
                problems.push(format!("{language}/{name}:{number}: {why}"));
            }
        }
    }
    let mut languages: BTreeSet<_> = lines.keys().map(|(language, _)| *language).collect();
    // Without the source there is nothing to fall back to, and it is missed like any other line.
    languages.insert(SOURCE);
    let mut languages = Vec::from_iter(languages);
    languages.sort_by_key(|language| *language != SOURCE);
    for language in &languages {
        for (name, shape) in FORMATS {
            if said(&lines, language, name).is_none() {
                let what = format!("`{name}` is missing, which is {shape}");
                problems.push(format!("{language}/formats.properties: {what}"));
            }
        }
        // Whoever starts with a copy of another language changes one of them and forgets the other.
        // Then nobody can tell whether 1,234 is a little more than one or more than a thousand.
        let [decimal, group] = ["decimal", "group"].map(|name| said(&lines, language, name));
        if decimal.is_some() && decimal == group {
            let what = "`decimal` and `group` cannot be the same";
            problems.push(format!("{language}/formats.properties: {what}"));
        }
    }
    // A folder with a wrong name has that problem once and not once for each of its files.
    problems.dedup();
    if problems.is_empty() {
        Ok(code(&lines, &languages))
    } else {
        Err(problems)
    }
}

/// Adds a line to those that are known, or says why it cannot be right.
fn read<'files>(
    language: &'files str,
    area: &str,
    line: &'files str,
    lines: &mut Lines<'files>,
) -> Result<(), String> {
    let (name, text) = line.split_once(" = ").ok_or("a line is `name = text`")?;
    // Nobody sees such a space. One that is meant is written as an escape, and that is seen.
    if text.trim() != text {
        return Err("the text begins or ends with a space".to_owned());
    }
    if text.contains(|letter: char| letter.is_whitespace() && letter != ' ') {
        return Err("a special space is written as an escape, like \\u00a0".to_owned());
    }
    let text = unescaped(text).ok_or("after a backslash comes u and four hexadecimal digits")?;
    match area {
        "formats" => check_format(name, &text)?,
        "currencies" => check_currency(name, &text)?,
        _ => check_text(language, area, name, &text, lines)?,
    }
    match lines.insert((language, name), text) {
        Some(_) => Err(format!("`{name}` is there twice")),
        None => Ok(()),
    }
}

fn check_format(name: &str, text: &str) -> Result<(), String> {
    let known = FORMATS.iter().find(|(known, _)| *known == name);
    let (_, shape) = known.ok_or_else(|| format!("nothing reads `{name}`"))?;
    let value = shape.in_rust(text);
    value.map_or_else(|| Err(format!("`{name}` has to be {shape}")), |_| Ok(()))
}

fn check_currency(name: &str, text: &str) -> Result<(), String> {
    let parts: Vec<_> = text.split(" | ").collect();
    if is_code(name) && parts.len() == 3 && !parts.into_iter().any(is_blank) {
        Ok(())
    } else {
        Err("a line in this file is like `USD = $ | US dollar | US dollars`".to_owned())
    }
}

fn check_text(
    language: &str,
    area: &str,
    name: &str,
    text: &str,
    lines: &Lines,
) -> Result<(), String> {
    // A label without words does not look broken, and what stands beside it belongs to nothing.
    if is_blank(text) {
        return Err(format!("`{name}` has no text"));
    }
    let words = name
        .strip_prefix(area)
        .and_then(|rest| rest.strip_prefix('.'));
    if !words.is_some_and(|words| words.split('.').all(is_word)) {
        return Err(format!("a name in this file is like `{area}.title`"));
    }
    if language == SOURCE {
        return Ok(());
    }
    // Most often the text in the source has got another name, and the translation has to follow it.
    let source = lines
        .get(&(SOURCE, name))
        .ok_or_else(|| format!("`{SOURCE}` has no `{name}`"))?;
    let (wanted, found) = (places(source), places(text));
    if wanted == found {
        Ok(())
    } else {
        Err(format!(
            "the text in `{SOURCE}` fills in {wanted:?}, and this one {found:?}"
        ))
    }
}

fn is_blank(text: &str) -> bool {
    text.trim().is_empty()
}

/// The text with the character for each `\uXXXX` in it.
fn unescaped(text: &str) -> Option<String> {
    let mut parts = text.split('\\');
    let mut unescaped = parts.next()?.to_owned();
    for part in parts {
        let (digits, rest) = part.strip_prefix('u')?.split_at_checked(4)?;
        let mut digits = digits.chars();
        let code = digits.try_fold(0, |code, digit| Some(code * 16 + digit.to_digit(16)?))?;
        unescaped.push(char::from_u32(code)?);
        unescaped += rest;
    }
    Some(unescaped)
}

/// Whether a name is the tag of a language, like `es` or `es-MX`. It ends up in the pages.
fn is_tag(name: &str) -> bool {
    let is_small = |letter: char| letter.is_ascii_lowercase();
    let bare = name.split('-').next().unwrap_or(name);
    matches!(bare.len(), 2..=3) && bare.chars().all(is_small) && name.split('-').all(is_word)
}

/// Whether a name is the code of a currency. No other line has a name in capitals.
fn is_code(name: &str) -> bool {
    name.len() == 3 && name.chars().all(|letter| letter.is_ascii_uppercase())
}

fn is_word(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|letter| letter.is_ascii_alphanumeric())
}

/// The names of the places in a text that are filled in, in alphabetical order.
fn places(mut text: &str) -> Vec<&str> {
    let mut names = Vec::new();
    while let Some((_, name, after)) = placeholder::first_in(text) {
        names.push(name);
        text = after;
    }
    names.sort_unstable();
    names
}

fn in_braces(names: &[&str]) -> String {
    let names: Vec<_> = names.iter().map(|name| format!("{{{name}}}")).collect();
    names.join(" and ")
}

/// What a language says. Where `es-MX` has nothing of its own, that is what `es` says.
fn said<'lines>(
    lines: &'lines Lines,
    language: &'lines str,
    name: &'lines str,
) -> Option<&'lines str> {
    let bare = language.split_once('-').map_or(language, |(bare, _)| bare);
    let own = lines.get(&(language, name));
    own.or_else(|| lines.get(&(bare, name))).map(String::as_str)
}

/// The texts of the source, by name. No other name has a dot in it.
fn texts_of_source<'lines>(lines: &'lines Lines) -> Vec<(&'lines str, &'lines str)> {
    let source = lines
        .iter()
        .filter(|((language, _), _)| *language == SOURCE);
    let named = source.map(|((_, name), text)| (*name, text.as_str()));
    named.filter(|(name, _)| name.contains('.')).collect()
}

/// The code that `src/language.rs` includes. The types in it are described there.
fn code(lines: &Lines, languages: &[&str]) -> String {
    let count = languages.len();
    let [mut variants, mut all, mut about, mut pick] = [const { String::new() }; 4];
    for (place, language) in languages.iter().enumerate() {
        let variant = variant(language);
        let default = if place == 0 { "#[default]" } else { "" };
        let texts = (0..count).map(|other| if other == place { "text, " } else { "_, " });
        let texts: String = texts.collect();
        variants += &format!("/// `{language}`\n{default} {variant},\n");
        all += &format!("Self::{variant}, ");
        about += &format!("Self::{variant} => &{},\n", what_it_brings(lines, language));
        pick += &format!("(Self::{variant}, [{texts}]) => text,\n");
    }
    let [mut texts, mut names] = [const { String::new() }; 2];
    let source = texts_of_source(lines);
    for (place, (name, text)) in source.iter().enumerate() {
        let mut values = places(text);
        values.dedup();
        let takes = match in_braces(&values) {
            nothing if nothing.is_empty() => "nothing is filled into this text".to_owned(),
            values => format!("{name} takes {values}"),
        };
        let own = languages.iter().map(|language| said(lines, language, name));
        let own: Vec<_> = own.map(|own| own.unwrap_or(text)).collect();
        texts += &format!(
            "Text {{ name: {name:?}, values: &{values:?}, takes: {takes:?}, texts: {own:?} }},\n"
        );
        names += &format!("({name:?}) => {{ &$crate::TEXTS[{place}] }};\n");
    }
    format!(
        "/// A language openrunic speaks. There is one for every folder in `languages/`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Language {{
{variants}}}

impl Language {{
    /// Every language. The first is the one the others are translated from.
    pub const ALL: [Self; {count}] = [{all}];

    pub(crate) const fn about(self) -> &'static About {{
        match self {{
{about}}}
    }}

    pub(crate) const fn pick(self, texts: [&'static str; {count}]) -> &'static str {{
        match (self, texts) {{
{pick}}}
    }}
}}

#[doc(hidden)]
pub static TEXTS: [Text; {}] = [
{texts}];

#[doc(hidden)]
#[macro_export]
macro_rules! text_named {{
{names}($other:tt) => {{ compile_error!(concat!(\"there is no text \", stringify!($other))) }};
}}
",
        source.len()
    )
}

/// The value of the type `About` for a language.
fn what_it_brings(lines: &Lines, language: &str) -> String {
    let names = texts_of_source(lines).into_iter().map(|(name, _)| name);
    let is_missing = |name: &&str| !lines.contains_key(&(language, name));
    let missing: Vec<_> = names.filter(is_missing).collect();
    let formats = FORMATS.iter().filter_map(|(name, shape)| {
        let value = shape.in_rust(said(lines, language, name)?)?;
        Some(format!("{name}: {value}, "))
    });
    let formats: String = formats.collect();
    let names: BTreeSet<_> = lines.keys().map(|(_, name)| *name).collect();
    let codes = names.into_iter().filter(|name| is_code(name));
    let currencies = codes.filter_map(|code| {
        let parts: Vec<_> = said(lines, language, code)?.split(" | ").collect();
        Some(format!("({code:?}, {parts:?}), "))
    });
    let currencies: String = currencies.collect();
    format!(
        "About {{ tag: {language:?}, missing: &{missing:?}, formats: Formats {{ {formats} }}, \
         currencies: &[{currencies}] }}"
    )
}

/// The name of a language in Rust: `Es`, or `EsMx`.
fn variant(language: &str) -> String {
    let parts = language.split('-').map(|part| {
        let (first, rest) = part.split_at(1);
        first.to_ascii_uppercase() + &rest.to_ascii_lowercase()
    });
    parts.collect()
}

/// What stops the build. A mistake in the file of a language has to be found by whoever made it, and
/// not by whoever reads the page.
#[cfg(test)]
mod tests {
    use super::{File, as_rust};

    const ENGLISH: &str =
        "chart.severity = Severity\nchart.dose = Give {dose} mg\nchart.name = Name\n";

    /// Builds a program whose source has three texts, and in which these files are as well: each is its
    /// path and what is in it.
    fn build(files: &[(&str, &str)]) -> Result<String, Vec<String>> {
        let formats = include_str!("../languages/en/formats.properties");
        build_only(
            &[
                &[
                    ("en/formats.properties", formats),
                    ("en/chart.properties", ENGLISH),
                ],
                files,
            ]
            .concat(),
        )
    }

    fn build_only(files: &[(&str, &str)]) -> Result<String, Vec<String>> {
        let files = files.iter().map(|(path, content)| {
            let (language, name) = path.split_once('/').unwrap();
            let [language, name, content] = [language, name, content].map(str::to_owned);
            File {
                language,
                name,
                content,
            }
        });
        as_rust(&Vec::from_iter(files))
    }

    /// What the build says about one more file. The language has everything else it needs.
    fn problems(path: &str, content: &str) -> Vec<String> {
        let formats = include_str!("../languages/es/formats.properties");
        let language = path.split_once('/').unwrap().0;
        let own_formats = format!("{language}/formats.properties");
        if path == own_formats {
            build(&[(path, &format!("{content}\n{formats}"))]).unwrap_err()
        } else {
            build(&[(path, content), (&own_formats, formats)]).unwrap_err()
        }
    }

    #[test]
    fn a_mistake_is_named_with_its_file_and_its_line() {
        let escape = "after a backslash comes u and four hexadecimal digits";
        let name = "a name in this file is like `chart.title`";
        let chart = "es/chart.properties";
        for (path, content, problem) in [
            (chart, "chart.name: Nombre", "1: a line is `name = text`"),
            (
                chart,
                "# A note\n\nchart.name = Nombre ",
                "3: the text begins or ends with a space",
            ),
            (
                chart,
                "chart.name = El\u{a0}nombre",
                "1: a special space is written as an escape, like \\u00a0",
            ),
            (chart, "chart.name = Nombre\\n", &format!("1: {escape}")),
            (chart, "chart.name = \\u+0a0", &format!("1: {escape}")),
            (chart, "chart.name = \\ud800", &format!("1: {escape}")),
            (chart, "chart.name = \\u00a", &format!("1: {escape}")),
            (chart, "chart.name = ", "1: `chart.name` has no text"),
            (chart, "chart.name = \\u00a0", "1: `chart.name` has no text"),
            (chart, "nav.name = Nombre", &format!("1: {name}")),
            (chart, "chartname = Nombre", &format!("1: {name}")),
            (chart, "chart.full name = Nombre", &format!("1: {name}")),
            (chart, "chart..name = Nombre", &format!("1: {name}")),
            (
                chart,
                "chart.fullName = Nombre",
                "1: `en` has no `chart.fullName`",
            ),
            (
                chart,
                "chart.name = Nombre\nchart.name = Nombre",
                "2: `chart.name` is there twice",
            ),
            (
                "es/currencies.properties",
                "USD = $ | dólar",
                "1: a line in this file is like `USD = $ | US dollar | US dollars`",
            ),
            (
                "es/currencies.properties",
                "usd = $ | dólar | dólares",
                "1: a line in this file is like `USD = $ | US dollar | US dollars`",
            ),
            (
                "es/currencies.properties",
                "USD = $ | \\u00a0 | dólares",
                "1: a line in this file is like `USD = $ | US dollar | US dollars`",
            ),
            (
                "es/formats.properties",
                "weeks = 52",
                "1: nothing reads `weeks`",
            ),
            (
                "es/formats.properties",
                "decimal = ",
                "1: `decimal` has to be a text",
            ),
            (
                "es/formats.properties",
                "digits = 01234",
                "1: `digits` has to be the ten digits from nought to nine",
            ),
            (
                "es/formats.properties",
                "digits = 0123456798",
                "1: `digits` has to be the ten digits from nought to nine",
            ),
            (
                "es/formats.properties",
                "group_size = three",
                "1: `group_size` has to be a whole number",
            ),
            (
                "es/formats.properties",
                "months = enero, febrero",
                "1: `months` has to be 12 different names, separated by commas",
            ),
            (
                "es/formats.properties",
                "weekdays = lunes, martes, , jueves, viernes, sábado, domingo",
                "1: `weekdays` has to be 7 different names, separated by commas",
            ),
            (
                "es/formats.properties",
                "weekdays = lunes, martes, martes, jueves, viernes, sábado, domingo",
                "1: `weekdays` has to be 7 different names, separated by commas",
            ),
            (
                "es/formats.properties",
                "weekdays = lunes, martes, miércoles, jueves, viernes, sábado, domingo, lunes",
                "1: `weekdays` has to be 7 different names, separated by commas",
            ),
            (
                "es/formats.properties",
                "one = exactly 1",
                "1: `one` has to be a plural rule of the CLDR, or `never`",
            ),
            (
                "es/formats.properties",
                "time = {hour} h",
                "1: `time` has to be a text with {hour} and {minute}",
            ),
        ] {
            assert_eq!(problems(path, content), [format!("{path}:{problem}")]);
        }
    }

    /// A translation that lost its value is still a sentence, and one with another value would show the
    /// name of the place to whoever reads it.
    #[test]
    fn a_translation_has_the_places_of_its_source() {
        let problem = |text| problems("es/chart.properties", &format!("chart.dose = {text}"));
        let expected = |found| {
            let why = format!("the text in `en` fills in [\"dose\"], and this one {found}");
            [format!("es/chart.properties:1: {why}")]
        };
        assert_eq!(problem("Administrar mg"), expected("[]"));
        assert_eq!(problem("Administrar {dosis} mg"), expected("[\"dosis\"]"));
        assert_eq!(
            problem("{dose}: {dose} mg"),
            expected("[\"dose\", \"dose\"]")
        );
    }

    /// The order may be another one, and a brace with something else in it is a part of the sentence.
    #[test]
    fn a_translation_may_say_it_in_its_own_order() {
        let english = "nav.of = {count} of {total} { all }\n";
        let spanish = "nav.of = De {total}, {count}\n";
        let formats = include_str!("../languages/es/formats.properties");
        let code = build(&[
            ("en/nav.properties", english),
            ("es/nav.properties", spanish),
            ("es/formats.properties", formats),
        ]);
        let texts = "values: &[\"count\", \"total\"], takes: \"nav.of takes {count} and {total}\", \
                     texts: [\"{count} of {total} { all }\", \"De {total}, {count}\"]";
        assert!(code.unwrap().contains(texts));
    }

    #[test]
    fn a_place_that_stands_twice_in_a_text_needs_its_value_once() {
        let code = build(&[("en/nav.properties", "nav.both = {name} and {name}")]);
        let text = r#"values: &["name"], takes: "nav.both takes {name}""#;
        assert!(code.unwrap().contains(text));
    }

    #[test]
    fn a_file_nobody_would_read_is_a_mistake() {
        let expected = "es/nav.txt: nothing reads it, it is no .properties file";
        assert_eq!(problems("es/nav.txt", "nav.title = Inicio"), [expected]);
        for folder in ["Spanish", "ES", "e", "es_MX", "es-", "español"] {
            let expected = format!("{folder}: a folder has the tag of a language as its name");
            assert_eq!(
                problems(&format!("{folder}/chart.properties"), ""),
                [expected]
            );
        }
    }

    #[test]
    fn every_mistake_is_named_at_once() {
        let problems = problems(
            "es/chart.properties",
            "chart.name\nchart.dose = \nchart.other = Otro",
        );
        assert_eq!(problems.len(), 3, "{problems:?}");
    }

    /// Otherwise a language would have the plurals or the dates of another one, and nobody would see it
    /// who does not speak it.
    #[test]
    fn a_language_without_its_own_formats_does_not_build() {
        let problems = build(&[("es/chart.properties", "chart.name = Nombre")]).unwrap_err();
        assert_eq!(problems.len(), 25);
        let one = "es/formats.properties: `one` is missing, which is a plural rule of the CLDR, or `never`";
        assert!(
            problems.iter().any(|problem| problem == one),
            "{problems:?}"
        );
    }

    #[test]
    fn without_the_language_all_others_fall_back_to_nothing_builds() {
        let formats = include_str!("../languages/es/formats.properties");
        let problems = build_only(&[
            ("es/formats.properties", formats),
            ("es/chart.properties", "chart.name = Nombre"),
        ])
        .unwrap_err();
        assert_eq!(
            problems[0],
            "es/chart.properties:1: `en` has no `chart.name`"
        );
        assert!(problems[1].starts_with("en/formats.properties: `digits` is missing"));
    }

    #[test]
    fn the_point_and_the_comma_of_a_number_are_not_the_same() {
        let formats = include_str!("../languages/es/formats.properties");
        let formats = formats.replace("group = .", "group = ,");
        let expected = "es/formats.properties: `decimal` and `group` cannot be the same";
        let problems = build(&[("es/formats.properties", &formats)]).unwrap_err();
        assert_eq!(problems, [expected]);
    }

    /// The files come in the order of the alphabet, and German stands before English in it.
    #[test]
    fn the_source_is_the_first_language_whatever_the_others_are_called() {
        let formats = include_str!("../languages/es/formats.properties");
        let code = build_only(&[
            ("de/chart.properties", "chart.name = Name"),
            ("de/formats.properties", formats),
            ("en/chart.properties", ENGLISH),
            ("en/formats.properties", formats),
        ]);
        let expected = "ALL: [Self; 2] = [Self::En, Self::De, ]";
        assert!(code.unwrap().contains(expected));
    }

    /// Somebody from Mexico who reads the Spanish of Spain reads their own language with a few
    /// unfamiliar words. English is not their language.
    #[test]
    fn a_region_says_what_its_language_says_before_it_says_what_the_source_says() {
        let formats = include_str!("../languages/es/formats.properties");
        let code = build(&[
            ("es/formats.properties", formats),
            ("es/chart.properties", "chart.severity = Gravedad"),
            ("es/currencies.properties", "MXN = $ | peso | pesos"),
            ("es-MX/chart.properties", "chart.name = Nombre"),
        ])
        .unwrap();
        let currency = r#"("MXN", ["$", "peso", "pesos"])"#;
        assert_eq!(code.matches(currency).count(), 2);
        for expected in [
            "ALL: [Self; 3] = [Self::En, Self::Es, Self::EsMx, ]",
            r#"texts: ["Severity", "Gravedad", "Gravedad"]"#,
            r#"texts: ["Name", "Name", "Nombre"]"#,
            r#"texts: ["Give {dose} mg", "Give {dose} mg", "Give {dose} mg"]"#,
            // Only its own texts count, so nobody takes a region for finished.
            r#"tag: "es", missing: &["chart.dose", "chart.name"]"#,
            r#"tag: "es-MX", missing: &["chart.dose", "chart.severity"]"#,
        ] {
            assert!(code.contains(expected), "{expected}");
        }
    }

    #[test]
    fn a_language_can_begin_with_its_formats_and_nothing_else() {
        let formats = include_str!("../languages/es/formats.properties");
        let code = build(&[("fr/formats.properties", formats)]).unwrap();
        let missing = r#"tag: "fr", missing: &["chart.dose", "chart.name", "chart.severity"]"#;
        assert!(code.contains(missing));
        assert!(code.contains(r#"texts: ["Severity", "Severity"]"#));
    }
}
