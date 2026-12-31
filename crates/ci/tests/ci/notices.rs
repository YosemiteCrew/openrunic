//! The file with the licences of what is linked into our programs.
//!
//! It is made of packages that do not exist, from a cargo that says what the test has written down for it. Once it is
//! made for our images, as their Dockerfiles do it.

use crate::support::{Ran, Runner};
use std::fs;
use std::path::Path;
use std::process::Command;

/// What cargo says of a crate of ours.
const OURS: &str = "openrunic-api v0.1.0 (/repo/crates/api)|AGPL-3.0-only\n";

/// A licence that somebody grants. It is longer than a note that only names one.
fn licence(owner: &str) -> String {
    let terms = ["Pass it on, and this text with it."; 20].join("\n");
    format!("Copyright {owner}\n\n{terms}")
}

/// A computer on which an image is built: with cargo, which answers with what is in `trees/<package>`, with rustc, and
/// with the texts that are needed whatever is linked.
fn build() -> Runner {
    let rustc = r#"case "$*" in --version) echo "rustc 9.9.9";; "--print sysroot") echo "$here/rust";; esac"#;
    Runner::new()
        .with_program(
            "cargo",
            r#"echo "$*" >> "$here/asked"; cat "$here/trees/$4""#,
        )
        .with_program("rustc", rustc)
        .with(
            "rust/share/doc/rust/licenses/Apache-2.0.txt",
            "Apache's text",
        )
        .with(
            "rust/share/doc/rust/licenses/Unicode-3.0.txt",
            "Unicode's text",
        )
        .with(
            "work/crates/ci/licences/compiler_builtins.txt",
            "LLVM's text",
        )
        .with("work/crates/ci/licences/musl.txt", "musl's text")
        .with("cargo/registry/src/crates/.cargo-ok", "")
}

/// Puts a package where cargo unpacks the sources, with these files.
fn with_package(runner: Runner, package: &str, files: &[(&str, &str)]) -> Runner {
    let place = format!("cargo/registry/src/crates/{package}");
    let manifest = [("Cargo.toml", "[package]\n")];
    let files = manifest.iter().chain(files);
    files.fold(runner, |runner, (file, text)| {
        runner.with(&format!("{place}/{file}"), text)
    })
}

/// Has the file made for the programs of these packages.
fn notices(runner: &Runner, programs: &[&str]) -> Ran {
    let home = runner.path().join("cargo");
    let arguments = [&["notices", "notices.txt"], programs].concat();
    runner.ci(&arguments, &[("CARGO_HOME", home.to_str().unwrap())])
}

/// The file, without what it begins with.
fn made(runner: &Runner) -> String {
    let file = runner.read("work/notices.txt");
    let begins = "What the programs of openrunic are made of besides its own code\n";
    assert!(file.starts_with(begins), "{file}");
    let (_, file) = file.split_once("THIRD-PARTY-NOTICES.md.\n\n").unwrap();
    file.to_owned()
}

/// What went wrong, which is all that was said, and no file was made.
fn refused(runner: &Runner, code: i32) -> String {
    let ran = notices(runner, &["openrunic-api"]);
    assert_eq!(ran.code, Some(code), "{ran:?}");
    assert_eq!(runner.read("work/notices.txt"), "");
    ran.out
        .trim_end()
        .replace(&runner.path().display().to_string(), "$here")
}

