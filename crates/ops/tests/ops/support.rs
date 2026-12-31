use std::{
    env,
    fs::{self, File, Permissions},
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        LazyLock,
        atomic::{AtomicU32, Ordering},
    },
    thread,
};

use serde_json::json;
use sha2::{Digest, Sha256};

/// A practice that has seen two patients, one of them twice, and the record of its migrations.
pub const PRACTICE: &str = r#"
    CREATE TABLE "Patient" ("id" UUID PRIMARY KEY, "name" TEXT NOT NULL);
    CREATE TABLE "Appointment" ("id" INTEGER PRIMARY KEY, "patientId" UUID NOT NULL);
    CREATE TABLE "Encounter" ("id" INTEGER PRIMARY KEY, "patientId" UUID NOT NULL, "note" TEXT);
    CREATE TABLE "_prisma_migrations" ("migration_name" TEXT NOT NULL, "finished_at" TIMESTAMPTZ);
    INSERT INTO "Patient" VALUES
      ('0198f000-0000-7000-8000-000000000001', 'Testina Patientsson'),
      ('0198f000-0000-7000-8000-000000000002', 'Fabrica Example');
    INSERT INTO "Appointment" VALUES (1, '0198f000-0000-7000-8000-000000000001');
    INSERT INTO "Encounter" VALUES
      (1, '0198f000-0000-7000-8000-000000000001', 'First visit'),
      (2, '0198f000-0000-7000-8000-000000000002', 'First visit'),
      (3, '0198f000-0000-7000-8000-000000000002', 'Follow-up');
    INSERT INTO "_prisma_migrations" VALUES
      ('20260102000000_add', '2026-01-02T10:00:00Z'),
      ('20260101000000_init', '2026-01-01T10:00:00Z'),
      ('20260103000000_failed', NULL);
"#;

/// Where an installation has the migrations of its release.
pub const MIGRATIONS: &str = "crates/database/migrations";

/// What stands here for docker-compose.yml: the settings that it cannot do without, and one it can.
pub const COMPOSE: &str = "\
name: openrunic
user: ${OPENRUNIC_DB_APP_USER:?required}
secret: ${API_SECRET:?required}
setting: ${OTHER_SETTING:?required}
password: ${POSTGRES_PASSWORD:?required}
other: ${OPENRUNIC_DB_APP_PASSWORD:?required}
port: ${WEB_PORT:-3000}
";

/// What a release before 0.6.0 made a database with when nobody had said anything else.
pub const FORMER_WORD: &str = "openrunic-evaluation-only";

