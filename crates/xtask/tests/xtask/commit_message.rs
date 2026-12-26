//! Which messages and titles are let through, and what is said about the others.

use crate::support::Repository;
use openrunic_xtask::Failure;
use openrunic_xtask::commit_message::Problem::{
    BreakingChange, Form, FullStop, LongFirstLine, LongLine, NoScope, NotApart, Scope, Space, Type,
};
use openrunic_xtask::commit_message::{Problem, Rules, SCOPES, TYPES, run};
use openrunic_xtask::repo::git;
use std::fs;
use std::sync::LazyLock;

/// Getting the patterns ready takes much longer than using them.
static RULES: LazyLock<Rules> = LazyLock::new(|| Rules::new().unwrap());

/// What is wrong with a commit that has this message.
fn problems(message: &str) -> Vec<Problem> {
    RULES.problems(message, None)
}

/// What is wrong with the same text in the file that Git gives to the hook.
fn problems_in_file(file: &str) -> Vec<Problem> {
    RULES.problems(file, Some("#"))
}

fn title_problems(title: &str) -> Vec<Problem> {
    RULES.title_problems(title)
}

/// So many times this letter.
fn times(count: usize, letter: &str) -> String {
    letter.repeat(count)
}

#[test]
fn every_type_and_every_scope_is_let_through() {
    for kind in TYPES {
        assert_eq!(problems(&format!("{kind}: show the last page")), []);
        for scope in SCOPES {
            let first = format!("{kind}({scope}): show the last page");
            assert_eq!(problems(&first), [], "{first}");
            assert_eq!(title_problems(&first), [], "{first}");
        }
    }
}

#[test]
fn a_change_that_breaks_something_is_marked_in_front_of_the_colon() {
    assert_eq!(problems("feat!: show the last page"), []);
    assert_eq!(problems("feat(api)!: show the last page"), []);
    assert_eq!(title_problems("feat(api)!: show the last page"), []);
}

#[test]
fn several_scopes_have_a_slash_or_a_comma_between_them() {
    for scopes in ["web/api", "web\\api", "web,api", "web, api", "web/ui, api"] {
        assert_eq!(problems(&format!("feat({scopes}): x")), [], "{scopes}");
    }
}

#[test]
fn each_scope_that_is_not_in_the_list_is_named() {
    assert_eq!(
        problems("feat(web,frontend/Api): x"),
        [Scope("frontend".into()), Scope("Api".into())]
    );
    assert_eq!(problems("feat(web ,api): x"), [Scope("web ".into())]);
    assert_eq!(problems("feat(web,): x"), [Scope(String::new())]);
}

#[test]
fn a_type_that_is_not_in_the_list_is_named() {
    assert_eq!(problems("Feat(web): x"), [Type("Feat".into())]);
    assert_eq!(problems("feature: x"), [Type("feature".into())]);
    assert_eq!(
        problems("fonctionnalité: x"),
        [Type("fonctionnalité".into())]
    );
}

/// The brackets and the colon of a subject are its own. Taken for those of the scope, they would
/// make a good message look as if its scope were unknown.
#[test]
fn a_subject_can_have_brackets_and_a_colon_in_it() {
    assert_eq!(problems("feat!: show (all) pages (again)!: x"), []);
    assert_eq!(problems("feat: show the pages: all of them"), []);
}

#[test]
fn what_does_not_begin_with_a_type_and_a_subject_is_refused() {
    for message in [
        "show the last page",
        "feat",
        "feat:",
        "feat: ",
        "feat:x",
        "feat x",
        "feat (web): x",
        "feat(web) : x",
        "feat(web: x",
        "feat!!: x",
        "(web): x",
        ": x",
        " feat: x",
        "",
        " \n",
    ] {
        assert!(problems(message).contains(&Form), "{message:?}");
        assert_eq!(title_problems(message), [Form], "{message:?}");
    }
}

/// Behind one of these, some programs begin a new line and others go on.
#[test]
fn nothing_hides_behind_another_kind_of_line_end() {
    for end in ['\r', '\u{2028}', '\u{2029}'] {
        assert_eq!(problems(&format!("feat: x{end}and more")), [Form]);
        assert_eq!(
            title_problems(&format!("feat(web): x{end}and more")),
            [Form]
        );
        assert_eq!(problems(&format!("Merge branch 'x'{end}and more")), [Form]);
    }
}

