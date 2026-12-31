//! Installing programs, with a `curl` that gives out what the test has, and a `sha256sum` that knows it.

use crate::support::{Ran, Runner};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

/// It gives out the file that it is asked for, and writes down the address.
const CURL: &str = r#"
test "$1 $2 $3 $4 $5 $6 $7" = '-sSfL --retry 5 --retry-delay 2 --retry-all-errors -o'
echo "$9" >> "$here/asked"
/bin/cp "$here/served/${9##*/}" "$8""#;

/// It says of a file what is written down about it.
const SHA256SUM: &str = r#"echo "$(/bin/cat "$here/sums/${1##*/}")  $1""#;

/// The first is an archive with the program in it, the second one with a folder around the program, and the third is the
/// program itself.
const ACTIONLINT: &str = "https://github.com/rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_linux_amd64.tar.gz";
const SHELLCHECK: &str = "https://github.com/koalaman/shellcheck/releases/download/v0.11.0/shellcheck-v0.11.0.linux.x86_64.tar.xz";
const HADOLINT: &str =
    "https://github.com/hadolint/hadolint/releases/download/v2.15.1/hadolint-linux-x86_64";

/// What each project has published as the sum of its file.
const ACTIONLINT_SUM: &str = "8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8";
const SHELLCHECK_SUM: &str = "8c3be12b05d5c177a04c29e3c78ce89ac86f1595681cab149b65b97c4e227198";
const HADOLINT_SUM: &str = "c7187db94eeeeca956519a6af171adc31453941a1e777961f6e680f697c8c507";

fn file_of(address: &str) -> &str {
    address.rsplit('/').next().unwrap()
}

/// Has `curl` give out an archive of these files, each of which says which one it is.
fn with_archive(runner: Runner, address: &str, files: &[&str]) -> Runner {
    let archive = file_of(address);
    let runner = files.iter().fold(runner, |runner, file| {
        let place = format!("made/{archive}/{file}");
        runner.with(&place, format!("this is {file}\n"))
    });
    pack(&runner, archive);
    runner
}

fn pack(runner: &Runner, archive: &str) {
    fs::create_dir_all(runner.path().join("served")).unwrap();
    let (to, from) = (format!("../served/{archive}"), format!("../made/{archive}"));
    runner.does("tar", &["-cf", &to, "-C", &from, "."]);
}

/// A runner on which these three can be installed.
fn runner() -> Runner {
    let runner = Runner::new()
        .with_program("curl", CURL)
        .with_program("sha256sum", SHA256SUM)
        .with(&format!("sums/{}", file_of(ACTIONLINT)), ACTIONLINT_SUM)
        .with(&format!("sums/{}", file_of(SHELLCHECK)), SHELLCHECK_SUM)
        .with(&format!("sums/{}", file_of(HADOLINT)), HADOLINT_SUM)
        .with(
            &format!("served/{}", file_of(HADOLINT)),
            "this is hadolint\n",
        );
    let runner = with_archive(runner, ACTIONLINT, &["LICENSE", "actionlint"]);
    let around = [
        "shellcheck-v0.11.0/LICENSE",
        "shellcheck-v0.11.0/shellcheck",
    ];
    with_archive(runner, SHELLCHECK, &around)
}

/// No program was put anywhere, and the runner looks for programs where it did before.
fn is_as_before(runner: &Runner) -> bool {
    let is_there = |program: &str| {
        let place = format!("temp/programs/bin/{program}");
        runner.path().join(place).exists()
    };
    !is_there("actionlint") && !is_there("hadolint") && runner.read("folders").is_empty()
}

