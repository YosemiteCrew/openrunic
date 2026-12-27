//! Starting a browser and a server, and leaving neither behind.

use crate::support::{folder, without_browser};
use openrunic_browser_tests::{Browser, Failure, Server, Situation, StandIn, Start, answers};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use std::{env, fs, process};

/// The command line of every program that has these words in it.
fn running(words: &str) -> Vec<String> {
    let arguments = ["-A", "-ww", "-o", "command="];
    let all = Command::new("ps").args(arguments).output().unwrap();
    let all = String::from_utf8_lossy(&all.stdout).into_owned();
    let all = all.lines().filter(|line| line.contains(words));
    all.map(str::to_owned).collect()
}

#[test]
fn nothing_is_left_of_a_browser() {
    without_browser(|| {
        let ours = format!("openrunic-browser-{}-", process::id());
        let mut browser = Browser::start(&Browser::installed().unwrap(), &[]).unwrap();
        drop(browser.open(&Situation::default()).unwrap());
        assert!(browser.name().contains("Chrome/"), "{}", browser.name());
        assert!(running(&ours).len() > 1, "it has several processes");
        drop(browser);
        assert_eq!(running(&ours), Vec::<String>::new());
        let left = fs::read_dir(env::temp_dir()).unwrap().flatten();
        let left = left.filter(|entry| entry.file_name().to_string_lossy().starts_with(&ours));
        assert_eq!(left.count(), 0);
    });
}

#[test]
fn a_program_that_is_no_browser_is_said_to_be_gone() {
    let start = |program: &str| match Browser::start(Path::new(program), &[]) {
        Ok(_) => panic!("{program} is no browser"),
        Err(failure) => failure.to_string(),
    };
    assert_eq!(
        start("/usr/bin/true"),
        "could not run: the browser went away, and it printed nothing"
    );
    let missing = start("/no/such/browser");
    assert!(
        missing.starts_with("could not run: the browser went away, and the last it printed was\n")
            && missing.contains("/no/such/browser"),
        "{missing}"
    );
}

/// An address on this computer where nobody answers.
fn free() -> SocketAddr {
    let anywhere = TcpListener::bind("127.0.0.1:0").unwrap();
    anywhere.local_addr().unwrap()
}

/// How a server is started that is no more than this line of shell.
fn server(line: &str, at: SocketAddr) -> Start {
    Start {
        name: "the app".to_owned(),
        program: "/bin/sh".to_owned(),
        arguments: ["-c", line].map(str::to_owned).into(),
        folder: env::temp_dir(),
        settings: vec![("GREETING".to_owned(), "hello".to_owned())],
        address: format!("http://{at}"),
        patience: Duration::from_secs(10),
    }
}

/// Answers there after a moment, as a server does that has to get ready first.
fn answer_in_a_moment(at: SocketAddr) -> JoinHandle<()> {
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        let (mut caller, _) = TcpListener::bind(at).unwrap().accept().unwrap();
        // A caller who is still talking when the line is cut hears nothing. An empty line is the end.
        let asked = BufReader::new(&caller).lines().map(Result::unwrap);
        assert!(asked.take_while(|line| !line.is_empty()).count() > 0);
        caller.write_all(b"HTTP/1.1 503 Busy\r\n\r\n").unwrap();
    })
}

/// What a server failed to start with.
fn why(start: &Start) -> String {
    match Server::start(start) {
        Err(Failure::CouldNotRun(why)) => why,
        Err(other) => panic!("a test could not run, and that is no finding: {other}"),
        Ok(_) => panic!("it started"),
    }
}

#[test]
fn a_server_is_waited_for_and_ends_with_everything_it_started() {
    let at = free();
    let answering = answer_in_a_moment(at);
    let start = Start {
        folder: folder("server"),
        ..server("echo $GREETING; pwd; sleep 61.75 & sleep 62.25", at)
    };
    let running_server = Server::start(&start).unwrap();
    answering.join().unwrap();
    let said = running_server.said();
    assert!(said.starts_with("hello\n"), "{said}");
    assert!(said.ends_with("/server"), "{said}");
    for sleeper in ["sleep 61.75", "sleep 62.25"] {
        assert!(running(sleeper).iter().any(|line| line == sleeper));
    }
    drop(running_server);
    for sleeper in ["sleep 61.75", "sleep 62.25"] {
        assert_eq!(running(sleeper), Vec::<String>::new());
    }
}

#[test]
fn a_server_that_does_not_come_is_a_reason_and_not_a_finding() {
    let at = free();
    assert_eq!(
        why(&server("echo no database >&2; exit 3", at)),
        format!(
            "the app ended before it answered at http://{at}, and the last it printed was\nno database"
        )
    );
    let hurried = Start {
        patience: Duration::from_millis(300),
        ..server("sleep 63.5", at)
    };
    assert_eq!(
        why(&hurried),
        format!("the app did not answer at http://{at} within 300ms, and it printed nothing")
    );
    assert_eq!(running("sleep 63.5"), Vec::<String>::new());
    let nowhere = Start {
        folder: "/no/such/folder".into(),
        ..server("sleep 64", at)
    };
    assert!(why(&nowhere).starts_with("the app did not start: "));
}

/// The tests would look at whatever that is, and say what they found about this one.
#[test]
fn a_server_is_not_started_where_something_answers_already() {
    let somebody = StandIn::start(|_| openrunic_browser_tests::Answer::html("x")).unwrap();
    let address = somebody.address();
    assert!(answers(&address));
    let at = address.trim_start_matches("http://").parse().unwrap();
    assert_eq!(
        why(&server("sleep 65", at)),
        format!("something answers at {address} already, where the app was to start")
    );
    drop(somebody);
    assert!(!answers(&address));
}

/// Waits until this is so.
fn wait_until(what: &str, is_so: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(60);
    while !is_so() {
        assert!(Instant::now() < until, "waited too long to {what}");
        thread::sleep(Duration::from_millis(100));
    }
}

/// Killed, and not asked to stop, so nothing that the program would do on its way out can help.
#[test]
fn a_run_that_is_killed_leaves_neither_a_browser_nor_an_app() {
    without_browser(|| {
        // An app that never answers, so that the run is still waiting for it.
        let tools = folder("killed");
        let app = tools.join("pnpm");
        fs::write(&app, "#!/bin/sh\nwhile :; do sleep 1; done\n").unwrap();
        fs::set_permissions(&app, fs::Permissions::from_mode(0o755)).unwrap();
        let mut run = Command::new(env!("CARGO_BIN_EXE_openrunic-browser-tests"))
            .arg("required-routes")
            .env_remove("OPENRUNIC_E2E_BASE_URL")
            .env("OPENRUNIC_E2E_FOLDER", &tools)
            .env("OPENRUNIC_E2E_PORT", free().port().to_string())
            .env("PATH", format!("{}:/bin:/usr/bin", tools.display()))
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let app = app.display().to_string();
        let browser = format!("openrunic-browser-{}-", run.id());
        wait_until("have both running", || {
            !running(&app).is_empty() && !running(&browser).is_empty()
        });
        run.kill().unwrap();
        run.wait().unwrap();
        wait_until("have neither running", || {
            running(&app).is_empty() && running(&browser).is_empty()
        });
    });
}
