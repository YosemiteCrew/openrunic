//! The one file of an installation with secrets in it. It is made by copying a file that everybody
//! can read, and it is edited by people, so what is tried here is mostly what must not happen to it.

use std::{collections::HashSet, fs, time::Duration};

use openrunic_ops::{
    Error,
    environment::{Prepared, Settings, prepare},
};

use crate::support::Folder;

const EXAMPLE: &str = "\
# openrunic configuration
POSTGRES_USER=openrunic
POSTGRES_DB=openrunic
POSTGRES_PASSWORD=generate-me
WEB_PORT=3000
";

/// A folder with these two files. Everybody can read both.
fn files(example: &str, environment: Option<&str>) -> Folder {
    let folder = Folder::new();
    folder.write(".env.example", example);
    folder.set_mode(".env.example", 0o644);
    if let Some(environment) = environment {
        folder.write(".env", environment);
        folder.set_mode(".env", 0o644);
    }
    folder
}

/// What becomes of a file, with `<secret>` for every secret that was made, and what got one.
fn filled(environment: &str) -> (String, Vec<String>) {
    let folder = files(EXAMPLE, Some(environment));
    let generated = prepare(folder.path()).unwrap().generated;
    let contents = folder.read(".env");
    // No other word in these files is as long as a secret.
    let words = contents.split(|next: char| !next.is_ascii_alphanumeric() && !"-_".contains(next));
    let mut shown = contents.clone();
    for secret in words.filter(|word| word.len() == 43) {
        shown = shown.replacen(secret, "<secret>", 1);
    }
    (shown, generated)
}

fn settings(environment: &str) -> Settings {
    Settings::read(files("", Some(environment)).path()).unwrap()
}

#[test]
fn a_first_run_makes_the_file_and_only_its_owner_can_read_it() {
    let folder = files(EXAMPLE, None);

    let prepared = prepare(folder.path()).unwrap();

    let expected = Prepared {
        is_new: true,
        generated: vec!["POSTGRES_PASSWORD".to_owned()],
        missing: Vec::new(),
    };
    assert_eq!(prepared, expected);
    assert_eq!(folder.mode(".env"), "600");
    let contents = folder.read(".env");
    let (before, after) = EXAMPLE.split_once("generate-me").unwrap();
    let secret = contents
        .strip_prefix(before)
        .and_then(|rest| rest.strip_suffix(after));
    assert_eq!(secret.unwrap().len(), 43);
}

#[test]
fn a_file_everybody_could_read_is_closed_even_when_nothing_is_added_to_it() {
    let folder = files(EXAMPLE, Some("POSTGRES_PASSWORD=already-set\n"));

    let prepared = prepare(folder.path()).unwrap();

    let missing = ["POSTGRES_USER", "POSTGRES_DB", "WEB_PORT"];
    let expected = Prepared {
        is_new: false,
        generated: Vec::new(),
        missing: missing.map(str::to_owned).to_vec(),
    };
    assert_eq!(prepared, expected);
    assert_eq!(folder.mode(".env"), "600");
    // The password the database knows is never changed.
    assert_eq!(folder.read(".env"), "POSTGRES_PASSWORD=already-set\n");
}

#[test]
fn a_file_its_owner_may_only_read_is_no_obstacle() {
    let files = [
        ("POSTGRES_PASSWORD=already-set\n", 0),
        ("POSTGRES_PASSWORD=generate-me\n", 1),
    ];
    for (environment, generated) in files {
        let folder = self::files(EXAMPLE, Some(environment));
        folder.set_mode(".env", 0o400);
        let prepared = prepare(folder.path()).unwrap();
        assert_eq!(prepared.generated.len(), generated, "{environment}");
        assert_eq!(folder.mode(".env"), "600");
    }
}

#[test]
fn what_is_no_text_stays_as_it_is() {
    // An editor that is older than UTF-8 wrote this, and the database knows the password from it.
    let before = b"# f\xfcr uns\nPOSTGRES_PASSWORD=gr\xfcn\nAPI_SECRET=".as_slice();
    let after = b" # f\xfcr die API\nNAME=\xe9\xff".as_slice();
    let folder = files(EXAMPLE, None);
    let path = folder.write(".env", [before, b"generate-me", after].concat());

    let prepared = prepare(folder.path()).unwrap();

    assert_eq!(prepared.generated, ["API_SECRET"]);
    let contents = fs::read(path).unwrap();
    let secret = contents.strip_prefix(before).unwrap();
    let secret = secret.strip_suffix(after).unwrap();
    assert!(secret.len() == 43 && secret.is_ascii());
}

