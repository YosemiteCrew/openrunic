//! What becomes of a commit, of what is staged for it, and of what is not staged.

use crate::hooks::Clone;
use crate::stand_in::{path_with, stand_in};
use crate::support::{Ran, xtask};
use openrunic_xtask::program::feed;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::Command;

/// Somebody at work in a repository that runs these hooks.
struct Work(Clone);

impl Work {
    /// It has one file so far, `constants.rs`, and that is in order.
    fn new() -> Self {
        let work = Self(Clone::new());
        work.write("constants.rs", &constants(&[]));
        work.git(&["add", "--all"]);
        let ran = work.commit(&[]);
        assert_eq!(ran.code, Some(0), "{ran:?}");
        work
    }

    fn write(&self, path: &str, contents: &str) {
        let file = self.0.repository.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
    }

    fn on_disk(&self, path: &str) -> String {
        fs::read_to_string(self.0.repository.path().join(path)).unwrap()
    }

    /// What Git says to something that has to work.
    fn git(&self, arguments: &[&str]) -> String {
        let ran = self.0.git(arguments);
        assert_eq!(ran.code, Some(0), "{arguments:?}: {ran:?}");
        ran.out
    }

    /// Commits as somebody would. However it ends, no trace of it stays in Git's own folder.
    fn commit(&self, arguments: &[&str]) -> Ran {
        let commit = ["commit", "--quiet", "--message=fix(repo): x"];
        let ran = self.0.git(&[&commit, arguments].concat());
        for left in fs::read_dir(self.0.repository.path().join(".git")).unwrap() {
            let name = left.unwrap().file_name().into_string().unwrap();
            let is_trace = name.starts_with("staged-files") || name.ends_with(".lock");
            assert!(!is_trace, "{name}");
        }
        ran
    }

    /// Commits, and expects that it works.
    fn committed(&self, arguments: &[&str]) -> Ran {
        let ran = self.commit(arguments);
        assert_eq!(ran.code, Some(0), "{ran:?}");
        ran
    }

    /// Commits, and expects that it is refused and that nothing at all is different afterwards.
    fn refused(&self, arguments: &[&str]) -> Ran {
        let state = || {
            let index = self.git(&["ls-files", "--stage"]);
            (self.git(&["rev-parse", "HEAD"]), index, self.git(&["diff"]))
        };
        let before = state();
        let ran = self.commit(arguments);
        assert_eq!(ran.code, Some(1), "{ran:?}");
        assert_eq!(state(), before);
        ran
    }

    /// The contents of a file in the last commit.
    fn last(&self, path: &str) -> String {
        self.git(&["show", &format!("HEAD:{path}")])
    }

    /// The contents of a file as it is staged.
    fn staged(&self, path: &str) -> String {
        self.git(&["show", &format!(":{path}")])
    }

    fn status(&self) -> String {
        self.git(&["status", "--porcelain"])
    }

    /// Looks at what is staged without a commit, as anybody can.
    fn by_hand(&self) -> Ran {
        xtask(self.0.repository.path(), &["staged-files"], &[])
    }
}

/// Twenty lines that Rust has nothing to say about, with these in the place of some.
fn constants(changed: &[(usize, &str)]) -> String {
    let mut lines: Vec<_> = (0..20).map(|n| format!("const A{n}: u8 = {n};")).collect();
    for (at, line) in changed {
        lines[*at] = (*line).to_owned();
    }
    lines.join("\n") + "\n"
}

/// Something that is a token by its looks. It is put together here, or this file would hold one.
fn token() -> String {
    format!("const T: &str = \"npm_{}\";", "aB3d".repeat(9))
}

#[test]
fn what_is_staged_is_formatted_there_and_on_the_disk() {
    let work = Work::new();
    work.write("a.rs", "fn  a( ) { }\n");
    work.write("sub/b c.rs", "fn b(){}");
    work.write("notes.txt", "as  it   is");
    work.git(&["add", "--all"]);
    let ran = work.committed(&[]);
    let said = "staged-files: formatted, and staged again: a.rs, sub/b c.rs.\n";
    assert!(ran.err.ends_with(said), "{ran:?}");
    for (path, contents) in [
        ("a.rs", "fn a() {}\n"),
        ("sub/b c.rs", "fn b() {}\n"),
        ("notes.txt", "as  it   is"),
    ] {
        assert_eq!(work.last(path), contents);
        assert_eq!(work.on_disk(path), contents);
    }
    assert_eq!(work.status(), "");
}

