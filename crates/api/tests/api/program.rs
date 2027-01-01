//! The program itself, as whoever runs it sees it.

use std::{
    collections::BTreeMap,
    env,
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream},
    process::{Child, Command, Stdio},
    thread::{self, sleep},
    time::{Duration, Instant},
};

use openrunic_api_core::DEMO_STAFF;
use openrunic_database::{
    Database,
    demo::PRACTICE,
    testing::{APPLICATION, address, discard, empty},
};
use serde_json::Value;
use socket2::{Domain, Socket, Type};
use tokio::{io::copy_bidirectional, task::JoinSet};
use tokio_postgres::{NoTls, SimpleQueryMessage::Row};
use url::Url;
use uuid::Uuid;

/// How long to wait for something on a computer that has a lot to do.
const PATIENCE: Duration = Duration::from_secs(60);

/// A place that nobody listens at.
fn free_port() -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.local_addr().unwrap().port()
}

/// The program with these settings, and with none that happen to be there.
fn program(settings: &[(&str, &str)]) -> Command {
    let mut program = Command::new(env!("CARGO_BIN_EXE_openrunic-api"));
    for (name, _) in env::vars_os() {
        let known = name.to_string_lossy();
        if ["DATABASE_URL", "OIDC_", "OPENRUNIC_", "PORT"]
            .iter()
            .any(|ours| known.starts_with(ours))
        {
            program.env_remove(name);
        }
    }
    program.envs(settings.iter().copied());
    program
}

/// The program while it runs. It does not outlive the test that has started it.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Running {
    fn start(program: &mut Command) -> Self {
        let program = program.stdout(Stdio::piped()).stderr(Stdio::piped());
        Self(program.spawn().unwrap())
    }

    /// Stops it as a container is stopped.
    fn stop(&self) {
        self.hears("-TERM");
    }

    fn hears(&self, signal: &str) {
        let process = self.0.id().to_string();
        let told = Command::new("kill").args([signal, &process]).status();
        assert!(told.unwrap().success());
    }

    /// Waits until it listens there. When it does not, this says how it ended and what it said.
    fn listens_at(mut self, port: u16) -> Self {
        let begun = Instant::now();
        while TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err() {
            if self.0.try_wait().unwrap().is_some() || begun.elapsed() > PATIENCE {
                self.0.kill().unwrap();
                panic!("it does not listen: {:?}", self.ended());
            }
            sleep(Duration::from_millis(50));
        }
        self
    }

    /// Waits for the end. Then it says how it ended, and what there was on its two outputs.
    fn ended(mut self) -> (Option<i32>, String, String) {
        let begun = Instant::now();
        let status = loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                break status;
            }
            assert!(begun.elapsed() < PATIENCE, "it does not end");
            sleep(Duration::from_millis(20));
        };
        let (said, complained) = (self.0.stdout.take(), self.0.stderr.take());
        (status.code(), all_of(said), all_of(complained))
    }
}

/// Everything that there was on an output, when somebody listened to it.
fn all_of(output: Option<impl Read>) -> String {
    let mut said = String::new();
    if let Some(mut output) = output {
        output.read_to_string(&mut said).unwrap();
    }
    said
}

/// A server with these settings, at a place of its own.
fn server(settings: &[(&str, &str)]) -> (Running, u16) {
    let port = free_port();
    let running = Running::start(program(settings).env("PORT", port.to_string()));
    (running.listens_at(port), port)
}

/// Asks the server something, without waiting for the answer.
fn ask(port: u16, line: &str, headers: &str, body: &str) -> TcpStream {
    let mut server = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    server.set_read_timeout(Some(PATIENCE)).unwrap();
    let length = body.len();
    write!(
        server,
        "{line} HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n{headers}\r\n\
         content-type: application/json\r\ncontent-length: {length}\r\n\r\n{body}"
    )
    .unwrap();
    server
}

/// The head and the body of an answer.
fn answered(mut server: TcpStream) -> (String, String) {
    let mut answer = String::new();
    server.read_to_string(&mut answer).unwrap();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    (head.to_ascii_lowercase(), body.to_owned())
}

/// How a clinician of the demo practice says who they are.
fn a_clinician() -> String {
    let clinician = DEMO_STAFF.iter().find(|person| person.role == "clinician");
    format!("authorization: Bearer {}", clinician.unwrap().token)
}