#[test]
fn the_first_line_has_a_hundred_characters_at_most() {
    assert_eq!(problems(&format!("feat: {}", times(94, "a"))), []);
    assert_eq!(
        problems(&format!("feat: {}", times(95, "a"))),
        [LongFirstLine(101)]
    );
    assert_eq!(problems(&format!("feat: {}", times(94, "é"))), []);
    assert_eq!(problems(&format!("feat: {}", times(47, "🩺"))), []);
    assert_eq!(
        problems(&format!("feat: {}", times(48, "🩺"))),
        [LongFirstLine(102)]
    );
}

#[test]
fn there_is_no_space_around_the_first_line() {
    assert_eq!(problems("feat: x \n\nbody"), [Space]);
    assert_eq!(problems("feat: x\u{a0}"), [Space]);
    assert_eq!(problems("feat: x\u{feff}"), [Space]);
    assert_eq!(problems(" feat: x"), [Form, Space]);
}

#[test]
fn the_first_line_ends_without_a_full_stop() {
    assert_eq!(problems("feat: x."), [FullStop]);
    assert_eq!(problems("feat: x.."), [FullStop]);
    assert_eq!(problems("feat: and so on..."), []);
    assert_eq!(problems("feat: x\n\nA sentence."), []);
}

#[test]
fn a_breaking_change_is_not_announced_where_the_type_belongs() {
    for first in ["BREAKING CHANGE: it is gone", "BREAKING-CHANGE: it is gone"] {
        assert_eq!(problems(first), [Form, BreakingChange]);
        assert_eq!(problems(&format!("feat: x\n\n{first}")), []);
    }
}

#[test]
fn a_line_further_down_is_only_longer_with_a_link_in_it() {
    let hundred = times(100, "a");
    let longer = times(101, "a");
    assert_eq!(problems(&format!("feat: x\n\n{hundred}")), []);
    assert_eq!(
        problems(&format!("feat: x\n\n{longer}\n\nRefs: {hundred}")),
        [
            LongLine(longer.clone()),
            LongLine(format!("Refs: {hundred}"))
        ]
    );
    for link in [
        format!("{longer} https://example.org/pages"),
        format!("{longer} (http://example.org)"),
        format!("Co-authored-by: {longer} <testina@example.org>"),
        format!("Signed-off-by: {longer} <testina@example.org>  "),
    ] {
        assert_eq!(problems(&format!("feat: x\n\n{link}")), [], "{link}");
    }
    for none in [
        format!("{longer} https:// example.org"),
        format!("{longer} xhttps://example.org"),
        format!("{longer} <testina@example.org>"),
        format!("Co-authored-by: {longer} <testina>"),
        format!("Co-authored-by: {longer} <testina@example.org> and others"),
    ] {
        assert_eq!(
            problems(&format!("feat: x\n\n{none}")),
            [LongLine(none.clone())]
        );
    }
}

#[test]
fn an_empty_line_in_front_of_the_body_and_the_footer_is_only_advised() {
    assert_eq!(problems("feat: x\n\nWhy.\n\nRefs #925"), []);
    assert_eq!(problems("feat: x\nWhy."), [NotApart("body")]);
    assert_eq!(problems("feat: x\nRefs #925"), [NotApart("footer")]);
    for footer in [
        "Refs #925",
        "Refs: #925",
        "BREAKING CHANGE: it is gone",
        "BREAKING-CHANGE:",
        "breaking change: it is gone",
        "* BREAKING CHANGE: it is gone",
    ] {
        let message = format!("feat: x\n\nWhy.\n{footer}");
        assert_eq!(problems(&message), [NotApart("footer")], "{footer}");
    }
    for body in ["- Refs #925", "Two words: x", "Refs:#925", "Refs: ", "é: x"] {
        assert_eq!(problems(&format!("feat: x\n\nWhy.\n{body}")), [], "{body}");
    }
    assert!(!NotApart("body").is_refused());
    assert!(Form.is_refused());
}

#[test]
fn a_message_can_end_its_lines_as_windows_does() {
    assert_eq!(problems("feat: x\r\n\r\nWhy.\r\n\r\nRefs #925\r\n"), []);
    assert_eq!(problems("\r\nfeat: x\r\n"), []);
}

