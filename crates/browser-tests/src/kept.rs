//! Programs that cannot outlive whoever started them.

use command_fds::{CommandFdExt, FdMapping};
use std::ffi::OsStr;
use std::io::{self, BufRead, BufReader, PipeReader, PipeWriter, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

/// Stands between this program and the one it starts, and ends that one with everything it has started as soon as its own
/// standard input closes. That happens when this program lets go of it, and just as well when this program crashes or is
/// killed, so a browser is never left behind. One that nobody talks to any more goes on, and one that is only told to
/// close can hang while it does.
///
/// `src/keeper.rs` is what it does, and `build.rs` says how that becomes a program.
const KEEPER: &str = env!("OPENRUNIC_BROWSER_KEEPER");

/// How long the last line of a program may be on its way.
const READ_WITHIN: Duration = Duration::from_secs(5);

/// A program that runs until this is dropped.
pub(crate) struct Kept {
    keeper: Child,
    input: PipeWriter,
    lines: Receiver<String>,
    said: Vec<String>,
}

impl Kept {
    /// Starts a program with a folder that goes when the program does, and gives what it answers as well.
    ///
    /// The program reads on descriptor 3 what is written here and writes on descriptor 4 what is read here, which is where
    /// a browser expects its instructions. The keeper only hands them on. If it passed on what is said, it would wait for a
    /// browser that does not read any more, and miss the end of this program.
    pub(crate) fn start(
        folder: &Path,
        program: &OsStr,
        arguments: &[String],
    ) -> io::Result<(Self, PipeReader)> {
        let (heard, input) = io::pipe()?;
        let (output, answers) = io::pipe()?;
        let (complaints, prints) = io::pipe()?;
        let at = |child_fd, parent_fd| FdMapping {
            parent_fd,
            child_fd,
        };
        // In a group of its own, because a key that ends this program at a terminal ends everything in its group.
        let keeper = Command::new(KEEPER)
            .arg(folder)
            .arg(program)
            .args(arguments)
            .process_group(0)
            .stdin(Stdio::piped())
            .stderr(prints)
            .fd_mappings(vec![at(3, heard.into()), at(4, answers.into())])
            .map_err(io::Error::other)?
            .spawn()?;
        let (read, lines) = mpsc::channel();
        thread::spawn(move || {
            let mut lines = BufReader::new(complaints).lines().map_while(Result::ok);
            lines.try_for_each(|line| read.send(line))
        });
        let kept = Self {
            keeper,
            input,
            lines,
            said: Vec::new(),
        };
        Ok((kept, output))
    }

    /// Writes to the program.
    pub(crate) fn tell(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.input.write_all(bytes)
    }

    /// Ends the program, and gives the end of what it printed, for a message that says why it is not there any more.
    pub(crate) fn last_words(&mut self) -> String {
        let _ = self.keeper.wait();
        while let Ok(line) = self.lines.recv_timeout(READ_WITHIN) {
            self.said.push(line);
        }
        match self.said.rchunks(12).next() {
            None => "it printed nothing".to_owned(),
            Some(lines) => format!("the last it printed was\n{}", lines.join("\n")),
        }
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        // Its standard input is closed before that. It goes when nothing is left of the program and of its folder.
        let _ = self.keeper.wait();
    }
}