#[test]
fn a_document_is_formatted_as_its_language_is() {
    let work = Work::new();
    let documents = [
        ("a.css", "a{color:red}", "a {\n  color: red;\n}\n"),
        ("a.json", "{\"a\":1}", "{ \"a\": 1 }\n"),
        ("a.md", "# A\n* b", "# A\n\n- b\n"),
        ("a.yaml", "a:   1", "a: 1\n"),
        ("a.yml", "a:   1", "a: 1\n"),
        ("a.toml", "a  =  1", "a  =  1"),
        ("Cargo.lock", "a  =  1", "a  =  1"),
    ];
    for (path, written, _) in documents {
        work.write(path, written);
    }
    work.git(&["add", "--all"]);
    work.committed(&[]);
    for (path, _, formatted) in documents {
        assert_eq!(work.last(path), formatted, "{path}");
        assert_eq!(work.on_disk(path), formatted, "{path}");
    }
    assert_eq!(work.status(), "");
}

#[test]
fn a_document_that_cannot_be_read_is_refused() {
    let work = Work::new();
    work.write("a.md", "* a\n");
    work.write("b.json", "{\"b\": ");
    work.git(&["add", "--all"]);
    let ran = work.refused(&[]);
    assert!(ran.err.contains("staged-files: b.json: "), "{ran:?}");
    assert_eq!(work.on_disk("a.md"), "* a\n");
}

#[test]
fn what_is_not_staged_is_not_committed_and_not_touched() {
    let work = Work::new();
    work.write("constants.rs", &constants(&[(2, "const A2:u8=22;")]));
    work.git(&["add", "--all"]);
    let more = [(2, "const A2:u8=22;"), (15, "const A15:u8=115;")];
    work.write("constants.rs", &constants(&more));
    work.write("new.rs", "fn  new( ) { }\n");
    work.committed(&[]);
    let formatted = (2, "const A2: u8 = 22;");
    assert_eq!(work.last("constants.rs"), constants(&[formatted]));
    let on_disk = constants(&[formatted, (15, "const A15:u8=115;")]);
    assert_eq!(work.on_disk("constants.rs"), on_disk);
    assert_eq!(work.on_disk("new.rs"), "fn  new( ) { }\n");
    assert_eq!(work.status(), " M constants.rs\n?? new.rs\n");
}

/// Which part of such a line is staged cannot be told any more once it is formatted.
#[test]
fn a_file_stays_on_the_disk_as_it_is_when_what_is_not_staged_is_next_to_what_is_formatted() {
    for not_staged in [(2, "const A2:u8=222;"), (3, "const A3:u8=33;")] {
        let work = Work::new();
        let staged = (2, "const A2:u8=22;");
        work.write("constants.rs", &constants(&[staged]));
        work.git(&["add", "--all"]);
        let on_disk = constants(&[staged, not_staged]);
        work.write("constants.rs", &on_disk);
        let ran = work.committed(&[]);
        assert!(
            ran.err.contains("not formatted on the disk") && ran.err.ends_with(": constants.rs.\n"),
            "{ran:?}"
        );
        let formatted = constants(&[(2, "const A2: u8 = 22;")]);
        assert_eq!(work.last("constants.rs"), formatted);
        assert_eq!(work.staged("constants.rs"), formatted);
        assert_eq!(work.on_disk("constants.rs"), on_disk);
    }
}

#[test]
fn a_commit_with_a_secret_in_it_is_refused() {
    let work = Work::new();
    work.write("a.rs", "fn  a( ) { }\n");
    work.write("settings.toml", &token());
    work.git(&["add", "--all"]);
    let ran = work.refused(&[]);
    assert!(ran.err.contains("settings.toml:1  an npm token"), "{ran:?}");
    assert!(!ran.err.contains(&token()), "{ran:?}");
}

#[test]
fn a_secret_that_is_staged_is_found_though_it_is_gone_from_the_disk() {
    let work = Work::new();
    work.write("constants.rs", &constants(&[(15, &token())]));
    work.git(&["add", "--all"]);
    work.write("constants.rs", &constants(&[]));
    let ran = work.refused(&[]);
    assert!(ran.err.contains("constants.rs:16  an npm token"), "{ran:?}");
}

