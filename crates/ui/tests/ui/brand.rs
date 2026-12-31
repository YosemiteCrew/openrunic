//! The marks of openrunic.

use crate::support::{Shown, attributes, shown};
use openrunic_ui::{FOLDER, Glyph, Logo, LogoTheme, LogoVariant, files};

/// What a mark looks like as a file: its name, the box it is drawn in and the colour of its strokes.
const BUILDS: [(&str, &str, &str); 8] = [
    ("glyph", "0 0 240 240", "currentColor"),
    ("glyph-bone", "0 0 240 240", "#F5EFE6"),
    ("glyph-espresso", "0 0 240 240", "#2E211A"),
    ("lockup-horizontal", "0 0 480 132", "currentColor"),
    ("lockup-horizontal-dark", "0 0 480 132", "#F5EFE6"),
    ("lockup-horizontal-light", "0 0 480 132", "#2E211A"),
    ("lockup-stacked-dark", "0 0 320 280", "#F5EFE6"),
    ("lockup-stacked-light", "0 0 320 280", "#2E211A"),
];

/// What a file is called without the fingerprint and the ending it is served with.
fn own_name(name: &str) -> &str {
    name.rsplit_once('-').expect("it has a fingerprint").0
}

#[test]
fn every_build_is_the_approved_drawing_in_its_own_colour() {
    let mut found = Vec::new();
    for file in files().filter(|file| file.content_type == "image/svg+xml") {
        let name = own_name(&file.name);
        let drawing = Shown::page(str::from_utf8(&file.bytes).unwrap());
        let view_box = drawing.attribute("svg", "viewBox").unwrap().to_owned();
        let strokes = drawing.all("line");
        let mut colours: Vec<_> = strokes.iter().map(|line| line.attr("stroke")).collect();
        assert_eq!(colours.len(), 6, "{name}");
        colours.dedup();
        assert_eq!(colours.len(), 1, "{name}");
        found.push((name, view_box, colours[0].unwrap().to_owned()));
    }
    found.sort_unstable();
    let builds = BUILDS.map(|(name, view_box, colour)| (name, view_box.into(), colour.into()));
    assert_eq!(found, builds);
}

#[test]
fn the_logo_is_a_picture_with_the_name_and_the_proportions_of_its_drawing() {
    // The build, which file it is, or none if it takes the colour of the text around it, and how wide it
    // is at a height of 132 pixels.
    let (horizontal, stacked) = (LogoVariant::Horizontal, LogoVariant::Stacked);
    let (ink, light, dark) = (LogoTheme::Ink, LogoTheme::Light, LogoTheme::Dark);
    for (variant, theme, file, width) in [
        (horizontal, ink, None, "480"),
        (horizontal, light, Some("lockup-horizontal-light"), "480"),
        (horizontal, dark, Some("lockup-horizontal-dark"), "480"),
        // There is no such build in the colour of the text.
        (stacked, ink, Some("lockup-stacked-light"), "151"),
        (stacked, light, Some("lockup-stacked-light"), "151"),
        (stacked, dark, Some("lockup-stacked-dark"), "151"),
        (LogoVariant::Glyph, ink, None, "132"),
        (LogoVariant::Glyph, light, Some("glyph-espresso"), "132"),
        (LogoVariant::Glyph, dark, Some("glyph-bone"), "132"),
    ] {
        let logo = shown(Logo {
            variant,
            theme,
            height: 132,
        });
        let size = format!(".or-logo[width='{width}'][height='132']");
        match file {
            Some(file) => {
                let picture = format!("img{size}.or-logo--image[alt=openrunic]");
                let address = logo.attribute(&picture, "src").unwrap();
                let name = address.strip_prefix(FOLDER).unwrap();
                assert_eq!(own_name(name), file);
                assert!(files().any(|served| served.name == name));
            }
            None => {
                let mask = format!("svg{size}.or-logo--mask[role=img][aria-label=openrunic]");
                assert!(logo.has(&mask), "{variant:?}");
                let is_the_mark = logo.has(".or-logo--glyph");
                assert_eq!(is_the_mark, variant == LogoVariant::Glyph);
            }
        }
    }
    assert!(shown(Logo::default()).has("svg.or-logo--mask[width='116'][height='32']"));
}

#[test]
fn the_mark_stands_still_and_is_called_openrunic() {
    for size in [16, 32, 48, 96] {
        let glyph = shown(Glyph {
            size,
            ..Glyph::default()
        });
        assert!(glyph.has("span.or-glyph[role=img][aria-label=openrunic]:not(.or-glyph--animate)"));
        let track = format!("svg.or-glyph__track[width='{size}'][height='{size}']:only-child");
        assert!(glyph.has(&track));
    }
    assert!(shown(Glyph::default()).has("svg[width='48']"));
}

#[test]
fn the_mark_draws_its_six_strokes_while_something_loads() {
    let glyph = shown(Glyph {
        loading: "Loading the schedule",
        ..Glyph::default()
    });
    assert_eq!(
        glyph.name(".or-glyph--animate[role=img]"),
        "Loading the schedule"
    );
    assert_eq!(
        glyph.all("svg.or-glyph__track ~ .or-glyph__stroke").len(),
        6
    );
    assert_eq!(
        attributes(&glyph.one("span[role=img]")),
        ["aria-label", "class", "role"]
    );
}
