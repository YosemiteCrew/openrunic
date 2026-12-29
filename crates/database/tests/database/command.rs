//! The command that gets a database ready: what it does, what it says, and when it stops.
//!
//! An installation starts nothing else until this has ended well. Whoever has to find out why it did
//! not has only its words to go by, so they are held to the letter here.

use std::{
    collections::BTreeSet,
    io::{BufRead, BufReader},
    net::TcpListener,
    process::{Command, Output, Stdio},
    sync::mpsc::{Receiver, channel},
    thread,
    time::{Duration, Instant},
};

use jiff::civil::DateTime;
use openrunic_database::{
    Database,
    demo::PRACTICE,
    tables::{Table, practice::Organisation},
    testing::{self, APPLICATION, OWNER},
};
use tokio_postgres::Client;

use crate::{
    migrations::folder,
    support::{ask, connect, forget, new_database, rights},
};

/// Everything the command reads, so that nothing is taken over from whoever runs the tests.
const SETTINGS: [&str; 8] = [
    "DATABASE_URL",
    "DIRECT_URL",
    "NODE_ENV",
    "OPENRUNIC_DB_APP_USER",
    "OPENRUNIC_DB_WAIT_ATTEMPTS",
    "OPENRUNIC_ENV",
    "OPENRUNIC_SEED",
    "OPENRUNIC_SEED_FORCE",
];

/// What a start says until the tables are up to date, when they were already.
const READY: [&str; 4] = [
    "> waiting for the database",
    "> database is reachable",
    "> applying migrations",
    "> migrations applied",
];

/// What it says next when there is a practice.
const LEFT_ALONE: &str = "> database already holds 1 organisation(s); not seeding";

/// How somebody can insist on the demo practice.
const UNLESS: &str = "Set OPENRUNIC_SEED_FORCE=1 if this is a demo environment.";

/// What is said about any other word, `never` with a capital letter for example.
const MISSPELT: &str = "OPENRUNIC_SEED has to be if-empty or never.";

/// What a start says before the reason why there is no demo practice.
const NOT_SEEDED: [&str; 2] = [
    "> seeding the demo practice",
    "> to start without the demo practice, set OPENRUNIC_SEED=never",
];

fn command(name: &str, settings: &[(&str, &str)]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_openrunic-database"));
    for setting in SETTINGS {
        command.env_remove(setting);
    }
    command.arg(name).envs(settings.iter().copied());
    command
}

fn run(name: &str, settings: &[(&str, &str)]) -> Ran {
    command(name, settings).output().unwrap().into()
}

/// How a run ended, and what it said.
#[derive(Debug)]
struct Ran {
    code: Option<i32>,
    /// The lines of its output. One that belongs to the log starts with `> ` instead of the time.
    out: Vec<String>,
    err: String,
}

impl From<Output> for Ran {
    fn from(output: Output) -> Self {
        let out = String::from_utf8(output.stdout).unwrap();
        let lines = out.lines().map(|line| {
            let Some((time, message)) = line.split_once("  migrate  ") else {
                return line.to_owned();
            };
            let read = DateTime::strptime("%Y-%m-%dT%H:%M:%SZ", time);
            assert!(read.is_ok() && time.len() == 20, "{line}");
            format!("> {message}")
        });
        Self {
            code: output.status.code(),
            out: lines.collect(),
            err: String::from_utf8(output.stderr).unwrap(),
        }
    }
}

impl Ran {
    /// Holds a start to how it ended and to what it said after [`READY`].
    #[track_caller]
    fn ended(&self, code: i32, after: &[&str]) {
        assert_eq!(self.out, [&READY, after].concat(), "{}", self.err);
        assert_eq!(self.code, Some(code));
    }

    /// Holds it to have done all it was asked for.
    #[track_caller]
    fn succeeded(&self) {
        let ended = (self.code, self.err.as_str());
        assert_eq!(ended, (Some(0), ""), "{:?}", self.out);
    }
}

/// A new database with every table, and the connection of somebody who administers it.
async fn with_tables() -> (String, Client) {
    let (address, administrator, _) = new_database().await;
    let settings = [("DATABASE_URL", &*address), ("OPENRUNIC_SEED", "never")];
    run("migrate", &settings).succeeded();
    (address, administrator)
}

/// The address without the owner in it, which leaves a superuser. In a container the owner is one,
/// and elsewhere it usually is not, so the policies bind it.
fn superuser(address: &str) -> &str {
    address.split_once("&options").unwrap().0
}

