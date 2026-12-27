//! Programs that cannot outlive whoever started them.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

/// Stands between this program and the one it starts, in a process group of their own, and ends the
/// whole group as soon as its own standard input closes. That happens when this program lets go of
/// it, and just as well when this program crashes or is killed, so neither a browser nor a server is
/// ever left behind. A browser that is only told to close is not enough: it can hang while it does.
///
/// The program reads on descriptor 3 what is written here and writes on descriptor 4 what is read
/// here, which is where a browser expects its instructions.
///
/// Linux can write down the memory of a program that crashes, and nobody learns of the crash until it
/// has. For a page in a browser, which sets aside a great deal of memory, that is longer than a test
/// waits. So nothing is written down of what is started here.
///
/// Some shells say what became of what they started. Only the program is heard here, not the shell.
const KEEPER: &str = r#"
grace=$1; folder=$2; shift 2
[ ! -w /proc/self/coredump_filter ] || echo 0 > /proc/self/coredump_filter
stop() {
  trap : TERM
  [ "$grace" = 0 ] || { kill -TERM 0; sleep "$grace"; }
  [ -z "$folder" ] || rm -rf -- "$folder"
  kill -KILL 0
}
trap : TERM
exec 5>&2 2>/dev/null
{ cat; stop; } | { "$@" 3<&0 4>&1 </dev/null >&5 2>&5 5>&-; stop; }
"#;

/// A program that runs until this is dropped.
pub(crate) struct Kept {
    keeper: Child,
    folder: Option<PathBuf>,
    said: Arc<Mutex<Vec<String>>>,
}

impl Kept {
    /// Starts a program. When it is ended it is asked first and has this many seconds to follow, and
    /// the folder goes with it. `prepare` sets its surroundings, such as the folder it runs in.
    pub(crate) fn start(
        grace: u32,
        folder: Option<&Path>,
        program: &OsStr,
        arguments: &[String],
        prepare: impl FnOnce(&mut Command),
    ) -> io::Result<Self> {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", KEEPER, "keeper", &grace.to_string()]);
        command.arg(folder.unwrap_or(Path::new("")));
        command.arg(program).args(arguments);
        prepare(&mut command);
        let mut keeper = command
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let said = Arc::new(Mutex::new(Vec::new()));
        if let Some(complaints) = keeper.stderr.take() {
            let lines = Arc::clone(&said);
            thread::spawn(move || {
                for line in BufReader::new(complaints).lines().map_while(Result::ok) {
                    lines
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(line);
                }
            });
        }
        let folder = folder.map(Path::to_owned);
        Ok(Self {
            keeper,
            folder,
            said,
        })
    }

    /// Writes to the program.
    pub(crate) fn tell(&mut self, bytes: &[u8]) -> io::Result<()> {
        match &mut self.keeper.stdin {
            Some(input) => input.write_all(bytes).and_then(|()| input.flush()),
            None => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }

    /// What the program answers. It can be taken once.
    pub(crate) fn output(&mut self) -> Option<ChildStdout> {
        self.keeper.stdout.take()
    }

    /// What it printed so far, in lines.
    pub(crate) fn said(&self) -> Vec<String> {
        self.said
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Whether it ended by itself.
    pub(crate) fn has_ended(&mut self) -> bool {
        !matches!(self.keeper.try_wait(), Ok(None))
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        drop(self.keeper.stdin.take());
        // The keeper is the last of its group to go, so nothing is left once it has.
        let _ = self.keeper.wait();
        // It has removed the folder already, but for what the program was still writing meanwhile. What
        // cannot be removed is a few files for the system to tidy up.
        if let Some(folder) = &self.folder {
            let _ = fs::remove_dir_all(folder);
        }
    }
}

/// The end of what a program printed, for a message that says why it is not there any more.
pub(crate) fn last_words(said: &[String]) -> String {
    let start = said.len().saturating_sub(12);
    match said.get(start..).unwrap_or_default() {
        [] => "it printed nothing".to_owned(),
        lines => format!("the last it printed was\n{}", lines.join("\n")),
    }
}
