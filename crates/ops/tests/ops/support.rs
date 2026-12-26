use std::{
    env, fs,
    fs::Permissions,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        LazyLock,
        atomic::{AtomicU32, Ordering},
    },
    thread,
};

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
pub const MIGRATIONS: &str = "packages/database/prisma/migrations";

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
        let name = format!("bin/{name}");
        self.write(&name, format!("#!/bin/sh\nPATH=/usr/bin:/bin\n{script}\n"));
        self.set_mode(&name, 0o755);
    }

    /// Puts the command at this place in the folder and runs it from another. It finds no programs
    /// but the ones in `bin`, so that no test can ever reach the real `docker`.
    pub fn run_from(&self, from: &str, command: &str, arguments: &[&str]) -> Ran {
        let built = Path::new(env!("CARGO_BIN_EXE_openrunic-ops"));
        let command = self.0.join(command);
        if !command.exists() {
            fs::create_dir_all(command.parent().unwrap()).unwrap();
            // The same file under another name, unless the two are on different disks.
            let linked = fs::hard_link(built, &command);
            let copy = |_| fs::copy(built, &command).map(drop);
            linked.or_else(copy).unwrap();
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
        assert_eq!(
            (self.code, self.err.as_str()),
            (Some(0), ""),
            "{}",
            self.out
        );
        self.out
    }

    /// What it said, when it answered no.
    #[track_caller]
    pub fn refused(self) -> String {
        assert_eq!(
            (self.code, self.err.as_str()),
            (Some(1), ""),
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
        folder.write(
            "docker-compose.yml",
            "name: openrunic # OPENRUNIC_DB_APP_USER\n",
        );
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
            .docker("* up *", "echo containers are up")
    }

    /// An installation that uses this database, with docker compose's way to it.
    pub fn with(database: &Database) -> Self {
        let name = &database.0;
        let environment = format!("POSTGRES_USER=postgres\nPOSTGRES_DB={name}\n");
        Self::new(&environment).docker("* exec -T postgres *", &in_container())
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

    /// How containers were started since the last time this was asked.
    pub fn started(&self) -> Vec<String> {
        let starts = |call: &String| call.starts_with("compose up");
        self.calls().into_iter().filter(starts).collect()
    }
}

/// What the `docker` of a test does to run a program of Postgres where the database for tests is.
pub fn in_container() -> String {
    let (docker, container) = &*SERVER;
    // The words before the program are: compose -f <file> exec -T postgres.
    format!("shift 6; exec {docker} exec -i {container} \"$@\"")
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
        let statement = format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.0);
        let mut command = asking("postgres", &statement);
        if thread::panicking() {
            // The test has said why it failed. A second panic would end the whole program and hide it.
            let _ = command.status();
        } else {
            said(&mut command);
        }
    }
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