/// Git, and the services that merge for somebody, write these on their own.
#[test]
fn what_a_program_wrote_is_let_through() {
    for message in [
        "Merge pull request #1 from example/branch",
        "Merge branch 'dev' into feat/pages",
        "Merge branch 'dev'\n\n# Conflicts:\n#\tREADME.md",
        "Merge branch 'dev'\r\n\r\nWhy.",
        "Merge remote-tracking branch 'origin/dev'",
        "Merge tag 'v1.2.3'",
        "Merge dev into feat/pages",
        "Merged in feat/pages (pull request #1)",
        "Merged feat/pages into dev",
        "Merged PR 12: Show the last page",
        "Automatic merge from dev",
        "Auto-merged dev into feat/pages",
        "Revert \"feat(web): show the last page\"",
        "revert the last page",
        "Reapply \"feat(web): show the last page\"",
        "fixup! feat(web): show the last page",
        "squash! feat(web): show the last page",
        "amend! feat(web): show the last page",
        "1.2.3",
        "v1.2.3-beta.1+build.5",
        "chore: 1.2.3",
        "chore(release): v1.2.3 [skip ci]",
        "chore(release): 1.2.3 (CI SKIP)\n\nWhat is new.",
    ] {
        assert_eq!(problems(message), [], "{message}");
    }
}

#[test]
fn what_only_looks_like_it_is_judged_like_any_other() {
    for message in [
        "Merge the two pages",
        "Merge branch",
        "Merge branch ",
        "Merged the two pages",
        "Merged PR 12",
        "Auto-merged dev",
        "Reverts the last page",
        "Revert",
        "fixup the last page",
        "Fixup! feat: x",
        "\nRevert \"feat: x\"",
        "1.2",
        "1.2.3 shows the last page",
        "1.2.3.4",
        "01.2.3",
        "1.2.3-beta.01",
        "1.2.3-",
        "chore 1.2.3",
        "9007199254740992.0.0",
        "1.2.3 [skip tests]",
    ] {
        assert!(problems(message).contains(&Form), "{message}");
    }
    assert_eq!(problems("feat: 1.2.3."), [FullStop]);
    let long = format!("1.2.3-{}", times(251, "a"));
    assert_eq!(problems(&long), [Form, LongFirstLine(257)]);
    assert_eq!(problems(long.trim_end_matches("a")), [Form]);
    assert_eq!(problems(&format!("1.2.3-{}", times(250, "a"))), []);
}

#[test]
fn a_title_needs_a_scope() {
    assert_eq!(title_problems("feat: x"), [NoScope]);
    assert_eq!(title_problems("feat(): x"), [NoScope]);
    assert_eq!(title_problems("Feat!: x"), [Type("Feat".into()), NoScope]);
    assert_eq!(problems("feat(): x"), []);
}

#[test]
fn a_title_has_a_comma_between_two_scopes() {
    assert_eq!(title_problems("feat(web,api): x"), []);
    assert_eq!(title_problems("feat(web , api): x"), []);
    // On some keyboards a space comes out like this when another key is held a moment too long.
    assert_eq!(title_problems("feat(web,\u{a0}api): x"), []);
    assert_eq!(
        title_problems("feat(web/api, ,Ui): x"),
        [
            Scope("web/api".into()),
            Scope(String::new()),
            Scope("Ui".into())
        ]
    );
}

/// Whatever made the commits of a pull request, a person can edit its title.
#[test]
fn a_title_is_never_excused() {
    for title in ["Revert \"feat(web): x\"", "Merge branch 'dev'", "1.2.3"] {
        assert_eq!(title_problems(title), [Form], "{title}");
    }
}

#[test]
fn the_comments_in_the_file_are_not_judged() {
    let long = times(101, "a");
    let file = format!("feat: x\n\nWhy.\n\n# {long}\n#\tmodified: {long}\n");
    assert_eq!(problems_in_file(&file), []);
    assert_eq!(problems(&file).len(), 2);
    assert_eq!(RULES.problems("feat: x\n;; Notes.", Some(";;")), []);
    // Two paragraphs from the command line. Git keeps the first of them, and it is the title.
    assert!(problems_in_file("#925 is next\n\nfeat: x\n").contains(&Form));
}

