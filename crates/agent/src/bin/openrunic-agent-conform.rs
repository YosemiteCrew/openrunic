//! Asks the model an operator has set up thirty small questions, and says whether the assistant can run
//! on it. The exit code is 0 when it can, 1 when it cannot and 2 when there is nothing to ask.

use std::{
    env,
    io::{self, Write},
    process::ExitCode,
};

use openrunic_agent::conform;
use openrunic_schema::Instant;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let write = |line: &str| {
        // Whoever reads this may have seen enough and gone, and the exit code still says the rest.
        let _ = writeln!(io::stdout(), "{line}");
    };
    ExitCode::from(conform::command(|name| env::var(name).ok(), Instant::now, write).await)
}
