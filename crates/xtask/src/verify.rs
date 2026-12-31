//! What CI asks of a change, on your own computer and before you push it.
//!
//! It has every gate that needs no scanner, no browser and no internet, in the order of what it costs, so
//! that a mistake in the wording of a document does not wait for every test to run. It stops at the first
//! one that does not pass. `docs/quality-gates.md` lists what the tests start besides cargo.
//!
//! The others are not in it, each for a reason that is written down: here for a command of cargo or of our
//! own programs, and in `only_rust.rs` for any other program and for an action. One that was only skipped
//! where its program is missing would make this green because it could not look. `cargo xtask pipelines` and
//! `cargo xtask only-rust` check that whatever CI runs is on one of these lists, so nobody learns of a gate
//! from the push that fails it.

use crate::Failure;
use std::env;
use std::path::Path;
use std::process::Command;

/// What is run, one after the other. `xtask` is what `.cargo/config.toml` calls this program.
pub const STEPS: &[&str] = &[
    "xtask empty-files",
    "xtask version-claims",
    "xtask css",
    "xtask gallery",
    "xtask exceptions",
    "xtask migrations",
    "xtask roadmap --check",
    "xtask pipelines",
    "xtask only-rust",
    "xtask sonar-settings",
    "xtask secrets",
    "xtask phi",
    "xtask format --check",
    "cargo fmt --all --check",
    "cargo clippy --workspace --all-targets --all-features --locked -- -D warnings",
    // What only a browser runs is left out of every other build.
    "cargo clippy --package openrunic-client --target wasm32-unknown-unknown --locked -- -D warnings",
    "cargo doc --workspace --no-deps --locked",
    // The tests of these two open pages in a browser.
    "cargo test --workspace --exclude openrunic-browser-tests --exclude openrunic-client-files --locked",
];

/// Everything else that CI runs with cargo or with this program, and every other task, by how the
/// command begins, and why it is not a step.
pub const LEFT_OUT: &[(&str, &str)] = &[
    // Somebody on the internet has the answer.
    (
        "xtask advisories",
        "it asks the registers that give advisories their numbers",
    ),
    (
        "xtask aikido-coverage",
        "it waits for what Aikido says about a pull request",
    ),
    (
        "xtask sonar-thresholds",
        "it reads what SonarQube Cloud published about a pull request",
    ),
    // A program that does not come with cargo, or something nobody has on their own computer.
    (
        "xtask compose",
        "it reads JSON, and yq is what makes that out of a Compose file",
    ),
    (
        "xtask coverage",
        "it needs cargo-llvm-cov and a browser, and runs every test a second time",
    ),
    ("cargo deny", "it needs cargo-deny"),
    ("xtask infrastructure", "it needs trivy"),
    (
        "xtask image-contents",
        "it reads what syft has found in an image",
    ),
    (
        "xtask packages-listed",
        "it reads what syft has found in this folder",
    ),
    ("xtask workflow-audit", "it needs zizmor"),
    (
        "xtask each",
        "what it runs is shellcheck and hadolint, which do not come with cargo",
    ),
    (
        "xtask drill",
        "it needs Docker, and works on the installation in this folder",
    ),
    (
        "xtask within",
        "it needs Docker, and works on the installation in this folder",
    ),
    (
        "cargo ops",
        "it needs Docker, and works on the installation in this folder",
    ),
    (
        "cargo run --locked --package openrunic-browser-tests",
        "it needs a browser",
    ),
    (
        "cargo test --locked --package openrunic-client-files",
        "it needs a browser",
    ),
    (
        "xtask forbidden-terms",
        "the names it looks for are a secret of the repository",
    ),
    // They look at a commit, and Git runs them when there is one.
    (
        "xtask commit-message",
        "Git runs it for the message of each commit",
    ),
    (
        "xtask staged-files",
        "Git runs it for what is about to be committed",
    ),
    // They are about a run of a workflow.
    (
        "xtask results",
        "it asks what became of the other jobs of a workflow",
    ),
    (
        "xtask images",
        "it tells a workflow which images there are to look at",
    ),
    (
        "ci",
        "it installs, promotes, releases or publishes something for a workflow",
    ),
    (
        "cargo install --locked --path crates/ci",
        "it installs that program on a runner",
    ),
    // A step does the same already.
    (
        "cargo build",
        "Clippy and the tests build everything that this builds",
    ),
    (
        "cargo test --locked --package openrunic-xtask",
        "the tests of the workspace have these in them",
    ),
    ("xtask verify", "this is it"),
    // They find nothing wrong with a change, whatever is in it.
    (
        "cargo metadata",
        "the release asks it which version everything is",
    ),
    (
        "cargo run --locked --package openrunic-ui --bin openrunic-gallery",
        "it makes the pages that show every component",
    ),
    (
        "xtask migration-notes",
        "it points something out to a reviewer and does not fail",
    ),
    (
        "xtask fold-traffic",
        "it keeps the record of how often this is cloned",
    ),
    (
        "xtask hooks",
        "it tells Git which hooks to run in this clone",
    ),
];

/// Runs one of the steps for whoever asked for it, and fails when it does not pass.
pub fn does(root: &Path, asked: &str, step: &str) -> Result<(), Failure> {
    let words = step.strip_prefix("cargo ").unwrap_or(step);
    let ran = Command::new("cargo")
        .current_dir(root)
        .args(words.split(' '))
        // A link in a comment that leads nowhere is a warning, and here every warning counts.
        .env("RUSTDOCFLAGS", "-D warnings")
        .status()
        .map_err(|error| Failure::CouldNotRun(format!("cargo did not start: {error}")))?;
    if ran.success() {
        return Ok(());
    }
    Err(Failure::Found(format!(
        "{asked}: `{step}` did not pass, and nothing after it was run."
    )))
}

/// Runs every step until one does not pass.
pub fn run(root: &Path, _arguments: &[String]) -> Result<(), Failure> {
    // Only the last step needs it, and by then everything else has been waited for.
    if env::var_os("DATABASE_URL").is_none_or(|address| address.is_empty()) {
        let why = "DATABASE_URL is not set, and the tests need a Postgres of their own. \
                   crates/database/README.md has the commands that start one.";
        return Err(Failure::CouldNotRun(why.to_owned()));
    }
    for step in STEPS {
        println!("\nverify: {step}");
        does(root, "verify", step)?;
    }
    println!(
        "\nverify: everything passed. docs/quality-gates.md has what CI looks at besides, and why \
         that is not in here."
    );
    Ok(())
}