/// The demo practice in a database of its own, as an installation has it. It gives the address of the owner and
/// that of the program.
async fn installed() -> (String, String) {
    let owner = empty().await.unwrap();
    let database = Database::at(&owner).unwrap();
    database.migrate(APPLICATION).await.unwrap();
    database.seed().await.unwrap();
    let shared = address(APPLICATION).await.unwrap();
    let name = owner.rsplit('/').next().unwrap();
    let ours = format!("{}/{name}", shared.rsplit_once('/').unwrap().0);
    (owner, ours)
}

/// What a program that does not start says about it.
fn refused(settings: &[(&str, &str)], arguments: &[&str]) -> String {
    let (code, said, complained) = Running::start(program(settings).args(arguments)).ended();
    assert_eq!((code, said.as_str()), (Some(1), ""));
    complained
}

const PROVIDER: [(&str, &str); 3] = [
    ("OIDC_ISSUER", "https://sign-in.example.org"),
    ("OIDC_AUDIENCE", "openrunic"),
    ("OIDC_JWKS_URI", "https://sign-in.example.org/keys"),
];

#[tokio::test]
async fn it_says_at_the_start_where_it_listens_and_who_can_sign_in() {
    let database = address(APPLICATION).await.unwrap();
    let database = ("DATABASE_URL", database.as_str());

    let (demo, port) = server(&[database, ("OPENRUNIC_AUTH_MODE", "demo-tokens")]);
    demo.stop();
    let (code, said, warned) = demo.ended();
    assert_eq!(code, Some(0));
    // The warning is where whoever looks for what went wrong finds it, and not between the requests.
    assert!(
        warned.contains("This deployment has NO authentication."),
        "{warned}"
    );
    assert!(!said.contains("authentication"), "{said}");
    assert!(
        said.contains(&format!("openrunic-api listening on port {port}\n")),
        "{said}"
    );
    assert!(
        said.contains("openrunic-api received SIGTERM, shutting down\n"),
        "{said}"
    );

    let mut settings = vec![database];
    settings.extend(PROVIDER);
    let (with_a_provider, _) = server(&settings);
    with_a_provider.stop();
    let named = "  openrunic-api: bearer tokens are verified against https://sign-in.example.org\n";
    assert_eq!(with_a_provider.ended().2, named);

    let (somebody_works_on_it, _) = server(&[database, ("OPENRUNIC_ENV", "development")]);
    // Ctrl and C.
    somebody_works_on_it.hears("-INT");
    let (code, said, warned) = somebody_works_on_it.ended();
    assert_eq!((code, warned.as_str()), (Some(0), ""));
    assert!(
        said.contains("openrunic-api received SIGINT, shutting down\n"),
        "{said}"
    );
}

