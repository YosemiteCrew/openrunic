//! The program that runs the tests of the apps, from outside: what it says, and what its exit code is.

use crate::support::{folder, page, rules, without_browser};
use openrunic_browser_tests::{Answer, Request, StandIn};
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

/// The program, told to look for these words in the names of its tests.
fn program(words: &[&str]) -> Command {
    let mut program = Command::new(env!("CARGO_BIN_EXE_openrunic-browser-tests"));
    program.args(words);
    program
        .env_remove("CI")
        .env_remove("OPENRUNIC_E2E_GALLERY_URL");
    program
}

fn printed(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn a_run_without_a_browser_is_no_pass() {
    let run = program(&[])
        .env("OPENRUNIC_E2E_BROWSER", "/no/such/browser")
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(2));
    let said = printed(&run);
    assert!(
        said.contains("could not run: there is no browser."),
        "{said}"
    );
    // Nobody has looked anywhere else.
    assert!(said.contains("Looked for /no/such/browser\n"), "{said}");
}

#[test]
fn a_run_that_cannot_fetch_the_accessibility_rules_is_no_pass() {
    // Nobody answers at this address, so nothing gets out.
    let run = program(&["components"])
        .env("CARGO_TARGET_DIR", folder("offline"))
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(2));
    let said = printed(&run);
    assert!(
        said.contains("could not run: the accessibility rules cannot be had: curl"),
        "{said}"
    );

    // A computer without the program that fetches them.
    let run = program(&["components"])
        .env("CARGO_TARGET_DIR", folder("without-curl"))
        .env("PATH", "/no/such/folder")
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(2));
    let said = printed(&run);
    let expected = "could not run: the accessibility rules cannot be had: No such file";
    assert!(said.contains(expected), "{said}");
}

/// A gallery with a page for each of these examples.
fn gallery(examples: &'static [(&str, &str)]) -> StandIn {
    StandIn::start(move |request: &Request| {
        let links = examples.iter().enumerate();
        let links = links.map(|(at, (name, _))| format!("<li><a href=/{at}>{name}</a>"));
        let index = format!(
            "<h1>Gallery</h1><a href=/>Top</a><ul>{}</ul>",
            links.collect::<String>()
        );
        let at = request.address.trim_start_matches('/').parse::<usize>();
        match at.ok().and_then(|at| examples.get(at)) {
            Some((_, markup)) => page(markup),
            None if request.address == "/" => page(&index),
            None => Answer::json(404, &"nothing here".into()),
        }
    })
    .unwrap()
}

/// A folder for the results of one test, with the rules in it so that they need not be fetched again.
fn target(name: &str) -> PathBuf {
    let target = folder(name);
    let (_, rules) = rules();
    fs::create_dir(target.join("accessibility-rules")).unwrap();
    for package in fs::read_dir(rules).unwrap().flatten() {
        let place = target.join("accessibility-rules").join(package.file_name());
        fs::copy(package.path(), place).unwrap();
    }
    target
}

/// Runs what has this word in its name with these settings: the exit code, and what was printed.
fn run(name: &str, word: &str, settings: &[(&str, &str)]) -> (Option<i32>, String) {
    let target = target(name);
    let mut run = program(&[word]);
    run.envs(settings.iter().copied())
        .env("CARGO_TARGET_DIR", &target);
    let run = without_browser(|| run.output().unwrap());
    (run.status.code(), printed(&run))
}

fn look_at(gallery: &str, name: &str) -> (Option<i32>, String) {
    run(
        name,
        "components",
        &[("OPENRUNIC_E2E_GALLERY_URL", gallery)],
    )
}

/// Nothing has to run for it, so it can be looked at the way it was written.
#[test]
fn a_gallery_may_be_a_folder_with_files_in_it() {
    let folder = folder("files");
    let page = |markup: &str| {
        let head = "<title>A page</title><link rel=stylesheet href=gallery.css>";
        format!("<!doctype html><html lang=en>{head}{markup}")
    };
    let list = page("<h1>Gallery</h1><a href=button.html>Button: Primary</a>");
    fs::write(folder.join("index.html"), list).unwrap();
    fs::write(folder.join("button.html"), page("<button>Book</button>")).unwrap();
    fs::write(
        folder.join("gallery.css"),
        "button{color:#999;background:#fff}",
    )
    .unwrap();
    let address = format!("file://{}/index.html", folder.display());
    let (code, said) = look_at(&address, "gallery-of-files");
    assert_eq!(code, Some(1), "{said}");
    // The stylesheet counts, and reading it is no mistake of the page.
    assert!(said.contains("rule color-contrast (1 elements)"), "{said}");
    assert!(!said.contains("the browser reports an error"), "{said}");
}