#[test]
fn a_secret_that_is_not_staged_does_not_keep_anybody_from_committing_the_rest() {
    let work = Work::new();
    work.write("constants.rs", &constants(&[(2, "const A2:u8=22;")]));
    work.git(&["add", "--all"]);
    let on_disk = constants(&[(2, "const A2: u8 = 22;"), (15, &token())]);
    work.write("constants.rs", &on_disk);
    work.committed(&[]);
    assert!(!work.last("constants.rs").contains("npm_"));
    assert_eq!(work.on_disk("constants.rs"), on_disk);
}

/// Git leaves this file out until somebody insists.
#[test]
fn the_settings_of_somebodys_own_copy_are_not_committed() {
    let work = Work::new();
    work.write(".env", "PORT=4000\n");
    work.git(&["add", "--force", ".env"]);
    let ran = work.refused(&[]);
    assert!(ran.err.contains(".env:1"), "{ran:?}");
}

/// On some disks these two are one file, and only one of them would be looked at.
#[test]
fn two_names_that_differ_only_in_case_hide_nothing_from_each_other() {
    let work = Work::new();
    work.write("first", &token());
    work.write("second", "nothing");
    for (contents, path) in [("first", "NAME"), ("second", "name")] {
        let contents = work.git(&["hash-object", "-w", contents]);
        let entry = format!("100644,{},{path}", contents.trim_end());
        work.git(&["update-index", "--add", "--cacheinfo", &entry]);
    }
    let ran = work.commit(&[]);
    assert_ne!(ran.code, Some(0), "{ran:?}");
    assert_eq!(
        work.git(&["ls-tree", "--name-only", "HEAD", "name", "NAME"]),
        ""
    );
}

#[test]
fn what_is_not_rust_though_it_says_so_is_refused() {
    let work = Work::new();
    work.write("a.rs", "fn  a( ) { }\n");
    work.write("b.rs", "fn b( {\n");
    work.git(&["add", "--all"]);
    let ran = work.commit(&[]);
    assert_eq!(ran.code, Some(1), "{ran:?}");
    assert!(ran.err.contains("b.rs: error: "), "{ran:?}");
    assert_eq!(work.staged("a.rs"), "fn  a( ) { }\n");
    assert_eq!(work.on_disk("a.rs"), "fn  a( ) { }\n");
}

#[test]
fn a_commit_that_brings_no_file_is_let_through() {
    let work = Work::new();
    work.committed(&["--allow-empty"]);
    work.git(&["rm", "--quiet", "constants.rs"]);
    symlink("crates", work.0.repository.path().join("link.rs")).unwrap();
    work.git(&["add", "link.rs"]);
    let module = "160000,ae5f1e0b1c9a5b1e0f1e0b1c9a5b1e0f1e0b1c9a,module";
    work.git(&["update-index", "--add", "--cacheinfo", module]);
    let ran = work.committed(&[]);
    assert_eq!(ran.err, "staged-files: there is no file to look at.\n");
    let names = ["ls-tree", "--name-only", "HEAD"];
    assert_eq!(work.git(&names), "crates\nlink.rs\nmodule\n");
}

#[test]
fn a_link_that_became_a_file_is_looked_at() {
    let work = Work::new();
    let path = work.0.repository.path().join("a.rs");
    symlink("constants.rs", &path).unwrap();
    work.git(&["add", "--all"]);
    work.committed(&[]);
    fs::remove_file(&path).unwrap();
    work.write("a.rs", "fn  a( ) { }\n");
    work.git(&["add", "--all"]);
    work.committed(&[]);
    assert_eq!(work.last("a.rs"), "fn a() {}\n");
}

#[test]
fn a_file_that_is_only_announced_is_not_part_of_the_commit() {
    let work = Work::new();
    work.write("a.rs", "fn  a( ) { }\n");
    work.write("later.rs", "fn  later( ) { }\n");
    work.git(&["add", "a.rs"]);
    work.git(&["add", "--intent-to-add", "later.rs"]);
    work.committed(&[]);
    assert_eq!(work.last("a.rs"), "fn a() {}\n");
    assert_eq!(work.on_disk("later.rs"), "fn  later( ) { }\n");
    assert_eq!(work.status(), " A later.rs\n");
}

