//! Having Git run the hooks of this repository, and what they do once it does.

use crate::stand_in::{path_with, stand_in};
use crate::support::{Ran, Repository, xtask};
use openrunic_xtask::hooks::FOLDER;
use openrunic_xtask::repo::git;
use openrunic_xtask::verify::STEPS;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The hooks as they are in this repository.
const HOOKS: [(&str, &str); 3] = [
    ("commit-msg", include_str!("../../hooks/commit-msg")),
    ("pre-commit", include_str!("../../hooks/pre-commit")),
    ("pre-push", include_str!("../../hooks/pre-push")),
];

/// Whoever runs these tests may have hooks for all of their repositories.
const NOBODYS: [(&str, &str); 2] = [
    ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ("GIT_CONFIG_SYSTEM", "/dev/null"),
];

/// A repository that brings the hooks, and in which Git does not run them yet.
fn with_hooks() -> Repository {
    let made = Repository::new();
    // A template of somebody's own can have put some here.
    let _ = fs::remove_dir_all(made.path().join(".git/hooks"));
    let folder = made.path().join(FOLDER);
    fs::create_dir_all(&folder).unwrap();
    for (name, hook) in HOOKS {
        fs::write(folder.join(name), hook).unwrap();
        fs::set_permissions(folder.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    }
    git(made.path(), &["add", FOLDER]).unwrap();
    made
}

/// Installs them, and gives the exit code and all that was said.
fn install(repository: &Repository) -> (Option<i32>, String) {
    let ran = xtask(repository.path(), &["hooks"], &NOBODYS);
    (ran.code, ran.out + &ran.err)
}

/// Where Git was told to look for hooks.
fn setting(repository: &Repository) -> String {
    let asked = [
        "config",
        "--local",
        "--default",
        "",
        "--get",
        "core.hooksPath",
    ];
    let said = git(repository.path(), &asked).unwrap();
    String::from_utf8(said).unwrap().trim().to_owned()
}

fn set(repository: &Repository, folder: &str) {
    git(repository.path(), &["config", "core.hooksPath", folder]).unwrap();
}

/// A repository in which Git runs the hooks, as somebody works in it.
///
/// `cargo xtask` starts the program these tests are built with. Otherwise it would be built first.
/// Whatever else cargo is told to do is written down and not done. It fails when it is told a word
/// that a test names.
pub struct Clone {
    pub repository: Repository,
    cargo: Repository,
}

impl Clone {
    pub fn new() -> Self {
        let script = format!(
            "[ \"$1\" = xtask ] && shift && exec '{}' \"$@\"\n\
             echo \"$@\" >> \"$0.told\"\n\
             case \" $* \" in *\" ${{CARGO_FAILS_AT:-nothing}} \"*) exit 101 ;; esac",
            env!("CARGO_BIN_EXE_xtask")
        );
        let made = Self {
            repository: with_hooks().committed(),
            cargo: stand_in("cargo", &script),
        };
        assert_eq!(install(&made.repository).0, Some(0));
        made
    }

    /// Runs Git in one of its worktrees, as somebody would.
    pub fn git_in(&self, folder: &Path, arguments: &[&str], variables: &[(&str, &str)]) -> Ran {
        let ran = Command::new("git")
            .current_dir(folder)
            .args(arguments)
            .env("PATH", path_with(&self.cargo))
            .envs(NOBODYS)
            .envs(variables.iter().copied())
            .output()
            .unwrap();
        Ran {
            code: ran.status.code(),
            out: String::from_utf8(ran.stdout).unwrap(),
            err: String::from_utf8(ran.stderr).unwrap(),
        }
    }

    pub fn git(&self, arguments: &[&str]) -> Ran {
        self.git_in(self.repository.path(), arguments, &[])
    }

    /// The first line of the last commit.
    fn last(&self, folder: &Path) -> String {
        self.git_in(folder, &["log", "-1", "--format=%s"], &[]).out
    }
}

#[test]
fn a_clone_that_was_told_nothing_runs_the_hooks_of_this_repository() {
    let repository = with_hooks();
    let said = "hooks: Git runs those in crates/xtask/hooks from now on.\n";
    assert_eq!(install(&repository), (Some(0), said.to_owned()));
    assert_eq!(setting(&repository), "crates/xtask/hooks");
    let said = "hooks: Git runs those in crates/xtask/hooks already.\n";
    assert_eq!(install(&repository), (Some(0), said.to_owned()));
    assert_eq!(setting(&repository), "crates/xtask/hooks");
}

#[test]
fn a_folder_of_hooks_that_somebody_chose_stays() {
    for chosen in ["/outside/the/tree", ".husky", "/dev/null"] {
        let repository = with_hooks();
        set(&repository, chosen);
        let said = format!(
            "hooks: core.hooksPath stays '{chosen}', because somebody chose it. Those of this \
             repository run only if the ones there call them, in crates/xtask/hooks.\n"
        );
        assert_eq!(install(&repository), (Some(0), said));
        assert_eq!(setting(&repository), chosen);
    }
}

#[test]
fn a_folder_that_somebody_chose_for_all_of_their_repositories_stays() {
    let repository = with_hooks();
    let global = repository.path().join("global");
    fs::write(&global, "[core]\n\thooksPath = /outside/the/tree\n").unwrap();
    let global = global.display().to_string();
    let theirs = [("GIT_CONFIG_GLOBAL", global.as_str())];
    let ran = xtask(repository.path(), &["hooks"], &theirs);
    assert_eq!(ran.code, Some(0));
    assert!(ran.out.contains("stays '/outside/the/tree'"), "{}", ran.out);
    assert_eq!(setting(&repository), "");
}

#[test]
fn what_this_repository_set_before_is_nobodys_choice() {
    // With an empty setting Git takes the whole repository for the folder of its hooks.
    for before in [".husky/_", ""] {
        let repository = with_hooks();
        set(&repository, before);
        let (code, said) = install(&repository);
        assert_eq!(code, Some(0), "{said}");
        assert_eq!(setting(&repository), "crates/xtask/hooks");
    }
}

#[test]
fn hooks_that_somebody_put_where_git_looks_first_are_not_switched_off() {
    let repository = with_hooks();
    let usual = repository.path().join(".git/hooks");
    fs::create_dir_all(&usual).unwrap();
    fs::write(usual.join("pre-commit.sample"), "").unwrap();
    fs::write(usual.join("pre-push"), "").unwrap();
    fs::write(usual.join("post-checkout"), "").unwrap();
    let usual = usual.display().to_string();
    let said = format!(
        "hooks: somebody put post-checkout, pre-push into {usual}, and Git runs the hooks of one \
         folder only.\nTo have those of this repository instead:\n  git config core.hooksPath \
         crates/xtask/hooks\nTo keep the others:\n  git config core.hooksPath '{usual}'\n"
    );
    assert_eq!(install(&repository), (Some(1), said));
    assert_eq!(setting(&repository), "");
    set(&repository, &usual);
    assert_eq!(install(&repository).0, Some(0));
    assert_eq!(setting(&repository), usual);
}

#[test]
fn a_folder_of_hooks_that_cannot_be_read_is_not_taken_for_an_empty_one() {
    let repository = with_hooks();
    let usual = repository.path().join(".git/hooks");
    fs::create_dir_all(&usual).unwrap();
    fs::set_permissions(&usual, fs::Permissions::from_mode(0o000)).unwrap();
    let (code, said) = install(&repository);
    fs::set_permissions(&usual, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(code, Some(2), "{said}");
    assert!(said.contains(&usual.display().to_string()), "{said}");
    assert_eq!(setting(&repository), "");
}

/// The sources of a release can be unpacked anywhere.
#[test]
fn somebody_elses_repository_is_left_alone() {
    let repository = Repository::new().with("openrunic/README.md", "");
    let said = format!(
        "hooks: {} has no crates/xtask/hooks, so nothing was installed.\n",
        repository.path().display()
    );
    assert_eq!(install(&repository), (Some(0), said));
    assert_eq!(setting(&repository), "");
}

#[test]
fn without_a_repository_nothing_is_said_to_be_installed() {
    let repository = with_hooks();
    fs::remove_dir_all(repository.path().join(".git")).unwrap();
    let (code, said) = install(&repository);
    assert_eq!(code, Some(2));
    assert!(said.contains("not a git repository"), "{said}");
}

#[test]
fn a_setting_that_cannot_be_written_is_not_a_success() {
    let repository = with_hooks();
    fs::write(repository.path().join(".git/config.lock"), "").unwrap();
    let (code, said) = install(&repository);
    assert_eq!(code, Some(2));
    assert!(said.contains("could not lock config file"), "{said}");
    assert_eq!(setting(&repository), "");
}

/// Git passes over a hook that is not executable, and only gives a hint that it does.
#[test]
fn every_hook_can_be_started() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("hooks");
    let mut names = Vec::new();
    for hook in fs::read_dir(folder).unwrap() {
        let hook = hook.unwrap();
        let mode = hook.metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "{:?}", hook.path());
        names.push(hook.file_name().into_string().unwrap());
    }
    names.sort();
    assert_eq!(names, HOOKS.map(|(name, _)| name));
}

