//! Finding a component of the design system that nobody can look at.

use crate::support::Repository;
use openrunic_xtask::Failure;
use openrunic_xtask::gallery::run;

/// A library with a button, which its gallery shows, and with this in another file of each.
fn with(component: &str, example: &str) -> Repository {
    Repository::new()
        .with(
            "crates/ui/src/actions.rs",
            "/// The button.\npub struct Button<'a> {\n}\n\nimpl ToHtml for Button<'_> {\n}\n",
        )
        .with("crates/ui/src/surfaces.rs", component)
        .with(
            "crates/ui/src/gallery/stories/actions.rs",
            "fn button() -> Component {\n    Component {\n        group: \"Actions\",\n        \
             name: \"Button\",\n        about: \"What somebody presses.\",\n        \
             stories: vec![\n            Story::new(\"Default\", \"\", body),\n        ],\n    }\n}\n",
        )
        .with("crates/ui/src/gallery/stories/surfaces.rs", example)
}

fn missing(made: &Repository) -> Vec<String> {
    match run(made.path(), &[]) {
        Ok(()) => vec![],
        Err(Failure::Found(report)) => {
            let lines = report.lines().filter_map(|line| line.strip_prefix("  "));
            lines.map(str::to_owned).collect()
        }
        Err(refused) => panic!("it did not look: {refused:?}"),
    }
}

const CARD: &str = "pub struct Card<'a, T> {\n}\n\nimpl<T: ToHtml> ToHtml for Card<'_, T> {\n}\n";
const EXAMPLE: &str = "Component { group: \"Surfaces\", name: \"Card\", about: \"Paper.\", \
                       stories: vec![middle(card)] }\n";

#[test]
fn a_component_without_an_example_is_found() {
    assert_eq!(missing(&with(CARD, "")), ["Card"]);
    assert_eq!(missing(&with(CARD, EXAMPLE)), [""; 0]);
    // The name of a story, or of a field in one, is not that of a component.
    assert_eq!(
        missing(&with(CARD, "Story { name: \"Card\", about: \"\" }")),
        ["Card"]
    );
    assert_eq!(
        missing(&with(CARD, &EXAMPLE.replace("Card", "Cards"))),
        ["Card"]
    );
}

#[test]
fn one_that_is_listed_without_any_example_is_found_as_well() {
    let empty = EXAMPLE.replace("middle(card)", "");
    assert_eq!(missing(&with(CARD, &empty)), ["Card"]);
}

#[test]
fn what_no_page_can_use_or_draw_is_no_component() {
    for component in [
        // Another component draws it for itself.
        "struct Label<'a> {\n}\n\nimpl ToHtml for Label<'_> {\n}\n",
        "pub(crate) struct Label<'a> {\n}\n\nimpl ToHtml for Label<'_> {\n}\n",
        // A column belongs to a table, and only the table is drawn.
        "pub struct Column<'a, T> {\n}\n",
    ] {
        assert_eq!(missing(&with(component, "")), [""; 0], "{component}");
    }
    let drawn = "pub enum Mark {\n}\n\nimpl ToHtml for Mark {\n}\n";
    assert_eq!(missing(&with(drawn, "")), ["Mark"]);
    // The frame around the examples is not a part of the library.
    assert_eq!(missing(&with("", drawn)), [""; 0]);
}

#[test]
fn a_library_that_is_not_there_is_refused() {
    let made = Repository::new().with("packages/ui/src/actions.rs", CARD);
    let Err(Failure::CouldNotRun(why)) = run(made.path(), &[]) else {
        panic!("it passed without a component");
    };
    assert!(
        why.starts_with("there is no component in crates/ui/src/"),
        "{why}"
    );
}