#[test]
fn programs_are_put_in_front_of_the_ones_the_runner_has() {
    let runner = runner();
    // The action hands over everything it was given as one value.
    let ran = runner.ci(&["install", " actionlint  shellcheck\nhadolint "], &[]);
    let said = format!("Installing {ACTIONLINT}\nInstalling {SHELLCHECK}\nInstalling {HADOLINT}\n");
    let done = Ran {
        code: Some(0),
        out: said,
        err: String::new(),
    };
    assert_eq!(ran, done);
    assert_eq!(
        runner.read("asked"),
        format!("{ACTIONLINT}\n{SHELLCHECK}\n{HADOLINT}\n")
    );
    let bin = runner.path().join("temp/programs/bin");
    for (program, is) in [
        ("actionlint", "actionlint"),
        ("shellcheck", "shellcheck-v0.11.0/shellcheck"),
        ("hadolint", "hadolint"),
    ] {
        let place = bin.join(program);
        let mode = fs::metadata(&place).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755, "{program}");
        let says = fs::read_to_string(place).unwrap();
        assert_eq!(says, format!("this is {is}\n"));
    }
    assert_eq!(runner.read("folders"), format!("{}\n", bin.display()));
}

#[test]
fn a_program_can_be_named_by_itself_and_installed_again() {
    let runner = runner();
    for names in [["actionlint", "hadolint"], ["hadolint", "actionlint"]] {
        let ran = runner.ci(&["install", names[0], names[1]], &[]);
        assert_eq!(ran.code, Some(0), "{ran:?}");
    }
    assert_eq!(
        runner.read("asked"),
        format!("{ACTIONLINT}\n{HADOLINT}\n{HADOLINT}\n{ACTIONLINT}\n")
    );
}

#[test]
fn a_name_that_is_not_on_the_list_is_refused_before_anything_is_downloaded() {
    // Whatever takes a name for a pattern would find `hadolint` for the last two.
    for name in ["actionlin", "actionlint2", "hadolin.", "hadolint*"] {
        let runner = runner();
        let ran = runner.ci(&["install", &format!("actionlint {name}")], &[]);
        assert_eq!(ran.code, Some(2));
        assert_eq!(
            ran.out,
            format!(
                "::error::install could not run: there is no program called {name} on its list.\n"
            )
        );
        assert_eq!(runner.read("asked"), "");
        assert!(is_as_before(&runner));
    }
}

#[test]
fn it_has_to_be_told_what_to_install() {
    for arguments in [
        ["install"].as_slice(),
        &["install", ""],
        &["install", " \n"],
    ] {
        let runner = runner();
        let ran = runner.ci(arguments, &[]);
        assert_eq!(ran.code, Some(2));
        assert_eq!(
            ran.out,
            "::error::install could not run: it was not told what to install.\n"
        );
        assert!(is_as_before(&runner));
    }
}