/// The file of a hook.
fn file_of(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("hooks")
        .join(name)
}

/// Runs a hook as Git would, with nothing but these variables.
fn hook(name: &str, variables: &[(&str, PathBuf)]) -> Ran {
    let ran = Command::new(file_of(name))
        .arg("message")
        .env_clear()
        .envs(variables.iter().map(|(name, value)| (name, value)))
        .output()
        .unwrap();
    Ran {
        code: ran.status.code(),
        out: String::from_utf8(ran.stdout).unwrap(),
        err: String::from_utf8(ran.stderr).unwrap(),
    }
}

#[test]
fn a_hook_that_does_not_find_cargo_stops_what_was_going_on() {
    let nowhere = PathBuf::from("/nowhere");
    for (name, _) in HOOKS {
        let ran = hook(
            name,
            &[("PATH", nowhere.clone()), ("HOME", nowhere.clone())],
        );
        assert_eq!(ran.code, Some(127), "{name}: {ran:?}");
    }
}

/// A graphical client does not have what a terminal puts on the path.
#[test]
fn a_hook_looks_for_cargo_where_rustup_puts_it() {
    let home = stand_in(".cargo/bin/cargo", "echo \"$@\"");
    let system = ("PATH", PathBuf::from("/usr/bin:/bin"));
    for (name, _) in HOOKS {
        let told = &format!("xtask hook {} message\n", file_of(name).display());
        let ran = hook(name, &[system.clone(), ("HOME", home.path().to_owned())]);
        assert_eq!((ran.code, &ran.out), (Some(0), told), "{ran:?}");
        let moved = home.path().join(".cargo");
        let ran = hook(name, &[system.clone(), ("CARGO_HOME", moved)]);
        assert_eq!((ran.code, &ran.out), (Some(0), told), "{ran:?}");
    }
}