#[test]
fn a_text_that_several_share_stands_once_below_all_their_names() {
    let (theirs, own) = (
        licence("2026 Testina Patientsson"),
        licence("2025 Placeholder Nullsson"),
    );
    let runner = build()
        .with(
            "trees/openrunic-api",
            format!(
                "{OURS}zebra v1.0.0|MIT\nant v2.1.0 (proc-macro)|MIT OR ISC\nzebra v1.0.0|MIT (*)\n"
            ),
        )
        .with(
            "trees/openrunic-web",
            "openrunic-macros v0.1.0 (proc-macro) (/repo/crates/macros)|AGPL-3.0-only\n\
             bee v0.3.0+4|ISC\nant v2.1.0 (proc-macro)|MIT OR ISC (*)\n",
        );
    let runner = with_package(
        runner,
        "zebra-1.0.0",
        &[("LICENSE", &format!("\n  {theirs}\n\n"))],
    );
    let runner = with_package(
        runner,
        "ant-2.1.0",
        &[("LICENSE-ISC", &own), ("LICENSE-MIT", &theirs)],
    );
    let runner = with_package(runner, "bee-0.3.0+4", &[("LICENSE", &own)]);

    let ran = notices(&runner, &["openrunic-api", "openrunic-web"]);
    assert_eq!(ran.out, "notices.txt: 6 names, 6 texts.\n");
    assert_eq!(ran.code, Some(0));
    let line = "-".repeat(80);
    assert_eq!(
        made(&runner),
        format!(
            "\
The standard library of rustc 9.9.9: (MIT OR Apache-2.0) AND Unicode-3.0
ant 2.1.0: MIT OR ISC
bee 0.3.0+4: ISC
compiler_builtins: MIT AND Apache-2.0 WITH LLVM-exception AND (MIT OR Apache-2.0)
musl: MIT
zebra 1.0.0: MIT

{line}
The standard library of rustc 9.9.9
{line}

Apache's text

{line}
ant 2.1.0
bee 0.3.0+4
{line}

{own}

{line}
ant 2.1.0
zebra 1.0.0
{line}

{theirs}

{line}
compiler_builtins
{line}

LLVM's text

{line}
The standard library of rustc 9.9.9
{line}

Unicode's text

{line}
musl
{line}

musl's text
"
        )
    );
}

#[test]
fn the_file_does_not_depend_on_what_was_read_first() {
    let [first, second] = [["ant", "bee", "cat"], ["cat", "ant", "bee"]].map(|names| {
        let tree = |name| format!("{OURS}{name} v1.0.0|MIT\n");
        let runner = names.iter().fold(build(), |runner, name| {
            let runner = runner.with(&format!("trees/{name}"), tree(name));
            with_package(
                runner,
                &format!("{name}-1.0.0"),
                &[("LICENSE", &licence(name))],
            )
        });
        assert_eq!(notices(&runner, &names).code, Some(0));
        made(&runner)
    });
    assert_eq!(first, second);
}

#[test]
fn a_package_that_is_there_in_two_versions_is_named_with_both() {
    let runner = build().with("trees/openrunic-api", "ant v1.0.0|MIT\nant v2.0.0|ISC\n");
    let (one, two) = (
        licence("2025 Placeholder Nullsson"),
        licence("2026 Placeholder Nullsson"),
    );
    let runner = with_package(runner, "ant-1.0.0", &[("LICENSE", &one)]);
    let runner = with_package(runner, "ant-2.0.0", &[("LICENSE", &two)]);
    assert_eq!(notices(&runner, &["openrunic-api"]).code, Some(0));
    let made = made(&runner);
    let line = "-".repeat(80);
    assert!(
        made.contains("\nant 1.0.0: MIT\nant 2.0.0: ISC\n"),
        "{made}"
    );
    assert!(
        made.contains(&format!("\nant 1.0.0\n{line}\n\n{one}\n")),
        "{made}"
    );
    assert!(
        made.contains(&format!("\nant 2.0.0\n{line}\n\n{two}\n")),
        "{made}"
    );
}

#[test]
fn cargo_is_asked_for_what_is_linked_and_for_the_computer_that_it_is_built_for() {
    let runner = build()
        .with("trees/openrunic-api", OURS)
        .with("trees/openrunic-client", OURS);
    let ran = notices(
        &runner,
        &["openrunic-api", "openrunic-client@wasm32-unknown-unknown"],
    );
    assert_eq!(ran.code, Some(0));
    assert_eq!(
        runner.read("asked"),
        "tree --locked -p openrunic-api -e normal --prefix none --format {p}|{l}\n\
         tree --locked -p openrunic-client -e normal --prefix none --format {p}|{l} \
         --target wasm32-unknown-unknown\n"
    );
}