#[tokio::test]
async fn whoever_is_being_served_when_it_is_told_to_stop_still_gets_an_answer() {
    let (owner, ours) = installed().await;
    let settings = [
        ("DATABASE_URL", ours.as_str()),
        ("OPENRUNIC_ENV", "development"),
    ];
    let (mut running, port) = server(&settings);

    // Somebody else is busy with the patient, so the change has to wait for them.
    let (somebody_else, connection) = tokio_postgres::connect(&owner, NoTls).await.unwrap();
    tokio::spawn(connection);
    let busy = format!(
        "BEGIN; SET LOCAL openrunic.tenant_id = '{PRACTICE}';
         SELECT id FROM \"Patient\" WHERE mrn = 'OR-100482' FOR UPDATE"
    );
    let patient = somebody_else.simple_query(&busy).await.unwrap();
    let patient = patient.iter().find_map(|answer| match answer {
        Row(row) => row.get(0),
        _ => None,
    });
    let line = format!("PATCH /bff/v0/patients/{}", patient.unwrap());
    let waits = ask(port, &line, &a_clinician(), r#"{"preferredName":"Tess"}"#);
    tokio::time::sleep(Duration::from_millis(300)).await;

    running.stop();
    let mut said = BufReader::new(running.0.stdout.as_mut().unwrap()).lines();
    assert!(said.any(|line| line.unwrap().contains("received SIGTERM")));
    somebody_else.simple_query("COMMIT").await.unwrap();

    let (head, body) = answered(waits);
    assert!(
        head.starts_with("http/1.1 200 ") && body.contains("Tess"),
        "{head} {body}"
    );
    assert_eq!(running.ended().0, Some(0));
    discard(&owner).await.unwrap();
}

/// In a container a signal is lost when nobody listens for it, and whoever stops one that has only just begun waits
/// until it is ended by force.
#[cfg(unix)]
#[tokio::test]
async fn whoever_stops_it_before_it_is_ready_is_heard_too() {
    use std::os::{fd::OwnedFd, unix::net::UnixStream};
    let database = address(APPLICATION).await.unwrap();
    let port = free_port();
    // Nobody reads what it says and there is no room for more, so it gets no further than to the line that says where it
    // listens.
    let (mut output, mut full) = UnixStream::pair().unwrap();
    full.set_nonblocking(true).unwrap();
    while full.write(b"\n").is_ok() {}
    full.set_nonblocking(false).unwrap();
    let settings = [
        ("DATABASE_URL", database.as_str()),
        ("OPENRUNIC_ENV", "development"),
        ("PORT", &port.to_string()),
    ];
    let mut program = program(&settings);
    let running = Running(program.stdout(OwnedFd::from(full)).spawn().unwrap());
    // Otherwise there is no end to what it says.
    drop(program);
    let mut running = running.listens_at(port);
    running.stop();

    let mut said = String::new();
    output.read_to_string(&mut said).unwrap();
    let said = said.trim_start();
    assert_eq!(running.0.wait().unwrap().code(), Some(0), "{said}");
    assert!(
        said.ends_with("openrunic-api received SIGTERM, shutting down\n"),
        "{said}"
    );
}

/// Nobody has to wait for an appointment because the assistant is set up wrongly, and whoever runs it learns what is
/// wrong with it.
#[tokio::test]
async fn it_does_without_an_assistant_that_is_set_up_wrongly_and_says_why() {
    let database = address(APPLICATION).await.unwrap();
    let (running, port) = server(&[
        ("DATABASE_URL", &database),
        ("OPENRUNIC_ENV", "development"),
        ("OPENRUNIC_AGENT_BASE_URL", "http://127.0.0.1:1/v1"),
        ("OPENRUNIC_AGENT_MODEL", "a-local-model"),
        ("OPENRUNIC_AGENT_DAILY_BUDGET_CENTS", "plenty"),
    ]);
    let (head, _) = answered(ask(port, "GET /readyz", "", ""));
    assert!(head.starts_with("http/1.1 200"), "{head}");
    running.stop();
    let (code, said, _) = running.ended();
    assert_eq!(code, Some(0));
    let why = "openrunic agent subsystem disabled: OPENRUNIC_AGENT_DAILY_BUDGET_CENTS must be a whole number of \
        cents.\n";
    assert!(said.contains(why), "{said}");
    assert!(!said.contains("plenty"), "{said}");
}

/// Passes on what is said to the database and what it says, until it is told to stop.
async fn the_way_to(database: String, listener: TcpListener) {
    listener.set_nonblocking(true).unwrap();
    let listener = tokio::net::TcpListener::from_std(listener).unwrap();
    let mut open = JoinSet::new();
    loop {
        let (mut near, _) = listener.accept().await.unwrap();
        let mut far = tokio::net::TcpStream::connect(&database).await.unwrap();
        open.spawn(async move { copy_bidirectional(&mut near, &mut far).await });
    }
}

/// Nobody has to start it again after the database was.
#[tokio::test(flavor = "multi_thread")]
async fn it_works_again_as_soon_as_its_database_is_back() {
    let (owner, ours) = installed().await;
    let mut ours = Url::parse(&ours).unwrap();
    let database = format!(
        "{}:{}",
        ours.host_str().unwrap(),
        ours.port().unwrap_or(5432)
    );
    let place = (Ipv4Addr::LOCALHOST, free_port());
    ours.set_host(Some("127.0.0.1")).unwrap();
    ours.set_port(Some(place.1)).unwrap();
    let there = || {
        let listener = TcpListener::bind(place).unwrap();
        tokio::spawn(the_way_to(database.clone(), listener))
    };
    let status = |port, line: &str| {
        let (head, _) = answered(ask(port, line, &a_clinician(), ""));
        head.split(' ').nth(1).unwrap().to_owned()
    };
    let asked = |port| {
        ["GET /bff/v0/patients", "GET /readyz", "GET /healthz"].map(|line| status(port, line))
    };

    let way = there();
    let (_running, port) = server(&[
        ("DATABASE_URL", ours.as_str()),
        ("OPENRUNIC_ENV", "development"),
    ]);
    assert_eq!(asked(port), ["200", "200", "200"]);
    way.abort();
    assert!(way.await.unwrap_err().is_cancelled());
    assert_eq!(asked(port), ["500", "503", "200"]);
    let _way = there();
    assert_eq!(asked(port), ["200", "200", "200"]);
    discard(&owner).await.unwrap();
}

/// When a partner complains, or a room was opened that nobody knows of, the number in the line of the call leads to
/// the request, and that one to the entry in the trail.
#[tokio::test]
async fn whoever_runs_it_sees_which_request_has_called_a_partner_and_what_came_of_it() {
    let (owner, ours) = installed().await;
    let settings = [
        ("DATABASE_URL", ours.as_str()),
        ("OPENRUNIC_ENV", "development"),
    ];
    let (running, port) = server(&settings);
    let first = |of: &str| {
        let (_, list) = answered(ask(port, &format!("GET /bff/v0{of}"), &a_clinician(), ""));
        let list: Value = serde_json::from_str(&list).unwrap();
        list["data"][0]["id"].as_str().unwrap().to_owned()
    };
    let (visit, chosen) = (first("/appointments"), first("/medications/prescriptions"));
    let (practice, connection) = tokio_postgres::connect(&owner, NoTls).await.unwrap();
    tokio::spawn(connection);
    let theirs = format!("SET openrunic.tenant_id = '{PRACTICE}'");
    practice.batch_execute(&theirs).await.unwrap();
    let references = async || -> BTreeMap<String, Option<String>> {
        let all = "SELECT id::text, \"erxRef\" FROM \"MedicationRequest\"";
        let all = practice.query(all, &[]).await.unwrap();
        all.iter().map(|row| (row.get(0), row.get(1))).collect()
    };
    let mut expected = references().await;
    assert!(expected.len() > 1, "there is nothing beside it");
    // The demo network has everything in its memory, so it knows nothing of what was sent before it was started.
    let mark =
        "UPDATE \"MedicationRequest\" SET \"erxRef\" = 'sent-before' WHERE id = $1::text::uuid";
    assert_eq!(practice.execute(mark, &[&chosen]).await.unwrap(), 1);
    expected.insert(chosen.clone(), Some("sent-before".to_owned()));

    let asked = [
        (
            format!("POST /bff/v0/appointments/{visit}/telehealth"),
            "201",
            "video.createVisitRoom mock-video success ",
        ),
        (
            format!("POST /bff/v0/medications/prescriptions/{chosen}/transmit"),
            "502",
            "erx.getTransmissionStatus mock-erx rejected ",
        ),
    ];
    let heads = asked.each_ref().map(|(line, status, _)| {
        let (head, _) = answered(ask(port, line, &a_clinician(), "{}"));
        assert!(head.starts_with(&format!("http/1.1 {status} ")), "{head}");
        head
    });
    running.stop();
    let (_, said, _) = running.ended();

    let of = |start: &str| said.lines().find(|line| line.starts_with(start)).unwrap();
    let number = |line: &str| line.rsplit(' ').next().unwrap().to_owned();
    for ((line, _, call), head) in asked.iter().zip(heads) {
        let request = number(of(line));
        assert!(head.contains(&format!("x-request-id: {request}")), "{head}");
        assert_eq!(request, number(of(call)));
    }
    // The one that was asked about keeps its number, and nobody has touched the others.
    assert_eq!(references().await, expected);
    discard(&owner).await.unwrap();
}

/// What is set up for other programs and for the pages, asked for from outside.
#[tokio::test]
async fn what_it_is_set_to_reaches_whoever_asks() {
    let database = address(APPLICATION).await.unwrap();
    let mut settings = vec![
        ("DATABASE_URL", database.as_str()),
        ("OPENRUNIC_ALLOWED_ORIGINS", "https://emr.example.org"),
        (
            "OIDC_AUTHORIZATION_ENDPOINT",
            "https://sign-in.example.org/authorize",
        ),
        ("OIDC_TOKEN_ENDPOINT", "https://sign-in.example.org/token"),
    ];
    settings.extend(PROVIDER);
    let (_running, port) = server(&settings);
    let about = "GET /fhir/.well-known/smart-configuration";
    let (head, said) = answered(ask(port, about, "origin: https://emr.example.org", ""));
    assert!(
        head.contains("access-control-allow-origin: https://emr.example.org"),
        "{head}"
    );
    let said: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(
        said["authorization_endpoint"],
        "https://sign-in.example.org/authorize"
    );
    assert_eq!(said["token_endpoint"], "https://sign-in.example.org/token");
    let (head, _) = answered(ask(
        port,
        about,
        "origin: https://elsewhere.example.org",
        "",
    ));
    assert!(!head.contains("access-control-allow-origin"), "{head}");
    // The demo tokens are nobody's once there is a provider.
    let (head, _) = answered(ask(port, "GET /bff/v0/me", &a_clinician(), ""));
    assert!(head.starts_with("http/1.1 401 "), "{head}");
}

#[tokio::test]
async fn a_container_can_ask_whether_it_is_well() {
    let is_well = |port: u16| {
        let port = port.to_string();
        let asked = Running::start(program(&[("PORT", &port)]).arg("health"));
        let (code, _, complained) = asked.ended();
        (code, complained)
    };
    let database = address(APPLICATION).await.unwrap();
    let (_running, port) = server(&[
        ("DATABASE_URL", &database),
        ("OPENRUNIC_ENV", "development"),
    ]);
    assert_eq!(is_well(port), (Some(0), String::new()));

    // It runs, and has nobody to ask about anything.
    let nowhere = format!("postgres://{APPLICATION}@127.0.0.1:1/openrunic");
    let (_running, port) = server(&[("DATABASE_URL", &nowhere), ("OPENRUNIC_ENV", "development")]);
    let complaint = "openrunic-api: the server answers with HTTP/1.1 503\n".to_owned();
    assert_eq!(is_well(port), (Some(1), complaint));

    // No test that runs beside this one is ever given this port.
    assert_eq!(is_well(1).0, Some(1));

    let mute = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = mute.local_addr().unwrap().port();
    // It listens to the question and says goodbye.
    let hangs_up = thread::spawn(move || _ = mute.accept().unwrap().0.read(&mut [0; 512]).unwrap());
    assert_eq!(is_well(port).0, Some(1));
    hangs_up.join().unwrap();
}

#[tokio::test]
async fn it_does_not_start_when_something_is_wrong() {
    let unspoken = Uuid::now_v7().simple().to_string();
    let elsewhere = format!("mysql://somebody:{unspoken}@db/x");
    let settings = [("DATABASE_URL", elsewhere.as_str()), ("PORT", "many")];
    let said = refused(&settings, &[]);
    for name in ["DATABASE_URL", "PORT", "OPENRUNIC_AUTH_MODE"] {
        assert!(said.contains(name), "{said}");
    }
    assert!(!said.contains(&unspoken));

    // What stands behind the address is said with all the rest, and under the name of the variable.
    let insecure = [
        ("DATABASE_URL", "postgres://db/openrunic?sslmode=perhaps"),
        ("OPENRUNIC_ENV", "development"),
        ("PORT", "many"),
    ];
    let said = refused(&insecure, &[]);
    assert!(said.contains("restart: PORT, DATABASE_URL"), "{said}");
    assert!(
        said.contains("DATABASE_URL has an sslmode that is not known"),
        "{said}"
    );

    let said = refused(&[], &["start"]);
    assert_eq!(
        said,
        "openrunic-api: The only argument there is is `health`.\n"
    );

    let database = address(APPLICATION).await.unwrap();
    // Only one of the two kinds of address, where there are two. The program could listen on the other one then, and
    // would get only some of the requests.
    let taken = Socket::new(Domain::IPV6, Type::STREAM, None).and_then(|taken| {
        taken.set_only_v6(true)?;
        taken.bind(&SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)).into())?;
        taken.listen(1)?;
        Ok(TcpListener::from(taken))
    });
    let taken = taken
        .or_else(|_| TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)))
        .unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    let settings = [
        ("DATABASE_URL", database.as_str()),
        ("OPENRUNIC_ENV", "development"),
        ("PORT", &port),
    ];
    assert!(refused(&settings, &[]).starts_with("openrunic-api: "));
}

/// A computer lets a program have only so many files and connections at a time.
#[test]
fn it_says_why_it_does_not_start_when_the_computer_has_no_room_for_it() {
    let port = free_port().to_string();
    let settings = [
        ("DATABASE_URL", "postgres://nobody@127.0.0.1:1/openrunic"),
        ("OPENRUNIC_ENV", "development"),
        ("PORT", &port),
    ];
    for files in 4.. {
        let program = program(&settings);
        let mut limited = Command::new("sh");
        limited.args(["-c", "ulimit -n $0 && exec \"$@\"", &files.to_string()]);
        limited.arg(program.get_program());
        for (name, value) in program.get_envs() {
            match value {
                Some(value) => limited.env(name, value),
                None => limited.env_remove(name),
            };
        }
        let mut running = Running::start(&mut limited);
        let mut first = String::new();
        let said = running.0.stdout.as_mut().unwrap();
        BufReader::new(said).read_line(&mut first).unwrap();
        if !first.is_empty() {
            assert!(files > 4, "{first}");
            return;
        }
        let (code, _, complained) = running.ended();
        assert_eq!(code, Some(1), "{complained}");
        assert!(complained.starts_with("openrunic-api: "), "{complained}");
    }
}
