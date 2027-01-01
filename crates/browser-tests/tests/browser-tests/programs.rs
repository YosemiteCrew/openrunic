//! Starting a browser, and leaving none behind.

use crate::support::without_browser;
use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use openrunic_browser_tests::{Answer, Browser, Situation, StandIn};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};
use std::{env, fs, process};

/// What there is of the browsers of a run: every program that was started for one, with its group, and their folders.
fn left_of(run: u32) -> Vec<String> {
    let arguments = ["-A", "-ww", "-o", "pgid=,command="];
    let programs = Command::new("ps").args(arguments).output().unwrap();
    let programs = String::from_utf8_lossy(&programs.stdout).into_owned();
    let folders = fs::read_dir(env::temp_dir()).unwrap().flatten();
    let folders = folders.map(|entry| entry.file_name().to_string_lossy().into_owned());
    let all = programs.lines().map(str::to_owned).chain(folders);
    let browser = format!("openrunic-browser-{run}-");
    all.filter(|one| one.contains(&browser)).collect()
}

/// Waits until nothing is there of the browsers of a run.
fn nothing_is_left_of(run: u32) {
    let until = Instant::now() + Duration::from_secs(60);
    while !left_of(run).is_empty() {
        assert!(Instant::now() < until, "{:#?}", left_of(run));
        thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn nothing_is_left_of_a_browser() {
    without_browser(|| {
        let mut browser = Browser::start(&Browser::installed().unwrap(), &[]).unwrap();
        drop(browser.open(&Situation::default()).unwrap());
        assert!(browser.name().contains("Chrome/"), "{}", browser.name());

        // Whoever keeps the browser has been told what it is started with, too.
        let keeper = env!("OPENRUNIC_BROWSER_KEEPER");
        let mut programs = left_of(process::id());
        programs.retain(|one| one.contains("--remote-debugging-pipe") && !one.contains(keeper));
        let group = programs[0].split_whitespace().next().unwrap();
        let group = Pid::from_raw(group.parse().unwrap());

        // It hangs, and does nothing any more that it is asked for.
        killpg(group, Signal::SIGSTOP).unwrap();
        drop(browser);
        assert!(killpg(group, None).is_err(), "some of it is still there");
        nothing_is_left_of(process::id());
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
    let missing = "could not run: the browser went away, and the last it printed was\n\
                   /no/such/browser did not start: No such file or directory (os error 2)";
    assert_eq!(start("/no/such/browser"), missing);
}

/// Killed, and not asked to stop, so nothing that the program would do on its way out can help. It goes together with
/// everything in its group, as it does at a terminal. The page that it waits for hangs in a script.
#[test]
fn a_run_that_is_killed_leaves_no_browser() {
    let page = "<!doctype html><script>const last = new XMLHttpRequest();
        last.open('GET', '/last', false); last.send(); for (;;);</script>";
    let (hangs, is_hanging) = mpsc::channel();
    let gallery = StandIn::start(move |request| {
        if request.address == "/last" {
            hangs.send(()).unwrap();
        }
        Answer::html(page)
    });
    let gallery = gallery.unwrap();
    without_browser(|| {
        let mut run = Command::new(env!("CARGO_BIN_EXE_openrunic-browser-tests"))
            .arg("components")
            .env("OPENRUNIC_E2E_GALLERY_URL", gallery.address())
            .process_group(0)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        is_hanging.recv_timeout(Duration::from_secs(60)).unwrap();
        assert!(left_of(run.id()).len() > 2, "it has a browser");
        killpg(Pid::from_raw(run.id().cast_signed()), Signal::SIGKILL).unwrap();
        run.wait().unwrap();
        nothing_is_left_of(run.id());
    });
}