/// With the `sha256sum` of this computer.
#[test]
fn a_file_that_was_swapped_is_not_even_unpacked() {
    for (program, address, sum) in [
        ("actionlint", ACTIONLINT, ACTIONLINT_SUM),
        ("hadolint", HADOLINT, HADOLINT_SUM),
    ] {
        let runner = Runner::new()
            .with_program("curl", CURL)
            .with_program("tar", r#"echo "$*" >> "$here/unpacked""#)
            .with(&format!("served/{}", file_of(address)), "made up\n");
        let ran = runner.ci(&["install", program], &[]);
        assert_eq!(ran.code, Some(1));
        assert_eq!(
            ran.out,
            format!(
                "Installing {address}\n\
                 ::error::{address} is not the file that is known here. Its SHA-256 has to be {sum}, and sha256sum \
                 says \"b0e76ff73bda4879cbe86fd7040b54dda54b7dfd96a4f2c0724c07814da7fefd\".\n"
            )
        );
        assert_eq!(runner.read("unpacked"), "");
        assert!(is_as_before(&runner));
    }
}

#[test]
fn an_archive_has_the_program_in_it_once() {
    for (files, there) in [
        (["LICENSE", "actionlint.1"], 0),
        (["actionlint", "completions/actionlint"], 2),
        // A folder of that name is no program.
        (["LICENSE", "actionlint/README"], 0),
    ] {
        let runner = Runner::new()
            .with_program("curl", CURL)
            .with_program("sha256sum", &format!("echo {ACTIONLINT_SUM}"));
        let runner = with_archive(runner, ACTIONLINT, &files);
        let ran = runner.ci(&["install", "actionlint"], &[]);
        assert_eq!(ran.code, Some(1), "{ran:?}");
        let why = format!(
            "::error::There has to be one file called actionlint in {ACTIONLINT}, and there are {there}.\n"
        );
        assert!(ran.out.ends_with(&why), "{}", ran.out);
        assert!(is_as_before(&runner));
    }
    // And neither is a link, so there is one here.
    let runner = runner();
    let archive = file_of(ACTIONLINT);
    let link = runner.path().join(format!("made/{archive}/bin"));
    fs::create_dir(&link).unwrap();
    symlink("../actionlint", link.join("actionlint")).unwrap();
    pack(&runner, archive);
    let ran = runner.ci(&["install", "actionlint"], &[]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
}

#[test]
fn nothing_is_installed_when_a_program_on_the_way_does_not_do_its_part() {
    for (program, does, code, why) in [
        (
            "curl",
            "exit 22",
            1,
            "curl did not succeed: exit status: 22.",
        ),
        (
            "sha256sum",
            "echo 'It cannot be read.' >&2; exit 1",
            2,
            "install could not run: sha256sum failed: It cannot be read.",
        ),
        ("sha256sum", "", 1, "and sha256sum says \"\"."),
        ("tar", "exit 2", 1, "tar did not succeed: exit status: 2."),
        ("tar", "", 1, "and there are 0."),
        // What cannot be looked into is not empty.
        (
            "tar",
            "rmdir \"$4\"",
            2,
            "install could not run: actionlint: No such file or directory (os error 2)",
        ),
    ] {
        let runner = runner().with_program(program, does);
        let ran = runner.ci(&["install", "actionlint"], &[]);
        assert_eq!(ran.code, Some(code), "{ran:?}");
        assert!(ran.out.ends_with(&format!("{why}\n")), "{}", ran.out);
        assert!(is_as_before(&runner), "{program}: {does}");
    }
}

#[test]
fn a_program_that_is_missing_on_the_way_is_named() {
    for (there, missing) in [
        ([].as_slice(), "curl"),
        (&[("curl", CURL)], "sha256sum"),
        (&[("curl", CURL), ("sha256sum", SHA256SUM)], "tar"),
    ] {
        let made = runner();
        let programs = made.path().join("only");
        let made = there.iter().fold(made, |made, (name, script)| {
            made.with_program(&format!("../only/{name}"), script)
        });
        let path = [("PATH", programs.to_str().unwrap())];
        let ran = made.ci(&["install", "actionlint"], &path);
        assert_eq!(ran.code, Some(2), "{ran:?}");
        let why = format!("::error::install could not run: {missing} did not start: ");
        assert!(ran.out.contains(&why), "{}", ran.out);
        assert!(is_as_before(&made));
    }
}

#[test]
fn the_runner_has_to_say_where_programs_go() {
    for no_folder in ["temp", "temp/programs/actionlint"] {
        let made = runner().with(no_folder, "This is no folder.");
        let ran = made.ci(&["install", "actionlint"], &[]);
        assert_eq!(ran.code, Some(2));
        let why = "::error::install could not run: actionlint: ";
        assert!(ran.out.contains(why), "{}", ran.out);
    }

    for (variable, asked) in [("RUNNER_TEMP", ""), ("GITHUB_PATH", HADOLINT)] {
        let made = runner();
        let ran = made.ci(&["install", "hadolint"], &[(variable, "")]);
        assert_eq!(ran.code, Some(2));
        let why = format!("::error::install could not run: {variable} is not set.\n");
        assert!(ran.out.ends_with(&why), "{}", ran.out);
        assert_eq!(made.read("asked").trim(), asked);
    }
}