/// The number of practices there really are.
async fn practices(administrator: &Client) -> String {
    let count = r#"SELECT count(*) FROM "Organisation""#;
    let mut count = ask(administrator, count).await.unwrap();
    count.remove(0).unwrap()
}

/// Holds what was said about the demo practice to what the database has of it, and that to all there
/// is.
async fn assert_summary(administrator: &Client, lines: &[String]) {
    let (first, tables) = lines.split_first().unwrap();
    // A line with an identifier that was there already corrects that row.
    let files = [
        include_str!("../../seed/demo.jsonl"),
        include_str!("../../seed/day.jsonl"),
    ];
    let ids: BTreeSet<&str> = files
        .iter()
        .flat_map(|file| file.lines())
        .filter_map(|line| line.split(r#""id":""#).nth(1)?.get(..36))
        .collect();
    let rows = ids.len();
    let expected = format!("Seeded {rows} rows across {} tables", tables.len());
    assert_eq!(first, &expected);
    assert_eq!(tables[0], "  Organisation                 1");
    let mut added = 0;
    for line in tables {
        let (table, count) = line.split_at(31);
        let column = if line == &tables[0] {
            Organisation::PRACTICE
        } else {
            "tenantId"
        };
        let sql = format!(
            r#"SELECT count(*) FROM "{}" WHERE "{column}" = '{PRACTICE}'"#,
            table.trim()
        );
        let found = ask(administrator, &sql).await.unwrap();
        assert_eq!(found, [Some(count.to_owned())], "{line}");
        added += count.parse::<usize>().unwrap();
    }
    assert_eq!(added, rows);
}

#[tokio::test]
async fn the_first_start_does_everything_and_the_next_one_nothing() {
    let (address, administrator, _) = new_database().await;
    let first = run("migrate", &[("DATABASE_URL", &address)]);
    first.succeeded();
    let mut expected = READY[..3].join("\n");
    for name in folder() {
        expected += &format!("\n> applied {name}");
    }
    expected += "\n> migrations applied\n> seeding the demo practice";
    let (before, after) = first.out.split_at(expected.lines().count());
    assert_eq!(before.join("\n"), expected);
    let (last, summary) = after.split_last().unwrap();
    assert_eq!(last, "> seed complete");
    assert_summary(&administrator, summary).await;

    let next = run("migrate", &[("DATABASE_URL", &address)]);
    next.succeeded();
    next.ended(0, &[LEFT_ALONE]);
    assert_eq!(practices(&administrator).await, "1");
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn nobody_invented_is_added_next_to_a_practice() {
    let (address, administrator) = with_tables().await;
    let database = Database::at(&address).unwrap();
    for count in ["1", "2"] {
        testing::practice(&database).await.unwrap();
        for owner in [&address, superuser(&address)] {
            let line = format!("> database already holds {count} organisation(s); not seeding");
            run("migrate", &[("DATABASE_URL", owner)]).ended(0, &[&line]);
            assert_eq!(practices(&administrator).await, count);
        }
    }
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn the_demo_practice_can_be_left_out_and_asked_for_later() {
    let (address, administrator) = with_tables().await;
    let address = ("DATABASE_URL", superuser(&address));
    let never = run("migrate", &[address, ("OPENRUNIC_SEED", "never")]);
    never.ended(0, &["> seeding disabled (OPENRUNIC_SEED=never)"]);
    assert_eq!(practices(&administrator).await, "0");

    let later = run("migrate", &[address, ("OPENRUNIC_SEED", "if-empty")]);
    later.succeeded();
    assert_eq!(later.out.last().unwrap(), "> seed complete");
    assert_eq!(practices(&administrator).await, "1");
    testing::discard(address.1).await.unwrap();
}

#[tokio::test]
async fn a_variable_that_is_blank_has_not_been_set() {
    let (address, administrator) = with_tables().await;
    let mut settings = SETTINGS.map(|name| (name, ""));
    settings[0].1 = &address;
    let ran = run("migrate", &settings);
    ran.succeeded();
    assert_eq!(ran.out.last().unwrap(), "> seed complete");
    assert_eq!(practices(&administrator).await, "1");
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn a_misspelt_never_does_not_add_the_demo_practice() {
    let (address, administrator) = with_tables().await;
    let settings = [("DATABASE_URL", &*address), ("OPENRUNIC_SEED", "Never")];
    let problem = format!("> ERROR: {MISSPELT}");
    run("migrate", &settings).ended(1, &[&NOT_SEEDED[..], &[&problem]].concat());
    assert_eq!(practices(&administrator).await, "0");

    // Where there is a practice it makes no difference, so it is no reason not to start.
    let database = Database::at(&address).unwrap();
    testing::practice(&database).await.unwrap();
    run("migrate", &settings).ended(0, &[LEFT_ALONE]);
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn a_server_for_real_use_has_to_say_what_it_wants_before_it_has_a_practice() {
    let (address, administrator) = with_tables().await;
    for name in ["NODE_ENV", "OPENRUNIC_ENV"] {
        let settings = [("DATABASE_URL", &*address), (name, "production")];
        let problem = format!("> ERROR: Refusing to seed with {name}=production. {UNLESS}");
        run("migrate", &settings).ended(1, &[&NOT_SEEDED[..], &[&problem]].concat());
        assert_eq!(practices(&administrator).await, "0");
    }

    let database = Database::at(&address).unwrap();
    testing::practice(&database).await.unwrap();
    for name in ["NODE_ENV", "OPENRUNIC_ENV"] {
        let settings = [("DATABASE_URL", &*address), (name, "production")];
        run("migrate", &settings).ended(0, &[LEFT_ALONE]);
    }
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn when_nobody_can_say_whether_there_is_a_practice_the_start_ends_there() {
    let (address, administrator) = with_tables().await;
    let hide = r#"ALTER TABLE "Organisation" RENAME TO "Elsewhere""#;
    administrator.batch_execute(hide).await.unwrap();
    let address = ("DATABASE_URL", superuser(&address));
    let ran = run("migrate", &[address]);
    let problem = "> ERROR: could not read the organisation count, so it is not safe to decide \
                   whether to seed. The database was reachable a moment ago; check the compose \
                   logs for the reason above.";
    ran.ended(1, &[problem]);
    let reason = "could not count organisations: the database refused: relation \"Organisation\" \
                  does not exist (42P01)\n";
    assert_eq!(ran.err, reason);

    // Nobody asks when the answer would make no difference.
    let never = run("migrate", &[address, ("OPENRUNIC_SEED", "never")]);
    never.ended(0, &["> seeding disabled (OPENRUNIC_SEED=never)"]);
    testing::discard(address.1).await.unwrap();
}

#[tokio::test]
async fn a_role_that_is_missing_is_said_last_along_with_what_to_do() {
    let (address, administrator, role) = new_database().await;
    // A name that has to be quoted, or what is said would be of no use to whoever has one.
    let (role, name) = (format!("{role}-\"app\""), format!("\"{role}-\"\"app\"\"\""));
    let settings = [
        ("DATABASE_URL", &*address),
        ("OPENRUNIC_DB_APP_USER", &role),
    ];
    let ran = run("migrate", &settings);
    ran.succeeded();
    let create = format!(
        "CREATE ROLE {name} LOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE INHERIT;"
    );
    let expected = [
        "> seed complete",
        &format!(
            "> WARNING: the role {role} does not exist, so the API cannot use this database yet."
        ),
        "> WARNING: Somebody who administers the server has to make it, in psql:",
        &format!("> WARNING:   {create}"),
        &format!("> WARNING:   \\password {name}"),
        "> WARNING: Then run this again, which gives it the rights it needs.",
        "> WARNING: If the API connects as another role, set OPENRUNIC_DB_APP_USER to its name \
         instead.",
        "> WARNING: docs/self-hosting.md says more about both.",
    ];
    assert_eq!(ran.out[ran.out.len() - expected.len()..], expected);

    administrator.batch_execute(&create).await.unwrap();
    run("migrate", &settings).ended(0, &[LEFT_ALONE]);
    let everything = "SELECT INSERT UPDATE DELETE";
    assert_eq!(rights(&administrator, &role, "Patient").await, everything);
    forget(&address, &name).await;
}

#[tokio::test]
async fn the_role_that_the_address_names_comes_first() {
    let (address, _, role) = new_database().await;
    let address = format!("{address}%20-c%20openrunic.app_role%3D{role}");
    let settings = [
        ("DATABASE_URL", &*address),
        ("OPENRUNIC_DB_APP_USER", APPLICATION),
        ("OPENRUNIC_SEED", "Never"),
    ];
    let ran = run("migrate", &settings);
    let warning = format!(
        "> WARNING: the role {role} does not exist, so the API cannot use this database yet."
    );
    assert!(ran.out.contains(&warning), "{:?}", ran.out);
    // It is said when the start fails for another reason as well.
    assert_eq!(ran.code, Some(1));
    let last = ran.out.last().unwrap();
    assert_eq!(last, &format!("> ERROR: {MISSPELT}"), "{}", ran.err);
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn a_restored_database_gets_nothing_but_the_rights_of_the_role() {
    let (address, administrator, role) = new_database().await;
    let settings = [
        ("DATABASE_URL", &*address),
        ("OPENRUNIC_DB_APP_USER", &*role),
    ];
    run(
        "migrate",
        &[&settings[..], &[("OPENRUNIC_SEED", "never")]].concat(),
    )
    .succeeded();

    // Without the role nobody can use the database, and whoever restores it has to find that out from this.
    let ran = run("grant", &settings);
    assert_eq!(
        (ran.code, &ran.out[..2]),
        (Some(1), &[READY[0], READY[1]].map(str::to_owned)[..])
    );
    let missing = format!(
        "> WARNING: the role {role} does not exist, so the API cannot use this database yet."
    );
    assert_eq!(ran.out[2], missing);
    let reason =
        format!("> ERROR: nobody was given any rights, because the role {role} does not exist");
    assert_eq!(ran.out.last(), Some(&reason));

    // No practice is no reason to add the demo practice.
    let create = format!("CREATE ROLE {role}");
    administrator.batch_execute(&create).await.unwrap();
    let ran = run("grant", &settings);
    ran.succeeded();
    let given = format!("> the role {role} has its rights here, and nothing else was changed");
    assert_eq!(ran.out, [READY[0], READY[1], &given]);
    let everything = "SELECT INSERT UPDATE DELETE";
    assert_eq!(rights(&administrator, &role, "Patient").await, everything);
    assert_eq!(practices(&administrator).await, "0");

    // And when it cannot, it says why at the end, as a start does.
    let unfinished = r#"UPDATE "_prisma_migrations" SET "finished_at" = NULL
        WHERE "migration_name" = '0000000000000_init'"#;
    administrator.batch_execute(unfinished).await.unwrap();
    let ran = run("grant", &settings);
    let reason = "> ERROR: migration 0000000000000_init: was started by an earlier release and did not finish";
    assert_eq!(
        (ran.code, ran.out.last().unwrap().as_str()),
        (Some(1), reason)
    );
    forget(&address, &role).await;
}

#[tokio::test]
async fn a_role_that_no_policy_would_hold_ends_the_start() {
    let (address, administrator) = with_tables().await;
    let name = ask(&administrator, "SELECT session_user").await.unwrap();
    let name = name[0].as_deref().unwrap();
    let settings = [("DATABASE_URL", &*address), ("OPENRUNIC_DB_APP_USER", name)];
    let ran = run("migrate", &settings);
    let problem = format!(
        "> ERROR: the database refused: the role {name} is not held to any policy; make it again \
         with NOSUPERUSER NOBYPASSRLS (P0001)"
    );
    assert_eq!(ran.out, [&READY[..3], &[&problem]].concat());
    assert_eq!(ran.code, Some(1));
    assert_eq!(practices(&administrator).await, "0");
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn a_migration_that_fails_ends_the_start() {
    let (address, administrator, _) = new_database().await;
    let in_the_way = r#"CREATE VIEW "TerminologyCode" AS SELECT 1"#;
    administrator.batch_execute(in_the_way).await.unwrap();
    let ran = run("migrate", &[("DATABASE_URL", &address)]);
    let (last, before) = ran.out.split_last().unwrap();
    assert_eq!(before, &READY[..3]);
    let expected = "> ERROR: migration 20260813000000_emr_data_model: the database refused: ";
    assert!(last.starts_with(expected), "{last}");
    assert_eq!(ran.code, Some(1));
    testing::discard(&address).await.unwrap();
}

/// A server that hangs up on everybody, and a word for each time it does.
fn hangs_up() -> (String, Receiver<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tell, told) = channel();
    thread::spawn(move || {
        for caller in listener.incoming() {
            if tell.send(()).is_err() {
                break;
            }
            drop(caller);
        }
    });
    let address = format!("postgres://user:secret@127.0.0.1:{port}/openrunic");
    (address, told)
}

#[test]
fn a_database_that_never_answers_ends_the_start_after_as_many_attempts_as_were_asked_for() {
    let (address, calls) = hangs_up();
    let settings = [
        ("DATABASE_URL", &*address),
        ("OPENRUNIC_DB_WAIT_ATTEMPTS", "3"),
    ];
    let started = Instant::now();
    let ran = run("migrate", &settings);
    assert!(started.elapsed() >= Duration::from_secs(2));
    assert_eq!(calls.try_iter().count(), 3);

    let problem = "> ERROR: the database never became reachable. Check that the postgres service \
                   is running and that the credentials in .env are correct.";
    assert_eq!(ran.out, [READY[0], problem]);
    assert_eq!(ran.code, Some(1));
    let reason = "database never became reachable: no connection to the database: ";
    assert!(ran.err.starts_with(reason), "{}", ran.err);
    assert!(!ran.err.contains("secret"), "{}", ran.err);
}

#[test]
fn a_number_of_attempts_that_is_none_is_as_good_as_not_given() {
    // That would be a minute, so this sees that each of them goes on, and leaves it at that.
    let started = ["", "0", "-1", "many"].map(|attempts| {
        let (address, calls) = hangs_up();
        let settings = [
            ("DATABASE_URL", &*address),
            ("OPENRUNIC_DB_WAIT_ATTEMPTS", attempts),
        ];
        let child = command("migrate", &settings).stdout(Stdio::null()).spawn();
        (attempts, child.unwrap(), calls)
    });
    for (attempts, mut child, calls) in started {
        for _ in 0..3 {
            let call = calls.recv_timeout(Duration::from_secs(60));
            assert!(call.is_ok(), "{attempts}");
        }
        child.kill().unwrap();
        child.wait().unwrap();
    }
}

#[tokio::test]
async fn a_database_that_is_late_is_waited_for() {
    let address = testing::empty().await.unwrap();
    let name = address.split(['/', '?']).nth(3).unwrap();
    let administrator = connect(OWNER).await;
    administrator.batch_execute("SET ROLE NONE").await.unwrap();
    let hide = format!("ALTER DATABASE {name} RENAME TO {name}_late");
    administrator.batch_execute(&hide).await.unwrap();

    let settings = [("DATABASE_URL", &*address), ("OPENRUNIC_SEED", "never")];
    let mut command = command("migrate", &settings);
    let mut child = command.stdout(Stdio::piped()).spawn().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let first = lines.next().unwrap().unwrap();
    assert!(first.ends_with("  waiting for the database"), "{first}");
    // Long enough for the first attempt to have come to nothing.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let show = format!("ALTER DATABASE {name}_late RENAME TO {name}");
    administrator.batch_execute(&show).await.unwrap();
    let next = lines.next().unwrap().unwrap();
    assert!(next.ends_with("  database is reachable"), "{next}");
    assert!(lines.last().unwrap().is_ok());
    assert!(child.wait().unwrap().success());
    testing::discard(&address).await.unwrap();
}

#[test]
fn without_an_address_that_can_be_used_nothing_is_tried() {
    let address = "postgres://user:secret@127.0.0.1:1/openrunic";
    let missing = "DATABASE_URL is not set. Copy .env.example to .env and fill it in, or run \
                   'cargo ops setup'.";
    let wrong = "the address of the database has to start with postgres:// or postgresql://";
    for (name, address, problem) in [
        ("DATABASE_URL", "", missing),
        // The other one is only for the difference between the two.
        ("DIRECT_URL", address, missing),
        ("DATABASE_URL", "mysql://root:secret@db/openrunic", wrong),
    ] {
        let ran = run("migrate", &[(name, address)]);
        assert_eq!((ran.code, ran.err.as_str()), (Some(1), ""));
        assert_eq!(ran.out, [format!("> ERROR: {problem}")]);

        let ran = run("seed", &[(name, address)]);
        assert_eq!(ran.err, format!("Error: {problem}\n"));
        assert_eq!((ran.code, ran.out.len()), (Some(1), 0));
    }
}

#[tokio::test]
async fn an_address_that_goes_straight_to_the_database_is_the_one_that_is_used() {
    let (address, administrator) = with_tables().await;
    // The application's own, with which nobody could change the tables.
    let application = address.replace(OWNER, APPLICATION);
    let settings = [("DATABASE_URL", &*application), ("DIRECT_URL", &address)];
    for name in ["seed", "migrate"] {
        run(name, &settings).succeeded();
        assert_eq!(practices(&administrator).await, "1");
    }
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn the_demo_practice_can_be_added_by_hand() {
    let (address, administrator) = with_tables().await;
    let ran = run("seed", &[("DATABASE_URL", superuser(&address))]);
    ran.succeeded();
    assert_summary(&administrator, &ran.out).await;
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn by_hand_it_is_refused_wherever_there_could_be_a_real_practice() {
    let (address, administrator) = with_tables().await;
    let refuse = |settings: &[(&str, &str)], problem: &str| {
        let ran = run("seed", &[&[("DATABASE_URL", &*address)], settings].concat());
        assert_eq!(ran.err, format!("Error: {problem}\n"));
        assert_eq!((ran.code, ran.out.len()), (Some(1), 0));
    };
    let (production, never) = (("NODE_ENV", "production"), ("OPENRUNIC_SEED", "never"));
    let problem = format!("Refusing to seed with NODE_ENV=production. {UNLESS}");
    refuse(&[production], &problem);
    for no in ["", "0", "false"] {
        refuse(&[production, ("OPENRUNIC_SEED_FORCE", no)], &problem);
    }
    // A word that the API would not start with is not taken for a demo either.
    for mode in ["production", "Development"] {
        let problem = format!("Refusing to seed with OPENRUNIC_ENV={mode}. {UNLESS}");
        refuse(&[("OPENRUNIC_ENV", mode)], &problem);
    }
    let problem = format!("Refusing to seed with OPENRUNIC_SEED=never. {UNLESS}");
    refuse(&[never], &problem);
    refuse(&[("OPENRUNIC_SEED", "Never")], MISSPELT);
    assert_eq!(practices(&administrator).await, "0");

    let database = Database::at(&address).unwrap();
    testing::practice(&database).await.unwrap();
    let problem =
        format!("Refusing to seed a database that already holds 1 organisation(s). {UNLESS}");
    refuse(&[], &problem);
    assert_eq!(practices(&administrator).await, "1");

    let force = ("OPENRUNIC_SEED_FORCE", "1");
    let settings = [("DATABASE_URL", &*address), production, never, force];
    run("seed", &settings).succeeded();
    assert_eq!(practices(&administrator).await, "2");
    // There is only ever one of it.
    let taken = "the database refused: duplicate key value violates unique constraint \
                 \"Organisation_pkey\" (23505)";
    refuse(&[force], taken);
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn by_hand_it_is_refused_when_nobody_can_say_whether_there_is_a_practice() {
    let (address, administrator) = with_tables().await;
    // The policies show this one no practice at all, which must not be taken for there being none.
    let application = address.replace(OWNER, APPLICATION);
    let ran = run("seed", &[("DATABASE_URL", &application)]);
    let problem = "Error: could not read the organisation count, so it is not safe to seed: the \
                   database refused: must be owner of table Organisation (42501)\n";
    assert_eq!((ran.code, ran.err.as_str()), (Some(1), problem));
    assert_eq!(practices(&administrator).await, "0");

    let force = ("OPENRUNIC_SEED_FORCE", "1");
    run("seed", &[("DATABASE_URL", &*application), force]).succeeded();
    assert_eq!(practices(&administrator).await, "1");
    testing::discard(&address).await.unwrap();
}

#[test]
fn anything_else_is_answered_with_how_to_use_it() {
    let address = [(
        "DATABASE_URL",
        "postgres://user:secret@127.0.0.1:1/openrunic",
    )];
    let mut nothing = Command::new(env!("CARGO_BIN_EXE_openrunic-database"));
    nothing.env_clear().envs(address);
    let (help, wait) = (command("--help", &address), command("wait", &address));
    // Whoever asks for one of these does not mean what the first word alone would do.
    let more = ["seed", "grant", "migrate"].map(|name| {
        let mut command = command(name, &address);
        command.arg("--dry-run");
        command
    });
    for mut command in [nothing, help, wait].into_iter().chain(more) {
        let ran = Ran::from(command.output().unwrap());
        assert_eq!(
            ran.err,
            "usage: openrunic-database migrate | grant | seed\n"
        );
        assert_eq!((ran.code, ran.out.len()), (Some(1), 0), "{command:?}");
    }
}