#[test]
fn settings_of_somebodys_own_are_not_called_missing() {
    let folder = files("A=1\nB=2\nC=3\n", Some("A=x\nC=y\nOWN=z\n"));
    assert_eq!(prepare(folder.path()).unwrap().missing, ["B"]);

    let folder = files("A=1\n", Some("export A = x\nOWN=z\n"));
    assert_eq!(prepare(folder.path()).unwrap().missing, [""; 0]);
}

#[test]
fn only_what_waits_for_a_secret_is_replaced() {
    // The file before and after, and what got a secret.
    let files = [
        (
            "POSTGRES_PASSWORD=generate-me\nAPI_SECRET=generate-me\n",
            "POSTGRES_PASSWORD=<secret>\nAPI_SECRET=<secret>\n",
            &["POSTGRES_PASSWORD", "API_SECRET"][..],
        ),
        (
            "# first\n\nA=1\nPASSWORD=generate-me\n# last",
            "# first\n\nA=1\nPASSWORD=<secret>\n# last",
            &["PASSWORD"],
        ),
        // The blanks somebody aligned it with stay.
        (
            "  PASSWORD = generate-me  \nKEEP_ME=already-set\nnot a pair",
            "  PASSWORD = <secret>  \nKEEP_ME=already-set\nnot a pair",
            &["PASSWORD"],
        ),
        ("A=generate-me\r\nB=2\r\n", "A=<secret>\r\nB=2\r\n", &["A"]),
        (
            "A=generate-me # made on the first run\n",
            "A=<secret> # made on the first run\n",
            &["A"],
        ),
        ("export A=generate-me\n", "export A=<secret>\n", &["A"]),
        ("\u{feff}A=generate-me\n", "\u{feff}A=<secret>\n", &["A"]),
        // Quotes go with what is in them, closed or not.
        (
            "A= \"generate-me\" # why\nB='generate-me'\n",
            "A= <secret> # why\nB=<secret>\n",
            &["A", "B"],
        ),
        (
            "A=\"generate-me\nB=generate-me'\n",
            "A=<secret>\nB=<secret>\n",
            &["A", "B"],
        ),
    ];
    for (before, after, names) in files {
        let (contents, generated) = filled(before);
        assert_eq!(contents, after);
        assert_eq!(generated, names, "{before}");
    }
}

#[test]
fn what_only_mentions_the_words_is_left_alone() {
    let lines = [
        "POSTGRES_PASSWORD=already-chosen\n",
        "# set this to generate-me\n#A=generate-me\n",
        "A=please-generate-me\nB=generate-me-not\nC=generate-me too\nD=generate-me#not\n",
        "A B=generate-me\n1A=generate-me\n=generate-me\ngenerate-me\n",
        "",
    ];
    for line in lines {
        assert_eq!(filled(line), (line.to_owned(), Vec::new()));
    }
}

#[test]
fn a_secret_fits_into_an_address_and_is_never_the_same_twice() {
    let count = 200;
    let example: String = (0..count)
        .map(|number| format!("KEY_{number}=generate-me\n"))
        .collect();
    let folder = files(&example, None);
    prepare(folder.path()).unwrap();

    let contents = folder.read(".env");
    let secrets: HashSet<_> = contents
        .lines()
        .map(|line| line.split_once('=').unwrap().1)
        .collect();
    assert_eq!(secrets.len(), count);
    assert!(secrets.iter().all(|secret| secret.len() == 43));
    // Each of the 64 characters turns up, and no other. That one of them is missing from 8600 by
    // chance is not something anybody will ever see.
    let used: HashSet<_> = secrets.iter().flat_map(|secret| secret.chars()).collect();
    assert!(
        used.iter()
            .all(|next| next.is_ascii_alphanumeric() || matches!(next, '-' | '_'))
    );
    assert_eq!(used.len(), 64);
}

#[test]
fn a_machine_without_random_numbers_makes_no_secret() {
    let error = Error::Random(getrandom::Error::UNSUPPORTED).to_string();
    assert!(
        error.starts_with("No random numbers to make a secret of: "),
        "{error}"
    );
}

#[test]
fn what_was_done_can_be_shown_to_anybody() {
    let folder = files(EXAMPLE, None);
    let prepared = format!("{:?}", prepare(folder.path()).unwrap());
    let contents = folder.read(".env");
    let secret = contents
        .split("PASSWORD=")
        .nth(1)
        .unwrap()
        .lines()
        .next()
        .unwrap();
    assert!(prepared.contains("POSTGRES_PASSWORD") && !prepared.contains(secret));
}

#[test]
fn an_installation_without_the_file_has_the_defaults() {
    let folder = Folder::new();
    let defaults = Settings {
        user: "openrunic".to_owned(),
        database: "openrunic".to_owned(),
        backups: folder.path().join("backups"),
        keep_days: 30,
        web_port: "3000".to_owned(),
        api_port: "4000".to_owned(),
    };
    assert_eq!(Settings::read(folder.path()).unwrap(), defaults);
    // So has one that sets them to nothing.
    folder.write(
        ".env",
        "POSTGRES_USER=\nPOSTGRES_DB=\"\"\nOPENRUNIC_BACKUP_DIR=''\nWEB_PORT= \n",
    );
    assert_eq!(Settings::read(folder.path()).unwrap(), defaults);
}

