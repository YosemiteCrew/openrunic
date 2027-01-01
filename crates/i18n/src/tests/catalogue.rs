//! What stops the build. A mistake in the file of a language has to be found by whoever made it, and
//! not by whoever reads the page.

use crate::catalogue::{File, as_rust};

const ENGLISH: &str = "chart.severity = Severity\nchart.dose = Give {dose} mg\nchart.name = Name\n";

/// Builds a program whose source has three texts, and in which these files are as well: each is its
/// path and what is in it.
fn build(files: &[(&str, &str)]) -> Result<String, Vec<String>> {
    let formats = include_str!("../../languages/en/formats.properties");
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
    let formats = include_str!("../../languages/es/formats.properties");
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
    let formats = include_str!("../../languages/es/formats.properties");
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
    let one =
        "es/formats.properties: `one` is missing, which is a plural rule of the CLDR, or `never`";
    assert!(
        problems.iter().any(|problem| problem == one),
        "{problems:?}"
    );
}

#[test]
fn without_the_language_all_others_fall_back_to_nothing_builds() {
    let formats = include_str!("../../languages/es/formats.properties");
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
    let formats = include_str!("../../languages/es/formats.properties");
    let formats = formats.replace("group = .", "group = ,");
    let expected = "es/formats.properties: `decimal` and `group` cannot be the same";
    let problems = build(&[("es/formats.properties", &formats)]).unwrap_err();
    assert_eq!(problems, [expected]);
}

/// The files come in the order of the alphabet, and German stands before English in it.
#[test]
fn the_source_is_the_first_language_whatever_the_others_are_called() {
    let formats = include_str!("../../languages/es/formats.properties");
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
    let formats = include_str!("../../languages/es/formats.properties");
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
    let formats = include_str!("../../languages/es/formats.properties");
    let code = build(&[("fr/formats.properties", formats)]).unwrap();
    let missing = r#"tag: "fr", missing: &["chart.dose", "chart.name", "chart.severity"]"#;
    assert!(code.contains(missing));
    assert!(code.contains(r#"texts: ["Severity", "Severity"]"#));
}
