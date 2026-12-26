//! Laying documents out, and never changing what they say.

use crate::support::Repository;
use openrunic_xtask::Failure;
use openrunic_xtask::format::{laid_out, run};
use std::fs;
use std::path::Path;

/// One document in each language with everything in it that a setting decides, and how it is
/// written.
const DOCUMENTS: &[(&str, &str, &str)] = &[
    (
        "a.css",
        r#"@charset "utf-8";
@import url("tokens.css");
a,b>c{color:var(--ink);background:url( "x.png" )}
.card{
  transition: color 1s, opacity 2s;
  will-change: var(--which) , opacity;


  --font: 'Bricolage Grotesque', ui-sans-serif, system-ui, -apple-system, 'Segoe UI', Roboto, 'Helvetica Neue', Arial, sans-serif;
  --shadow: 0 1px 2px var(--edge), 0 2px 4px var(--edge);
  background: linear-gradient(to left, var(--surface-data) 40%, transparent) 100% 0 / 44px 100% no-repeat local, none;
  margin:-.5em auto 0 !important
}
/* Two
     lines. */
li:nth-child(2n+1)::before{content:"it's"}
[type=text]{grid-template-areas:'a b' 'c d'}
@keyframes turn{to{rotate:1turn;transition:color 1s,opacity 2s}}
"#,
        r#"@charset "utf-8";
@import url('tokens.css');
a,
b > c {
  color: var(--ink);
  background: url('x.png');
}
.card {
  transition:
    color 1s,
    opacity 2s;
  will-change: var(--which), opacity;

  --font:
    'Bricolage Grotesque', ui-sans-serif, system-ui, -apple-system, 'Segoe UI', Roboto,
    'Helvetica Neue', Arial, sans-serif;
  --shadow: 0 1px 2px var(--edge), 0 2px 4px var(--edge);
  background:
    linear-gradient(to left, var(--surface-data) 40%, transparent) 100% 0 / 44px 100% no-repeat
      local,
    none;
  margin: -0.5em auto 0 !important;
}
/* Two
     lines. */
li:nth-child(2n + 1)::before {
  content: "it's";
}
[type='text'] {
  grid-template-areas: 'a b' 'c d';
}
@keyframes turn {
  to {
    rotate: 1turn;
    transition:
      color 1s,
      opacity 2s;
  }
}
"#,
    ),
    (
        "a.json",
        r#"{"a":1,"list":[1,2,3],
  "long": ["a text that takes some room", "another text that takes some room", "and a third one of them"],
  "empty": {}, "nested": {"b": null} //why
}"#,
        r#"{
  "a": 1,
  "list": [1, 2, 3],
  "long": [
    "a text that takes some room",
    "another text that takes some room",
    "and a third one of them"
  ],
  "empty": {},
  "nested": { "b": null } //why
}
"#,
    ),
    ("a.jsonc", "{\n\"a\": 1}", "{\n  \"a\": 1,\n}\n"),
    (
        "a.md",
        r#"# Title #

* one
* two
    * three

1) first
2) second

A *light* and a __strong__ word, in a line that is longer than one hundred characters and that nobody breaks.
And a second one.
| a | b |
|---|:-:|
| 1 | long text |

~~~json
{"a":1}
~~~

```css
.a{color:var(--ink)}
```

```json
{ "a": ... }
```

```rust

  fn  main() {

    let   x = 1;
  }

```

<details>
  <summary>More</summary>

text

</details>

***
"#,
        r#"# Title

- one
- two
  - three

1. first
2. second

A _light_ and a **strong** word, in a line that is longer than one hundred characters and that nobody breaks.
And a second one.

| a   |     b     |
| --- | :-------: |
| 1   | long text |

```json
{ "a": 1 }
```

```css
.a {
  color: var(--ink);
}
```

```json
{ "a": ... }
```

```rust

  fn  main() {

    let   x = 1;
  }

```

<details>
  <summary>More</summary>

text

</details>

---
"#,
    ),
    (
        "a.yaml",
        r#"# Why it is so.
name:   "CI"
on: [push,   pull_request]
jobs:
    build:
        steps:
        - run: |
            echo "one"  
              two
        - name: "it's"
          with: {node: "22"}


        - uses: "${{ matrix.os }}" # The one above.
"#,
        r#"# Why it is so.
name: 'CI'
on: [push, pull_request]
jobs:
  build:
    steps:
      - run: |
          echo "one"  
            two
      - name: "it's"
        with: { node: '22' }

      - uses: '${{ matrix.os }}' # The one above.
"#,
    ),
];

