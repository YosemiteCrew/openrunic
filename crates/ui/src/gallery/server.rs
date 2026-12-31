//! Serving the gallery, so that a browser can look at it.

use crate::pages::Page;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

/// Longer than any request that a browser sends for a page.
const LONGEST_REQUEST: u64 = 16 * 1024;

/// Answers every request at this address, until somebody stops the program.
pub fn serve(address: &str, pages: Vec<Page>) -> io::Result<()> {
    let listener = TcpListener::bind(address)?;
    println!("The gallery is at http://{}/", listener.local_addr()?);
    let pages = Arc::new(pages);
    for stream in listener.incoming() {
        let pages = Arc::clone(&pages);
        // A browser opens connections that it may never use, and one of them must not keep the
        // others waiting.
        std::thread::spawn(move || {
            let answered = stream.and_then(|stream| answer(stream, &pages));
            if let Err(why) = answered {
                eprintln!("A request was not answered: {why}");
            }
        });
    }
    Ok(())
}

fn answer(mut stream: TcpStream, pages: &[Page]) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut lines = BufReader::new((&stream).take(LONGEST_REQUEST)).lines();
    let request = lines.next().transpose()?.unwrap_or_default();
    // Only the first line counts, but a connection that is closed before all of it was read takes the
    // answer away again.
    for line in lines {
        if line?.is_empty() {
            break;
        }
    }
    let mut words = request.split_whitespace();
    let (method, address) = (words.next(), words.next().unwrap_or_default());
    let name = address
        .trim_start_matches('/')
        .split(['?', '#'])
        .next()
        .unwrap_or_default();
    let name = if name.is_empty() { "index.html" } else { name };
    let page = pages.iter().find(|page| page.address == name);
    let (status, content_type, bytes) = match page {
        _ if method != Some("GET") => ("405 Method Not Allowed", "text/plain", &b"Only GET.\n"[..]),
        Some(page) => ("200 OK", page.content_type, &*page.bytes),
        None => (
            "404 Not Found",
            "text/plain",
            &b"There is no such page.\n"[..],
        ),
    };
    // What the apps allow, so that nothing works here that would not work there.
    write!(
        stream,
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Content-Security-Policy: default-src 'none'; style-src 'self'; img-src 'self'; \
         font-src 'self'; frame-src 'self'\r\n\
         Cache-Control: no-cache\r\n\
         Connection: close\r\n\r\n",
        bytes.len()
    )?;
    stream.write_all(bytes)
}