#[test]
fn every_file_with_terms_is_found() {
    let files = [
        "LICENSE-MIT",
        "Licence.md",
        "copying",
        "COPYRIGHT",
        "NOTICE.txt",
        "UNLICENSE",
        // What `license-file` names, whatever that is called.
        "legal/terms.txt",
        "licenses/Beerware",
        "src/tables/LICENSE-UNICODE",
    ];
    let runner = build().with("trees/openrunic-api", "ant v1.0.0|\n");
    let runner = files.iter().fold(runner, |runner, file| {
        with_package(runner, "ant-1.0.0", &[(file, &licence(file))])
    });
    let manifest = "[package]\nname = \"ant\"\nlicense-file = \"legal/terms.txt\"\n";
    let others = [
        "README.md",
        "src/license.rs",
        "legal/other.txt",
        "src/old-license",
    ];
    let runner = others.iter().fold(runner, |runner, file| {
        with_package(runner, "ant-1.0.0", &[(file, "This is no licence.")])
    });
    let runner = runner.with("cargo/registry/src/crates/ant-1.0.0/Cargo.toml", manifest);

    let ran = notices(&runner, &["openrunic-api"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let made = made(&runner);
    // Its author has given it no licence that has a name.
    assert!(made.contains("\nant 1.0.0: see below\n"), "{made}");
    for file in files {
        assert!(made.contains(&licence(file)), "{file}: {made}");
    }
    assert!(!made.contains("This is no licence."), "{made}");
}

/// It is an old one, and nearly all of those are in Latin-1.
#[test]
fn a_text_that_is_not_in_utf8_keeps_the_name_of_its_author() {
    let runner = build().with("trees/openrunic-api", "ant v1.0.0|MIT\n");
    let text = licence("1999 Bj\u{f6}rn Nullsson");
    let latin: Vec<u8> = text
        .chars()
        .map(|sign| u8::try_from(sign).unwrap())
        .collect();
    assert!(String::from_utf8(latin.clone()).is_err());
    let runner = with_package(runner, "ant-1.0.0", &[])
        .with("cargo/registry/src/crates/ant-1.0.0/LICENSE", latin);
    assert_eq!(notices(&runner, &["openrunic-api"]).code, Some(0));
    assert!(made(&runner).contains(&text));
}

#[test]
fn a_package_without_a_text_has_the_one_that_was_copied_from_its_repository() {
    let copied = licence("2026 Testina Patientsson");
    let runner = build()
        .with("trees/openrunic-api", "ant v1.0.0|MIT\nbee v1.0.0|MIT\n")
        .with("work/crates/ci/licences/ant.txt", &copied)
        .with("work/crates/ci/licences/bee.txt", &copied);
    let runner = with_package(runner, "ant-1.0.0", &[]);
    // This is what is left of a link when a package was packed on Windows.
    let runner = with_package(runner, "bee-1.0.0", &[("LICENSE", "../LICENSE-MIT")]);
    assert_eq!(notices(&runner, &["openrunic-api"]).code, Some(0));
    let (made, line) = (made(&runner), "-".repeat(80));
    let shared = format!("\n{line}\nant 1.0.0\nbee 1.0.0\n{line}\n\n{copied}\n");
    assert!(made.contains(&shared), "{made}");
}

#[test]
fn a_package_without_any_text_is_refused_and_it_is_said_where_one_belongs() {
    let runner = build().with("trees/openrunic-api", "ant v1.0.0|MIT\n");
    let runner = with_package(runner, "ant-1.0.0", &[("LICENSE", "MIT OR Apache-2.0")]);
    assert_eq!(
        refused(&runner, 1),
        "::error::ant brings no text of its licence. Copy it from the repository of ant to \
         crates/ci/licences/ant.txt."
    );
}

#[test]
fn a_text_that_nothing_needs_any_more_is_refused() {
    let unneeded = "::error::crates/ci/licences/ant.txt is not needed any more: ant is not linked, or brings its \
                    licence itself. Remove it.";
    let copied = licence("2026 Testina Patientsson");
    let runner = || build().with("work/crates/ci/licences/ant.txt", &copied);

    let gone = runner().with("trees/openrunic-api", OURS);
    assert_eq!(refused(&gone, 1), unneeded);

    let mended = runner().with("trees/openrunic-api", "ant v1.0.1|MIT\n");
    let mended = with_package(mended, "ant-1.0.1", &[("LICENSE", &copied)]);
    assert_eq!(refused(&mended, 1), unneeded);
}

#[test]
fn a_package_that_is_from_somewhere_else_is_refused() {
    for origin in [
        "(https://example.org/ant.git#0123abcd)",
        "(registry `https://example.org/index`)",
    ] {
        for kind in ["", "(proc-macro) "] {
            let tree = format!("{OURS}ant v1.0.0 {kind}{origin}|MIT\n");
            let runner = build().with("trees/openrunic-api", tree);
            let runner = with_package(runner, "ant-1.0.0", &[("LICENSE", &licence("nobody"))]);
            assert_eq!(
                refused(&runner, 1),
                format!(
                    "::error::ant 1.0.0 is not from crates.io but {origin}, and no licence is looked for there. Take \
                     one from crates.io."
                )
            );
        }
    }
}

#[test]
fn a_package_whose_sources_are_not_there_could_not_be_looked_at() {
    let runner = build().with("trees/openrunic-api", "ant v1.0.0|MIT\n");
    let runner = with_package(runner, "ant-1.0.1", &[("LICENSE", &licence("nobody"))]);
    assert_eq!(
        refused(&runner, 2),
        "::error::notices could not run: cargo has no folder ant-1.0.0. `cargo fetch --locked` brings it."
    );
}

#[test]
fn an_answer_that_names_no_package_is_not_taken_for_a_good_one() {
    for (answer, why) in [
        ("", "cargo tree has nothing to say about openrunic-api."),
        (
            "ant v1.0.0\n",
            "cargo tree says `ant v1.0.0`, which is no package.",
        ),
        (
            "\nant v1.0.0|MIT\n",
            "cargo tree says ``, which is no package.",
        ),
        (
            "ant|MIT (*)\n",
            "cargo tree says `ant|MIT (*)`, which is no package.",
        ),
    ] {
        let runner = build().with("trees/openrunic-api", answer);
        let runner = with_package(runner, "ant-1.0.0", &[("LICENSE", &licence("nobody"))]);
        assert_eq!(
            refused(&runner, 2),
            format!("::error::notices could not run: {why}")
        );
    }
}

#[test]
fn what_cannot_be_asked_or_read_ends_it() {
    let good = || build().with("trees/openrunic-api", OURS);
    let fails = r#"echo "no such thing" >&2; exit 101"#;
    let without = |file: &str| {
        let runner = good();
        fs::remove_file(runner.path().join(file)).unwrap();
        runner
    };
    let missing = "No such file or directory (os error 2)";
    for (runner, why) in [
        (
            good().with_program("cargo", fails),
            "cargo failed: no such thing".to_owned(),
        ),
        (
            good().with_program("rustc", fails),
            "rustc failed: no such thing".to_owned(),
        ),
        (
            without("rust/share/doc/rust/licenses/Apache-2.0.txt"),
            format!("$here/rust/share/doc/rust/licenses/Apache-2.0.txt: {missing}"),
        ),
        (
            without("rust/share/doc/rust/licenses/Unicode-3.0.txt"),
            format!("$here/rust/share/doc/rust/licenses/Unicode-3.0.txt: {missing}"),
        ),
    ] {
        assert_eq!(
            refused(&runner, 2),
            format!("::error::notices could not run: {why}")
        );
    }
    for name in ["compiler_builtins", "musl"] {
        let refused = refused(&without(&format!("work/crates/ci/licences/{name}.txt")), 1);
        assert!(
            refused.starts_with(&format!("::error::{name} brings no text")),
            "{refused}"
        );
    }
}

#[test]
fn without_a_file_and_a_package_it_says_what_it_needs() {
    for arguments in [["notices"].as_slice(), &["notices", "notices.txt"]] {
        let runner = build();
        let ran = runner.ci(arguments, &[]);
        assert_eq!(ran.code, Some(2));
        let usage = "usage: cargo ci notices <file> <package>[@<target>]...";
        assert_eq!(
            ran.out,
            format!("::error::notices could not run: {usage}\n")
        );
        assert_eq!(runner.read("work/notices.txt"), "");
    }
}

#[test]
fn a_file_that_cannot_be_written_is_said() {
    let runner = build().with("trees/openrunic-api", OURS);
    let home = runner.path().join("cargo");
    let ran = runner.ci(
        &["notices", "nowhere/notices.txt", "openrunic-api"],
        &[("CARGO_HOME", home.to_str().unwrap())],
    );
    assert_eq!(ran.code, Some(2));
    let why = "nowhere/notices.txt: No such file or directory (os error 2)";
    assert_eq!(ran.out, format!("::error::notices could not run: {why}\n"));
}

/// Most people have never set it.
#[test]
fn without_a_place_of_its_own_cargo_is_in_the_home_of_whoever_is_there() {
    let text = licence("2026 Testina Patientsson");
    let runner = build()
        .with("trees/openrunic-api", "ant v1.0.0|MIT\n")
        .with("home/.cargo/registry/src/crates/ant-1.0.0/Cargo.toml", "")
        .with("home/.cargo/registry/src/crates/ant-1.0.0/LICENSE", &text);
    let home = runner.path().join("home");
    let variables = [("CARGO_HOME", ""), ("HOME", home.to_str().unwrap())];
    let ran = runner.ci(&["notices", "notices.txt", "openrunic-api"], &variables);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(made(&runner).contains(&text));
}

/// So it is on a computer that has never compiled one of our programs.
#[test]
fn what_cargo_only_brings_when_it_is_asked_is_found() {
    let text = licence("2026 Testina Patientsson");
    let brings = r#"mkdir -p "$CARGO_HOME/registry"
        mv "$here/brought" "$CARGO_HOME/registry/src"
        echo "ant v1.0.0|MIT""#;
    let runner = build()
        .with_program("cargo", brings)
        .with("brought/crates/ant-1.0.0/Cargo.toml", "")
        .with("brought/crates/ant-1.0.0/LICENSE", &text);
    fs::remove_dir_all(runner.path().join("cargo")).unwrap();
    let ran = notices(&runner, &["openrunic-api"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(made(&runner).contains(&text));
}

/// Made for our images by the words of their Dockerfiles. Where those leave it to the computer what a program is built
/// for, it is one of those that the images are for: on another one other packages are linked.
#[test]
fn everything_in_our_images_has_its_licence() {
    let step = include_str!("../../../api/Dockerfile").split_once(" -- notices ");
    let (step, _) = step.unwrap().1.split_once("\n\n").unwrap();
    let words = step.split_whitespace().filter(|word| *word != "\\");
    let programs = words.skip(1).map(|program| match program.split_once('@') {
        Some(_) => program.to_owned(),
        None => format!("{program}@x86_64-unknown-linux-musl"),
    });
    let runner = Runner::new();
    let ran = Command::new(env!("CARGO_BIN_EXE_ci"))
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .arg("notices")
        .arg(runner.path().join("work/notices.txt"))
        .args(programs)
        .output()
        .unwrap();
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stdout)
    );

    let made = made(&runner);
    for name in [
        "maud",
        "maud_macros",
        "aws-lc-sys",
        "wasm-bindgen",
        "bytes",
        "regex-syntax",
    ] {
        assert!(made.contains(&format!("\n{name} ")), "{name}: {made}");
    }
    for owner in [
        // Two that are in `licences`.
        "Copyright (c) 2014 Chris Wong\n",
        "Copyright \u{a9} 2005-2020 Rich Felker, et al.\n",
        // One that a package has, and one in the middle of a package.
        "Copyright (c) 2018 Carl Lerche\n",
        "Copyright (c) 2015-2020 the fiat-crypto authors",
    ] {
        assert!(made.contains(owner), "{owner}: {made}");
    }
    assert!(!made.contains("\nopenrunic"), "{made}");
}

/// What the file says about the library of Rust is true of these parts. Whoever adds one here has read its licence: it
/// may be taken under Apache-2.0 and has no NOTICE, or its text is among those that are always in the file.
#[test]
fn the_library_of_rust_has_no_part_that_nobody_has_looked_at() {
    // What is Rust's own, and what was not written for it.
    let known = [
        "alloc core panic_abort panic_unwind proc_macro profiler_builtins rustc_std_workspace_alloc \
         rustc_std_workspace_core rustc_std_workspace_std std std_detect sysroot test unwind",
        "addr2line adler2 cfg_if compiler_builtins dlmalloc getopts gimli hashbrown libc memchr miniz_oxide object \
         rustc_demangle rustc_literal_escaper",
    ];
    let known: Vec<_> = known.iter().flat_map(|names| names.split(' ')).collect();
    for target in [[].as_slice(), &["--target", "wasm32-unknown-unknown"]] {
        let mut rustc = Command::new("rustc");
        let folder = rustc
            .args(["--print", "target-libdir"])
            .args(target)
            .output()
            .unwrap();
        let folder = String::from_utf8(folder.stdout).unwrap();
        let files = fs::read_dir(Path::new(folder.trim())).unwrap();
        let files = files.map(|file| file.unwrap().file_name().into_string().unwrap());
        // As in `libstd-0123456789abcdef.rlib`.
        let parts = files.filter_map(|file| {
            let (name, _) = file
                .strip_suffix(".rlib")?
                .strip_prefix("lib")?
                .rsplit_once('-')?;
            Some(name.to_owned())
        });
        let parts: Vec<_> = parts.collect();
        assert!(parts.iter().any(|part| part == "std"), "{folder}");
        for part in parts {
            assert!(
                known.contains(&part.as_str()),
                "{part} is new in the library of Rust"
            );
        }
    }
}
