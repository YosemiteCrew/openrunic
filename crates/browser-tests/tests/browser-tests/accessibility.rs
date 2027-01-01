//! Whether a page that somebody cannot use is noticed.

use crate::support::{folder, on, rules, why};
use openrunic_browser_tests::{Failure, Page, Rules, Wanted};
use std::fs;

/// A picture without words, and a text nobody with weak eyes can read.
const BROKEN: &str = "<main><h1>Schedule</h1><img src=data:, class=logo>
    <p style='color:#999;background:#fff'>Room 1</p>
    <p class=off style='color:#999;background:#fff'>Room 2</p></main>";

fn check(page: &mut Page<'_>, wanted: &Wanted) -> Result<(), Failure> {
    page.check_accessibility("Schedule", &rules().0, wanted)?;
    page.is_well()
}

fn wcag() -> Wanted {
    Wanted {
        sets: vec!["wcag2a".to_owned(), "wcag2aa".to_owned()],
        ..Wanted::default()
    }
}

#[test]
fn everything_that_is_wrong_is_said_with_where_it_is_and_what_to_do() {
    on(BROKEN, |page| {
        let why = why(check(page, &wcag()));
        for part in [
            "not everybody can use \"Schedule\":\n\n",
            "  critical: Images must have alternative text\n    rule image-alt (1 elements)\n      <img \
             src=\"data:,\" class=\"logo\">\n        Fix any of the following: ",
            "    rule color-contrast (2 elements)\n",
            "Each one is a person who cannot use this screen.",
        ] {
            assert!(why.contains(part), "{part}: {why}");
        }
    });
}

/// A test goes on after it, so that it says everything that is wrong and not only the first thing.
#[test]
fn a_broken_rule_fails_at_the_end_and_not_at_once() {
    on(BROKEN, |page| {
        page.check_accessibility("Schedule", &rules().0, &wcag())
            .unwrap();
        why(page.is_well());
    });
}

#[test]
fn a_page_everybody_can_use_passes_and_the_rules_leave_nothing_on_it() {
    on("<main><h1>Schedule</h1><p>Room 1</p></main>", |page| {
        check(page, &Wanted::default()).unwrap();
        assert_eq!(page.evaluate("typeof axe").unwrap(), "undefined");
    });
}

/// While it fades in, a dialog has the colours of what is behind it as well.
#[test]
fn what_is_still_coming_in_is_judged_once_it_is_there() {
    let coming = "<main><h1>Schedule</h1><p style='animation:in 3s'>Room 1</p>
        <p style='animation:wait 1s infinite'>Loading</p></main>
        <style>p{color:#555;background:#fff} @keyframes in{from{opacity:.2}} @keyframes wait{to{opacity:1}}</style>";
    on(coming, |page| check(page, &wcag()).unwrap());
}

#[test]
fn a_rule_can_be_left_out_for_a_reason_or_look_at_a_part() {
    let known = |rule: &str| vec![(rule.to_owned(), "it is being changed".to_owned())];
    on(BROKEN, |page| {
        let one = Wanted {
            tolerated: known("image-alt"),
            ..wcag()
        };
        let why = why(check(page, &one));
        assert!(!why.contains("image-alt"), "{why}");
        assert!(why.contains("rule color-contrast (2 elements)"), "{why}");
    });
    on(BROKEN, |page| {
        let narrowed = Wanted {
            narrowed: vec![("color-contrast".to_owned(), ":not(.off)".to_owned())],
            tolerated: known("image-alt"),
            ..wcag()
        };
        let why = why(check(page, &narrowed));
        assert!(why.contains("rule color-contrast (1 elements)"), "{why}");
        // The next check knows nothing of it.
        let both = Wanted {
            tolerated: [known("image-alt"), known("color-contrast")].concat(),
            ..wcag()
        };
        check(page, &both).unwrap();
    });
}

/// Without a set, every rule counts, also those no law asks for.
#[test]
fn all_rules_are_more_than_those_of_a_set() {
    let markup = "<main><h1>Schedule</h1><h3>Morning</h3></main>";
    on(markup, |page| {
        check(page, &wcag()).unwrap();
        let why = why(check(page, &Wanted::default()));
        assert!(why.contains("rule heading-order"), "{why}");
    });
}

#[test]
fn rules_that_are_not_the_ones_that_were_chosen_are_fetched_again() {
    let folder = folder("rules");
    let first = Rules::fetch(&folder);
    assert!(first.is_ok());
    let entries = || -> Vec<_> { fs::read_dir(&folder).unwrap().flatten().collect() };
    let [package] = entries().try_into().unwrap();
    let genuine = fs::read(package.path()).unwrap();
    fs::write(package.path(), [genuine.as_slice(), b"and more"].concat()).unwrap();
    assert!(Rules::fetch(&folder).is_ok());
    assert_eq!(fs::read(package.path()).unwrap(), genuine);
    assert_eq!(entries().len(), 1);
}

#[test]
fn a_run_without_rules_is_no_pass() {
    let place = folder("no-rules").join("file");
    fs::write(&place, "").unwrap();
    let Err(failure) = Rules::fetch(&place) else {
        panic!("there is no folder to put them in");
    };
    assert!(
        failure.to_string().starts_with("could not run: "),
        "{failure}"
    );
}
