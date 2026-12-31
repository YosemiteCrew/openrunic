//! A service on this machine that answers what a test tells it to.

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use std::io::{BufRead, BufReader, Read, Write, read_to_string};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

/// It runs until the tests are over.
pub struct Server {
    /// Where it answers, such as `http://127.0.0.1:49152`.
    pub address: String,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Server {
    /// Starts one that is given each request, its first line, its headers and the form if there is one, and
    /// answers what this makes of it. An empty answer hangs up.
    pub fn start(mut answer: impl FnMut(&str) -> String + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&asked);
        thread::spawn(move || {
            for connection in listener.incoming() {
                let mut connection = connection.unwrap();
                let mut sent = BufReader::new(&connection);
                let mut request: String = sent
                    .by_ref()
                    .lines()
                    .map_while(Result::ok)
                    .take_while(|line| !line.is_empty())
                    .map(|line| line + "\n")
                    .collect();
                let length = request
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: ")?.parse().ok());
                let form = sent.take(length.unwrap_or(0));
                request += &read_to_string(form).unwrap();
                heard.lock().unwrap().push(request.clone());
                // Whoever asked may have stopped waiting.
                let _ = connection.write_all(answer(&request).as_bytes());
            }
        });
        Self { address, asked }
    }

    /// Every request so far.
    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

/// An answer as it goes over the wire, with a header of its own if it needs one.
pub fn reply(status: u16, header: &str, body: &str) -> String {
    let length = body.len();
    let header = if header.is_empty() {
        String::new()
    } else {
        format!("{header}\r\n")
    };
    format!(
        "HTTP/1.1 {status} Said\r\nContent-Length: {length}\r\nConnection: close\r\n{header}\r\n{body}"
    )
}

/// The header with which a program signs in as this, a name and a password with a colon between them.
pub fn signs_in(as_whom: &str) -> String {
    format!("Authorization: Basic {}", BASE64_STANDARD.encode(as_whom))
}
