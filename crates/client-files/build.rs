//! Builds the program for the browser and leaves it in `OUT_DIR` as the two files the library
//! embeds.
//!
//! Where it is measured how much of the program the tests reach, there is another one beside it that counts what runs.
//! The library embeds the first one all the same, so no server ever sends a program that counts.

use std::env;
use std::error::Error;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use wasm_bindgen_cli_support::Bindgen;

const TARGET: &str = "wasm32-unknown-unknown";

/// The folder for what is counted while the tests run. Only `cargo xtask coverage` names one.
const COUNTS: &str = "OPENRUNIC_CLIENT_COUNTS";

/// Small before fast: a page needs the program once, over whatever connection the practice has.
/// It is set here and not in the manifest of the workspace, because the servers want the opposite.
const PROFILE: [(&str, &str); 6] = [
    ("CARGO_PROFILE_RELEASE_OPT_LEVEL", "z"),
    ("CARGO_PROFILE_RELEASE_LTO", "fat"),
    ("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "1"),
    ("CARGO_PROFILE_RELEASE_PANIC", "abort"),
    ("CARGO_PROFILE_RELEASE_DEBUG", "false"),
    ("CARGO_PROFILE_RELEASE_STRIP", "debuginfo"),
];

/// What the cargo that runs this script sets for its own compilers. A linter that takes the place of the compiler or
/// checks for overflow have no meaning for the browser, and some of them would stop the build. Flags and the folder are
/// not among these, because [`compile`] says both itself.
const NOT_FOR_THE_BROWSER: [&str; 13] = [
    "CARGO_BUILD_INCREMENTAL",
    "CARGO_BUILD_RUSTC",
    "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
    "CARGO_BUILD_RUSTC_WRAPPER",
    "CARGO_BUILD_TARGET",
    "CARGO_INCREMENTAL",
    "CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS",
    "CARGO_PROFILE_RELEASE_INCREMENTAL",
    "CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS",
    "RUSTC",
    "RUSTC_LINKER",
    "RUSTC_WORKSPACE_WRAPPER",
    "RUSTC_WRAPPER",
];

fn main() -> Result<(), Box<dyn Error>> {
    let here = PathBuf::from(variable("CARGO_MANIFEST_DIR")?);
    let out = PathBuf::from(variable("OUT_DIR")?);
    let workspace = here.join("../..").canonicalize()?;
    let client = workspace.join("crates/client");
    for watched in [
        client.join("src"),
        client.join("Cargo.toml"),
        workspace.join("Cargo.lock"),
    ] {
        println!("cargo::rerun-if-changed={}", watched.display());
    }

    let (bindings, program) = bind(&compile(&workspace, &client, &out, false)?)?;
    let program_name = format!("client-{}.wasm", fingerprint(&program));
    let script = format!(
        "{bindings}\n__wbg_init({{ module_or_path: new URL('{program_name}', import.meta.url) }})\
         .catch((reason) => console.error(reason));\n"
    );
    let script_name = format!("client-{}.js", fingerprint(script.as_bytes()));

    fs::write(out.join("client.wasm"), program)?;
    fs::write(out.join("client.js"), script)?;
    println!("cargo::rustc-env=OPENRUNIC_CLIENT_PROGRAM={program_name}");
    println!("cargo::rustc-env=OPENRUNIC_CLIENT_SCRIPT={script_name}");

    println!("cargo::rerun-if-env-changed={COUNTS}");
    if env::var_os(COUNTS).is_some() {
        let compiled = compile(&workspace, &client, &out, true)?;
        let (bindings, program) = bind(&compiled)?;
        // The counts are in the memory of the program. Each test puts a function on its pages that reads them there.
        let script = format!(
            "{bindings}\n__wbg_init({{ module_or_path: new URL('counting.wasm', import.meta.url) }})\
             .then((program) => window.openrunicHasStarted(program))\
             .catch((reason) => console.error(reason));\n"
        );
        fs::write(out.join("counting.js"), script)?;
        fs::write(out.join("counting.wasm"), program)?;
        // What each count is about stands in the program from before the bindings.
        fs::copy(compiled, out.join("counted.wasm"))?;
    }
    Ok(())
}

/// Writes the JavaScript that a compiled program needs, and gives it with the program that goes with it.
fn bind(compiled: &Path) -> Result<(String, Vec<u8>), Box<dyn Error>> {
    let mut bound = Bindgen::new()
        .input_path(compiled)
        .web(true)?
        .typescript(false)
        .remove_name_section(true)
        .remove_producers_section(true)
        .omit_default_module_path(true)
        .generate_output()?;
    let program = bound.wasm_mut().emit_wasm();
    Ok((bound.js().to_owned(), program))
}

fn variable(name: &str) -> Result<OsString, String> {
    env::var_os(name).ok_or_else(|| format!("cargo did not set {name}"))
}

/// Compiles the program with the cargo that runs this script, into a folder of its own, so that
/// the two never wait for each other. `--locked` keeps it at the versions in `Cargo.lock`, which
/// hold the compiler's half of the bindings and the half used below at the same version.
fn compile(
    workspace: &Path,
    client: &Path,
    out: &Path,
    counts: bool,
) -> Result<PathBuf, Box<dyn Error>> {
    let folder = out.join("browser");
    let mut cargo = Command::new(variable("CARGO")?);
    for name in NOT_FOR_THE_BROWSER {
        cargo.env_remove(name);
    }
    cargo
        .args([
            "rustc",
            "--lib",
            "--crate-type",
            "cdylib",
            "--release",
            "--locked",
        ])
        .args(["--target", TARGET, "--manifest-path"])
        .arg(client.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(&folder)
        .envs(PROFILE);
    let flags = if counts {
        // One of these flags is not stable yet. That is allowed for this crate, in this build, and for nothing else.
        cargo.env("RUSTC_BOOTSTRAP", "openrunic_client");
        cargo.arg("--").args(counting(out)?);
        OsString::new()
    } else {
        same_paths_everywhere(workspace)?
    };
    cargo.env("CARGO_ENCODED_RUSTFLAGS", flags);
    if !cargo.status()?.success() {
        return Err(format!(
            "the program for the browser did not compile. If the target is missing, \
             `rustup target add {TARGET}` installs it"
        )
        .into());
    }
    Ok(folder.join(TARGET).join("release/openrunic_client.wasm"))
}

/// Has the compiler count how often each piece of our own crate runs.
fn counting(out: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    // A program that counts brings a library along that writes the counts into a file. A page has no files, and the
    // tests read the memory instead, so that is left out. Its name is still asked for.
    let left_out = out.join("left-out");
    fs::write(&left_out, "__llvm_profile_runtime\n")?;
    let mut flags = vec![
        "-Cinstrument-coverage".to_owned(),
        "-Zno-profiler-runtime".to_owned(),
        format!("-Clink-arg=--allow-undefined-file={}", left_out.display()),
        // LLVM has no place for what it says about the functions when everything is optimised as one.
        "-Clto=thin".to_owned(),
    ];
    for part in ["cnts", "data", "names"] {
        for end in ["start", "stop"] {
            flags.push(format!("-Clink-arg=--export=__{end}___llvm_prf_{part}"));
        }
    }
    Ok(flags)
}

/// A program that stops says where, and those places name source files. Without this they would be
/// folders of whoever built it, and two builds of the same sources would differ.
fn same_paths_everywhere(workspace: &Path) -> Result<OsString, Box<dyn Error>> {
    let packages = match env::var_os("CARGO_HOME") {
        Some(folder) => PathBuf::from(folder),
        None => env::home_dir()
            .ok_or("there is no home folder")?
            .join(".cargo"),
    };
    let mut flags = OsString::new();
    for (folder, name) in [(packages.as_path(), "packages"), (workspace, "openrunic")] {
        if !flags.is_empty() {
            flags.push("\u{1f}");
        }
        flags.push("--remap-path-prefix=");
        flags.push(folder);
        flags.push("=");
        flags.push(name);
    }
    Ok(flags)
}

/// Sixteen hexadecimal digits that change with the content (FNV-1a). They only have to differ from
/// one build to the next; nothing trusts them.
fn fingerprint(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}
