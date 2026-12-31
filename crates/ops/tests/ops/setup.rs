//! The first run, and what it finds missing before it starts anything.

use std::fs;

use crate::support::{Database, FORMER_WORD, Folder, Installation, MIGRATIONS, PRACTICE};

/// An installation nobody has run yet, for this database.
fn cloned(database: &Database) -> Installation {
    let installation = Installation::with(database);
    fs::remove_file(installation.folder.path().join(".env")).unwrap();
    let example = format!(
        "# The database.\nPOSTGRES_USER=postgres\nPOSTGRES_DB={}\nPOSTGRES_PASSWORD=generate-me\n\
         API_SECRET=generate-me\nAPI_PORT=4100\n",
        database.0
    );
    installation.folder.write(".env.example", example);
    disk(&installation.folder, "52428800");
    installation
}

/// The same with a database from before, and with a file that has every setting of its template.
fn in_use(database: &Database) -> Installation {
    let compose = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docker-compose.yml");
    let compose = fs::read_to_string(compose).unwrap();
    // It is found by the name that the file gives it.
    let (_, volume) = compose.split_once("\n  pgdata:\n    name: ").unwrap();
    let volume = volume.lines().next().unwrap();
    let installation = cloned(database).docker("volume ls *", &format!("echo {volume}"));
    let example = installation.folder.read(".env.example");
    let environment = example.replace("generate-me", "known-to-the-database");
    installation.folder.write(".env", environment);
    installation
}

/// How the database is started that is there already.
const DATABASE: &str = "compose up --detach --wait --no-recreate postgres";

/// Leaves this many kilobytes of room on the disk.
fn disk(folder: &Folder, available: &str) {
    let columns = "Filesystem 1024-blocks Used Available Capacity Mounted on";
    let _ = fs::remove_file(folder.path().join("bin/df"));
    folder.program(
        "df",
        &format!("echo '{columns}'\necho '/dev/disk1 99 9  {available} 9% /'"),
    );
}

const CHECKS: &str = "\
openrunic self-host install

  ok    Docker Engine        29.5.2
  ok    Docker Compose       docker compose (plugin)
  ok    Free disk space      50.0 GB available
  ok    Compose file         ~/docker-compose.yml
";

#[test]
fn a_first_run_ends_with_a_practice_somebody_can_be_booked_into() {
    let database = Database::new(PRACTICE);
    let installation = cloned(&database);

    let said = installation.run(&["setup"]).succeeded();

    let expected = format!(
        "{CHECKS}
  created  ~/.env
  generated secrets for: POSTGRES_PASSWORD, API_SECRET

Building images and starting the stack
  (this compiles the whole workspace, unless nothing in it has changed since the last time)

containers are up

Verifying the install
  ok    practice             2 patients, 1 appointments

  ------------------------------------------------------------
  openrunic is running.        install took 0.0s
  ------------------------------------------------------------

  Web      http://localhost:3000
  API      http://localhost:4100

  Demo access tokens (send as: Authorization: Bearer <token>)
    dev-clinician-a    Dr. Adaeze Okafor, clinician
    dev-frontdesk-a    Front desk
    dev-biller-a       Billing
    dev-auditor-a      Audita Trailmore, audit trail only
    dev-stockkeeper-a  Stocka Shelfward, stockroom and stock counts
    dev-readonly-a     Reada Overlook, reads everything, writes nothing

  These tokens are published in the source and are not secrets. This
  deployment has no authentication. Read docs/self-hosting.md before
  putting anything real into it.

  They are for the API. The sign-in page has a button for each of these
  people once OPENRUNIC_DEMO_MODE=true stands in .env.
"
    );
    assert_eq!(said, expected);
    assert_eq!(
        installation.started(),
        ["compose up --detach --wait --build"]
    );
    // The secrets are in the file, for its owner alone, and in nothing that was said.
    assert_eq!(installation.folder.mode(".env"), "600");
    let environment = installation.folder.read(".env");
    for name in ["POSTGRES_PASSWORD=", "API_SECRET="] {
        let secret = environment
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .unwrap();
        assert!(secret.len() == 43 && !said.contains(secret));
    }
}

