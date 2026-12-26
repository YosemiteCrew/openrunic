//! Finding a key, a token or a password before it is committed.
//!
//! What this check looks for may not stand in this file either. So whatever would be found has a `~`
//! in it here, which is taken out before the check sees it, and a long one is put together from
//! pieces. Nobody ever gave out any of them.

use crate::support::{Ran, Repository, xtask};
use openrunic_xtask::Failure;
use openrunic_xtask::repo::root;
use openrunic_xtask::secrets::{Scanner, run};
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

/// Each line of a file with a secret on it, and what the secret is.
fn scan(name: &str, contents: &[u8]) -> Vec<(usize, &'static str)> {
    static SCANNER: LazyLock<Scanner> = LazyLock::new(|| Scanner::new().unwrap());
    let found = SCANNER.scan(Path::new(name), contents);
    found.into_iter().collect()
}

/// What is found in a source file that says this.
fn in_source(text: &str) -> Vec<&'static str> {
    let found = scan(
        "crates/clinic/src/patient.rs",
        text.replace('~', "").as_bytes(),
    );
    found.into_iter().map(|(_, what)| what).collect()
}

/// Every one of the first is found and called what it is. In the others nothing is. A failure says
/// which one it was by its place in the list, because nothing that looks like a secret is printed.
fn told_apart(what: &str, real: &[&str], fine: &[&str]) {
    for (place, text) in real.iter().enumerate() {
        assert_eq!(in_source(text), [what], "number {place} of the real ones");
    }
    for (place, text) in fine.iter().enumerate() {
        assert_eq!(in_source(text), [""; 0], "number {place} of the others");
    }
}

/// So many characters, each of these in turn.
fn body(characters: &str, length: usize) -> String {
    characters.chars().cycle().take(length).collect()
}

/// An npm token, which is as good as any other where it does not matter what was found.
fn token() -> String {
    format!("npm_{}", body("azAZ09", 36))
}

/// What a token is, the ways it begins, the characters that follow, and how many the shortest has.
const TOKENS: &[(&str, &str, &str, usize)] = &[
    ("an npm token", "npm_", "azAZ09_", 36),
    ("a GitHub token", "gho_ ghp_ ghr_ ghs_ ghu_", "azAZ09_", 36),
    ("a GitHub token", "github_pat_", "azAZ09_", 82),
    ("a code hosting token", "glpat-", "azAZ09_-", 20),
    ("a mail service key", "SG.", "azAZ09_-.", 66),
    (
        "an online shop token",
        "shpat_ shpca_ shppa_ shpss_",
        "azAZ09",
        32,
    ),
    (
        "a payment service key",
        "rk_live_ rk_test_ sk_live_ sk_test_",
        "azAZ09",
        24,
    ),
    ("a monitoring service token", "glc_", "azAZ09+/", 32),
    (
        "a language model key",
        "sk-ant-api00- sk-ant-api09-",
        "azAZ09_-",
        92,
    ),
    ("a language model key", "gsk_", "azAZ09", 52),
    ("a language model key", "hf_", "azAZ", 34),
    ("an issue tracker key", "lin_api_", "azAZ09_", 32),
    ("a notes service token", "ntn_09090909090", "azAZ09", 35),
    ("a password manager token", "ops_ey", "azAZ09+/=", 100),
    ("a secret store token", "hvb. hvr. hvs.", "azAZ09_-", 90),
    (
        "a web hosting token",
        "vca_ vci_ vck_ vcp_ vcr_",
        "azAZ09",
        20,
    ),
    ("a data platform token", "dapi", "afAF09", 32),
    ("a container registry token", "dckr_pat_", "azAZ09_-", 27),
    ("a design tool token", "figd_", "azAZ09_-", 40),
    ("a content delivery token", "cfat_ cfk_ cfut_", "azAZ09", 48),
    ("a private network key", "tskey-az-a-", "azAZ09_", 16),
];

#[test]
fn a_token_counts_from_the_shortest_one_its_service_gives_out() {
    for (what, beginnings, characters, shortest) in TOKENS {
        for beginning in beginnings.split(' ') {
            let whole = body(characters, *shortest);
            let short = body(characters, shortest - 1);
            assert_eq!(in_source(&format!("{beginning}{whole}")), [*what]);
            assert_eq!(in_source(&format!("{beginning}{short}")), [""; 0]);

            // With one character that no token has, it is something else.
            let (first, rest) = whole.split_at(1);
            let other = format!("{beginning}{first}!{}", &rest[1..]);
            assert_eq!(in_source(&other), [""; 0], "{other}");
        }
    }
}