/// A folder for one test, gone when the test is done.
///
/// It is outside of the repository, because a command looks for the installation it belongs to above
/// itself, and must not find the one somebody is working on. There are blanks and a quote in its
/// name, so every test shows that no path ever goes through a shell.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new() -> Self {
        let path = env::temp_dir().join(name("somebody's openrunic "));
        fs::create_dir_all(&path).unwrap();
        // A link on the way there would make the same folder look like two.
        Self(path.canonicalize().unwrap())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Writes a file, and the folders it is in.
    pub fn write(&self, name: &str, contents: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        path
    }

    pub fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }

    /// The names of what is in one of its folders, sorted.
    pub fn list(&self, name: &str) -> Vec<String> {
        let entries = fs::read_dir(self.0.join(name)).unwrap();
        let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<_> = names.collect();
        names.sort();
        names
    }

    /// Who may read and write one of its files, as `600`.
    pub fn mode(&self, name: &str) -> String {
        let permissions = fs::metadata(self.0.join(name)).unwrap().permissions();
        format!("{:o}", permissions.mode() & 0o777)
    }

    pub fn set_mode(&self, name: &str, mode: u32) {
        fs::set_permissions(self.0.join(name), Permissions::from_mode(mode)).unwrap();
    }

    /// Writes a program into its `bin`.
    pub fn program(&self, name: &str, script: &str) {
        let place = self.0.join("bin").join(name);
        let script = format!("#!/bin/sh\nPATH=/usr/bin:/bin\n{script}\n");
        let text = self.write(&format!("bin/{name}.txt"), script);
        // Another process writes the program. Linux starts none that somebody has open for writing, and what this one
        // has open is also open in whatever another test starts at the same moment.
        let mut install = Command::new("install");
        let installed = install.args(["-m", "755"]).args([text, place]).status();
        assert!(installed.unwrap().success(), "{name}");
    }

    /// Puts the command at this place in the folder and runs it from another. It finds no programs
    /// but the ones in `bin`, so that no test can ever reach the real `docker`.
    pub fn run_from(&self, from: &str, command: &str, arguments: &[&str]) -> Ran {
        let built = Path::new(env!("CARGO_BIN_EXE_openrunic-ops"));
        let command = self.0.join(command);
        if !command.exists() {
            fs::create_dir_all(command.parent().unwrap()).unwrap();
            // The same file under another name, unless the two are on different disks. macOS counts another name
            // as a change of the file, and ends a program that is just starting when its file has changed. A copy
            // costs nothing there, because it shares what is in it with the first one.
            let is_linked = !cfg!(target_os = "macos") && fs::hard_link(built, &command).is_ok();
            if !is_linked {
                fs::copy(built, &command).unwrap();
            }
        }
        let mut command = Command::new(command);
        command.args(arguments).current_dir(self.0.join(from));
        command.env("PATH", self.0.join("bin")).stdin(Stdio::null());
        let output = command.output().unwrap();
        let read = |bytes: Vec<u8>| {
            let text = String::from_utf8(bytes).unwrap();
            steady(&text.replace(self.0.to_str().unwrap(), "~"))
        };
        Ran {
            code: output.status.code(),
            out: read(output.stdout),
            err: read(output.stderr),
        }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// How a command ended and what it said, with `~` for the folder of the test and `0.0s` for how long
/// something took.
#[derive(Debug, PartialEq)]
pub struct Ran {
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

impl Ran {
    /// What it said, when it did what it is for and had nothing to complain about.
    #[track_caller]
    pub fn succeeded(self) -> String {
        self.ended(0)
    }

    /// What it said, when it answered no.
    #[track_caller]
    pub fn refused(self) -> String {
        self.ended(1)
    }

    /// What it said, when it brought back what an earlier release had left.
    #[track_caller]
    pub fn earlier(self) -> String {
        self.ended(3)
    }

    /// What it said, when it brought back what a later release had left.
    #[track_caller]
    pub fn later(self) -> String {
        self.ended(4)
    }

    #[track_caller]
    fn ended(self, code: i32) -> String {
        assert_eq!(
            (self.code, self.err.as_str()),
            (Some(code), ""),
            "{}",
            self.out
        );
        self.out
    }

    /// The reason why it stopped.
    #[track_caller]
    pub fn stopped(self) -> String {
        assert_eq!(self.code, Some(1), "{}", self.out);
        self.err
    }
}

fn steady(text: &str) -> String {
    let word = |word: &str| {
        let time = word.trim_end().trim_end_matches('.');
        let number = time.strip_suffix('s').filter(|number| number.contains('.'));
        if number.is_some_and(|number| number.parse::<f64>().is_ok()) {
            word.replacen(time, "0.0s", 1)
        } else {
            word.to_owned()
        }
    };
    text.split_inclusive(char::is_whitespace)
        .map(word)
        .collect()
}

/// An installation for one test, with a `docker` of its own that does what the test needs.
pub struct Installation {
    pub folder: Folder,
    docker: Vec<(String, String)>,
}

impl Installation {
    pub fn new(environment: &str) -> Self {
        let folder = Folder::new();
        folder.write("docker-compose.yml", COMPOSE);
        // It has all that its template has, until a test says otherwise.
        folder.write(".env.example", environment);
        folder.write(".env", environment);
        let installation = Self {
            folder,
            docker: Vec::new(),
        };
        let df = Path::new("/bin/df").canonicalize().unwrap();
        installation
            .folder
            .write("bin/README", "What this test can run.\n");
        // A release without a migration, until a test gives it some.
        let lock = format!("{MIGRATIONS}/migration_lock.toml");
        installation
            .folder
            .write(&lock, "provider = \"postgresql\"\n");
        symlink(df, installation.folder.path().join("bin/df")).unwrap();
        installation
            .docker("*", "echo \"docker did not expect: $*\" >&2; exit 64")
            .docker("compose version", "echo v2")
            .docker("version --format {{.Server.Version}}", "echo 29.5.2")
            .docker("volume ls *", "")
            .docker("* up *", "echo containers are up")
            .docker("* build migrate", "echo image is built")
            .docker("* run *", "echo \"rights in $POSTGRES_DB\"")
    }

    /// An installation that uses this database, with docker compose's way to it. Its release has the migrations
    /// that the database has had, if any.
    pub fn with(database: &Database) -> Self {
        let name = &database.0;
        let environment = format!("POSTGRES_USER=postgres\nPOSTGRES_DB={name}\n");
        let installation = Self::new(&environment);
        let had =
            r#"SELECT "migration_name" FROM "_prisma_migrations" WHERE "finished_at" IS NOT NULL"#;
        let had = asking(name, had).output().unwrap().stdout;
        for name in String::from_utf8(had).unwrap().lines() {
            let path = format!("{MIGRATIONS}/{name}/migration.sql");
            installation.folder.write(&path, "");
        }
        installation.docker("* exec -T postgres *", &in_container())
    }

    /// What `docker` does when it is called like this. What was said last counts.
    pub fn docker(mut self, call: &str, action: &str) -> Self {
        self.docker
            .push((call.replace(' ', "\\ "), action.to_owned()));
        let cases = self.docker.iter().rev();
        let cases: String = cases
            .map(|(call, action)| format!("{call}) {action} ;;\n"))
            .collect();
        let script =
            format!("echo \"$*\" >> \"${{0%/*}}/../docker.log\"\ncase \"$*\" in\n{cases}esac");
        self.folder.program("docker", &script);
        self
    }

    /// Puts files of a backup with this name there, as the commands write them: `.dump`, a `.manifest.json` that fits
    /// it, and `.verified`.
    pub fn has_backup(&self, name: &str, endings: &[&str]) {
        let archive = format!("everything there was in {name}");
        let hash = Sha256::digest(&archive);
        let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
        let manifest = json!({
            "formatVersion": 1,
            "createdAt": "2026-08-13T12:15:00.000Z",
            "archive": format!("{name}.dump"),
            "archiveBytes": archive.len(),
            "archiveSha256": hash,
            "postgresVersion": "17.2",
            "database": "openrunic",
            "appliedMigrations": [],
            "rowCounts": { "Patient": 2 },
            "totalRows": 2,
            "samplePatientId": null,
            "sampleChartDigests": {},
            "objectStores": [],
        });
        for ending in endings {
            let contents = match *ending {
                ".dump" => archive.clone(),
                ".manifest.json" => manifest.to_string(),
                _ => String::new(),
            };
            self.folder
                .write(&format!("backups/{name}{ending}"), contents);
        }
    }

    /// Runs `openrunic-ops` from the folder of the installation.
    pub fn run(&self, arguments: &[&str]) -> Ran {
        self.folder.run_from("", "bin/openrunic-ops", arguments)
    }

    /// How `docker` was called since the last time this was asked, without the path of the compose
    /// file. Asking whether it is there is left out.
    pub fn calls(&self) -> Vec<String> {
        let log = self.folder.path().join("docker.log");
        let calls = fs::read_to_string(&log).unwrap_or_default();
        let _ = fs::remove_file(log);
        let file = format!("-f {}/docker-compose.yml ", self.folder.path().display());
        let calls = calls.lines().map(|call| call.replace(&file, ""));
        calls.filter(|call| call != "compose version").collect()
    }

    /// How images were built and containers started since the last time this was asked.
    pub fn started(&self) -> Vec<String> {
        let starts = |call: &String| {
            let ways = ["compose up", "compose build", "compose run"];
            ways.iter().any(|way| call.starts_with(way))
        };
        self.calls().into_iter().filter(starts).collect()
    }
}

/// What the `docker` of a test does to run a program of Postgres where the database for tests is.
pub fn in_container() -> String {
    let (docker, container) = &*SERVER;
    // The words before the program are: compose -f <file> exec -T postgres.
    format!("shift 6; exec {docker} exec -i {container} \"$@\"")
}

/// What `docker` does to ask something in a database, next to what a command asks there.
pub fn meanwhile(database: &Database, statement: &str) -> String {
    let psql = in_container().replace("shift 6; exec ", "");
    let statement = statement.replace('"', "\\\"");
    let asks = format!(
        "psql -U postgres -d {} -qc \"{statement}\" </dev/null >&2",
        database.0
    );
    psql.replace("\"$@\"", &asks)
}

/// A database for one test, gone when the test is done.
pub struct Database(pub String);

impl Database {
    pub fn new(tables: &str) -> Self {
        let name = name("openrunic_ops_");
        ask("postgres", &format!("CREATE DATABASE {name}"));
        let database = Self(name);
        database.ask(tables);
        database
    }

    /// Runs statements and answers with what they say, one row on a line.
    pub fn ask(&self, statements: &str) -> String {
        ask(&self.0, statements)
    }

    /// What a restore has left of the databases that had its name before.
    pub fn replaced(&self) -> Vec<String> {
        self.beside("replaced")
    }

    /// The databases that a restore has made beside it, by what they are for. Of a long name they have the
    /// beginning, which nobody else has either.
    pub fn beside(&self, what: &str) -> Vec<String> {
        let named = format!(
            "SELECT datname FROM pg_database WHERE starts_with(datname, '{:.38}_{what}_') ORDER BY 1",
            self.0
        );
        let names = ask("postgres", &named);
        names.lines().map(str::to_owned).collect()
    }

    /// An archive of it.
    pub fn dump(&self) -> Vec<u8> {
        let (docker, container) = &*SERVER;
        let mut command = Command::new(docker);
        command.args([
            "exec", container, "pg_dump", "-U", "postgres", "-Fc", &self.0,
        ]);
        command.output().unwrap().stdout
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        // A test that failed has said why. A second panic would end the whole program and hide it.
        if thread::panicking() {
            let _ = drop_database(&self.0).status();
        } else {
            self.replaced().iter().for_each(|old| forget(old));
            forget(&self.0);
        }
    }
}

/// Deletes a database of the server for tests.
pub fn forget(database: &str) {
    said(&mut drop_database(database));
}

fn drop_database(name: &str) -> Command {
    let statement = format!("DROP DATABASE IF EXISTS \"{name}\" WITH (FORCE)");
    asking("postgres", &statement)
}

/// Lets only one test at a time verify a backup, until this is dropped. It is always restored into the same
/// database, which is gone when the next one begins.
pub fn one_at_a_time() -> File {
    let lock = File::create(env::temp_dir().join("openrunic-ops-verify.lock")).unwrap();
    lock.lock().unwrap();
    forget("openrunic_verify");
    lock
}

/// Runs statements in a database of the server for tests, as its administrator.
pub fn ask(database: &str, statements: &str) -> String {
    said(&mut asking(database, statements))
}

fn asking(database: &str, statements: &str) -> Command {
    let (docker, container) = &*SERVER;
    let mut command = Command::new(docker);
    command.args(["exec", container, "psql", "-U", "postgres", "-d", database]);
    command.args(["-v", "ON_ERROR_STOP=1", "-qAtc", statements]);
    command
}

/// The address of a database on the server for tests, with patience for a computer that is busy.
pub fn address(database: &str) -> String {
    format!("{}/{database}?connect_timeout=60", server())
}

/// What is in front of the name of the database in `DATABASE_URL`.
fn server() -> String {
    let address = env::var("DATABASE_URL").expect(NEEDS);
    let (server, _) = address.rsplit_once('/').expect(NEEDS);
    server.to_owned()
}

const NEEDS: &str = "These tests need the Postgres of crates/database/README.md: in a container on \
                     this machine, and with its address in DATABASE_URL";

/// Where `docker` is, and the container behind the port in `DATABASE_URL`. The commands run the
/// programs of Postgres in its container, so an address alone is not enough for them.
static SERVER: LazyLock<(String, String)> = LazyLock::new(|| {
    let docker = said(Command::new("sh").args(["-c", "command -v docker"]));
    let server = server();
    let (_, port) = server.rsplit_once(':').expect(NEEDS);
    let publishes = format!("publish={port}");
    let names = ["ps", "--filter", &publishes, "--format", "{{.Names}}"];
    let container = said(Command::new(&docker).args(names));
    assert!(!container.is_empty(), "{NEEDS}");
    (docker, container)
});

/// What a program says, which must work.
fn said(command: &mut Command) -> String {
    let output = command.output().unwrap();
    let complaint = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{complaint}");
    String::from_utf8(output.stdout)
        .unwrap()
        .trim_end()
        .to_owned()
}

/// A name nobody else has, not even the same tests when they are run twice at once.
fn name(start: &str) -> String {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    format!("{start}{}_{count}", std::process::id())
}
