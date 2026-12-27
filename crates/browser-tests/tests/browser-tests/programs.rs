//! Starting a browser, and leaving none behind.

use crate::support::{folder, without_browser};
use openrunic_browser_tests::{Browser, Situation};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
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
        wait_until("have nothing of it running", || running(&ours).is_empty());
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

    // It answers, and not as a browser does.
    let babbler = folder("babbler").join("browser");
    fs::write(&babbler, "#!/bin/sh\nprintf 'hello\\0' >&4\ncat <&3\n").unwrap();
    fs::set_permissions(&babbler, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        start(&babbler.to_string_lossy()),
        "could not run: the browser went away, and it printed nothing"
    );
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
fn a_run_that_is_killed_leaves_no_browser() {
    without_browser(|| {
        // A gallery that takes a call and says nothing, so that the run is still waiting for it.
        let gallery = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", gallery.local_addr().unwrap());
        let mut run = Command::new(env!("CARGO_BIN_EXE_openrunic-browser-tests"))
            .arg("components")
            .env("OPENRUNIC_E2E_GALLERY_URL", address)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let browser = format!("openrunic-browser-{}-", run.id());
        let (_call, _) = gallery.accept().unwrap();
        assert!(!running(&browser).is_empty());
        run.kill().unwrap();
        run.wait().unwrap();
        wait_until("have no browser left", || running(&browser).is_empty());
    });
}
