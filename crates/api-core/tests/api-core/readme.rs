//! The README is what everybody copies from, so what stands in it is code that is compiled and tested.

use std::{fs, path::Path};

/// Lines without what is at their ends, because an example is not as far to the right as its original.
fn lines(text: &str) -> String {
    text.lines().map(str::trim).collect::<Vec<_>>().join("\n")
}

/// Everything in the files of a folder.
fn everything_in(folder: &Path, text: &mut String) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            everything_in(&path, text);
        } else {
            text.push_str(&lines(&fs::read_to_string(path).unwrap()));
            text.push('\n');
        }
    }
}

#[test]
fn every_example_is_taken_from_code_that_runs() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut code = lines(&fs::read_to_string(here.join("tests/api-core/reports.rs")).unwrap());
    everything_in(&here.join("../api-patients/src"), &mut code);
    everything_in(&here.join("../api-patients/tests"), &mut code);
    // How the program starts is in the documentation, which is compiled as well.
    let server = fs::read_to_string(here.join("src/server.rs")).unwrap();
    code.push_str(&lines(&server.replace("///", "")));
    let readme = fs::read_to_string(here.join("README.md")).unwrap();
    let examples: Vec<_> = readme.split("```rust\n").skip(1).collect();
    assert!(examples.len() > 15, "{}", examples.len());
    for example in examples {
        let (example, _) = example.split_once("\n```").unwrap();
        assert!(
            code.contains(&lines(example)),
            "nobody runs this:\n{example}"
        );
    }
}