/// These documents, committed as they are in this column.
fn repository(column: impl Fn(&(&str, &'static str, &'static str)) -> &'static str) -> Repository {
    let repository = Repository::new().with("src/main.rs", "fn  main() {}\n");
    let documents = DOCUMENTS.iter();
    documents
        .fold(repository, |made, document| {
            made.with(document.0, column(document))
        })
        .committed()
}

fn read(folder: &Path, name: &str) -> String {
    fs::read_to_string(folder.join(name)).unwrap()
}

/// Runs the task on these arguments. What it found comes back as text.
fn found(folder: &Path, arguments: &[&str]) -> String {
    let arguments: Vec<_> = arguments.iter().map(|&word| word.to_owned()).collect();
    match run(folder, &arguments) {
        Err(Failure::Found(found)) => found,
        other => panic!("{other:?}"),
    }
}

/// Why a text is not laid out.
fn refused(name: &str, text: &str) -> String {
    laid_out(name, text.as_bytes()).unwrap().unwrap_err()
}

#[test]
fn every_language_is_written_the_way_this_repository_writes_it() {
    let repository = repository(|document| document.1);
    run(repository.path(), &[]).unwrap();
    for (name, _, expected) in DOCUMENTS {
        assert_eq!(read(repository.path(), name), *expected, "{name}");
    }
    assert_eq!(read(repository.path(), "src/main.rs"), "fn  main() {}\n");
}

/// Otherwise whoever ran it would be told by CI to run it again.
#[test]
fn what_was_laid_out_is_in_order() {
    let repository = repository(|document| document.2);
    assert_eq!(run(repository.path(), &["--check".into()]), Ok(()));
}

#[test]
fn a_check_names_what_would_change_and_changes_nothing() {
    let repository = repository(|document| document.1);
    let mut expected = "format: these files are not laid out as they should be:".to_owned();
    for (name, ..) in DOCUMENTS {
        expected += &format!("\n  {name}: `cargo xtask format` would change it");
    }
    assert_eq!(found(repository.path(), &["--check"]), expected);
    for (name, written, _) in DOCUMENTS {
        assert_eq!(read(repository.path(), name), *written, "{name}");
    }
}

/// The hook names everything that is staged, whatever language it is in, in a folder without Git.
#[test]
fn only_the_files_that_are_named_are_laid_out() {
    let repository = repository(|document| document.1);
    let folder = repository.path();
    fs::remove_dir_all(folder.join(".git")).unwrap();
    let named = ["src/main.rs".into(), format!("{}/a.md", folder.display())];
    run(folder, &named).unwrap();
    for (name, written, expected) in DOCUMENTS {
        let expected = if *name == "a.md" { expected } else { written };
        assert_eq!(read(folder, name), *expected, "{name}");
    }
    assert_eq!(run(folder, &["src/main.rs".into()]), Ok(()));
}

/// The libraries make mistakes with documents that are written in an unusual way. Whoever wrote one
/// is told, and it stays as it is. Everything else is laid out all the same.
#[test]
fn a_document_that_would_say_something_else_is_left_as_it_is() {
    let script = "run: |\n  one\n    \n  two\n";
    let repository = Repository::new()
        .with("a.yaml", script)
        .with("b.json", "{\"a\":1}");
    let found = found(repository.path(), &[]);
    assert!(
        found.ends_with(
            "\n  a.yaml: it has to be written another way, because laying it out would turn \
             \"'one\\n  \\ntwo\\n' 0 None\" into \"'one\\n\\ntwo\\n' 0 None\""
        ),
        "{found}"
    );
    assert_eq!(read(repository.path(), "a.yaml"), script);
    assert_eq!(read(repository.path(), "b.json"), "{ \"a\": 1 }\n");

    // It is another length when `--gap` is a sum.
    let sum = refused("a.css", "a { width: calc(1px - (2 * var(--gap))) }");
    assert!(
        sum.ends_with("would turn \"brackets around var(--gap)\" into \"\""),
        "{sum}"
    );

    let task = refused("a.md", "- [ ] ---\n");
    assert!(task.contains("because laying it out would turn"), "{task}");
}

/// What only looks like a change of its own would be one on the page.
#[test]
fn a_task_to_tick_off_does_not_come_out_of_nowhere() {
    let why = refused("a.md", "-\n  [ ] a\n");
    assert!(
        why.contains("turn \"<li>[ ] a</li>\" into \"<li><input"),
        "{why}"
    );
}