/// `git commit --verbose` shows the changes below this line, and drops them again.
#[test]
fn the_changes_below_the_cut_are_not_judged() {
    let cut = "------------------------ >8 ------------------------";
    let long = times(101, "a");
    assert_eq!(problems_in_file(&format!("feat: x\n# {cut}\n+{long}")), []);
    for kept in [format!("; {cut}"), cut.to_owned()] {
        let file = format!("feat: x\n\n{kept}\n+{long}");
        assert_eq!(problems_in_file(&file), [LongLine(format!("+{long}"))]);
    }
}

/// `git commit --message="#925: show the last page"` keeps this line, whatever it looks like.
#[test]
fn a_message_of_comments_alone_is_refused() {
    assert_eq!(problems_in_file("#925: show the last page\n"), [Form]);
    assert_eq!(problems_in_file("# Why.\nfeat: x\n"), []);
    assert_eq!(problems_in_file("# Why.\n# Why not.\n"), [Form]);
}

#[test]
fn each_problem_says_what_to_do() {
    let said = |problem: Problem| problem.to_string();
    assert_eq!(
        said(Form),
        "It has to begin with `type(scope): subject`, with a space after the colon, such as \
         `fix(api): show the last page of results`."
    );
    assert_eq!(problems("fix(api): show the last page of results"), []);
    assert_eq!(
        said(Type("Feat".into())),
        "`Feat` is not one of the types: build, chore, ci, docs, feat, fix, perf, refactor, \
         revert, style, test."
    );
    let scopes = "web, portal, api, database, fhir, types, ui, lib, repo, ci, docs";
    assert_eq!(
        said(Scope("Web".into())),
        format!("`Web` is not one of the scopes: {scopes}.")
    );
    assert_eq!(
        said(NoScope),
        format!("It needs a scope in brackets, one of {scopes}.")
    );
    assert_eq!(
        said(BreakingChange),
        "A breaking change is marked with `!` in front of the colon, or with a line further down \
         that begins with `BREAKING CHANGE: `."
    );
    assert_eq!(
        said(LongFirstLine(120)),
        "The first line has 120 characters, and 100 is the most."
    );
    assert_eq!(said(Space), "The first line begins or ends with a space.");
    assert_eq!(said(FullStop), "The first line ends with a full stop.");
    assert_eq!(
        said(LongLine(times(101, "a"))),
        format!(
            "The line \"{}...\" has 101 characters, and 100 is the most unless there is a link in \
             it.",
            times(40, "a")
        )
    );
    assert_eq!(
        said(NotApart("footer")),
        "An empty line belongs in front of the footer."
    );
}

/// What the task finds in a file of this repository.
fn in_file(repository: &Repository, file: &str) -> Result<(), Failure> {
    run(repository.path(), &[file.to_owned()])
}

fn in_range(repository: &Repository, from: &str, to: &str) -> Result<(), Failure> {
    let arguments = ["--from", from, "--to", to].map(str::to_owned);
    run(repository.path(), &arguments)
}

/// Commits nothing under this message, whatever Git would do to it, and names the commit.
fn commit(repository: &Repository, message: &str) -> String {
    let message = format!("--message={message}");
    let commit = ["commit", "--quiet", "--allow-empty", "--cleanup=verbatim"];
    git(repository.path(), &[&commit[..], &[&message]].concat()).unwrap();
    name(repository, "HEAD")
}

fn name(repository: &Repository, revision: &str) -> String {
    let name = git(repository.path(), &["rev-parse", "--short", revision]).unwrap();
    String::from_utf8(name).unwrap().trim().to_owned()
}

#[test]
fn a_refused_message_is_not_lost() {
    let repository = Repository::new();
    fs::write(repository.path().join("good"), "feat: x\n# Notes.\n").unwrap();
    fs::write(repository.path().join("bad"), "Show the last page.\n").unwrap();
    assert_eq!(in_file(&repository, "good"), Ok(()));
    assert_eq!(
        in_file(&repository, "bad"),
        Err(Failure::Found(format!(
            "The message is refused:\n  - It has to begin with `type(scope): subject`, with a \
             space after the colon, such as `fix(api): show the last page of results`.\n  - The \
             first line ends with a full stop.\ncommit-message: nothing was committed. Commit \
             again with `--edit --file=\"{}/bad\"` to go on with this message.",
            repository.path().display()
        )))
    );
}

