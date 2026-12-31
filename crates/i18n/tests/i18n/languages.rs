//! The languages there are: whether everything in their files is in the program, and what they
//! lack.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use openrunic_i18n::{Language, TEXTS};

/// The texts in the folder of a language, by area and name. It is read here in the simplest way
/// there is, and not with the code that is being tested.
fn on_disk(language: &str) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut areas = BTreeMap::new();
    for file in names_in(language) {
        let area = file.strip_suffix(".properties").unwrap();
        if matches!(area, "formats" | "currencies") {
            continue;
        }
        let content = fs::read_to_string(languages().join(language).join(&file)).unwrap();
        let lines = content
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'));
        let texts = lines.map(|line| {
            let (name, text) = line.split_once(" = ").unwrap();
            (name.to_owned(), without_escapes(text))
        });
        areas.insert(area.to_owned(), texts.collect());
    }
    areas
}

/// French, for one, wants a space where no line may break before a question mark: `\u00a0?`.
fn without_escapes(text: &str) -> String {
    let mut parts = text.split("\\u");
    let mut text = parts.next().unwrap().to_owned();
    for part in parts {
        let (code, rest) = part.split_at(4);
        text.push(char::from_u32(u32::from_str_radix(code, 16).unwrap()).unwrap());
        text += rest;
    }
    text
}

fn languages() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("languages")
}

fn names_in(folder: &str) -> Vec<String> {
    let entries = fs::read_dir(languages().join(folder)).unwrap();
    let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    names.filter(|name| !name.starts_with('.')).collect()
}

/// Somebody who writes a file and sees nothing change has worked for nothing.
#[test]
fn everything_that_stands_in_a_file_is_in_the_program() {
    let folders = names_in("");
    assert_eq!(folders.len(), Language::ALL.len());
    for tag in folders {
        let language = Language::from_tag(&tag).unwrap();
        let mut count = 0;
        for (name, text) in on_disk(&tag).into_values().flatten() {
            let place = TEXTS
                .binary_search_by_key(&name.as_str(), |text| text.name)
                .unwrap();
            let position = Language::ALL
                .iter()
                .position(|other| *other == language)
                .unwrap();
            assert_eq!(TEXTS[place].texts[position], text, "{name} in {tag}");
            count += 1;
        }
        assert_eq!(language.coverage().translated, count, "{tag}");
        assert_eq!(language.coverage().total, TEXTS.len());
    }
}

/// Whoever adds a text adds it in every language that has the area, or asks somebody who can. A
/// region such as `es-MX` holds only what it says in its own way, as long as there is an `es`.
#[test]
fn an_area_that_a_language_has_begun_is_complete() {
    let source = on_disk(Language::default().tag());
    let has_a_language = |region: &Language| {
        let bare = region.tag().split_once('-').map(|(bare, _)| bare);
        bare.is_some_and(|bare| Language::from_tag(bare).is_some())
    };
    let mut missing = Vec::new();
    for language in Language::ALL
        .into_iter()
        .filter(|language| !has_a_language(language))
    {
        for (area, texts) in on_disk(language.tag()) {
            let names = source[&area]
                .keys()
                .filter(|name| !texts.contains_key(*name));
            missing
                .extend(names.map(|name| format!("{}/{area}.properties: {name}", language.tag())));
        }
    }
    assert!(
        missing.is_empty(),
        "these texts have no translation yet:\n{}",
        missing.join("\n")
    );
}

/// A wrong clinical word is more dangerous than an English one that somebody has to work through.
/// So these areas wait for a person who speaks the language and works with patients.
#[test]
fn nothing_clinical_is_translated() {
    let source = on_disk(Language::default().tag());
    for language in Language::ALL.into_iter().skip(1) {
        for area in [
            "assistant",
            "chart",
            "clinical",
            "encounter",
            "insurance",
            "orders",
            "results",
        ] {
            let missing = language.coverage().missing;
            assert!(
                source[area]
                    .keys()
                    .all(|name| missing.contains(&name.as_str())),
                "{area}"
            );
        }
    }
}

#[test]
fn what_a_language_lacks_is_counted_and_named() {
    let source = Language::default().coverage();
    assert_eq!((source.translated, source.missing), (source.total, &[][..]));
    for language in Language::ALL {
        let coverage = language.coverage();
        assert_eq!(coverage.translated + coverage.missing.len(), coverage.total);
        assert!(coverage.missing.is_sorted());
    }
    let spanish = Language::Es.coverage();
    assert!(spanish.translated > 1_900 && spanish.missing.contains(&"chart.tab.summary"));
}

/// The tag comes from a cookie or an address, and goes into an attribute of the page.
#[test]
fn a_language_is_found_by_exactly_its_tag() {
    for language in Language::ALL {
        assert_eq!(Language::from_tag(language.tag()), Some(language));
    }
    assert_eq!(Language::from_tag("es"), Some(Language::Es));
    for tag in ["", "ES", "es-ZZ", "es ", "qaa"] {
        assert_eq!(Language::from_tag(tag), None, "{tag}");
    }
}