/// How the parts of a document are written says nothing, and is no reason to refuse it.
#[test]
fn what_only_looks_different_is_not_taken_for_a_change() {
    for (name, written, expected) in [
        (
            "a.md",
            "| a  b |\n| - |\n| c   d |\n",
            "| a b |\n| --- |\n| c d |\n",
        ),
        ("a.md", "*  <p>\n   x\n   </p>\n", "- <p>\n   x\n   </p>\n"),
        ("a.md", "`a` \\\nb\n", "`a`\\\nb\n"),
        ("a.md", "```css\n\n```\n", "```css\n```\n"),
        ("a.md", "a\n\n    b", "a\n\n    b\n"),
        ("a.md", "# a\t\n", "# a\n"),
        (
            "a.css",
            "A{COLOR:RED;margin:.50em}",
            "a {\n  color: RED;\n  margin: 0.50em;\n}\n",
        ),
        (
            "a.css",
            "a{width:calc(1px + (2px * 3) - var(--gap))}",
            "a {\n  width: calc(1px + 2px * 3 - var(--gap));\n}\n",
        ),
        (
            "a.css",
            "a{width:calc((2 * max(var(--gap), 3px)) - (var(--gap) + 1px))}",
            "a {\n  width: calc(2 * max(var(--gap), 3px) - (var(--gap) + 1px));\n}\n",
        ),
        (
            "a.css",
            "a{transition:color 1s,/* The\nlast. */opacity 2s}",
            "a {\n  transition:\n    color 1s,\n    /* The\nlast. */ opacity 2s;\n}\n",
        ),
        ("a.yaml", "a: \"b\"\n", "a: 'b'\n"),
        (
            "a.yaml",
            "a:\n  b: [\n    'c', # why\n  ]\n  d:  1\n",
            "a:\n  b: [\n    'c', # why\n  ]\n  d: 1\n",
        ),
        (
            "a.yaml",
            "a: |-  # why\n\n    }\n    ]\nb: [\n  'c', # <d>\n]\n",
            "a: |- # why\n\n  }\n  ]\nb: [\n  'c', # <d>\n]\n",
        ),
        ("a.jsonc", "[\n1, 2]", "[\n  1,\n  2,\n]\n"),
        ("a.jsonc", "[1 // one\n, 2]", "[\n  1, // one\n  2,\n]\n"),
        (
            "a.json",
            "{\"a\": 1, // why\n}",
            "{\n  \"a\": 1 // why\n}\n",
        ),
    ] {
        let laid_out = laid_out(name, written.as_bytes()).unwrap();
        assert_eq!(laid_out.as_deref(), Ok(expected), "{written}");
    }
}

/// SVG has elements with a capital in their name, and under another one they are not found.
#[test]
fn a_capital_that_says_something_stays() {
    let written = "a{pitch:.5KHZ}DIV linearGradient,svg>foreignObject{color:#fFA;--myInk:tAN}";
    let expected = "a {\n  pitch: 0.5kHz;\n}\ndiv linearGradient,\nsvg > foreignObject {\n  color: #ffa;\n  --myInk: tAN;\n}\n";
    let laid_out = laid_out("a.css", written.as_bytes()).unwrap();
    assert_eq!(laid_out.as_deref(), Ok(expected));
}

/// All of them are named, and not only the first.
#[test]
fn a_file_that_is_not_what_its_name_says_is_refused() {
    let broken = [
        ("a.json", &b"{\"a\": }"[..]),
        ("a.jsonc", b"[1 /* and */ 2]"),
        ("b.yaml", b"a: [1\nb: 2\n"),
        ("c.css", b"a { color: red }}"),
        ("d.md", b"caf\xe9\n"),
    ];
    let repository = broken
        .iter()
        .fold(Repository::new().with("e.json", "[1]\n"), |made, file| {
            made.with(file.0, file.1)
        });
    let found = found(repository.path(), &["--check"]);
    for (name, _) in broken {
        assert_eq!(
            found.matches(&format!("\n  {name}: ")).count(),
            1,
            "{found}"
        );
    }
    assert!(!found.contains("e.json") && !found.contains("would change it"));
}

/// It would take the others with it, and nobody would learn which file it was.
#[test]
fn a_library_that_breaks_off_does_not_end_the_program() {
    let why = refused("a.css", "@import url'a.css');\n");
    assert_eq!(why, "a library that reads it broke off");
}

/// `.editorconfig` asks editors for the same.
#[test]
fn a_line_ends_in_one_character_and_a_file_does_not_begin_with_a_mark() {
    for (name, written, expected) in DOCUMENTS {
        for ending in ["\r\n", "\r"] {
            let text = format!("\u{feff}{}", written.replace('\n', ending));
            let laid_out = laid_out(name, text.as_bytes()).unwrap();
            assert_eq!(laid_out.as_deref(), Ok(*expected), "{name}");
        }
    }
}

