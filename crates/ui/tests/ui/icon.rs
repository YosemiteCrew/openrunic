//! The icons.

use crate::support::{classes, shown};
use openrunic_ui::{Icon, Symbol};
use std::collections::BTreeSet;

#[test]
fn an_icon_that_stands_next_to_its_word_is_not_said() {
    let icon = shown(Symbol::new(Icon::Calendar));
    assert!(icon.has("span.or-icon[aria-hidden=true]:not([role]):not([aria-label])"));
    assert!(icon.has("span > svg.lucide.lucide-calendar[aria-hidden=true]"));
}

#[test]
fn an_icon_that_stands_alone_is_a_picture_with_a_name() {
    let icon = shown(Symbol {
        label: "Verified",
        class: "claim__verified",
        ..Symbol::new(Icon::Check)
    });
    assert_eq!(
        icon.name("span.or-icon.claim__verified[role=img]"),
        "Verified"
    );
    // The span has the name, and the drawing in it would only be said once more.
    assert!(!icon.has("span[aria-hidden]"));
    assert!(icon.has("span > svg[aria-hidden=true]"));
}

#[test]
fn an_icon_is_as_large_as_it_is_told() {
    let size = |icon: Symbol| {
        let icon = shown(icon);
        let of = |name| icon.attribute("svg", name).unwrap().to_owned();
        (of("width"), of("height"))
    };
    assert_eq!(size(Symbol::new(Icon::Check)), ("20".into(), "20".into()));
    let small = Symbol {
        size: 14,
        ..Symbol::new(Icon::Check)
    };
    assert_eq!(size(small), ("14".into(), "14".into()));
}

#[test]
fn every_icon_is_a_drawing_of_its_own_in_the_stroke_of_the_brand() {
    let mut drawings = BTreeSet::new();
    let mut names = BTreeSet::new();
    for icon in Icon::ALL {
        let name = icon.name();
        let shown = shown(Symbol::new(*icon));
        let drawing = shown.one("svg");
        assert!(classes(&drawing).contains(&&*format!("lucide-{name}")));
        // Lines in the colour of the text, round at their ends, and thinner than the set has them.
        for (attribute, value) in [
            ("viewBox", "0 0 24 24"),
            ("fill", "none"),
            ("stroke", "currentColor"),
            ("stroke-width", "1.75"),
            ("stroke-linecap", "round"),
            ("stroke-linejoin", "round"),
        ] {
            assert_eq!(drawing.attr(attribute), Some(value), "{name}");
        }
        let lines = drawing.inner_html();
        assert!(!lines.is_empty(), "{name}");
        assert!(drawings.insert(lines), "{name} looks like another one");
        assert!(names.insert(name), "{name} is there twice");
        let is_a_word = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        assert!(name.chars().all(is_a_word), "{name}");
    }
    assert!(names.contains("calendar") && names.len() > 100);
}
