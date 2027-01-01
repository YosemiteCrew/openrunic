//! Keeps a program for as long as the run that has started it is there, and then leaves nothing of it.
//!
//! This is the work of `build.rs`, which says how it becomes a program of its own. The library starts that program, and
//! has no use for what is in here.

use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use std::{fs, thread};

/// How long the system may take to take down what was ended. One with a lot of memory needs a moment.
const TAKEN_DOWN_WITHIN: Duration = Duration::from_secs(10);

/// Runs a program until it ends by itself, or until the other end of `run` closes, because the run lets go of it or is
/// gone. Then everything it has started is ended as well, and its folder is removed. The only thing that can go wrong is
/// that it does not start.
///
/// Gives the group that they were in, so that a test can see whether somebody is left in it.
///
/// The program inherits the descriptors on which a browser is told things and answers. What it prints goes to where this
/// one says what is wrong.
pub(crate) fn keep(
    folder: &Path,
    program: &OsStr,
    arguments: &[OsString],
    mut run: impl Read + Send + 'static,
) -> io::Result<Pid> {
    // Linux can write down the memory of a program that crashes, and nobody learns of the crash until it has. For a page
    // in a browser, which sets aside a great deal of memory, that is longer than a test waits. So nothing is written down
    // of what is started here. Other systems have no such file, and need none.
    let _ = fs::write("/proc/self/coredump_filter", "0");

    // Whatever it starts is in its group, too.
    let mut running = Command::new(program)
        .args(arguments)
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(io::stderr())
        .spawn()?;
    let group = Pid::from_raw(running.id().cast_signed());

    let (over, is_over) = mpsc::channel();
    let ended = over.clone();
    thread::spawn(move || over.send(io::copy(&mut run, &mut io::sink()).is_ok()));
    thread::spawn(move || ended.send(running.wait().is_ok()));
    let _ = is_over.recv();

    // Nothing is asked to close, because a browser can hang while it does. One that was just being started can have
    // missed it, so it is said until nobody is left to hear it.
    let until = Instant::now() + TAKEN_DOWN_WITHIN;
    while killpg(group, Signal::SIGKILL).is_ok() && Instant::now() < until {
        thread::sleep(Duration::from_millis(10));
    }
    // Not before that, because they write into it until the end. A program that does not get that far has none.
    let _ = fs::remove_dir_all(folder);
    Ok(group)
}