#[test]
fn every_setting_is_read() {
    let settings = settings(
        "POSTGRES_USER=owner\nPOSTGRES_DB=practice\nOPENRUNIC_BACKUP_DIR=/mnt/other-disk\n\
         OPENRUNIC_BACKUP_RETAIN_DAYS=7\nWEB_PORT=80\nAPI_PORT=8080\n",
    );
    let expected = Settings {
        user: "owner".to_owned(),
        database: "practice".to_owned(),
        backups: "/mnt/other-disk".into(),
        keep_days: 7,
        web_port: "80".to_owned(),
        api_port: "8080".to_owned(),
    };
    assert_eq!(settings, expected);
}

#[test]
fn a_line_means_what_docker_compose_takes_it_for() {
    let lines = [
        ("POSTGRES_DB=one", "one"),
        ("  POSTGRES_DB = one  ", "one"),
        ("POSTGRES_DB=\"one\"", "one"),
        ("POSTGRES_DB='one'", "one"),
        ("POSTGRES_DB=one # why", "one"),
        ("POSTGRES_DB=one#two", "one#two"),
        ("POSTGRES_DB=\"one\" # why", "one"),
        ("POSTGRES_DB='one # two'", "one # two"),
        ("POSTGRES_DB=\"it's\"", "it's"),
        ("POSTGRES_DB=one\"", "one\""),
        ("POSTGRES_DB=one=two", "one=two"),
        ("POSTGRES_DB=one\r", "one"),
        ("\u{feff}POSTGRES_DB=one", "one"),
        ("export POSTGRES_DB=one", "one"),
        ("POSTGRES_DB=one\nPOSTGRES_DB=two", "two"),
        ("POSTGRES_DB=one\nPOSTGRES_DB=", "openrunic"),
        ("#POSTGRES_DB=one", "openrunic"),
        (
            "MY_POSTGRES_DB=one\nPOSTGRES_DBS=two\npostgres_db=three",
            "openrunic",
        ),
        ("POSTGRES_DB", "openrunic"),
    ];
    for (line, database) in lines {
        assert_eq!(settings(line).database, database, "{line}");
    }
}

#[test]
fn backups_are_kept_for_as_many_days_as_the_setting_starts_with() {
    let days = [
        ("7", 7),
        ("30 days", 30),
        ("30.5", 30),
        ("0", 0),
        ("-5", 0),
        ("a month", 0),
    ];
    for (text, expected) in days {
        let settings = settings(&format!("OPENRUNIC_BACKUP_RETAIN_DAYS={text}"));
        // Zero is for ever. A setting that cannot be read must not delete anything.
        assert_eq!(settings.keep_days, expected, "{text}");
    }
}

#[test]
fn the_folder_for_backups_is_taken_from_the_installation() {
    let folder = Folder::new();
    let folders = [
        ("backups/practice", folder.path().join("backups/practice")),
        (
            "../backups",
            folder.path().parent().unwrap().join("backups"),
        ),
        ("./a/./b/../c", folder.path().join("a/c")),
        ("/../../mnt", "/mnt".into()),
    ];
    for (setting, expected) in folders {
        folder.write(".env", format!("OPENRUNIC_BACKUP_DIR={setting}"));
        assert_eq!(Settings::read(folder.path()).unwrap().backups, expected);
    }
}

#[test]
fn a_file_that_cannot_be_read_is_not_taken_for_one_that_is_not_there() {
    let folder = Folder::new();
    let error = prepare(folder.path()).unwrap_err();
    assert!(
        matches!(&error, Error::File(path, _) if path.ends_with(".env.example")),
        "{error}"
    );

    folder.write(".env.example", EXAMPLE);
    folder.write(".env/a folder in its place", "");
    let errors = [
        prepare(folder.path()).unwrap_err(),
        Settings::read(folder.path()).unwrap_err(),
    ];
    for error in errors {
        assert!(
            matches!(&error, Error::File(path, _) if path.ends_with(".env")),
            "{error}"
        );
    }
}

#[test]
fn a_file_built_to_be_slow_is_read_in_a_moment() {
    let blanks = " ".repeat(200_000);
    let started = std::time::Instant::now();
    let (_, generated) = filled(&format!(
        "A{blanks}={blanks}generate-me{blanks}\nB={blanks}x"
    ));
    assert_eq!(generated, ["A"]);
    assert!(started.elapsed() < Duration::from_secs(5));
}