#[test]
fn a_file_with_nothing_in_it_stays_empty() {
    for name in ["a.css", "a.json", "a.jsonc", "a.md", "a.yaml"] {
        for written in ["", "\n", " \n\n"] {
            assert_eq!(laid_out(name, written.as_bytes()), Some(Ok(String::new())));
        }
    }
}

/// Every library counts for itself, and one of them only learns about the semicolon afterwards.
#[test]
fn a_line_has_at_most_a_hundred_characters() {
    for (name, start, end) in [
        ("a.json", "{\n  \"a\": [\"", "\", \"b\"]\n}\n"),
        ("a.css", "a {\n  --font: ", ", serif;\n}\n"),
        ("a.css", "a {\n  font-family: ", ", serif;\n}\n"),
        ("a.yaml", "a: [", ", b]\n"),
    ] {
        let with_a_line_of = |length: usize| {
            let used = start.lines().last().unwrap().len() + end.lines().next().unwrap().len();
            format!("{start}{}{end}", "a".repeat(length - used))
        };
        let full = with_a_line_of(100);
        assert_eq!(laid_out(name, full.as_bytes()), Some(Ok(full)), "{name}");
        let too_long = with_a_line_of(101);
        let laid_out = laid_out(name, too_long.as_bytes()).unwrap().unwrap();
        assert_ne!(laid_out, too_long, "{name}");
        assert!(laid_out.lines().all(|line| line.len() <= 100), "{laid_out}");
    }
}

/// Its language comes first on the line that opens it, and something else can follow.
#[test]
fn an_example_is_laid_out_like_a_document() {
    for (tag, written, expected) in [
        ("json", "{\"a\":1}", "{ \"a\": 1 }"),
        ("json title=\"a.json\"", "{\"a\":1}", "{ \"a\": 1 }"),
        ("json,ignore", "{\"a\":1}", "{ \"a\": 1 }"),
        ("markdown", "* a", "- a"),
    ] {
        let page = |example: &str| format!("```{tag}\n{example}\n```\n");
        let laid_out = laid_out("a.md", page(written).as_bytes()).unwrap();
        assert_eq!(laid_out, Ok(page(expected)));
    }
}

/// The lines around them are a rule and a heading in any other place.
#[test]
fn the_settings_above_a_page_are_laid_out_as_well() {
    let written = "---\nversion: \"1\"\n\n---\n* a\n\n---\nb: \"2\"\n---\n";
    let expected = "---\nversion: '1'\n---\n\n- a\n\n---\n\n## b: \"2\"\n";
    let laid_out = laid_out("a.md", written.as_bytes()).unwrap();
    assert_eq!(laid_out.as_deref(), Ok(expected));
}

/// An example is laid out when it is in a language that is known here. In any other one, where a
/// line begins can mean something, and so can an empty line. The same goes for a drawing in a
/// comment.
#[test]
fn an_example_and_a_drawing_keep_their_spaces() {
    for (name, text) in [
        ("a.md", "```text\n  a\n    b\n```\n"),
        ("a.md", "a\n\n      b  c\n"),
        ("a.md", "```text\n  a\n\n\n    b\n```\n"),
    ] {
        let laid_out = laid_out(name, text.as_bytes()).unwrap();
        assert_eq!(laid_out.as_deref(), Ok(text));
    }
    let drawing = "/* a -> b\n        |\n        c */";
    let written = format!("a{{\n{drawing}\ntop:0}}");
    let laid_out = laid_out("a.css", written.as_bytes()).unwrap();
    assert_eq!(laid_out, Ok(format!("a {{\n  {drawing}\n  top: 0;\n}}\n")));
}

#[test]
fn what_a_program_writes_is_left_to_it() {
    for name in [
        "pnpm-lock.yaml",
        "docs/pnpm-lock.yaml",
        "Cargo.lock",
        "LICENSE",
        ".md/a",
    ] {
        assert_eq!(laid_out(name, b"a:   1"), None, "{name}");
    }
}

/// Neither may count as a repository that is in order.
#[test]
fn a_check_that_has_nothing_to_look_at_did_not_run() {
    let repository = Repository::new().with("src/main.rs", "");
    for arguments in [
        &[][..],
        &["--check".into()],
        &["--fix".into()],
        &["a.md".into()],
    ] {
        let ran = run(repository.path(), arguments);
        assert!(matches!(ran, Err(Failure::CouldNotRun(_))), "{arguments:?}");
    }
}