#[test]
fn a_commit_of_everything_leaves_nothing_behind() {
    let work = Work::new();
    work.write("constants.rs", &constants(&[(2, "const A2:u8=22;")]));
    work.committed(&["--all"]);
    let formatted = constants(&[(2, "const A2: u8 = 22;")]);
    assert_eq!(work.last("constants.rs"), formatted);
    assert_eq!(work.on_disk("constants.rs"), formatted);
    assert_eq!(work.status(), "");
}

/// Git makes this commit from an index of its own.
#[test]
fn a_commit_of_one_file_leaves_what_else_is_staged_alone() {
    let work = Work::new();
    work.write("constants.rs", &constants(&[(2, "const A2:u8=22;")]));
    work.write("a.rs", "fn  a( ) { }\n");
    work.git(&["add", "a.rs"]);
    work.committed(&["constants.rs"]);
    let formatted = constants(&[(2, "const A2: u8 = 22;")]);
    assert_eq!(work.last("constants.rs"), formatted);
    assert_eq!(work.staged("constants.rs"), formatted);
    assert_eq!(work.staged("a.rs"), "fn  a( ) { }\n");
    assert_eq!(work.status(), "A  a.rs\n");
}

/// Then the usual one is not there to be changed, and must not be made either: while there is a file
/// of that name, Git does nothing at all.
#[test]
fn git_can_keep_its_index_in_another_place() {
    let work = Work::new();
    let folder = work.0.repository.path().join(".git");
    let index = folder.join("elsewhere");
    fs::copy(folder.join("index"), &index).unwrap();
    work.write("constants.rs", &constants(&[(2, "const A2:u8=22;")]));
    let commit = ["commit", "--quiet", "--message=fix: x", "constants.rs"];
    let index = [("GIT_INDEX_FILE", index.to_str().unwrap())];
    let ran = work.0.git_in(work.0.repository.path(), &commit, &index);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let formatted = constants(&[(2, "const A2: u8 = 22;")]);
    assert_eq!(work.last("constants.rs"), formatted);
    assert!(!folder.join("index.lock").exists());
}

#[test]
fn it_can_be_run_without_a_commit() {
    let work = Work::new();
    work.write("a.rs", "fn  a( ) { }\n");
    work.git(&["add", "--all"]);
    let ran = work.by_hand();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(work.staged("a.rs"), "fn a() {}\n");
    assert_eq!(work.on_disk("a.rs"), "fn a() {}\n");
    assert_eq!(work.status(), "A  a.rs\n");
}

#[test]
fn nothing_changes_when_git_cannot_do_its_part() {
    let work = Work::new();
    work.write("a.rs", "fn  a( ) { }\n");
    work.git(&["add", "--all"]);
    let folder = work.0.repository.path().join(".git");
    let is_unchanged = || {
        assert_eq!(work.staged("a.rs"), "fn  a( ) { }\n");
        assert_eq!(work.on_disk("a.rs"), "fn  a( ) { }\n");
    };

    // This is how one Git tells the others that it is changing what is staged.
    fs::write(folder.join("index.lock"), "").unwrap();
    let ran = work.by_hand();
    assert_eq!(ran.code, Some(2), "{ran:?}");
    assert!(ran.err.contains("index.lock"), "{ran:?}");
    fs::remove_file(folder.join("index.lock")).unwrap();
    is_unchanged();

    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    let ran = work.by_hand();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(ran.code, Some(2), "{ran:?}");
    assert!(ran.err.contains(".git/staged-files-"), "{ran:?}");
    is_unchanged();
}

/// Otherwise it would be committed as it is formatted, and stay on the disk as it is.
#[test]
fn a_file_that_cannot_be_changed_on_the_disk_stops_the_commit() {
    let work = Work::new();
    let written = constants(&[(2, "const A2:u8=22;")]);
    work.write("constants.rs", &written);
    work.git(&["add", "--all"]);
    let path = work.0.repository.path().join("constants.rs");
    for mode in [0o444, 0o000] {
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        let ran = work.commit(&[]);
        assert_eq!(ran.code, Some(1), "{ran:?}");
        assert!(ran.err.contains("ermission denied"), "{ran:?}");
        assert_eq!(work.staged("constants.rs"), written);
    }
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(work.on_disk("constants.rs"), written);
    work.committed(&[]);
    assert_eq!(work.status(), "");
}