#[test]
fn a_comment_begins_with_whatever_git_was_told() {
    let repository = Repository::new();
    let file = repository.path().join("message");
    fs::write(&file, format!("feat: x\n\n;; {}\n", times(101, "a"))).unwrap();
    assert!(in_file(&repository, "message").is_err());
    git(repository.path(), &["config", "core.commentString", ";;"]).unwrap();
    assert_eq!(in_file(&repository, "message"), Ok(()));
    fs::write(&file, "# x\n").unwrap();
    assert!(in_file(&repository, "message").is_err());
}

#[test]
fn a_message_that_cannot_be_read_is_not_a_good_one() {
    let Err(Failure::CouldNotRun(why)) = in_file(&Repository::new(), "none") else {
        panic!("it was let through");
    };
    assert!(why.starts_with("none: "), "{why}");
}

#[test]
fn every_commit_of_a_range_is_judged_and_the_bad_ones_are_named() {
    let repository = Repository::new();
    let before = commit(&repository, "Before anybody asked");
    let good = commit(&repository, "feat(web): show the last page");
    let bad = commit(&repository, "\n\nShow the last page\n\nWhy.");
    commit(&repository, "Revert \"feat(web): show the last page\"");
    let empty = commit(&repository, "Feat(web): x\nWhy.");
    assert_eq!(in_range(&repository, &before, &good), Ok(()));
    let Err(Failure::Found(said)) = in_range(&repository, &before, "HEAD") else {
        panic!("it was let through");
    };
    let form = Form.to_string();
    let kind = Type("Feat".into()).to_string();
    let apart = NotApart("body").to_string();
    assert_eq!(
        said,
        format!(
            "{empty} \"Feat(web): x\" is refused:\n  - {kind}\n  - {apart}\n{bad} \"Show the last \
             page\" is refused:\n  - {form}\ncommit-message: `git rebase --interactive {before}` \
             rewords a commit."
        )
    );
}

/// A merge is a commit of the range like any other, and so is what came in with it.
#[test]
fn what_was_merged_is_judged_as_well() {
    let repository = Repository::new();
    let git = |arguments: &[&str]| git(repository.path(), arguments).unwrap();
    commit(&repository, "feat: x");
    git(&["branch", "base"]);
    git(&["checkout", "--quiet", "-b", "other"]);
    commit(&repository, "Feat: y");
    git(&["checkout", "--quiet", "dev"]);
    commit(&repository, "feat: z");
    git(&["merge", "--quiet", "--no-ff", "--no-edit", "other"]);
    let Err(Failure::Found(said)) = in_range(&repository, "base", "dev") else {
        panic!("it was let through");
    };
    assert_eq!(said.matches(" is refused:").count(), 1, "{said}");
    assert!(said.contains("\"Feat: y\" is refused:"), "{said}");
}

/// Whoever reads a log takes each of its lines for something this says itself.
#[test]
fn a_message_does_not_begin_a_line_of_what_is_said() {
    let repository = Repository::new();
    let before = commit(&repository, "feat: x");
    let long = format!("Quoted {}\u{1b}[2J", times(101, "a"));
    commit(&repository, &format!("feat(\rQuoted): y\n\n{long}"));
    let Err(Failure::Found(said)) = in_range(&repository, &before, "HEAD") else {
        panic!("it was let through");
    };
    assert_eq!(said.matches("Quoted").count(), 2, "{said}");
    assert!(
        !said
            .lines()
            .any(|line| line.trim_start().starts_with("Quoted"))
    );
    assert!(!said.contains(['\r', '\u{1b}']), "{said:?}");
}

#[test]
fn a_range_that_shows_nothing_is_not_a_good_one() {
    let repository = Repository::new();
    let first = commit(&repository, "feat: x");
    assert_eq!(
        in_range(&repository, &first, &first),
        Err(Failure::CouldNotRun(format!(
            "--from and --to are both {first}, so there is nothing to look at"
        )))
    );
    git(
        repository.path(),
        &["checkout", "--quiet", "--orphan", "other"],
    )
    .unwrap();
    commit(&repository, "Another beginning");
    for (from, to) in [("dev", "other"), ("none", "dev"), ("--all", "dev")] {
        let Err(Failure::CouldNotRun(why)) = in_range(&repository, from, to) else {
            panic!("{from} to {to} was let through");
        };
        assert!(why.starts_with("git merge-base "), "{why}");
        assert!(why.ends_with("fetch the whole history."), "{why}");
    }
}

