//! The examples in the README are pieces of real pages and of their tests, so they go on being true.

use std::fs;
use std::path::Path;

use crate::sources::{crates, sources};

/// The lines that say something, without how far they are indented.
fn plain(text: &str) -> String {
    let lines: Vec<_> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    lines.join("\n")
}

#[test]
fn every_example_is_a_piece_of_something_that_runs() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let readme = fs::read_to_string(here.join("README.md")).unwrap();
    let mut real = Vec::new();
    for folder in crates() {
        for part in ["src", "tests"] {
            real.extend(
                sources(&folder.join(part))
                    .into_iter()
                    .map(|(_, source)| plain(&source)),
            );
        }
    }
    let examples: Vec<_> = readme
        .split("```rust\n")
        .skip(1)
        .filter_map(|example| example.split_once("\n```").map(|(example, _)| example))
        .collect();
    assert!(
        examples.len() > 10,
        "the README has {} examples",
        examples.len()
    );
    let mut invented = Vec::new();
    for example in examples {
        // This stands for what was left out.
        for piece in example
            .split("// ...")
            .map(plain)
            .filter(|piece| !piece.is_empty())
        {
            if !real.iter().any(|source| source.contains(&piece)) {
                invented.push(piece);
            }
        }
    }
    assert!(
        invented.is_empty(),
        "nowhere in the sources:\n\n{}",
        invented.join("\n\n")
    );
}
