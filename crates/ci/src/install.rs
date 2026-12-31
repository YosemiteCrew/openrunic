//! Installs programs that the runner does not have, or has in another version, in front of the ones it has.
//!
//! The list is here and in no workflow, so that two workflows cannot use two versions of the same program. Each has the
//! SHA-256 of its file, as its project published it. It is compared before anything is unpacked, so a file that was
//! swapped fails the job instead of running next to the repository.

use crate::{Failure, program, runner};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{fs, io};

/// What can be installed: its name, the sum of its file, and where that is. The last two are changed together.
const PROGRAMS: [(&str, &str, &str); 11] = [
    (
        "actionlint",
        "8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8",
        "https://github.com/rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_linux_amd64.tar.gz",
    ),
    (
        "cargo-deny",
        "f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c",
        "https://github.com/EmbarkStudios/cargo-deny/releases/download/0.22.3/cargo-deny-0.22.3-x86_64-unknown-linux-musl.tar.gz",
    ),
    (
        "cargo-llvm-cov",
        "d01fe75620737e7319bedcee93cd3a44d312ed0c0702cff6d4ea3e1a1f98b482",
        "https://github.com/taiki-e/cargo-llvm-cov/releases/download/v0.9.4/cargo-llvm-cov-x86_64-unknown-linux-gnu.tar.gz",
    ),
    (
        "gitleaks",
        "fa0500f6b7e41d28791ebc680f5dd9899cd42b58629218a5f041efa899151a8e",
        "https://github.com/gitleaks/gitleaks/releases/download/v8.24.2/gitleaks_8.24.2_linux_x64.tar.gz",
    ),
    (
        "grype",
        "38525dab1e06f162ebaa02f94d82d1f807076b011a44180cf2777edf1a7b9c26",
        "https://github.com/anchore/grype/releases/download/v0.117.0/grype_0.117.0_linux_amd64.tar.gz",
    ),
    (
        "hadolint",
        "c7187db94eeeeca956519a6af171adc31453941a1e777961f6e680f697c8c507",
        "https://github.com/hadolint/hadolint/releases/download/v2.15.1/hadolint-linux-x86_64",
    ),
    (
        "shellcheck",
        "8c3be12b05d5c177a04c29e3c78ce89ac86f1595681cab149b65b97c4e227198",
        "https://github.com/koalaman/shellcheck/releases/download/v0.11.0/shellcheck-v0.11.0.linux.x86_64.tar.xz",
    ),
    (
        "syft",
        "2a2e837a2c8d59ec9af5472ee22d3b04ee463c4e44476ecf993fd1e5ab6ebc7f",
        "https://github.com/anchore/syft/releases/download/v1.51.0/syft_1.51.0_linux_amd64.tar.gz",
    ),
    (
        "trivy",
        "2edd39da482bb4e9831962487b68f68e3928ec3137794757f54d00383d79547b",
        "https://github.com/aquasecurity/trivy/releases/download/v0.73.0/trivy_0.73.0_Linux-64bit.tar.gz",
    ),
    (
        "yq",
        "fa52a4e758c63d38299163fbdd1edfb4c4963247918bf9c1c5d31d84789eded4",
        "https://github.com/mikefarah/yq/releases/download/v4.53.3/yq_linux_amd64",
    ),
    (
        "zizmor",
        "d8c3d6d14ecd442fbfb87706f120736cee84b04c511834a34527adfc968f8108",
        "https://github.com/zizmorcore/zizmor/releases/download/v1.17.0/zizmor-x86_64-unknown-linux-gnu.tar.gz",
    ),
];

/// Installs the programs that are named. One argument can have several names in it, because the action hands over all
/// that it was given as one.
pub fn run(arguments: &[String]) -> Result<(), Failure> {
    let mut programs = Vec::new();
    // Every name is looked up before the first file is downloaded.
    for name in arguments.iter().flat_map(|names| names.split_whitespace()) {
        let Some(known) = PROGRAMS.iter().find(|(known, ..)| *known == name) else {
            let why = format!("there is no program called {name} on its list.");
            return Err(Failure::CouldNotRun(why));
        };
        programs.push(known);
    }
    if programs.is_empty() {
        let why = "it was not told what to install.";
        return Err(Failure::CouldNotRun(why.to_owned()));
    }
    let folder = PathBuf::from(runner::needed("RUNNER_TEMP")?).join("programs");
    for program in programs {
        install(program, &folder)?;
    }
    runner::path(&folder.join("bin"))
}

/// Downloads a program, makes sure that it is the one that is known here, and puts it into the folder `bin`.
fn install(&(name, sum, address): &(&str, &str, &str), folder: &Path) -> Result<(), Failure> {
    println!("Installing {address}");
    let could_not = |error: io::Error| Failure::CouldNotRun(format!("{name}: {error}"));
    let bin = folder.join("bin");
    fs::create_dir_all(&bin).map_err(could_not)?;

    let mut file = folder.join(address.rsplit_once('/').unwrap_or_default().1);
    // A download breaks off now and then, and a gate that is red for that reason teaches people to press the button
    // again without reading.
    let options = "-sSfL --retry 5 --retry-delay 2 --retry-all-errors -o".split(' ');
    program::run(Command::new("curl").args(options).arg(&file).arg(address))?;
    let said = program::said(Command::new("sha256sum").arg(&file))?;
    let has = said.split_whitespace().next().unwrap_or_default();
    if has != sum {
        return Err(Failure::Found(format!(
            "{address} is not the file that is known here. Its SHA-256 has to be {sum}, and sha256sum says \"{has}\"."
        )));
    }

    if address.contains(".tar.") {
        let unpacked = folder.join(name);
        fs::create_dir_all(&unpacked).map_err(could_not)?;
        let mut tar = Command::new("tar");
        program::run(tar.arg("-xf").arg(&file).arg("-C").arg(&unpacked))?;
        // Some of them have a folder around the program.
        let found = files(name, &unpacked).map_err(could_not)?;
        let [program] = found.as_slice() else {
            let there = found.len();
            return Err(Failure::Found(format!(
                "There has to be one file called {name} in {address}, and there are {there}."
            )));
        };
        file.clone_from(program);
    }
    #[cfg(unix)]
    fs::set_permissions(&file, PermissionsExt::from_mode(0o755)).map_err(could_not)?;
    fs::rename(&file, bin.join(name)).map_err(could_not)
}

/// Every file of this name in a folder and in the ones below it. A link is none.
fn files(name: &str, folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            found.extend(files(name, &entry.path())?);
        } else if kind.is_file() && entry.file_name() == name {
            found.push(entry.path());
        }
    }
    Ok(found)
}