#[test]
fn what_is_no_hook_of_this_repository_has_nothing_to_do() {
    let repository = with_hooks();
    let hook = |arguments: &[&str]| {
        let ran = xtask(
            repository.path(),
            &[&["hook"], arguments].concat(),
            &NOBODYS,
        );
        (ran.code, ran.out + &ran.err)
    };
    let said = "hook could not run: Git starts this, with the file of a hook\n";
    assert_eq!(hook(&[]), (Some(2), said.to_owned()));
    let said = "hook could not run: there is nothing to do for hooks/post-merge\n";
    assert_eq!(hook(&["hooks/post-merge"]), (Some(2), said.to_owned()));
}

#[test]
fn a_commit_needs_a_message_in_form_in_every_worktree() {
    let clone = Clone::new();
    let main = clone.repository.path();
    let linked = main.join("linked");
    let add = ["worktree", "add", "--quiet", "linked"];
    assert_eq!(clone.git(&add).code, Some(0));
    for folder in [main, &linked] {
        let commit = |message| {
            let commit = ["commit", "--quiet", "--allow-empty", "--message", message];
            clone.git_in(folder, &commit, &[])
        };
        let refused = commit("Show the last page");
        assert_eq!(refused.code, Some(1), "{refused:?}");
        assert!(refused.err.contains("type(scope): subject"), "{refused:?}");
        assert_eq!(clone.last(folder), "A commit\n");
        let taken = commit("fix(web): show the last page");
        assert_eq!(taken.code, Some(0), "{taken:?}");
        assert_eq!(clone.last(folder), "fix(web): show the last page\n");
        let back = ["reset", "--quiet", "--hard", "HEAD~1"];
        assert_eq!(clone.git_in(folder, &back, &[]).code, Some(0));
    }
}