#[test]
fn anything_else_is_answered_with_how_to_use_it() {
    let repository = Repository::new();
    for arguments in [
        &[][..],
        &["--help"],
        &["--from", "dev"],
        &["--pull-request", "926"],
        &["one", "two"],
    ] {
        let arguments: Vec<_> = arguments.iter().map(|word| (*word).to_owned()).collect();
        let Err(Failure::CouldNotRun(why)) = run(repository.path(), &arguments) else {
            panic!("{arguments:?} was let through");
        };
        assert!(why.starts_with("usage: "), "{why}");
    }
}

#[cfg(unix)]
mod started {
    use super::commit;
    use crate::stand_in::{path_with, stand_in};
    use crate::support::{Ran, Repository, xtask};

    const TITLE: [&str; 4] = ["commit-message", "--pull-request", "example/pages", "12"];

    /// Asks for the title while this script answers in the place of curl.
    fn title(script: &str, token: &str) -> Ran {
        let curl = stand_in("curl", script);
        let path = path_with(&curl);
        let environment = [("PATH", path.as_str()), ("GITHUB_TOKEN", token)];
        xtask(Repository::new().path(), &TITLE, &environment)
    }

    /// It answers with this title, provided that it was asked for the right thing with the token.
    fn answering(title: &str) -> String {
        format!(
            r#"told="$(cat)"
case "$told" in
  *'url = "https://api.github.com/repos/example/pages/pulls/12"'*'Bearer a token"'*)
    printf '%s\n200' '{{"number": 12, "title": "{title}"}}' ;;
  *) printf '\n404' ;;
esac"#
        )
    }

    #[test]
    fn the_title_is_the_one_the_pull_request_has_now() {
        assert_eq!(
            title(&answering("feat(web): show the last page"), "a token"),
            Ran {
                code: Some(0),
                out: "commit-message: the title is in form.\n".to_owned(),
                err: String::new(),
            }
        );
        let refused = title(&answering("feat: show the last page"), "a token");
        assert_eq!(refused.code, Some(1));
        assert_eq!(refused.out, "");
        assert!(
            refused
                .err
                .starts_with("\"feat: show the last page\" is refused:\n  - It needs a scope"),
            "{refused:?}"
        );
        assert!(
            refused.err.ends_with(
                "commit-message: edit the title of the pull request, and this looks at it again.\n"
            ),
            "{refused:?}"
        );
    }

    #[test]
    fn a_title_that_cannot_be_had_is_not_a_good_one() {
        // One that ends well has to read its input first, as curl does.
        let nothing = "cat > /dev/null; printf '{}\\n200'".to_owned();
        for (script, why) in [
            (answering("feat(web): x"), "GitHub answered 404"),
            (nothing, "missing field `title`"),
            ("echo refused >&2; exit 7".to_owned(), "refused"),
        ] {
            let ran = title(&script, "another token");
            assert_eq!(ran.code, Some(2), "{ran:?}");
            let begins = "commit-message could not run: pull request 12: ";
            assert!(ran.err.starts_with(begins), "{ran:?}");
            assert!(ran.err.contains(why), "{ran:?}");
        }
        let without = xtask(Repository::new().path(), &TITLE, &[]);
        assert_eq!(without.code, Some(2), "{without:?}");
    }

    #[test]
    fn advice_is_given_and_nothing_is_refused_for_it() {
        let repository = Repository::new();
        let before = commit(&repository, "feat: x");
        let name = commit(&repository, "feat: y\nWhy.");
        let range = ["commit-message", "--from", &before, "--to", "HEAD"];
        assert_eq!(
            xtask(repository.path(), &range, &[]),
            Ran {
                code: Some(0),
                out: format!(
                    "{name} \"feat: y\" could be better:\n  - An empty line belongs in front of \
                     the body.\ncommit-message: 1 commits are in form.\n"
                ),
                err: String::new(),
            }
        );
    }
}
