//! Running another program that has to be told something.

use std::io::Write;
use std::process::{Command, Stdio};
use std::thread;

/// Runs a program with this on its standard input, and gives what it printed, or in its own words
/// why it failed.
///
/// The input is written while the output is read. A program that waits for its output to be read
/// does not read its input either, and two that wait for each other never end.
pub fn feed(program: &mut Command, input: &[u8]) -> Result<Vec<u8>, String> {
    let name = program.get_program().display().to_string();
    let mut running = program
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("{name} did not start: {error}"))?;
    let stdin = running.stdin.take();
    let (told, ended) = thread::scope(|scope| {
        let telling = scope.spawn(move || stdin.map_or(Ok(()), |mut stdin| stdin.write_all(input)));
        let ended = running.wait_with_output();
        (telling.join(), ended)
    });
    let ended = ended.map_err(|error| format!("{name}: {error}"))?;
    if !ended.status.success() {
        let why = String::from_utf8_lossy(&ended.stderr);
        return Err(match why.trim() {
            "" => format!("{name}: {}", ended.status),
            why => why.to_owned(),
        });
    }
    match told {
        Ok(Ok(())) => Ok(ended.stdout),
        _ => Err(format!("{name} did not take all it was given")),
    }
}
