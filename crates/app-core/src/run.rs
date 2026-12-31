//! Starting an app, and stopping it.

use std::env;
use std::error::Error;
use std::process::ExitCode;
use std::sync::Arc;

use axum::http::StatusCode;
use jiff::Timestamp;
use openrunic_api_core::listen;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;
use tokio::signal;

use crate::address::SIGN_IN;
use crate::log::Log;
use crate::serve::{App, Server};
use crate::settings::Settings;

type Done = Result<(), Box<dyn Error>>;

/// Serves an app until it is told to stop. It is all that the `main` of an app does.
///
/// The settings come from the environment; `port` is what counts when `PORT` is not set. With the argument
/// `health` the program starts nothing and asks the server that runs on this machine already, which is
/// what the health check of a container needs: there is no other program in the image that could.
pub fn run(app: App, port: u16) -> ExitCode {
    let argument = env::args().nth(1);
    let done = || -> Done {
        let settings = Settings::read(port, |name| env::var(name).ok())?;
        let runtime = Runtime::new()?;
        match argument.as_deref() {
            None => runtime.block_on(serve(app, settings)),
            Some("health") => runtime.block_on(ask(settings.port)),
            Some(_) => Err("The only argument there is is `health`.".into()),
        }
    };
    match done() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

async fn serve(app: App, settings: Settings) -> Done {
    let log = Log::new(|line| eprintln!("{line}"));
    for remark in &settings.remarks {
        log.write(remark);
    }
    let listener = TcpListener::bind((settings.host.as_str(), settings.port)).await?;
    let address = listener.local_addr()?;
    let pages = Arc::new(Server::new(app, settings, Box::new(Timestamp::now), log)?).router();
    eprintln!("listening on {address}");
    // What has begun is finished, so that nobody loses what they have just sent to an update.
    listen(pages, listener, told_to_stop()).await;
    Ok(())
}

/// Whether the server here draws pages. It does not ask for the API: a server that shows that the API is
/// gone does what it should, and starting it again would not bring the API back.
async fn ask(port: u16) -> Done {
    let page = format!("http://127.0.0.1:{port}{SIGN_IN}");
    match crate::api::client()?.get(page).send().await?.status() {
        StatusCode::OK => Ok(()),
        status => Err(format!("the server answers with the status {status}").into()),
    }
}

/// Waits for Ctrl and C, or for the signal with which a container is stopped.
async fn told_to_stop() {
    #[cfg(unix)]
    if let Ok(mut stopped) = signal::unix::signal(signal::unix::SignalKind::terminate()) {
        tokio::select! {
            _ = stopped.recv() => {}
            _ = signal::ctrl_c() => {}
        }
        return;
    }
    let _ = signal::ctrl_c().await;
}