/// Somebody works on while what is staged is being formatted.
#[test]
fn what_is_saved_in_the_meantime_is_not_lost() {
    let work = Work::new();
    work.write("constants.rs", &constants(&[(2, "const A2:u8=22;")]));
    work.write("later.rs", "fn  later( ) { }\n");
    work.git(&["add", "--all"]);
    let script = "echo '// More.' >> constants.rs; PATH=\"${PATH#*:}\"; exec rustfmt \"$@\"";
    let rustfmt = stand_in("rustfmt", script);
    let path = path_with(&rustfmt);
    let folder = work.0.repository.path();
    let ran = xtask(folder, &["staged-files"], &[("PATH", &path)]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(ran.out.ends_with("staged: constants.rs.\n"), "{ran:?}");
    let formatted = constants(&[(2, "const A2: u8 = 22;")]);
    assert_eq!(work.staged("constants.rs"), formatted);
    let on_disk = constants(&[(2, "const A2:u8=22;")]) + "// More.\n// More.\n";
    assert_eq!(work.on_disk("constants.rs"), on_disk);
    assert_eq!(work.on_disk("later.rs"), "fn later() {}\n");
}

/// What is not staged is on the disk and nowhere else.
#[test]
fn a_full_disk_costs_nobody_what_is_not_staged() {
    let work = Work::new();
    let written = constants(&[(2, "const A2:u8=22;")]);
    work.write("constants.rs", &written);
    work.git(&["add", "--all"]);
    let on_disk = written + &"// More.\n".repeat(30_000);
    work.write("constants.rs", &on_disk);
    // From here a disk with no room for a longer file looks the same as a full one.
    // When coverage is measured, the program writes down what it ran, and that would not fit either.
    let script = format!(
        "trap '' XFSZ; ulimit -f 100; LLVM_PROFILE_FILE=/dev/null exec '{}' staged-files",
        env!("CARGO_BIN_EXE_xtask")
    );
    let ran = Command::new("/bin/sh")
        .args(["-c", &script])
        .current_dir(work.0.repository.path())
        .output()
        .unwrap();
    let said = String::from_utf8(ran.stderr).unwrap();
    assert_eq!(ran.status.code(), Some(2), "{said}");
    assert!(said.contains("/constants.rs: File too large"), "{said}");
    assert_eq!(work.on_disk("constants.rs"), on_disk);
    assert_eq!(work.git(&["ls-files", "--others"]), "");
}

#[test]
fn a_name_that_is_not_text_is_refused() {
    let work = Work::new();
    let contents = work.git(&["rev-parse", "HEAD:constants.rs"]);
    let entry = [b"100644 ", contents.trim_end().as_bytes(), b"\t\xff.rs\0"].concat();
    let mut stage = Command::new("git");
    stage.current_dir(work.0.repository.path());
    stage.args(["update-index", "-z", "--index-info"]);
    feed(&mut stage, &entry).unwrap();
    let ran = work.refused(&[]);
    assert!(ran.err.contains("a name that is not UTF-8"), "{ran:?}");
}

#[test]
fn a_file_is_renamed_and_keeps_its_mode() {
    let work = Work::new();
    work.write("old.rs", "fn main() {}\n");
    let path = work.0.repository.path().join("old.rs");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    work.git(&["add", "--all"]);
    work.committed(&[]);
    work.git(&["mv", "old.rs", "new.rs"]);
    work.write("new.rs", "fn main() { }\n");
    work.git(&["add", "--all"]);
    work.committed(&[]);
    assert_eq!(work.last("new.rs"), "fn main() {}\n");
    let listed = work.git(&["ls-tree", "HEAD", "old.rs", "new.rs"]);
    assert!(
        listed.starts_with("100755") && listed.ends_with("\tnew.rs\n"),
        "{listed}"
    );
    let path = work.0.repository.path().join("new.rs");
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o755
    );
}

#[test]
fn a_file_can_have_any_name() {
    let work = Work::new();
    let names = [
        "-rf.rs",
        "it's.rs",
        "a \"b\".rs",
        "ü.rs",
        "[x].rs",
        "*.rs",
        "$HOME.rs",
        "a\tb.rs",
        "a\nb.rs",
        ".hidden.rs",
    ];
    for name in names {
        work.write(name, "fn  a( ) { }\n");
    }
    // This one would be an option if it were handed on as it is.
    work.write("--tracked", &token());
    work.git(&["add", "--all"]);
    let ran = work.refused(&[]);
    assert!(ran.err.contains("--tracked:1  an npm token"), "{ran:?}");
    work.write("--tracked", "");
    work.git(&["add", "--all"]);
    work.committed(&[]);
    for name in names {
        assert_eq!(work.last(name), "fn a() {}\n", "{name}");
        assert_eq!(work.on_disk(name), "fn a() {}\n", "{name}");
    }
    assert_eq!(work.status(), "");
}