/// Git starts a hook at the top of the repository, wherever the commit was made.
#[test]
fn a_refused_message_is_taken_up_again_from_any_folder() {
    let clone = Clone::new();
    let folder = clone.repository.path().join("crates");
    let commit = |arguments: &[&str]| {
        let commit = ["commit", "--quiet", "--allow-empty"];
        let editor = [("GIT_EDITOR", "sed -i.old 's/^Show/fix(web): show/'")];
        clone.git_in(&folder, &[&commit, arguments].concat(), &editor)
    };
    let refused = commit(&["--message=Show the last page"]);
    assert_eq!(refused.code, Some(1), "{refused:?}");
    let file = refused.err.split('"').nth(1).unwrap();
    let taken = commit(&["--edit", &format!("--file={file}")]);
    assert_eq!(taken.code, Some(0), "{taken:?}");
    assert_eq!(clone.last(&folder), "fix(web): show the last page\n");
}

/// What cargo is told before a push. It is all that `cargo xtask verify` and CI ask Clippy, or a push
/// that went well could fail there.
fn clippy() -> Vec<String> {
    let steps = STEPS.iter().filter_map(|step| step.strip_prefix("cargo "));
    let clippy = steps.filter(|step| step.starts_with("clippy "));
    clippy.map(|step| format!("{step}\n")).collect()
}

#[test]
fn a_push_waits_for_clippy() {
    let clone = Clone::new();
    let origin = Repository::new();
    let origin = origin.path().display().to_string();
    let push = |fails_at| {
        let push = ["push", "--quiet", &origin, "HEAD:refs/heads/main"];
        let folder = clone.repository.path();
        let ran = clone.git_in(folder, &push, &[("CARGO_FAILS_AT", fails_at)]);
        let told = clone.cargo.path().join("cargo.told");
        let was_told = fs::read_to_string(&told).unwrap();
        fs::remove_file(told).unwrap();
        let asked = ["for-each-ref", "--format=%(refname)"];
        let arrived = git(Path::new(&origin), &asked).unwrap();
        (ran.code == Some(0), was_told, arrived)
    };
    let [everything, browser] = &clippy()[..] else {
        panic!("{:?}", clippy());
    };
    let nothing: &[u8] = b"";
    let refused = push("--workspace");
    assert_eq!(refused, (false, everything.clone(), nothing.to_vec()));
    let both = format!("{everything}{browser}");
    let refused = push("wasm32-unknown-unknown");
    assert_eq!(refused, (false, both.clone(), nothing.to_vec()));
    let pushed = push("");
    assert_eq!(pushed, (true, both, b"refs/heads/main\n".to_vec()));
}
