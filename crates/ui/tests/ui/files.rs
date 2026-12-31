//! What a server sends besides its pages.

use openrunic_ui::{FOLDER, File, files, stylesheet};
use std::collections::BTreeSet;

fn rules(own_rules: &str) -> String {
    String::from_utf8(stylesheet(own_rules).bytes.into_owned()).unwrap()
}

/// What a file is called without its fingerprint, and the fingerprint.
fn parts(file: &File) -> (String, &str) {
    let (name, extension) = file.name.rsplit_once('.').unwrap();
    let (name, fingerprint) = name.rsplit_once('-').unwrap();
    (format!("{name}.{extension}"), fingerprint)
}

#[test]
fn a_browser_may_keep_a_file_for_ever_because_its_name_changes_with_it() {
    let own = stylesheet(".chart { color: var(--text-ink); }");
    let changed = stylesheet(".chart { color: var(--text-heading); }");
    let again = stylesheet(".chart { color: var(--text-ink); }");
    assert_ne!(own.name, changed.name);
    assert_eq!(own.name, again.name);
    let mut fingerprints = BTreeSet::new();
    for file in files().cloned().chain([own, changed]) {
        let (name, fingerprint) = parts(&file);
        assert_eq!(fingerprint.len(), 16, "{name}");
        assert!(fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert!(
            fingerprints.insert(fingerprint.to_owned()),
            "{name} is like another"
        );
    }
}

#[test]
fn every_file_is_what_it_says_it_is() {
    let mut kinds = BTreeSet::new();
    for file in files().cloned().chain([stylesheet("")]) {
        let (name, _) = parts(&file);
        let begins_with = match file.content_type {
            "font/woff2" => "wOF2",
            "image/svg+xml" => "<svg",
            "text/plain; charset=utf-8" => "",
            "text/css; charset=utf-8" => "",
            other => panic!("{name} is {other}"),
        };
        assert!(file.bytes.starts_with(begins_with.as_bytes()), "{name}");
        let extension = name.rsplit_once('.').unwrap().1.to_owned();
        kinds.insert((extension, file.content_type));
    }
    // One kind for each ending, and the other way round.
    let endings: BTreeSet<_> = kinds.iter().map(|(ending, _)| ending).collect();
    assert_eq!(endings.len(), kinds.len());
    assert_eq!(kinds.len(), 4);
}

#[test]
fn what_is_under_a_licence_travels_with_it() {
    let texts: Vec<_> = files()
        .filter(|file| file.content_type.starts_with("text/plain"))
        .map(|file| (parts(file).0, str::from_utf8(&file.bytes).unwrap()))
        .collect();
    let licence = |name: &str| {
        let text = texts.iter().find(|(own, _)| own == name);
        text.expect(name).1
    };
    for file in files().filter(|file| file.content_type == "font/woff2") {
        let (name, _) = parts(file);
        let family = name.split('-').next().unwrap();
        let licence = licence(&format!("OFL-{family}.txt"));
        assert!(licence.contains("SIL OPEN FONT LICENSE"), "{family}");
    }
    assert!(licence("ISC-Lucide.txt").contains("ISC License"));
}

#[test]
fn the_stylesheet_finds_its_fonts_and_marks_under_the_names_they_are_served_as() {
    let rules = rules(".chart { background: url('glyph-bone.svg') }");
    let mut wanted: BTreeSet<_> = rules
        .split("url(")
        .skip(1)
        .map(|part| part.split(')').next().unwrap().trim_matches(['"', '\'']))
        .collect();
    let served: BTreeSet<_> = files().map(|file| &*file.name).collect();
    assert!(
        wanted.is_subset(&served),
        "{:?}",
        wanted.difference(&served)
    );
    // Relative to the stylesheet, which lies next to them.
    assert!(wanted.iter().all(|name| !name.contains('/')));
    let bone = files()
        .find(|file| file.name.starts_with("glyph-bone-"))
        .unwrap();
    assert!(wanted.remove(&*bone.name));
    // All fonts are asked for, and the marks that take the colour of the text around them.
    let names: BTreeSet<_> = files()
        .filter(|file| wanted.contains(&*file.name))
        .map(|file| parts(file).0)
        .collect();
    let fonts: BTreeSet<_> = files()
        .filter(|file| file.content_type == "font/woff2")
        .map(|file| parts(file).0)
        .collect();
    let marks = ["glyph.svg", "lockup-horizontal.svg"].map(str::to_owned);
    assert_eq!(names, fonts.into_iter().chain(marks).collect());
}

#[test]
fn an_address_that_is_not_ours_stays_as_it_is() {
    for own in [
        ".a{background:url(\"https://example.org/plan.svg\")}",
        ".a{background:url(plan.svg)}",
        ".a{background:url(",
    ] {
        assert!(rules(own).ends_with(own), "{own}");
    }
}

#[test]
fn the_rules_of_an_app_come_last_and_win() {
    let own = ".or-btn{border-radius:0}";
    let rules = rules(own);
    assert!(rules.ends_with(own));
    // Tokens first, then the plain elements, then the components.
    let place = |part: &str| rules.find(part).expect(part);
    assert!(place("--terracotta:") < place("\na:hover"));
    assert!(place("\na:hover") < place("\n.or-btn "));
}

#[test]
fn comments_stay_here_and_everything_else_is_sent() {
    // What somebody writes, and what a browser gets of it.
    for (written, sent) in [
        ("a{}/* why */b{}", "a{}b{}"),
        ("a{}/* one *//* two */b{}", "a{}b{}"),
        ("a{}/***/b{}", "a{}b{}"),
        ("a{width:calc(1px / 2)}", "a{width:calc(1px / 2)}"),
        // In a text it is no comment, wherever the text ends.
        ("a{content:'/* x */'}", "a{content:'/* x */'}"),
        ("a{content:\"it's /* x */\"}", "a{content:\"it's /* x */\"}"),
        ("a{content:'\\'/* x */'}", "a{content:'\\'/* x */'}"),
        ("a{content:'x'}/* why */", "a{content:'x'}"),
        // A browser reads on to the end as well.
        ("a{}/* why", "a{}"),
    ] {
        assert!(
            rules(written).ends_with(&format!("}}\n{sent}")),
            "{written}"
        );
    }
    assert!(!rules("").contains("/*"));
}

#[test]
fn a_page_finds_the_files_where_the_server_puts_them() {
    assert!(FOLDER.starts_with('/') && FOLDER.ends_with('/'));
    let logo = openrunic_ui::Logo {
        theme: openrunic_ui::LogoTheme::Dark,
        ..openrunic_ui::Logo::default()
    };
    let logo = crate::support::shown(logo);
    let address = logo.attribute("img", "src").unwrap();
    let name = address.strip_prefix(FOLDER).unwrap();
    assert!(files().any(|file| file.name == name));
}