#[test]
fn a_file_that_is_gone_from_the_disk_or_behind_a_link_is_formatted_only_where_it_is_staged() {
    let work = Work::new();
    let folder = work.0.repository.path();
    let paths = ["gone.rs", "link.rs", "folder/a.rs", "now_a_folder.rs"];
    let written = "fn  a( ) { }\n";
    for path in paths {
        work.write(path, written);
    }
    work.git(&["add", "--all"]);
    // The links lead to these. They say the same as what is staged, and nobody staged them.
    work.write("other.rs", written);
    work.write("others/a.rs", written);
    for path in ["gone.rs", "link.rs", "now_a_folder.rs"] {
        fs::remove_file(folder.join(path)).unwrap();
    }
    symlink("other.rs", folder.join("link.rs")).unwrap();
    fs::create_dir(folder.join("now_a_folder.rs")).unwrap();
    fs::remove_dir_all(folder.join("folder")).unwrap();
    symlink("others", folder.join("folder")).unwrap();
    work.committed(&[]);
    for path in paths {
        assert_eq!(work.last(path), "fn a() {}\n", "{path}");
    }
    assert!(!folder.join("gone.rs").exists());
    assert_eq!(work.on_disk("other.rs"), written);
    assert_eq!(work.on_disk("others/a.rs"), written);
}

/// Some editors end a line in another way, and Git evens that out when the file is staged.
#[test]
fn other_line_ends_on_the_disk_are_no_change_that_is_not_staged() {
    let work = Work::new();
    work.write(".gitattributes", "* text=auto eol=lf\n");
    work.write("a.rs", "fn  a( ) { }\r\nfn  b( ) { }\r\n");
    work.git(&["add", "--all"]);
    work.committed(&[]);
    assert_eq!(work.last("a.rs"), "fn a() {}\nfn b() {}\n");
    assert_eq!(work.on_disk("a.rs"), "fn a() {}\nfn b() {}\n");
    assert_eq!(work.status(), "");
}

/// Git can be told to take a file for unchanged, for settings that everybody has their own of.
#[test]
fn what_git_was_told_to_overlook_on_the_disk_is_not_lost() {
    let work = Work::new();
    work.write("constants.rs", &constants(&[(2, "const A2:u8=22;")]));
    work.git(&["add", "--all"]);
    work.git(&["update-index", "--assume-unchanged", "constants.rs"]);
    let on_disk = constants(&[(2, "const A2:u8=222;")]);
    work.write("constants.rs", &on_disk);
    work.committed(&[]);
    let formatted = constants(&[(2, "const A2: u8 = 22;")]);
    assert_eq!(work.last("constants.rs"), formatted);
    assert_eq!(work.on_disk("constants.rs"), on_disk);
}

#[test]
fn a_commit_that_would_only_undo_the_formatting_is_refused() {
    let work = Work::new();
    work.write("constants.rs", &constants(&[(2, "const A2:u8=2;")]));
    work.git(&["add", "--all"]);
    let ran = work.commit(&[]);
    assert_eq!(ran.code, Some(1), "{ran:?}");
    assert!(
        ran.err.ends_with("so there is nothing to commit.\n"),
        "{ran:?}"
    );
    assert_eq!(work.on_disk("constants.rs"), constants(&[]));
    assert_eq!(work.status(), "");

    // It does not have to be alone.
    work.write("constants.rs", &constants(&[(2, "const A2:u8=2;")]));
    work.write("old.txt", "");
    work.git(&["add", "--all"]);
    work.committed(&[]);
    work.write("constants.rs", &constants(&[(2, "const A2:u8=2;")]));
    work.git(&["rm", "--quiet", "old.txt"]);
    work.git(&["add", "--all"]);
    work.committed(&[]);
    assert_eq!(work.git(&["ls-tree", "HEAD", "old.txt"]), "");
}

