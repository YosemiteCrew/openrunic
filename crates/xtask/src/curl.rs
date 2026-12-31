//! Asking a service something, through the `curl` program.
//!
//! Every runner and every developer's machine has it, so a small check that asks one question does
//! not have to build a TLS library first.

use openrunic_ci::program::feed;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

/// What a service answered.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    /// The HTTP status, such as 404.
    pub status: u16,
    /// What came with it.
    pub body: String,
}

/// Asks for what is at an address, and gives the answer whatever its status is, or why there was
/// none within the limit.
///
/// A setting is an option of curl's own configuration file with its value, such as `header` or
/// `user`. They reach it on its standard input and never as an argument, because any program on the
/// machine can read the arguments of another, and one of these is usually a token.
pub fn get(url: &str, settings: &[(&str, &str)], limit: Duration) -> Result<Answer, String> {
    let mut told = setting("url", url)?;
    for (name, value) in settings {
        told.push_str(&setting(name, value)?);
    }
    let mut curl = Command::new("curl");
    // Without `--disable`, which has to come first, what somebody has in their own configuration
    // file would change the answer.
    curl.args(["--disable", "--silent", "--show-error", "--globoff"]);
    // A redirect is followed, and curl does not take a token along to another host.
    curl.args(["--location", "--proto", "=http,https"]);
    curl.args(["--max-time", &limit.as_secs_f64().to_string()]);
    curl.args(["--write-out", "\\n%{http_code}", "--config", "-"]);
    let printed = feed(&mut curl, told.as_bytes())?;
    let printed = String::from_utf8_lossy(&printed);
    printed
        .rsplit_once('\n')
        .and_then(|(body, status)| {
            Some(Answer {
                status: status.parse().ok()?,
                body: body.to_owned(),
            })
        })
        .ok_or_else(|| "curl gave no status".to_owned())
}

/// A line of curl's configuration file.
fn setting(name: &str, value: &str) -> Result<String, String> {
    let value = value.trim();
    // It would end the line and start another setting. The value is not repeated, because it may be
    // a token.
    if value.contains(char::is_control) {
        return Err(format!("the {name} to send has a control character in it"));
    }
    let value = value.replace('\\', "\\\\").replace('"', "\\\"");
    Ok(format!("{name} = \"{value}\"\n"))
}

/// Asks up to this many times, with a pause in between, until an answer settles the question. The
/// last one counts, whatever it is.
pub fn persist(
    attempts: u32,
    pause: Duration,
    settles: impl Fn(&Answer) -> bool,
    ask: impl Fn() -> Result<Answer, String>,
) -> Result<Answer, String> {
    let mut answer = ask();
    for _ in 1..attempts {
        if answer.as_ref().is_ok_and(&settles) {
            break;
        }
        thread::sleep(pause);
        answer = ask();
    }
    answer
}

/// For looking at something again until it is finished. Each call waits for the interval and says
/// that there is time for another look, until all of the time is up.
pub fn patience(interval: Duration, all: Duration) -> impl FnMut() -> bool {
    let started = Instant::now();
    move || {
        let is_time = started.elapsed() < all;
        if is_time {
            thread::sleep(interval);
        }
        is_time
    }
}
