//! Answers a test prepares, for what is not there while it runs.

use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use crate::Failure;

/// What is answered to a request.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// Something, with an HTTP status and the kind of thing it is, such as `text/html`.
    Gives {
        /// The HTTP status.
        status: u16,
        /// The media type.
        kind: String,
        /// What is in it.
        body: String,
    },
    /// Nothing: the connection breaks off.
    BreaksOff,
}

impl Answer {
    /// A record or a list, as an API gives it.
    pub fn json(status: u16, body: &Value) -> Self {
        Self::Gives {
            status,
            kind: "application/json".to_owned(),
            body: body.to_string(),
        }
    }

    /// A page.
    pub fn html(body: impl Into<String>) -> Self {
        Self::Gives {
            status: 200,
            kind: "text/html; charset=utf-8".to_owned(),
            body: body.into(),
        }
    }
}

/// A request somebody made.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// The method, such as `GET`.
    pub method: String,
    /// The whole address if a page asked, and the path with what follows it if a server did.
    pub address: String,
    /// The headers, with their names in small letters.
    pub headers: Vec<(String, String)>,
    /// What was sent along.
    pub body: String,
}

impl Request {
    /// A header by its name in small letters.
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut headers = self.headers.iter();
        let (_, value) = headers.find(|(known, _)| known == name)?;
        Some(value)
    }
}

/// How a request is answered.
type Reply = Box<dyn Fn(&Request) -> Answer + Send>;

/// A server on this computer that answers what a test tells it to, and remembers what it was asked.
///
/// It stands in for whatever an app would ask, so that the app itself, with its own server, is what
/// a test looks at. That goes for an app that asks from the browser as well as for one that asks from
/// its server.
pub struct StandIn {
    at: SocketAddr,
    shared: Arc<Shared>,
}

struct Shared {
    reply: Mutex<Reply>,
    asked: Mutex<Vec<Request>>,
    is_over: AtomicBool,
}

impl StandIn {
    /// Starts one that answers like this, where there is room for it.
    pub fn start(reply: impl Fn(&Request) -> Answer + Send + 'static) -> Result<Self, Failure> {
        Self::start_at(0, reply)
    }

    /// Starts one at this port, for an app that was told whom to ask before there was a test.
    pub fn start_at(
        port: u16,
        reply: impl Fn(&Request) -> Answer + Send + 'static,
    ) -> Result<Self, Failure> {
        let could_not = |error| Failure::CouldNotRun(format!("no server for the test: {error}"));
        let listener = TcpListener::bind(("127.0.0.1", port)).map_err(could_not)?;
        let at = listener.local_addr().map_err(could_not)?;
        let shared = Arc::new(Shared {
            reply: Mutex::new(Box::new(reply)),
            asked: Mutex::new(Vec::new()),
            is_over: AtomicBool::new(false),
        });
        let theirs = Arc::clone(&shared);
        thread::spawn(move || {
            for connection in listener.incoming().map_while(Result::ok) {
                if theirs.is_over.load(Ordering::Relaxed) {
                    break;
                }
                // Each on its own, because one that is slow to ask would keep all others waiting.
                let theirs = Arc::clone(&theirs);
                thread::spawn(move || theirs.serve(&connection));
            }
        });
        Ok(Self { at, shared })
    }

    /// Where it answers, such as `http://127.0.0.1:49152`.
    pub fn address(&self) -> String {
        format!("http://{}", self.at)
    }

    /// Answers like this from now on, and forgets what it was asked.
    pub fn answers(&self, reply: impl Fn(&Request) -> Answer + Send + 'static) {
        *held(&self.shared.reply) = Box::new(reply);
        held(&self.shared.asked).clear();
    }

    /// Every request so far.
    pub fn asked(&self) -> Vec<Request> {
        held(&self.shared.asked).clone()
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.shared.is_over.store(true, Ordering::Relaxed);
        // It waits for somebody to call, and this is the call.
        let _ = TcpStream::connect(self.at);
    }
}

impl Shared {
    fn serve(&self, connection: &TcpStream) {
        let Some(request) = received(connection) else {
            return;
        };
        let answer = held(&self.reply)(&request);
        held(&self.asked).push(request);
        if let Answer::Gives { status, kind, body } = answer {
            let length = body.len();
            let answer = format!(
                "HTTP/1.1 {status} Said\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\n\
                 Connection: close\r\n\r\n{body}"
            );
            // Whoever asked may have stopped waiting.
            let mut connection = connection;
            let _ = connection.write_all(answer.as_bytes());
        }
    }
}

/// What is behind a lock, even if a test failed while it held it.
fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Reads one request.
fn received(connection: &TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(connection);
    let mut lines = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        match line.trim_end() {
            "" => break,
            line => lines.push(line.to_owned()),
        }
    }
    let (first, headers) = lines.split_first()?;
    let mut first = first.split(' ');
    let mut request = Request {
        method: first.next()?.to_owned(),
        address: first.next()?.to_owned(),
        headers: headers
            .iter()
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.to_lowercase(), value.trim().to_owned()))
            .collect(),
        body: String::new(),
    };
    let body = match request.header("content-length") {
        Some(length) => exactly(&mut reader, length.parse().ok()?)?,
        None if request.header("transfer-encoding") == Some("chunked") => pieces(&mut reader)?,
        None => Vec::new(),
    };
    request.body = String::from_utf8_lossy(&body).into_owned();
    Some(request)
}

fn exactly(reader: &mut impl Read, length: usize) -> Option<Vec<u8>> {
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

/// A body whose sender did not know its length: each piece says how long it is, and an empty one is
/// the last.
fn pieces(reader: &mut impl BufRead) -> Option<Vec<u8>> {
    let mut whole = Vec::new();
    loop {
        let mut length = String::new();
        reader.read_line(&mut length).ok()?;
        let length = usize::from_str_radix(length.trim_end(), 16).ok()?;
        let piece = exactly(reader, length + 2)?;
        whole.extend(piece.get(..length)?);
        if length == 0 {
            return Some(whole);
        }
    }
}