/// Two branches that changed the same line, in the middle of being merged. The other one comes from
/// somebody who did not have the hooks.
fn merge(theirs: &str) -> Work {
    let work = Work::new();
    work.git(&["checkout", "--quiet", "-b", "theirs"]);
    work.write("constants.rs", &constants(&[(2, "const A2: u8 = 200;")]));
    work.write("theirs.rs", theirs);
    work.git(&["add", "--all"]);
    let tree = work.git(&["write-tree"]);
    let commit = ["commit-tree", tree.trim(), "-p", "HEAD", "-m", "feat: x"];
    let commit = work.git(&commit);
    work.git(&["reset", "--quiet", "--hard", commit.trim()]);
    work.git(&["checkout", "--quiet", "dev"]);
    work.write("constants.rs", &constants(&[(2, "const A2: u8 = 100;")]));
    work.committed(&["--all"]);
    let merge = ["merge", "--quiet", "theirs"];
    assert_eq!(work.0.git(&merge).code, Some(1));
    work
}

#[test]
fn in_a_merge_only_what_the_merge_itself_changed_is_looked_at() {
    let work = merge("fn  theirs( ) { }\n");
    work.write("constants.rs", &constants(&[(2, "const A2:u8=22;")]));
    work.git(&["add", "--all"]);
    work.committed(&[]);
    let formatted = constants(&[(2, "const A2: u8 = 22;")]);
    assert_eq!(work.last("constants.rs"), formatted);
    assert_eq!(work.last("theirs.rs"), "fn  theirs( ) { }\n");
    assert_eq!(
        work.git(&["rev-list", "--count", "--merges", "HEAD"]),
        "1\n"
    );

    let work = merge("");
    work.write("constants.rs", &constants(&[(2, &token())]));
    work.git(&["add", "--all"]);
    work.refused(&[]);
}

#[test]
fn a_merge_can_be_committed_though_it_changes_nothing_here() {
    let work = merge("");
    work.git(&["rm", "--quiet", "--force", "theirs.rs"]);
    work.write("constants.rs", &constants(&[(2, "const A2:u8=100;")]));
    work.git(&["add", "--all"]);
    work.committed(&[]);
    assert_eq!(
        work.git(&["rev-list", "--count", "--merges", "HEAD"]),
        "1\n"
    );
    assert_eq!(work.git(&["diff", "HEAD~1"]), "");
}

#[test]
fn a_linked_worktree_has_an_index_of_its_own() {
    let work = Work::new();
    work.git(&["worktree", "add", "--quiet", "linked"]);
    work.write("a.rs", "fn  a( ) { }\n");
    work.git(&["add", "a.rs"]);
    let linked = work.0.repository.path().join("linked");
    let in_linked = |arguments: &[&str]| {
        let ran = work.0.git_in(&linked, arguments, &[]);
        assert_eq!(ran.code, Some(0), "{arguments:?}: {ran:?}");
        ran.out
    };
    work.write("linked/constants.rs", &constants(&[(2, "const A2:u8=22;")]));
    in_linked(&["add", "--all"]);
    let on_disk = [(2, "const A2:u8=22;"), (15, "const A15:u8=115;")];
    work.write("linked/constants.rs", &constants(&on_disk));
    in_linked(&["commit", "--quiet", "--message=fix: x"]);
    let formatted = (2, "const A2: u8 = 22;");
    assert_eq!(
        in_linked(&["show", "HEAD:constants.rs"]),
        constants(&[formatted])
    );
    let on_disk = constants(&[formatted, (15, "const A15:u8=115;")]);
    assert_eq!(work.on_disk("linked/constants.rs"), on_disk);
    assert_eq!(work.status(), "A  a.rs\n?? linked/\n");
    assert_eq!(work.on_disk("a.rs"), "fn  a( ) { }\n");
}

#[test]
fn the_first_commit_of_a_branch_is_looked_at_as_well() {
    let work = Work::new();
    work.git(&["checkout", "--quiet", "--orphan", "first"]);
    work.write("a.rs", "fn  a( ) { }\n");
    work.git(&["add", "--all"]);
    work.committed(&[]);
    assert_eq!(work.last("a.rs"), "fn a() {}\n");
    assert_eq!(work.git(&["rev-list", "--count", "HEAD"]), "1\n");
    work.write("b.rs", &token());
    work.git(&["checkout", "--quiet", "--orphan", "second"]);
    work.git(&["add", "--all"]);
    assert_eq!(work.commit(&[]).code, Some(1));
}
