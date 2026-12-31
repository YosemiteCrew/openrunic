//! What a check gets to see of a YAML file, and what is refused because it is not certain.

use openrunic_xtask::compose::{Severity, check};
use openrunic_xtask::yaml::read;
use serde_json::Value;
use std::fs;
use std::path::Path;

/// What can be written in a file, and what it says. The JSON was written by hand.
const DOCUMENTS: &[(&str, &str)] = &[
    // Lists and mappings by how far in they are.
    (
        r"# A comment, and an empty line.

name: clinic # and one behind a value
services:
  db:
    image: 'postgres:17'
    ports:
      - 127.0.0.1:5432:5432
      - target: 80
        published: 8080
    command:
    - serve
    - --port=80
  web: {}
nested:
  - - a
    - b
  -
    c: 1
  - - - d
",
        r#"{
          "name": "clinic",
          "services": {
            "db": {
              "image": "postgres:17",
              "ports": ["127.0.0.1:5432:5432", { "target": 80, "published": 8080 }],
              "command": ["serve", "--port=80"]
            },
            "web": {}
          },
          "nested": [["a", "b"], { "c": 1 }, [["d"]]]
        }"#,
    ),
    // Lists and mappings between brackets, which can be closed as far out as their key and further.
    (
        r#"list: [a, 'b', "c", 1, [d, []], {e: 2}, ]
map: { a: 1, 'b c': [x], "d":2, e: , "f":, g, h: { i: null } }
pairs: [a: 1, "b": 2, c]
keys: [{a}, {b,}]
words: [a:b, http://example.org/?a=1&b=2, -1, ?x, :y, it's, a b]
é: [
  'ü', # a comment, with ] in it
]
deep:
  lines: [
    'a',
    b
  ]
  more: {
    a: [
      1,
      "2"
  ],
    b: 'c'
  }
  out: [
    "d",
]
"#,
        r#"{
          "list": ["a", "b", "c", 1, ["d", []], { "e": 2 }],
          "map": { "a": 1, "b c": ["x"], "d": 2, "e": null, "f": null, "g": null, "h": { "i": null } },
          "pairs": [{ "a": 1 }, { "b": 2 }, "c"],
          "keys": [{ "a": null }, { "b": null }],
          "words": ["a:b", "http://example.org/?a=1&b=2", -1, "?x", ":y", "it's", "a b"],
          "é": ["ü"],
          "deep": { "lines": ["a", "b"], "more": { "a": [1, "2"], "b": "c" }, "out": ["d"] }
        }"#,
    ),
    // Text on one line and on several, with and without quotes.
    (
        r#"plain: it's a "word" # not this
with signs: a#b, c:d [e] {f} & * ! | > % @
folded: one
  two

  three
single: 'it''s \n # here
  and

  there'
double: "tab\t, quote\", back\\slash, \x41\u00e9\U0001F600, line\n
  folded \
  joined"
empty: ['', ""]
"#,
        r##"{
          "plain": "it's a \"word\"",
          "with signs": "a#b, c:d [e] {f} & * ! | > % @",
          "folded": "one two\nthree",
          "single": "it's \\n # here and\nthere",
          "double": "tab\t, quote\", back\\slash, Aé😀, line\n folded joined",
          "empty": ["", ""]
        }"##,
    ),
    // Blocks of text, and what becomes of their line breaks.
    (
        r"kept: |
  a
    b

  # no comment
  c: d
folded: >
  one
  two

  three
    four
  five
without: |-
  a

with: |+
  a

further in: |2
    a
  b
bracket: |
  a: [
  ]
last: >-
  end
",
        r##"{
          "kept": "a\n  b\n\n# no comment\nc: d\n",
          "folded": "one two\nthree\n  four\nfive\n",
          "without": "a",
          "with": "a\n\n",
          "further in": "  a\nb\n",
          "bracket": "a: [\n]\n",
          "last": "end"
        }"##,
    ),
    // Every kind of key, and keys with nothing behind them.
    (
        r#"? a
: 1
? b
"c d": 2
'e': 3
f:
g: ~
h:
  -
  - null
a:b: 4
-i: 5
? "j"
: - 6
"1": 7
? |-
  k
: 8
"#,
        r#"{
          "a": 1, "b": null, "c d": 2, "e": 3, "f": null, "g": null, "h": [null, null], "a:b": 4,
          "-i": 5, "j": [6], "1": 7, "k": 8
        }"#,
    ),
    // An alias stands for what has its anchor, and the latest before it counts.
    (
        r"a: &a 1
b: *a
c: &c [*a, &word x]
d: [*c, *word]
e: &e
  f: *word
*word : *e
g: &a b:c
h: *a
i: &i
j: *i
k: &k { l: &k 2, m: *k }
n: *k
",
        r#"{
          "a": 1, "b": 1, "c": [1, "x"], "d": [[1, "x"], "x"], "e": { "f": "x" }, "x": { "f": "x" },
          "g": "b:c", "h": "b:c", "i": null, "j": null, "k": { "l": 2, "m": 2 }, "n": 2
        }"#,
    ),
    // `<<` brings in what is not there already, wherever it stands.
    (
        r"base: &base { image: a, user: b, read_only: true }
other: &other { user: c, init: true }
one: { <<: *base }
before:
  <<: *base
  user: d
behind:
  user: d
  image: ~
  <<: *base
several:
  <<: [*other, *base]
written here:
  <<: { a: 1 }
  b: 2
nothing: { <<: [], a: 1 }
in one another:
  <<:
    <<: *other
    init: false
",
        r#"{
          "base": { "image": "a", "user": "b", "read_only": true },
          "other": { "user": "c", "init": true },
          "one": { "image": "a", "user": "b", "read_only": true },
          "before": { "image": "a", "user": "d", "read_only": true },
          "behind": { "image": null, "user": "d", "read_only": true },
          "several": { "image": "a", "user": "c", "read_only": true, "init": true },
          "written here": { "a": 1, "b": 2 },
          "nothing": { "a": 1 },
          "in one another": { "user": "c", "init": false }
        }"#,
    ),
    // The tags of YAML itself, on what they fit.
    (
        r#"- !!str 1
- !!str
- !!str |
  2
- !!int "2"
- !!float 3
- !!float ".5"
- !!bool "true"
- !!null ""
- !!seq [4]
- !!map { a: 5 }
- &a !!str 6
- !!str &b 7
"#,
        r#"["1", "", "2\n", 2, 3.0, 0.5, true, null, [4], { "a": 5 }, "6", "7"]"#,
    ),
    // What can stand around a document, and between its lines.
    ("\u{feff}a: 1\n", r#"{ "a": 1 }"#),
    (
        "--- # here it begins\na: 1\n... # and here it ends\n# a\n",
        r#"{ "a": 1 }"#,
    ),
    (
        "a: 'b\r\n  c'\r\nd: |\r\n  e\r\n  f\r\n",
        r#"{ "a": "b c", "d": "e\nf\n" }"#,
    ),
    ("a: 1\rb: 2\r", r#"{ "a": 1, "b": 2 }"#),
    ("a:\t1\t# b\nc: [d,\te]\n", r#"{ "a": 1, "c": ["d", "e"] }"#),
    ("a: |\n  b\nc: |-\n  d", r#"{ "a": "b\n", "c": "d" }"#),
    ("\"a\\n\"", r#""a\n""#),
    ("[a, b]", r#"["a", "b"]"#),
    ("a", r#""a""#),
];

#[test]
fn a_document_says_what_is_written_in_it() {
    for (text, says) in DOCUMENTS {
        let says: Value = serde_json::from_str(says).unwrap();
        assert_eq!(read(text).unwrap(), says, "{text}");
    }
}

#[test]
fn json_is_yaml_as_well() {
    for (_, says) in DOCUMENTS {
        let value: Value = serde_json::from_str(says).unwrap();
        for text in [
            (*says).to_owned(),
            value.to_string(),
            serde_json::to_string_pretty(&value).unwrap(),
        ] {
            assert_eq!(read(&text).unwrap(), value, "{text}");
        }
    }
}

/// What is read when these words stand behind a key.
fn words(words: &str) -> Vec<Value> {
    let words = words.split_whitespace();
    let read = words.map(|word| read(&format!("a: {word}\n")).unwrap()["a"].clone());
    read.collect()
}

#[test]
fn a_word_is_a_value_only_where_yaml_1_2_says_so() {
    assert_eq!(words("~ null Null NULL"), [(); 4].map(|()| Value::Null));
    assert_eq!(words("true True TRUE"), [true; 3]);
    assert_eq!(words("false False FALSE"), [false; 3]);
    let whole = "0 -0 1 -1 +1 80 0x1F 0xff 0o17 9223372036854775807 -9223372036854775808 \
                 0x7fffffffffffffff 0o777777777777777777777";
    let is = [
        0,
        0,
        1,
        -1,
        1,
        80,
        31,
        255,
        15,
        i64::MAX,
        i64::MIN,
        i64::MAX,
        i64::MAX,
    ];
    assert_eq!(words(whole), is);
    let others = "0.5 -1.5 +1.5 .5 -.5 1. 1e3 1E-2 .5e+1 -0.0 01.5 12e03";
    let is = [
        0.5, -1.5, 1.5, 0.5, -0.5, 1.0, 1000.0, 0.01, 5.0, 0.0, 1.5, 12000.0,
    ];
    assert_eq!(words(others), is);
    let text = "nULL nil none tRUE yes no on off y n - -- + . .. 1.2.3 127.0.0.1 5432:5432 1:30 \
                2024-01-01 1e 1e+ e3 .e3 0x 0xg 0o 0o8 0b 0b2 _ _1 1,5 1/2 50% 2g inf nan .Nan";
    // A dash on its own would begin a list.
    let text = text.replace(" - ", " ");
    let is: Vec<_> = text.split_whitespace().collect();
    assert_eq!(words(&text), is);
}

#[test]
fn what_is_in_quotes_or_a_block_is_text() {
    for word in [
        "", "~", "null", "true", "1", "010", "1_0", "0.5", ".inf", "<<", "|", "> a",
    ] {
        for text in [
            format!("'{word}'"),
            format!("\"{word}\""),
            format!("|-\n {word}\n"),
            format!(">-\n {word}\n"),
        ] {
            assert_eq!(read(&text), Ok(word.into()), "{text}");
        }
    }
}

#[test]
fn a_number_that_is_not_the_same_for_everybody_is_refused() {
    // With another base, with a sign for groups, with a base that YAML 1.2 does not know, too big, and
    // not to be written in JSON.
    let numbers = "010 -07 00 08 1_000 -1_0 +_1 1_ 0x1_F 0_x1 1_0.5 1.5_0 .1_0 1e1_0 0b11 -0b1 0B1 \
                   0X1F 0O17 -0x1F +0o17 9223372036854775808 -9223372036854775809 \
                   0x8000000000000000 0o1000000000000000000000 1e999 -1e999 \
                   .inf .Inf .INF -.inf +.INF .nan .NaN .NAN";
    for number in numbers.split_whitespace() {
        for text in [
            format!("a: b\nc: {number}\n"),
            format!("- d\n- {number}: e\n"),
            format!("- f\n- !!int \"{number}\"\n"),
            format!("- g\n- !!float {number}\n"),
        ] {
            let why = "line 2: not every program reads the same number here. Write it in another \
                       way, or put quotes around it when it is text";
            assert_eq!(read(&text), Err(why.to_owned()), "{text}");
        }
        assert_eq!(read(&format!("!!str {number}")), Ok(number.into()));
    }
}

/// What is refused although it is YAML, by the reason that is given.
const REFUSED: &[(&str, &[&str])] = &[
    (
        "line 2: a tag here is not one of YAML itself, or does not fit the value",
        &[
            "a: 1\nb: !reset null\n",
            "a: 1\nb: !override [c]\n",
            "a: 1\nb: !override\n  c: d\n",
            "a: 1\nb: !secret 0123\n",
            "a: 1\nb: ! c\n",
            "a: 1\nb: !<tag:yaml.org,2002:str> c\n",
            "a: 1\nb: !str c\n",
            "a: 1\nb: !!binary aGk=\n",
            "a: 1\nb: !!set { c }\n",
            "a: 1\nb: !!timestamp 2024-01-01\n",
            "a: 1\nb: !!int c\n",
            "a: 1\nb: !!int 1.5\n",
            "a: 1\nb: !!float c\n",
            "a: 1\nb: !!float\n",
            "a: 1\nb: !!bool yes\n",
            "a: 1\nb: !!null 0\n",
            "a: 1\nb: !!seq { c: d }\n",
            "a: 1\nb: !!map [c]\n",
            "a: 1\n!key b: c\n",
        ],
    ),
    (
        "line 2: while parsing node, found unknown anchor",
        &["a: 1\nb: *c\n", "- &a 1\n- *b\n"],
    ),
    (
        "line 2: this alias is inside what it stands for",
        &[
            "a: 1\nb: &b [*b]\n",
            "a: &a\n  b: *a\n",
            "- &a\n  - &b [[*a], *b]\n",
        ],
    ),
    (
        "line 3: `a` stands twice in this mapping",
        &[
            "a: 1\nb: 2\na: 3\n",
            "a: 1\nb: 2\n'a': 3\n",
            "a: 1\nb: &c a\n*c : 3\n",
            "- { a: 1,\n    b: 2,\n    a: 3 }\n",
        ],
    ),
    (
        "line 3: `<<` stands twice in this mapping",
        &[
            "a: &a { b: 1 }\n<<: *a\n<<: *a\n",
            "a: &a { b: 1 }\n<<: *a\n'<<': 2\n",
        ],
    ),
    (
        "line 2: a key has to be text",
        &[
            "a: 1\n2: b\n",
            "a: 1\n0.5: b\n",
            "a: 1\ntrue: b\n",
            "a: 1\n~: b\n",
            "a: 1\n: b\n",
            "a: 1\n[b]: c\n",
            "a: 1\n{ b: c }: d\n",
            "- a\n- [: b]\n",
        ],
    ),
    (
        "line 2: `<<` takes a mapping, or a list of them that is written here",
        &[
            "a: 1\n<<: 2\n",
            "a: 1\n<<:\n",
            "a: 1\n<<: [[{ b: 1 }]]\n",
            "a: &a { b: 1 }\n<<: [*a, 2]\n",
            "a: &a [{ b: 1 }]\n<<: *a\n",
            "a: &a [{ b: 1 }]\n<<: [*a]\n",
        ],
    ),
    (
        "line 2: `<<` has to stand here as it is, without quotes",
        &[
            "a: 1\n'<<': { b: 1 }\n",
            "a: 1\n\"<<\": { b: 1 }\n",
            "a: 1\n!!str <<: { b: 1 }\n",
            "a: &a <<\n*a : { b: 1 }\n",
        ],
    ),
    (
        "line 3: a second document begins here, and only one is read",
        &[
            "a: 1\n\n---\nb: 2\n",
            "a: 1\n\n---\n",
            "---\n\n---\na: 1\n",
            "a: 1\n...\n---\nb: 2\n",
            "a: 1\n...\nb: 2\n",
        ],
    ),
    (
        "line 1: there is nothing in this file",
        &[
            "",
            "\n",
            "# a\n",
            "---\n",
            "--- # a\n...\n",
            "null\n",
            "~",
            "!!null",
        ],
    ),
    (
        "line 2: a line that begins with `%` says how to read the file, and none is followed here",
        &[
            "# a\n%YAML 1.2\n---\na: 1\n",
            "# a\n%TAG ! tag:example.org,2024:\n---\na: !b 1\n",
            "a: 1\n%b\n",
        ],
    ),
    (
        "line 2: a character here is forbidden in YAML, or ends the line only for some programs",
        &[
            "a: 1\nb: \u{1}\n",
            "a: 1\nb: 'c\u{7f}'\n",
            "a: 1\nb: 'c\0'\n",
            "a: 1\r\nb: \u{b}\r\n",
            "a: 1\n# b\u{85}c: 2\n",
            "a: 1\n# b\u{2028}c: 2\n",
            "a: 1\n# b\u{2029}c: 2\n",
            "a: 1\n\u{feff}b: 2\n",
            "a: 1\nb: \u{fffe}\n",
            "a: 1\nb: \u{ffff}\n",
        ],
    ),
    (
        "line 2: the name of an anchor has a `:` in it, and for some programs it ends there",
        &[
            "a: 1\nb: &c:d 2\n",
            "a: 1\nb:\t&c:d 2\n",
            "a: 1\n&b:c d: 2\n",
            "- a\n- [&b:c d]\n",
            "- a\n- [b,&c:d]\n",
            "- a\n- {&b:c d}\n",
            "- a\n- {\"b\":&c:d}\n",
        ],
    ),
    (
        "line 2: the colon after this key needs a space after it",
        &[
            "a: 1\nb: { c:, d: 2 }\n",
            "a: 1\nb: { c:}\n",
            "a: 1\nb: { c :}\n",
            "a: 1\nb: { !!str c:, d: 2 }\n",
            "a: 1\nb: [c:]\n",
            "a: 1\nb: [c:, d]\n",
        ],
    ),
    (
        "line 2: a word that begins with `|` or `>` needs quotes",
        &[
            "a: 1\nb: [c, |]\n",
            "a: 1\nb: [>-\n  c]\n",
            "a: 1\nb: { c: |\n  d }\n",
        ],
    ),
    (
        "line 2: this text goes on to the end of the file, which needs a line break",
        &[
            "a: 1\nb: |\n  c",
            "a: 1\nb: >\n  c\n  d",
            "- a\n- |+\n  b\n   ",
        ],
    ),
];

#[test]
fn what_is_not_certain_is_an_error_with_its_line() {
    for (why, texts) in REFUSED {
        for text in *texts {
            assert_eq!(read(text), Err((*why).to_owned()), "{text}");
        }
    }
}

#[test]
fn what_is_no_yaml_is_an_error_with_its_line() {
    for (line, text) in [
        (2, "a: 1\nb: c: d\n"),
        (2, "a: 1\n b: 2\n"),
        (2, "a: 1\n- b\n"),
        (2, "a: 1\nb: 'c' d\n"),
        (2, "a: 1\nb: 'c\n"),
        (2, "a: 1\nb: \"\\c\"\n"),
        (2, "a: 1\nb: [c] ]\n"),
        (2, "a: 1\nb: [- c]\n"),
        (2, "a: 1\nb: @c\n"),
        (2, "a: 1\nb: |c\n  d\n"),
        (3, "a:\n    b: 1\n  c: 2\n"),
        // Something is missing at the end of line 2, and it is noticed behind it.
        (3, "a: 1\nb\n"),
        (3, "a: 1\nb: [c\n"),
        (3, "a: 1\nb: { c\n"),
    ] {
        let why = read(text).unwrap_err();
        assert!(why.starts_with(&format!("line {line}: ")), "{text}{why}");
    }
}

#[test]
fn lists_and_mappings_can_be_128_deep_and_not_more() {
    for (opens, closes) in [("[", "]"), ("{ a: ", "}")] {
        let nested = |deep: usize, inside: &str| {
            format!("{}{inside}{}", opens.repeat(deep), closes.repeat(deep))
        };
        let too_deep = |line: usize| {
            let why = "this is inside more than 128 lists and mappings";
            Err(format!("line {line}: {why}"))
        };
        assert!(read(&nested(128, "1")).is_ok());
        assert_eq!(read(&nested(129, "1")), too_deep(1));
        // What an alias stands for is as deep as the alias is.
        let twice = |deep| format!("- &b {}\n- {}\n", nested(60, "1"), nested(deep, "*b "));
        assert!(read(&twice(67)).is_ok());
        assert_eq!(read(&twice(68)), too_deep(1));
    }
}

#[test]
fn a_file_cannot_stand_for_more_than_a_million_values_and_letters() {
    let too_much = |line| {
        let why = "there is too much in this file, with what its aliases stand for";
        Err(format!("line {line}: {why}"))
    };
    let text = |letters| format!("# a\n{}", "b".repeat(letters));
    assert!(read(&text(999_999)).is_ok());
    assert_eq!(read(&text(1_000_000)), too_much(2));
    // Each line stands for ten times as much as the one before.
    let mut lines = "- &a0 [b]\n".to_owned();
    for line in 1..=9 {
        let before = format!("*a{}, ", line - 1).repeat(10);
        lines += &format!("- &a{line} [{before}]\n");
    }
    assert_eq!(read(&lines), too_much(2));
    let few: Vec<_> = lines.lines().take(5).collect();
    assert!(read(&few.join("\n")).is_ok());
}

#[test]
fn the_compose_file_of_this_repository_is_as_closed_as_it_has_to_be() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docker-compose.yml");
    let text = fs::read_to_string(file).unwrap();
    let found = |text: &str| -> Vec<_> {
        let findings = check(&read(text).unwrap(), "docker-compose.yml").unwrap();
        let findings = findings.into_iter();
        let serious = findings.filter(|finding| finding.severity >= Severity::Medium);
        serious
            .map(|finding| (finding.rule, finding.service))
            .collect()
    };
    assert_eq!(found(&text), []);
    // Nothing would also be found in a file that nobody could read.
    let open = text.replacen("\n  api:\n", "\n  api:\n    privileged: true\n", 1);
    assert_eq!(found(&open), [("privileged-container", "api".to_owned())]);
}