#[test]
fn every_component_a_gallery_lists_is_looked_at() {
    let gallery = gallery(&[
        ("Button: Primary", "<button>Book</button>"),
        (
            "Card: No overflow on a long title",
            "<div data-testid=overflow-wrapper><h3 class=or-card__title>Fits</h3></div>",
        ),
    ]);
    let (code, said) = look_at(&gallery.address(), "good-gallery");
    assert_eq!(code, Some(0), "{said}");
    assert!(
        said.contains("4 tests in 2 projects and 1 suites"),
        "{said}"
    );
}

#[test]
fn a_component_somebody_cannot_use_fails_the_run() {
    let gallery = gallery(&[
        (
            "Button: Pale",
            "<button style='color:#999;background:#fff'>Book</button>",
        ),
        (
            "Input: Switched off",
            "<label class=or-input--disabled><span style='color:#999;background:#fff'>Off</span>
             <input disabled></label>",
        ),
        (
            "Card: With a long title",
            "<h3 class=or-card__title style='width:99px;overflow:hidden'>Muchtoolongforthat</h3>",
        ),
        ("Badge: Not there", ""),
        (
            "Card: No overflow, and nothing in a narrow place",
            "<h3 class=or-card__title>Fits</h3>",
        ),
    ]);
    let (code, said) = look_at(&gallery.address(), "bad-gallery");
    assert_eq!(code, Some(1), "{said}");
    for (name, why) in [
        ("Button: Pale", "rule color-contrast (1 elements)"),
        ("Card: With a long title", "h3.or-card__title is "),
        ("Badge: Not there", "see the example: "),
        (
            "Card: No overflow, and nothing in a narrow place",
            "inside [data-testid=overflow-wrapper]: there is none.",
        ),
    ] {
        for project in ["desktop-1440", "phone-375"] {
            let failed = format!("FAILED {project} components: {name}: everybody can use it\n");
            let (_, rest) = said.split_once(&failed).expect(&said);
            let rest = rest.split("FAILED").next().unwrap();
            assert!(rest.contains(why), "{name}: {rest}");
        }
    }
    assert!(said.contains("8 of 10 tests failed."), "{said}");
}

/// GitHub shows a line of the log beside the change when it is written like this.
#[test]
fn a_failure_in_the_pipeline_is_shown_beside_the_change() {
    let gallery = gallery(&[("Badge: 50% there", "")]);
    let address = gallery.address();
    let settings = [
        ("OPENRUNIC_E2E_GALLERY_URL", address.as_str()),
        ("CI", "true"),
    ];
    let (code, said) = run("annotated", "components", &settings);
    assert_eq!(code, Some(1), "{said}");
    let title = "::error title=phone-375 components: Badge: 50%25 there: everybody can use it::";
    let (_, shown) = said.split_once(title).expect(&said);
    let shown = shown.lines().next().unwrap();
    assert!(
        shown.contains("%0A%0AWhat it looked like is in "),
        "{shown}"
    );
}

#[test]
fn a_gallery_without_examples_is_no_pass() {
    let (code, said) = look_at(&gallery(&[]).address(), "empty-gallery");
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains("lists no component"), "{said}");
}

/// Nothing can be said about pages that nobody has seen.
#[test]
fn a_run_on_something_that_is_not_there_is_no_finding() {
    let nobody = StandIn::start(|_| Answer::BreaksOff).unwrap().address();
    for (word, setting, why) in [
        (
            "components",
            "OPENRUNIC_E2E_GALLERY_URL",
            "could not be opened",
        ),
        (
            "clinical-day",
            "DATABASE_URL",
            "no practice could be opened: ",
        ),
    ] {
        let (code, said) = run("nobody", word, &[(setting, &nobody)]);
        assert_eq!(code, Some(2), "{said}");
        assert!(
            said.contains("could not run: ") && said.contains(why),
            "{said}"
        );
    }
}