#[test]
fn a_second_run_keeps_every_secret_and_adds_what_is_new() {
    let database = Database::new(PRACTICE);
    let installation = in_use(&database);
    let environment = format!(
        "POSTGRES_USER=postgres\nPOSTGRES_DB={}\nPOSTGRES_PASSWORD=known-to-the-database\nWEB_PORT=8080\n",
        database.0
    );
    installation.folder.write(".env", &environment);

    let said = installation.run(&["setup", "--skip-build"]).succeeded();

    let expected = format!(
        "{CHECKS}
  found    ~/.env
  added to it: API_SECRET
  generated secrets for: API_SECRET
  note: .env is missing keys the template has: API_PORT

Starting the database that is there

containers are up

Starting the stack

containers are up
"
    );
    assert!(said.starts_with(&expected), "{said}");
    assert!(
        said.contains("\n  Web      http://localhost:8080\n  API      http://localhost:4000\n"),
        "{said}"
    );
    let now = installation.folder.read(".env");
    let added = now.strip_prefix(&environment).unwrap();
    assert!(added.contains("\nAPI_SECRET="), "{added}");
    let started = [DATABASE, "compose up --detach --wait"];
    assert_eq!(installation.started(), started);
}

#[test]
fn a_practice_in_use_is_not_upgraded_on_the_way() {
    // To start the new release would apply this, without a look at whether there is a way back.
    let database = Database::new(PRACTICE);
    let installation = in_use(&database);
    for name in ["20260102000000_add", "20260104000000_index"] {
        let path = format!("{MIGRATIONS}/{name}/migration.sql");
        installation.folder.write(&path, "");
    }

    let said = installation.run(&["setup"]).refused();

    let expected = format!(
        "{CHECKS}
  found    ~/.env

Starting the database that is there

containers are up

This installation is in use, and this release has 1 migration(s) that its database
does not have. To start it is an upgrade, so nothing but the database was started.

  cargo ops backup && cargo ops verify-backup
  cargo ops upgrade            # says what it would do
  cargo ops upgrade --apply
"
    );
    assert_eq!(said, expected);
    assert_eq!(installation.started(), [DATABASE]);

    // It is one row of anything that makes the difference.
    database.ask(r#"TRUNCATE "Patient", "Encounter""#);
    installation.run(&["setup"]).refused();
}

#[test]
fn a_first_run_that_broke_off_is_finished_by_the_next() {
    // Before there was a table, or after the first migrations and before anybody was in it.
    let empty = format!(r#"{PRACTICE} TRUNCATE "Patient", "Appointment", "Encounter""#);
    for tables in ["", &empty] {
        let database = Database::new("");
        let installation = in_use(&database);
        let path = format!("{MIGRATIONS}/20260104000000_index/migration.sql");
        installation.folder.write(&path, "");
        database.ask(tables);

        installation.run(&["setup"]).succeeded();

        let started = [DATABASE, "compose up --detach --wait --build"];
        assert_eq!(installation.started(), started);
    }
}

#[test]
fn a_database_that_does_not_start_ends_it() {
    let database = Database::new("");
    let installation = in_use(&database).docker("* up * postgres", "echo no room left; exit 1");

    let said = installation.run(&["setup"]).refused();

    let expected = "
Starting the database that is there

no room left

The database did not start. `docker compose logs postgres` says why.
";
    assert!(said.ends_with(expected), "{said}");
    assert_eq!(installation.started(), [DATABASE]);
}

#[test]
fn a_password_everybody_can_read_is_named_when_it_cannot_be_changed_here() {
    let line = "POSTGRES_PASSWORD=generate-me\n";
    let former = format!("POSTGRES_PASSWORD={FORMER_WORD}\n");
    // The word is in the file, or there is none, and then an earlier release took one of its own.
    for (is_there, before, after) in [
        (true, "  generated secrets for: API_SECRET\n", line),
        (
            false,
            "  added to it: POSTGRES_PASSWORD\n  generated secrets for: API_SECRET\n",
            &former,
        ),
    ] {
        let database = Database::new(PRACTICE);
        let installation = in_use(&database);
        let example = installation.folder.read(".env.example");
        let environment = example.replace(line, if is_there { line } else { "" });
        installation.folder.write(".env", environment);

        let said = installation.run(&["setup"]).succeeded();

        let expected = format!(
            "
  found    ~/.env
{before}  known to the database: POSTGRES_PASSWORD
    It was made with a word from the source of openrunic as this password, and would
    not learn of another one from .env. Everybody can read that word. How to change
    it in both places is in docs/self-hosting.md, under \"Security\".

Starting the database that is there
"
        );
        assert!(said.contains(&expected), "{said}");
        let environment = installation.folder.read(".env");
        assert!(environment.contains(&format!("\n{after}")), "{after}");
    }

    let guide = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/self-hosting.md");
    let guide = fs::read_to_string(guide).unwrap();
    let (_, security) = guide.split_once("\n## Security\n").unwrap();
    let (security, _) = security.split_once("\n## ").unwrap();
    assert!(security.contains("\n\\password openrunic\n"));
}

#[test]
fn a_database_whose_settings_are_lost_is_not_started_with_new_ones() {
    let database = Database::new(PRACTICE);
    let installation = in_use(&database);
    fs::remove_file(installation.folder.path().join(".env")).unwrap();

    let error = installation.run(&["setup"]).stopped();

    let expected = "\
There is a database already (the volume openrunic-pgdata), and ~/.env is not there. That file has \
the passwords the database was made with, and new ones would lock everybody out.

Put the file back. If nothing in that database is needed any more, `docker compose down`
and `docker volume rm openrunic-pgdata` delete it, and the next `cargo ops setup` starts over.
";
    assert_eq!(error, expected);
    assert!(!installation.folder.path().join(".env").exists());
    assert_eq!(installation.started(), [""; 0]);
}

#[test]
fn only_the_volume_of_this_application_is_its_database() {
    // The filter of Docker finds every volume that has the name somewhere in its own.
    let database = Database::new("");
    let others = "echo my-openrunic-pgdata; echo openrunic-pgdata-old";
    let installation = cloned(&database).docker("volume ls *", others);
    let said = installation.run(&["setup"]).succeeded();
    assert!(said.contains("\n  created  ~/.env\n"), "{said}");

    // Not being told is not the same as there being none.
    let installation = cloned(&database).docker("volume ls *", "echo refused >&2; exit 1");
    let error = installation.run(&["setup"]).stopped();
    assert_eq!(error, "docker volume ls failed: refused\n");
    assert!(!installation.folder.path().join(".env").exists());
}

#[test]
fn a_practice_without_anybody_in_it_is_counted_too() {
    let database = Database::new("");
    let said = cloned(&database).run(&["setup"]).succeeded();
    assert!(
        said.contains("\n  ok    practice             0 patients, 0 appointments\n"),
        "{said}"
    );
}

/// The tokens are published. A practice that has its own way in must not read that they are the one to use, nor that it
/// has none.
#[test]
fn whoever_does_not_try_out_the_demo_is_told_nothing_about_it() {
    let database = Database::new("");
    let with = |settings: &str| {
        let installation = cloned(&database);
        let example = installation.folder.read(".env.example");
        installation
            .folder
            .write(".env.example", format!("{example}{settings}"));
        let said = installation.run(&["setup"]).succeeded();
        let (_, said) = said
            .split_once("  API      http://localhost:4100\n\n")
            .unwrap();
        said.to_owned()
    };
    let server = "OIDC_ISSUER=https://id.example.org\n";
    let signs_in = "  Staff sign in at https://id.example.org.\n  What that server has to say about them is in \
                    docs/self-hosting.md.\n";
    assert_eq!(with(server), signs_in);
    assert_eq!(with(&format!("{server}OPENRUNIC_SEED=never\n")), signs_in);
    let begins = with("OPENRUNIC_SEED=never\n");
    assert!(
        begins.contains("OPENRUNIC_SEED=never stands in .env"),
        "{begins}"
    );
    assert!(begins.contains("nobody can sign in"), "{begins}");
    for said in [signs_in, &begins] {
        assert!(!said.contains("dev-"), "{said}");
    }
    let demo = with("OPENRUNIC_SEED=if-empty\n");
    assert!(demo.contains("dev-clinician-a"), "{demo}");
}

#[test]
fn a_stack_that_does_not_start_is_no_installation() {
    let database = Database::new("");
    let installation = cloned(&database).docker("* up *", "echo migrate exited; exit 1");

    let said = installation.run(&["setup"]).refused();

    let expected = "
migrate exited

The stack did not start. The output above names the failing container.
`docker compose logs migrate` is usually the informative one.
";
    assert!(said.ends_with(expected), "{said}");
}

#[test]
fn nothing_is_started_or_written_while_something_is_missing() {
    let database = Database::new("");
    let installation = cloned(&database);
    disk(&installation.folder, "10485759");

    let said = installation.run(&["setup"]).refused();

    let expected = "\
openrunic self-host install

  ok    Docker Engine        29.5.2
  ok    Docker Compose       docker compose (plugin)
  FAIL  Free disk space      10.0 GB available
        -> Free up space, or move the installation to a larger filesystem. Allow 10 GB for the images and the database, plus room for backups.
  ok    Compose file         ~/docker-compose.yml

Fix the failures above and run this again.
";
    assert_eq!(said, expected);
    assert!(!installation.folder.path().join(".env").exists());
    assert_eq!(installation.started(), [""; 0]);
}

#[test]
fn everything_that_is_missing_is_said_at_once() {
    let folder = Folder::new();
    folder.program(
        "docker",
        "echo 'Cannot connect to the Docker daemon' >&2; exit 1",
    );
    disk(&folder, "0");
    let expected = "\
Checking prerequisites

  FAIL  Docker Engine        not running, or the current user cannot reach it
        -> Install Docker Engine 24 or newer and start it. If it is running, add your user to the `docker` group and log in again.
  FAIL  Docker Compose       Docker Compose was not found.
        -> Install the Docker Compose plugin: `sudo apt install docker-compose-plugin`.
  FAIL  Free disk space      0.0 GB available
        -> Free up space, or move the installation to a larger filesystem. Allow 10 GB for the images and the database, plus room for backups.
  FAIL  Compose file         docker-compose.yml not found
        -> Run this from the directory the repository was cloned into.
";
    assert_eq!(
        folder
            .run_from("", "bin/openrunic-ops", &["doctor"])
            .refused(),
        expected
    );
    // To install into nothing is just as impossible.
    let said = folder
        .run_from("", "bin/openrunic-ops", &["setup"])
        .refused();
    assert!(
        said.ends_with("\nFix the failures above and run this again.\n"),
        "{said}"
    );
}

#[test]
fn a_machine_with_everything_passes() {
    // With the real `df`, asked about the disk this installation is on.
    let installation = Installation::new("");
    let ran = installation.run(&["doctor"]);
    let line = ran.out.lines().nth(4).unwrap_or_default();
    let (_, available) = line.split_once("Free disk space      ").unwrap();
    let available: f64 = available
        .strip_suffix(" GB available")
        .unwrap()
        .parse()
        .unwrap();
    assert!(available > 0.0);
    assert_eq!(ran.code, Some(i32::from(available < 10.0)), "{}", ran.out);

    disk(&installation.folder, "10485760");
    installation.folder.program("docker-compose", "");
    let installation = installation.docker("compose version", "exit 1");
    let expected = "\
Checking prerequisites

  ok    Docker Engine        29.5.2
  ok    Docker Compose       docker-compose (standalone)
  ok    Free disk space      10.0 GB available
  ok    Compose file         ~/docker-compose.yml
";
    assert_eq!(installation.run(&["doctor"]).succeeded(), expected);
}

#[test]
fn docker_has_to_be_at_least_version_24() {
    let versions = [
        ("24.0.0", true),
        ("100.1", true),
        ("v25.0.3+incompatible", true),
        ("23.9.99", false),
        ("5.24.0", false),
        ("dev", false),
    ];
    let mut installation = Installation::new("");
    disk(&installation.folder, "52428800");
    for (version, is_enough) in versions {
        let call = "version --format {{.Server.Version}}";
        installation = installation.docker(call, &format!("echo {version}"));
        let ran = installation.run(&["doctor"]);
        assert_eq!(ran.code, Some(i32::from(!is_enough)), "{}", ran.out);
        assert!(
            ran.out
                .contains(&format!("  Docker Engine        {version}\n")),
            "{}",
            ran.out
        );
    }
}

#[test]
fn an_installation_without_its_template_is_not_set_up() {
    let installation = Installation::new("");
    fs::remove_file(installation.folder.path().join(".env.example")).unwrap();
    disk(&installation.folder, "52428800");
    let error = installation.run(&["setup"]).stopped();
    assert_eq!(
        error,
        "~/.env.example: No such file or directory (os error 2)\n"
    );
}
