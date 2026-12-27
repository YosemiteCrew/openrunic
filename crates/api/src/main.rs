//! Serves the API. The settings come from the environment, and `openrunic-api health` asks a server that is
//! running whether it is well.

use std::{env, error::Error, io, process::ExitCode};

use openrunic_api::{health, run};
use tokio::signal;

#[tokio::main]
async fn main() -> ExitCode {
    match begin().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("openrunic-api: {why}");
            ExitCode::FAILURE
        }
    }
}

async fn begin() -> Result<(), Box<dyn Error>> {
    // What is no text is wrong, and has to be found to be so. It is not the same as nothing.
    let source = |name: &str| Some(env::var_os(name)?.to_string_lossy().into_owned());
    match env::args_os().nth(1) {
        None => run(source, told_to_stop()?).await,
        Some(argument) if argument == "health" => health(source),
        Some(_) => Err("The only argument there is is `health`.".into()),
    }
}

/// Waits for Ctrl and C, or for the signal with which a container is stopped.
///
/// It hears them from the moment it is called, which is before anything else is done. In a container a signal that
/// the program does not listen for is lost, and whoever stops one that has only just begun would wait until it is
/// ended by force.
#[cfg(unix)]
fn told_to_stop() -> io::Result<impl Future<Output = &'static str>> {
    use signal::unix::{SignalKind, signal};
    let (mut stopped, mut interrupted) = (
        signal(SignalKind::terminate())?,
        signal(SignalKind::interrupt())?,
    );
    Ok(async move {
        tokio::select! {
            _ = stopped.recv() => "SIGTERM",
            _ = interrupted.recv() => "SIGINT",
        }
    })
}

/// Waits for Ctrl and C.
#[cfg(not(unix))]
fn told_to_stop() -> io::Result<impl Future<Output = &'static str>> {
    Ok(async {
        let _ = signal::ctrl_c().await;
        "SIGINT"
    })
}
