//! The server of an app, for as long as a test run needs it.

use crate::Failure;
use crate::kept::{Kept, last_words};
use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

/// How an app is started.
#[derive(Clone, Debug)]
pub struct Start {
    /// What it is called in messages.
    pub name: String,
    /// The program.
    pub program: String,
    /// What it is told.
    pub arguments: Vec<String>,
    /// Where it runs.
    pub folder: PathBuf,
    /// Its settings.
    pub settings: Vec<(String, String)>,
    /// Where it will answer, such as `http://127.0.0.1:3100`.
    pub address: String,
    /// How long that may take.
    pub patience: Duration,
}

/// An app that answers until this is dropped. Nothing of it is left then, however the test run ends.
pub struct Server {
    program: Kept,
}

impl Server {
    /// Starts it and waits until it answers.
    pub fn start(start: &Start) -> Result<Self, Failure> {
        let Start { name, address, .. } = start;
        let could_not = |why: String| Err(Failure::CouldNotRun(why));
        // The tests would look at whatever that is and say what they found about this one.
        if answers(address) {
            return could_not(format!(
                "something answers at {address} already, where {name} was to start"
            ));
        }
        let program = OsStr::new(&start.program);
        let started = Kept::start(1, None, program, &start.arguments, |command| {
            command
                .current_dir(&start.folder)
                .envs(start.settings.iter().map(|(name, value)| (name, value)));
        });
        let mut program = match started {
            Ok(program) => program,
            Err(error) => return could_not(format!("{name} did not start: {error}")),
        };
        let until = Instant::now() + start.patience;
        while !answers(address) {
            let why = match (program.has_ended(), Instant::now() >= until) {
                (true, _) => format!("{name} ended before it answered at {address}"),
                (_, true) => {
                    let patience = start.patience;
                    format!("{name} did not answer at {address} within {patience:?}")
                }
                _ => {
                    thread::sleep(Duration::from_millis(100));
                    continue;
                }
            };
            return could_not(format!("{why}, and {}", last_words(&program.said())));
        }
        Ok(Self { program })
    }

    /// What it printed so far.
    pub fn said(&self) -> String {
        self.program.said().join("\n")
    }
}

/// Whether a web server answers here, whatever it says.
pub fn answers(address: &str) -> bool {
    // Without `--disable`, which has to come first, what somebody has in their own configuration file
    // would change how it is asked. A proxy would answer in the place of an app that is not there.
    let options =
        "--disable --silent --max-time 10 --noproxy localhost,127.0.0.1 --output /dev/null";
    let mut ask = Command::new("curl");
    let asked = ask.args(options.split(' ')).arg(address).status();
    asked.is_ok_and(|ended| ended.success())
}
