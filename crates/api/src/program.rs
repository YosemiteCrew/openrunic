//! Starting the API, asking whether it is well, and stopping it.

use std::{
    error::Error,
    io::{self, ErrorKind, Read, Write},
    net::{Ipv4Addr, Ipv6Addr, TcpStream},
    sync::Arc,
    time::Duration,
};

use openrunic_api_core::{
    Log, Server, SignIn, listen,
    settings::{Settings, Variables},
};
use openrunic_database::Database;
use tokio::net::TcpListener;

use crate::Api;

/// Whatever went wrong, for whoever starts it.
type Done = Result<(), Box<dyn Error>>;

/// Serves the API until `stop` is over, which says what has ended it. Whoever is being served then still
/// gets an answer.
///
/// `source` finds a setting by its name. Everything that is wrong with the settings is said at once.
///
/// # Errors
///
/// When something is wrong with the settings, or there is no place to listen at.
pub async fn run(
    source: impl Fn(&str) -> Option<String>,
    stop: impl Future<Output = &'static str>,
) -> Done {
    let log: Log = Arc::new(|line| {
        // Without anywhere to write to there is nobody to tell either.
        let _ = writeln!(io::stdout(), "{line}");
    });
    let settings = settings(&source)?;
    let database = Database::at(&settings.database)?;
    let sign_in = SignIn::new(&settings, &database)?;
    let mut api = Api::new(&settings, source, &log).await?;
    let server = Server::new(database, sign_in, std::mem::take(&mut api.routes))
        .open_to(settings.origins.clone())
        .logging_to(Arc::clone(&log))
        .router()?;
    api.open(server.clone());

    let listener = everywhere(settings.port).await?;
    if let Some(who) = settings.announcement() {
        let _ = write!(io::stderr(), "{who}");
    }
    log(&format!(
        "openrunic-api listening on port {}",
        settings.port
    ));
    let stopped = async {
        let signal = stop.await;
        log(&format!("openrunic-api received {signal}, shutting down"));
    };
    listen(server, listener, stopped).await;
    Ok(())
}

fn settings(source: impl Fn(&str) -> Option<String>) -> Result<Settings, Box<dyn Error>> {
    let mut variables = Variables::new(source);
    let settings = Settings::read(&mut variables);
    variables.finish()?;
    Ok(settings)
}

/// Listens on every address of this computer. One listener has those of both kinds, unless somebody has told the
/// system to keep them apart: then it has only the newer ones.
async fn everywhere(port: u16) -> io::Result<TcpListener> {
    match TcpListener::bind((Ipv6Addr::UNSPECIFIED, port)).await {
        // Somebody else is there already, and would go on getting half of the requests.
        Err(error) if error.kind() == ErrorKind::AddrInUse => Err(error),
        Err(_) => TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).await,
        listener => listener,
    }
}

/// How long the server that is asked how it is may take to answer.
const PATIENCE: Duration = Duration::from_secs(4);

/// Asks the server that runs on this computer whether it can do its work, for the health check of a
/// container: there is no other program in the image that could.
///
/// It asks for the database too. A server without one is running perfectly well and answers nothing.
///
/// # Errors
///
/// When it cannot, or there is none.
pub fn health(source: impl Fn(&str) -> Option<String>) -> Done {
    let port = Variables::new(source).number("PORT", 1..=u16::MAX, 4000);
    let mut server = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    server.set_read_timeout(Some(PATIENCE))?;
    server.write_all(b"GET /readyz HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n")?;
    let mut answer = [0; "HTTP/1.1 200".len()];
    server.read_exact(&mut answer)?;
    if answer == *b"HTTP/1.1 200" {
        return Ok(());
    }
    let status = String::from_utf8_lossy(&answer);
    Err(format!("the server answers with {status}").into())
}