/// In a string with several lines a token stands behind the `n` of `\n`, and that is no reason to
/// take it for the end of a word.
#[test]
fn a_token_counts_whatever_stands_around_it() {
    let token = token();
    for text in [
        format!(r#""first\n{token}\nlast""#),
        format!("token={token}&next=1"),
        format!("ü{token}ü"),
        format!("https://example.org/?token={token}"),
    ] {
        assert_eq!(in_source(&text), ["an npm token"], "{text}");
    }
}

/// Names in code have underscores too, and these tokens have one length.
#[test]
fn a_long_name_in_code_is_no_token() {
    for beginning in ["npm_", "ghs_", "github_pat_", "SG."] {
        let name = format!("{beginning}{}", body("a_name_in_code_", 90));
        assert_eq!(in_source(&name), [""; 0], "{name}");
    }
}

#[test]
fn a_token_made_of_parts_needs_each_of_them() {
    told_apart(
        "a GitHub token",
        &["ghs~_1_a.b.c", "ghs~_0123456789_azAZ09_-.azAZ09_-.-"],
        &[
            "ghs_a_a.b.c",
            "ghs__a.b.c",
            "ghs_1_a.b",
            "ghs_1_.b.c",
            "ghs_1_a..c",
            "ghs_1_a.b.",
        ],
    );

    let (chat, address) = (
        "a chat service token",
        "an address that posts to a chat service",
    );
    // Each of these is enough for the last part.
    for last in ["a", "z", "A", "Z", "0", "9"] {
        for beginning in ["xapp", "xoxa", "xoxb", "xoxo", "xoxp", "xoxr"] {
            told_apart(chat, &[&format!("{beginning}-azAZ09-{last}")], &[]);
        }
        let posts = format!("https~://hooks.az.example.com/services/TazAZ09/BazAZ09/{last}");
        told_apart(address, &[&posts, &posts.to_uppercase()], &[]);
    }
    told_apart(
        chat,
        &["xoxb~-1-2-3-4"],
        &["xoxc-a-b", "xoxb-a", "xoxb--b", "xoxb_a_b", "xoxb-a-"],
    );
    told_apart(
        address,
        &[],
        &[
            "https://example.com/services/T0/B0/x",
            "https://hooks./services/T0/B0/x",
            "https://hooks.example.com/T0/B0/x",
            "https://hooks.example.com/services/T/B0/x",
            "https://hooks.example.com/services/X0/B0/x",
            "https://hooks.example.com/services/T0/B/x",
            "https://hooks.example.com/services/T0/X0/x",
            "https://hooks.example.com/services/T0/x",
            "https://hooks.example.com/services/T0/B0/",
        ],
    );

    let end = body("azAZ09_", 16);
    told_apart(
        "a private network key",
        &[&format!("tskey~-client-azAZ09_-{end}")],
        &[
            &format!("tskey-CLIENT-a-{end}"),
            &format!("tskey--a-{end}"),
            &format!("tskey-client--{end}"),
            &format!("tskey-client-{end}"),
        ],
    );

    let (letters, digits) = (body("azAZ09", 32), body("afAF09", 8));
    told_apart(
        "a monitoring service token",
        &[&format!("glsa_{letters}_{digits}")],
        &[
            &format!("glsa_{letters}{digits}"),
            &format!("glsa_{letters}_{}", &digits[1..]),
            &format!("glsa_{letters}_{}", digits.replace('0', "g")),
            &format!("glsa_{}_{digits}", &letters[1..]),
        ],
    );

    let part = |length| body("azAZ09_-", length);
    let marked = |before, after| format!("sk-{}T3BlbkFJ{}", part(before), part(after));
    told_apart(
        "a language model key",
        &[&marked(20, 20), &marked(80, 74)],
        &[
            &marked(19, 20),
            &marked(20, 19),
            &format!("sk-{}", part(90)),
            &format!("sk-ant-api1{}-{}", 0, part(92)),
        ],
    );
}

#[test]
fn a_token_for_a_registry_counts_where_it_is_written_and_not_where_it_is_filled_in() {
    told_apart(
        "a token for a package registry",
        &[
            "//registry.example.org/:_authToken~=abc",
            "_authToken~= $TOKEN",
            "_authToken~=\n",
        ],
        &[
            "//registry.example.org/:_authToken=${TOKEN}",
            "_authToken=$TOKEN",
            "_authToken: string",
        ],
    );
    told_apart(
        "a token in the address of a Git repository",
        &["https://<abc>:x-oauth-basic~@github.com/clinic/notes.git"],
        &["https://<abc>:x-oauth-basic", "x-oauth-basic~@github.com"],
    );
}

#[test]
fn the_secret_key_of_a_cloud_account_counts_next_to_its_name() {
    let what = "the secret key of a cloud account";
    let key = body("azAZ09/+=", 40);
    for text in [
        format!("aws_secret_access_key = {key}"),
        format!("AWS_SECRET_ACCESS_KEY={key}"),
        format!(r#""SecretAccessKey": "{key}","#),
        format!("'secretAccessKey' => '{key}'"),
        format!("secret_access_key:\n  {key}"),
        format!("secret_access_key:\u{a0}{key}"),
    ] {
        told_apart(what, &[&text], &[]);
    }
    // The one in the provider's documentation, and what only begins or ends like it.
    let documented = format!("wJalrXUtnFEMI/K7MDENG/{}", "bPxRfiCYEXAMPLEKEY");
    let (first, last) = (&documented[1..], &documented[..39]);
    told_apart(
        what,
        &[
            &format!("aws_secret_access_key = x{first}"),
            &format!("aws_secret_access_key = {last}y"),
            &format!("aws_secret_access_key = {last}/"),
        ],
        &[
            &format!("aws_secret_access_key = {documented}"),
            &format!("aws_secret_access_key = {}", &key[1..]),
            &format!("aws_secret_access_key{}", body("azAZ09", 40)),
            &format!("secret_access_key_of_the_clinic = {key}"),
            &format!("secret_key = {key}"),
        ],
    );
}

#[test]
fn a_password_in_a_web_address_counts_unless_it_says_that_it_is_an_example() {
    told_apart(
        "a password in a web address",
        &[
            "http~://clinic:hunter22@example.org",
            "https~://clinic:hunter22@example.org/notes",
            "ftp~://clinic:hunter22@example.org",
            "ftps~://clinic:hunter22@files.example.org",
            "https~://x:hunter22@example.org",
            "https~://clinic:1234@192.0.2.1:8080",
            "https~://a-Z_09:a-Z_09@a-Z_09%+~#=.example.org",
            "https~://clinic:hunter22@example..org",
            "https~://clinic:hunter22@example.(org)",
            "https~://clinic:hunter22@example.)",
            // Only a database is asked for one of these as an example.
            "https~://clinic:secret@example.org",
            "https~://clinic:pass@example.org",
            "https~://admin:admin@example.org",
            // Masked with one character, and not with a mixture of them.
            "https~://clinic:xXxX@example.org",
            // An example does not hide what comes right after it, or what begins in its last letter.
            "https~://clinic:xxxx~@a.example.https~://clinic:hunter22@example.org",
            "https~://clinic:xxxx~@example.https~://clinic:hunter22@example.org",
        ],
        &[
            "https://example.org/clinic:hunter22@home",
            "https://clinic@example.org",
            "https://:hunter22@example.org",
            "https://clinic:@example.org",
            "https://clinic:hunter22@.org",
            "ssh://clinic:hunter22@example.org",
            // Nobody else reaches a computer whose name has no dot in it.
            "https://clinic:hunter22@localhost:3000/notes",
            "https://clinic:hunter22@db/notes",
            "https://clinic:a@example.org",
            "https://clinic:abc@example.org",
            "https://clinic:xxxxxxxx@example.org",
            "https://clinic:XXXXXXXX@example.org",
            "https://clinic:password@example.org",
            "https://clinic:MyPassword1@example.org",
            "https://clinic:your-password@example.org",
            "https://clinic:localhost@example.org",
            "https://myusername:hunter22@example.org",
            "https://YOUR_USERNAME:hunter22@example.org",
            "https://REPLACE_WITH_USERNAME:hunter22@example.org",
        ],
    );
    // A host may have a `~`, so here it is not taken out.
    let host = ["https", "://clinic:hunter22@~clinic.example.org"].concat();
    let found = [(1, "a password in a web address")];
    assert_eq!(scan("notes.md", host.as_bytes()), found);
}

#[test]
fn a_password_in_the_address_of_a_database_counts_unless_it_says_that_it_is_an_example() {
    let what = "a password in the address of a database";
    let schemes = "postgres postgresql POSTGRESQL mysql mysqlx jdbc:mysql mongodb mongodb+srv";
    for scheme in schemes.split(' ') {
        let address = format!("{scheme}~://clinic:hunter22@db.example.org:5432/clinic");
        told_apart(
            what,
            &[&address],
            &[&address.replace("hunter22", "password")],
        );
    }

    let address = |password: &str| format!("postgres://clinic:{password}@db/clinic");
    let real = "hunter22 a:b?c#d% pässword éé two\u{a0}words mypassword1 secrets root1 clinics clini \
                $password %password% xXxX x*x* clinic{} clinic%% clinic$()";
    for password in real.split(' ') {
        told_apart(what, &[&address(password)], &[]);
    }
    let examples = "a abc clinic localhost 127.0.0.1 example.com example.org test.com root admin user \
                    username myusername your_username pass password mypassword YOUR_PASSWORD \
                    REPLACE_WITH_PASSWORD Secret xxxx XXXXXXXX **** ..... ${PGPASSWORD:-none} \
                    {{password}} my%AZ_%one my$Aone my$Zone my$_one";
    for password in examples.split(' ') {
        told_apart(what, &[], &[&address(password)]);
    }
    // A variable that is filled in later has a name, and nobody gives it one that is any longer.
    for (before, letter, after, longest) in [
        ("{", "a", "}", 50),
        ("%", "A", "%", 30),
        ("$(", "a", ")", 50),
    ] {
        let variable = |length| address(&format!("my{before}{}{after}one", letter.repeat(length)));
        told_apart(
            what,
            &[&variable(longest + 1)],
            &[&variable(1), &variable(longest)],
        );
    }

    told_apart(
        what,
        &["postgres~://u:hunter22@/clinic?host=/run/postgres"],
        &[
            "postgres://db.example.org/clinic",
            "postgres://clinic@db.example.org/clinic",
            "postgres://clinic:@db.example.org/clinic",
            "postgres://:hunter22@db.example.org/clinic",
            "postgres://db/clinic:hunter22@home",
            "postgres://clinic:hunter22/@home",
            "postgres:// or clinic:hunter22@home",
            "postgres://clinic: hunter22@home",
            "postgres://clinic:password@db?owner=clinic@example.org",
            "redis://clinic:hunter22@db.example.org",
        ],
    );
}

/// A private key of this many characters that begins with this, with this between its lines.
fn private_key(begin: &str, characters: usize, line_break: &str) -> String {
    let key = body("MIazAZ09+/", characters - 1) + "=";
    let lines: Vec<_> = (0..characters)
        .step_by(64)
        .map(|start| &key[start..characters.min(start + 64)])
        .collect();
    let (lines, end) = (lines.join(line_break), begin.replace("BEGIN", "END"));
    format!("-----{begin}-----{line_break}{lines}{line_break}-----{end}-----")
}

#[test]
fn a_private_key_counts_whatever_kind_it_is_and_however_its_lines_end() {
    let key = |begin, characters, line_break| {
        let key = private_key(begin, characters, line_break);
        assert_eq!(in_source(&key), ["a private key"], "{key}");
        key
    };
    for begin in [
        "BEGIN PRIVATE KEY",
        "BEGINPRIVATE KEY",
        "BEGIN RSA PRIVATE KEY",
        "BEGIN DSA PRIVATE KEY",
        "BEGIN EC PRIVATE KEY",
        "BEGIN OPENSSH PRIVATE KEY",
        "BEGIN PGP PRIVATE KEY BLOCK",
        "BEGIN ENCRYPTED PRIVATE KEY",
        "BEGIN ANY SIZE PRIVATE KEY",
    ] {
        key(begin, 300, "\n");
    }
    for line_break in ["\n", "\r\n", r"\n", r"\r\n", "\n    ", "\u{a0}\n", ""] {
        key("BEGIN PRIVATE KEY", 300, line_break);
    }
    // The shortest there is, and one that was cut off before its end.
    let shortest = key("BEGIN PRIVATE KEY", 64, "\n");
    assert_eq!(
        in_source(shortest.split("-----END").next().unwrap()),
        ["a private key"]
    );
}

#[test]
fn what_only_looks_like_a_private_key_is_none() {
    for text in [
        private_key("BEGIN PRIVATE KEY", 63, "\n"),
        private_key("BEGIN PUBLIC KEY", 300, "\n"),
        private_key("BEGIN CERTIFICATE", 300, "\n"),
        private_key("BEGIN PRIVATE KEY", 300, "\n> "),
        "-----BEGIN~ PRIVATE KEY-----\n...\n-----END PRIVATE KEY-----".to_owned(),
        format!(
            "Between `-----BEGIN~ PRIVATE KEY-----` {}",
            body("and its end ", 200)
        ),
    ] {
        assert_eq!(in_source(&text), [""; 0], "{text}");
    }
}

#[test]
fn some_files_are_a_secret_as_a_whole() {
    assert_eq!(scan("clinic.p12", b"\0"), [(1, "a store of private keys")]);
    assert_eq!(scan("p12", b"\0"), []);

    let key = r#"{ "type": "service_account", "private_key_id": "1", "private_key": "x" }"#;
    for text in [
        key,
        &format!("\u{feff}{key}"),
        &key.replace('_', r"\u005f"),
        // One half of a character that takes two, which is still JSON.
        &key.replace("type", r"\ud800"),
        &key.replace("type", r"\uDFFF"),
    ] {
        let found = [(1, "the key file of a cloud account")];
        assert_eq!(scan("clinic.json", text.as_bytes()), found, "{text}");
        assert_eq!(scan("clinic.txt", text.as_bytes()), [], "{text}");
    }
    // A character that is not UTF-8 is no reason to stop either.
    let latin = [b"{ \"b\xfcro\": 1, ", &key.as_bytes()[1..]].concat();
    assert_eq!(
        scan("clinic.json", &latin),
        [(1, "the key file of a cloud account")]
    );
    for text in [
        r#"{ "private_key_id": "1" }"#,
        r#"{ "private_key": "1" }"#,
        r#"{ "schema": { "private_key_id": "1", "private_key": "x" } }"#,
        "{ // a comment\n}",
        "",
    ] {
        assert_eq!(scan("clinic.json", text.as_bytes()), [], "{text}");
    }
}

#[test]
fn every_line_with_a_secret_is_named_once() {
    let token = token();
    let key = private_key("BEGIN PRIVATE KEY", 300, "\n");
    let database = "postgres~://clinic:hunter22@db/clinic".replace('~', "");
    let text = format!("\n{token} {token}\r\n\n{database}?token={token}\n{key}\n{token}");
    assert_eq!(
        scan("notes.md", text.as_bytes()),
        [
            (2, "an npm token"),
            (4, "a password in the address of a database"),
            (4, "an npm token"),
            // This one has seven lines, and is named by the first.
            (5, "a private key"),
            (12, "an npm token"),
        ]
    );
}

/// A picture, or a file in some other encoding, can have a secret in it as well.
#[test]
fn a_file_does_not_have_to_be_text() {
    let contents = [b"\x89PNG\0\xff\xfe\n\xff", token().as_bytes(), b"\xff\0"].concat();
    assert_eq!(scan("clinic.png", &contents), [(2, "an npm token")]);
}

/// Puts a file into the working tree without telling Git.
fn untracked(made: &Repository, path: &str, contents: impl AsRef<[u8]>) {
    let file = made.path().join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, contents).unwrap();
}

/// What the check says about these lines.
fn refused(lines: &[&str]) -> String {
    format!(
        "secrets: this is not to be committed, and it is not shown here:\n  {}\n\
         Take each one out. One that was committed before stays in the history, so have it replaced\n\
         and tell the maintainers. A test that needs one puts it together when it runs.",
        lines.join("\n  ")
    )
}

fn check(made: &Repository, arguments: &[&str]) -> Result<(), Failure> {
    let arguments: Vec<_> = arguments
        .iter()
        .map(|&argument| argument.to_owned())
        .collect();
    run(made.path(), &arguments)
}

/// The whole of what is printed is here, and the token is not in it.
#[test]
fn a_secret_is_reported_by_where_it_is_and_never_shown() {
    let made = Repository::new()
        .with("README.md", "nothing here\n")
        .with("b.txt", format!("1\n2\n3\n4\n5\n6\n7\n8\n9\n{}", token()))
        .with("a/notes.md", format!("{}\n\n{}", token(), token()));
    let expected = refused(&[
        "a/notes.md:1  an npm token",
        "a/notes.md:3  an npm token",
        "b.txt:10  an npm token",
    ]);
    let ran = xtask(made.path(), &["secrets"], &[]);
    assert_eq!(
        ran,
        Ran {
            code: Some(1),
            out: String::new(),
            err: format!("{expected}\n"),
        }
    );
}

#[test]
fn a_tree_with_nothing_in_it_to_find_is_clean_and_its_files_are_counted() {
    let made = Repository::new()
        .with("README.md", "nothing here\n")
        .with("docs/notes.md", "nor here\n");
    untracked(&made, "draft.md", "nor here\n");
    // From a folder below, all of the repository is read as well.
    let below = made.path().join("docs");
    for (arguments, files) in [(["secrets", ""], 3), (["secrets", "--tracked"], 2)] {
        let arguments: Vec<_> = arguments
            .into_iter()
            .filter(|one| !one.is_empty())
            .collect();
        assert_eq!(
            xtask(&below, &arguments, &[]),
            Ran {
                code: Some(0),
                out: format!("secrets: none in {files} files.\n"),
                err: String::new(),
            }
        );
    }
}

/// It is there to find a secret before Git has it.
#[test]
fn the_working_tree_is_read_whether_git_knows_a_file_or_ignores_it() {
    let made = Repository::new().with(".gitignore", "*.mine\n");
    untracked(&made, "notes.md", token());
    untracked(&made, "deep/er/.env.mine", token());
    untracked(&made, "deep/build", token());
    untracked(&made, "deep/.env/notes.md", token());
    assert_eq!(
        check(&made, &[]),
        Err(Failure::Found(refused(&[
            "deep/.env/notes.md:1  an npm token",
            "deep/build:1  an npm token",
            "deep/er/.env.mine:1  an npm token",
            "notes.md:1  an npm token",
        ])))
    );
    assert_eq!(check(&made, &["--tracked"]), Ok(()));
}

/// The README has somebody make the first, and the others are full of what other people wrote.
#[test]
fn the_working_tree_may_hold_settings_and_what_was_built() {
    let made = Repository::new().with("README.md", "nothing here\n");
    let folders = [
        "node_modules",
        "dist",
        "build",
        ".next",
        "coverage",
        ".turbo",
        "target",
        ".git",
    ];
    for folder in folders {
        untracked(
            &made,
            &format!("apps/clinic/{folder}/deep/notes.md"),
            token(),
        );
    }
    untracked(&made, ".env", token());
    untracked(&made, "packages/database/.env", token());
    // This one is read, but it may be there.
    untracked(&made, "apps/clinic/.env.mine", "PASSWORD=hunter22\n");
    assert_eq!(check(&made, &[]), Ok(()));
}

#[test]
fn what_git_tracks_is_read_wherever_it_is_and_may_not_be_settings() {
    let settings = [
        ".env",
        ".env.example.mine",
        "apps/clinic/.env.production",
        "packages/database/.env",
    ];
    // These are for everybody, or are something else.
    let fine = [
        ".env.example",
        ".environment",
        "apps/clinic/.env.example",
        "clinic.env",
        "docs/.env/notes.md",
    ];
    let mut made = Repository::new().with("dist/notes.md", token());
    for name in settings.iter().chain(&fine) {
        made = made.with(name, "PASSWORD=\n");
    }
    let expected = Err(Failure::Found(refused(&[
        ".env:1  the settings of somebody's own copy",
        ".env.example.mine:1  the settings of somebody's own copy",
        "apps/clinic/.env.production:1  the settings of somebody's own copy",
        "dist/notes.md:1  an npm token",
        "packages/database/.env:1  the settings of somebody's own copy",
    ])));
    assert_eq!(check(&made, &["--tracked"]), expected);
    // A hook that names them gets the same answer.
    let named = [&settings[..], &fine, &["dist/notes.md"]].concat();
    assert_eq!(check(&made, &named), expected);
}

#[test]
fn a_file_or_a_folder_can_be_named() {
    let made = Repository::new()
        .with("clean.md", "nothing here\n")
        .with("notes.md", token())
        .with("deep/notes.md", token())
        .with("other/notes.md", token());
    assert_eq!(check(&made, &["clean.md"]), Ok(()));
    let whole = made.path().join("notes.md");
    assert_eq!(
        check(&made, &["clean.md", whole.to_str().unwrap(), "deep"]),
        Err(Failure::Found(refused(&[
            "deep/notes.md:1  an npm token",
            "notes.md:1  an npm token",
        ])))
    );
}

/// Nothing was looked at in either case, and that is not the same as finding nothing.
#[test]
fn a_name_that_leads_nowhere_is_refused_and_so_is_nothing_at_all() {
    let made = Repository::new().with("clean.md", "nothing here\n");
    for name in ["missing.md", "--staged", "--tracked"] {
        assert_eq!(
            check(&made, &["clean.md", name]),
            Err(Failure::CouldNotRun(format!(
                "there is no file {name}, looking from the top of the repository. The only option is \
                 --tracked, and it stands alone"
            )))
        );
    }
    let nothing = Err(Failure::CouldNotRun("there was no file to read".to_owned()));
    let empty = Repository::new();
    assert_eq!(check(&empty, &[]), nothing);
    assert_eq!(check(&empty, &["--tracked"]), nothing);
}

/// Git goes on listing a file that was deleted until it is told.
#[test]
fn a_file_that_is_gone_is_passed_over() {
    let made = Repository::new()
        .with("clean.md", "nothing here\n")
        .with("notes.md", token())
        .with("deep/notes.md", token());
    fs::remove_file(made.path().join("notes.md")).unwrap();
    fs::remove_dir_all(made.path().join("deep")).unwrap();
    fs::write(made.path().join("deep"), "now a file\n").unwrap();
    assert_eq!(check(&made, &["--tracked"]), Ok(()));
}

/// Git lists a link and a repository inside this one by one name each, whatever is in them.
#[cfg(unix)]
#[test]
fn a_folder_that_was_asked_about_is_read_and_may_not_hold_settings() {
    use std::os::unix::fs::symlink;
    let other = Repository::new()
        .with(".env", "")
        .with("notes.md", token())
        .with("target/notes.md", token())
        .committed();
    let made = Repository::new();
    symlink(other.path(), made.path().join("other")).unwrap();
    symlink("other/notes.md", made.path().join("link.md")).unwrap();
    openrunic_xtask::repo::git(made.path(), &["add", "other", "link.md"]).unwrap();
    let expected = Err(Failure::Found(refused(&[
        "link.md:1  an npm token",
        "other/.env:1  the settings of somebody's own copy",
        "other/notes.md:1  an npm token",
    ])));
    assert_eq!(check(&made, &["--tracked"]), expected);
    assert_eq!(check(&made, &["other", "link.md"]), expected);
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_is_not_called_clean() {
    use std::os::unix::fs::symlink;
    // One leads round in a circle, and the other to something that need not come to an end.
    for (leads_to, expected) in [
        ("link", ""),
        ("/dev/null", "this is neither a file nor a folder"),
    ] {
        let made = Repository::new().with("clean.md", "nothing here\n");
        symlink(leads_to, made.path().join("link")).unwrap();
        openrunic_xtask::repo::git(made.path(), &["add", "link"]).unwrap();
        // In the working tree a link is not followed.
        assert_eq!(check(&made, &[]), Ok(()));
        let Err(Failure::CouldNotRun(why)) = check(&made, &["--tracked"]) else {
            panic!("a link to {leads_to} was read");
        };
        let file = made.path().join("link");
        let expected = format!("{}: {expected}", file.display());
        assert!(why.starts_with(&expected), "{why}");
    }
}

#[test]
fn this_repository_holds_none() {
    assert_eq!(run(&root().unwrap(), &["--tracked".to_owned()]), Ok(()));
}
