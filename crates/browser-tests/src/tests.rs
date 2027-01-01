//! What is left of a program that was kept, tried with some that are smaller than a browser.

use crate::Browser;
use crate::browser::unique;
use crate::connection::{ANSWERS_WITHIN, Connection};
use crate::keeper::keep;
use crate::kept::Kept;
use nix::sys::signal::killpg;
use serde_json::json;
use std::collections::HashSet;
use std::io::{self, PipeReader, Read};
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};
use std::{env, fs};

/// With these arguments `dd` says back what it is told, on the descriptors that a browser has for that.
const ECHO: [&str; 4] = ["status=none", "bs=1", "if=/dev/fd/3", "of=/dev/fd/4"];

/// An empty folder that only this test has.
fn folder(name: &str) -> PathBuf {
    let folder = env::temp_dir().join(format!("openrunic-kept-{}-{name}", process::id()));
    fs::create_dir(&folder).unwrap();
    folder
}

/// What this gives, unless it takes far too long.
fn soon<T: Send + 'static>(what: impl FnOnce() -> T + Send + 'static) -> T {
    let (gives, given) = mpsc::channel();
    thread::spawn(move || gives.send(what()));
    given.recv_timeout(Duration::from_secs(60)).unwrap()
}

/// Starts a program that is kept.
fn start(folder: &Path, program: &str, arguments: &[&str]) -> (Kept, PipeReader) {
    let arguments: Vec<_> = arguments.iter().map(|&one| one.to_owned()).collect();
    Kept::start(folder, program.as_ref(), &arguments).unwrap()
}

/// Here `dd` is busy with large blocks, so it is still there for a moment after it was ended. Several times, because it can
/// be between two of them just then.
#[test]
fn a_program_has_gone_with_what_it_has_started_when_it_is_over() {
    for round in 0..8 {
        let folder = folder(&format!("busy-{round}"));
        let place = folder.to_str().unwrap();
        // After a thousand of them it ends by itself. That takes seconds.
        let busy = ["if=/dev/zero", "of=/dev/null", "bs=67108864", "count=1000"];
        let arguments = [&[place, "-exec", "dd"][..], &busy, &[";"]].concat();
        let arguments: Vec<_> = arguments.into_iter().map(Into::into).collect();
        let (run, lets_go) = io::pipe().unwrap();
        let its = folder.clone();
        let kept = thread::spawn(move || keep(&its, "find".as_ref(), &arguments, run));
        thread::sleep(Duration::from_millis(100));
        drop(lets_go);
        let group = soon(move || kept.join()).unwrap().unwrap();
        assert!(killpg(group, None).is_err(), "somebody is still there");
        assert!(!folder.exists());
    }
}

/// It is killed, as a system does it that has no memory left. What it has started learns nothing of that.
#[test]
fn what_a_program_has_started_goes_when_that_one_has_ended() {
    let folder = folder("ended");
    let place = folder.to_str().unwrap();
    let arguments = [&[place, "-exec", "dd"][..], &ECHO, &[";"]].concat();
    let (mut two, mut answers) = start(&folder, "find", &arguments);
    two.tell(b"hello").unwrap();
    let said = soon(move || {
        let mut said = [0; 5];
        answers.read_exact(&mut said).map(|()| (said, answers))
    });
    let (said, mut answers) = said.unwrap();
    assert_eq!(&said, b"hello");

    let first = format!("^find {place}");
    let killed = Command::new("pkill").args(["-KILL", "-f", &first]).status();
    assert!(killed.unwrap().success());
    soon(move || answers.read_to_end(&mut Vec::new())).unwrap();
    assert!(!folder.exists());
}

#[test]
fn a_folder_goes_although_a_program_writes_into_it_until_the_end() {
    let folder = folder("written");
    let part = folder.join("part");
    // It makes a file of every byte, and ends by itself only after seventeen thousand of them.
    let arguments = ["-a", "3", "-b", "1", "/dev/zero", part.to_str().unwrap()];
    let (split, _) = start(&folder, "split", &arguments);
    let its = folder.clone();
    soon(move || while fs::read_dir(&its).unwrap().count() < 100 {});
    soon(move || drop(split));
    assert!(!folder.exists());
}

/// What is said of a program after it has ended by itself.
fn last_words(program: &str, arguments: &[&str]) -> String {
    let (mut kept, mut answers) = start(Path::new("/no/folder"), program, arguments);
    soon(move || answers.read_to_end(&mut Vec::new())).unwrap();
    let words = kept.last_words();
    assert_eq!(kept.last_words(), words, "every step after that says why");
    words
}

#[test]
fn it_is_known_what_a_program_printed_last() {
    let numbers = (9_989..=10_000).map(|number| format!("\n{number}"));
    let numbers = format!("the last it printed was{}", numbers.collect::<String>());
    // More than once, because most of the time the last line is still on its way when it is asked for, and not always.
    for _ in 0..10 {
        assert_eq!(last_words("seq", &["10000"]), numbers);
    }
    let complaint = last_words("cat", &["/no/file"]);
    assert!(complaint.contains("\ncat: /no/file: "), "{complaint}");
    assert_eq!(
        last_words("/no/program", &[]),
        "the last it printed was\n/no/program did not start: No such file or directory (os error 2)"
    );
    // It has nothing to read. If it had what the keeper reads, it would wait here.
    assert_eq!(last_words("cat", &[]), "it printed nothing");
}

/// Linux has a file that says what would be. That other systems have none does no harm.
#[test]
fn nothing_is_written_down_of_the_memory_of_a_program() {
    let filter = last_words("cat", &["/proc/self/coredump_filter"]);
    if cfg!(target_os = "linux") {
        assert_eq!(filter, "the last it printed was\n00000000");
    } else {
        assert!(filter.contains("/proc/self/coredump_filter"), "{filter}");
    }
}

/// It answers, and not as a browser does.
#[test]
fn a_program_that_talks_nonsense_is_ended_and_said_to_be_gone() {
    let folder = folder("nonsense");
    let (mut echo, answers) = start(&folder, "dd", &ECHO);
    echo.tell(b"hello\0").unwrap();
    let mut connection = Connection::new((echo, answers));
    let said = soon(move || {
        let heard = connection.next(Instant::now() + ANSWERS_WITHIN);
        let told = connection.send(None, "Browser.getVersion", json!({}));
        [heard.unwrap_err(), told.unwrap_err()].map(|gone| gone.to_string())
    });
    let words = "could not run: the browser went away, and it printed nothing";
    assert_eq!(said, [words; 2]);
    assert!(!folder.exists());
}

#[test]
fn a_browser_that_says_nothing_is_given_up_when_its_time_is_over() {
    let folder = folder("silent");
    let mut browser = Browser {
        connection: Connection::new(start(&folder, "sleep", &["60"])),
        name: String::new(),
    };
    let patience = Duration::from_millis(50);
    let asked = Instant::now();
    let given_up = browser.ask_within(patience, "Browser.getVersion", json!({}));
    assert!(asked.elapsed() < ANSWERS_WITHIN);
    assert_eq!(
        given_up.unwrap_err().to_string(),
        "could not run: the browser did not answer Browser.getVersion within 50ms"
    );
}

#[test]
fn whatever_starts_at_the_same_moment_has_a_name_of_its_own() {
    let many = || (0..1_000).map(|_| unique()).collect::<Vec<_>>();
    let names = thread::scope(|scope| {
        let threads = [(); 8].map(|()| scope.spawn(many));
        threads.map(|one| one.join().unwrap()).concat()
    });
    let different: HashSet<_> = names.iter().collect();
    assert_eq!(different.len(), names.len());
}
