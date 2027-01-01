//! Browsers for the tests, and a server that says what a test wants it to say.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::Duration;

use openrunic_browser_tests::{Browser, Failure, Page, Situation};
use serde_json::{Value, json};

use crate::measured::{self, FILES};

/// Each test has one of these to itself. Starting one takes longer than most tests, so it stays for the tests after that, and
/// goes when they are over.
static BROWSERS: [Mutex<Option<Browser>>; 4] = [const { Mutex::new(None) }; 4];

/// What the servers allow a page, word for word.
const POLICY: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; \
                      font-src 'self'; img-src 'self'; connect-src 'self'; media-src 'self' blob:; \
                      form-action 'self'; frame-ancestors 'none'; base-uri 'none'";

/// The little a page needs to be seen: the stylesheet of the design system has the same rules.
const STYLES: &str = "[hidden] { display: none !important }
    .or-visually-hidden { position: absolute; width: 1px; height: 1px; overflow: hidden }
    .tall { height: 3000px }
    .low { height: 60px; overflow: auto }
    .low * { display: block; height: 30px }
    .scrim { position: fixed; inset: 0 }
    .scrim dialog { position: absolute; inset: 100px auto auto 100px; width: 400px; margin: 0 }
    [role=tooltip] { visibility: hidden }
    :hover > [role=tooltip]:not([data-closed]) { visibility: visible }";

/// What the browser asked for.
#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    /// The path and the query.
    pub address: String,
    headers: Vec<(String, String)>,
    /// What a form sent, as it was sent.
    pub body: String,
}

impl Request {
    pub fn path(&self) -> &str {
        self.address.split('?').next().unwrap_or_default()
    }

    /// What a field of the form says, wherever the form was sent.
    pub fn value(&self, name: &str) -> String {
        let (_, query) = self.address.split_once('?').unwrap_or_default();
        let pairs = query.split('&').chain(self.body.split('&'));
        let mut pairs = pairs.filter_map(|pair| pair.split_once('='));
        let value = pairs.find(|(known, _)| *known == name);
        value.map_or_else(String::new, |(_, value)| value.replace('+', " "))
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        let mut headers = self.headers.iter();
        let found = headers.find(|(known, _)| known.eq_ignore_ascii_case(name));
        found.map(|(_, value)| value.as_str())
    }

    /// `None` for a connection the browser has opened and not used.
    fn read(stream: &TcpStream) -> io::Result<Option<Self>> {
        let mut lines = BufReader::new(stream);
        let mut line = String::new();
        let mut next = |lines: &mut BufReader<&TcpStream>| {
            line.clear();
            lines.read_line(&mut line)?;
            io::Result::Ok(line.trim_end().to_owned())
        };
        let first = next(&mut lines)?;
        let mut words = first.split(' ');
        let (Some(method), Some(address)) = (words.next(), words.next()) else {
            return Ok(None);
        };
        let mut headers = Vec::new();
        while let Some((name, value)) = next(&mut lines)?.split_once(": ") {
            headers.push((name.to_owned(), value.to_owned()));
        }
        let mut request = Self {
            method: method.to_owned(),
            address: address.to_owned(),
            headers,
            body: String::new(),
        };
        let length = request.header("content-length");
        let mut body = vec![0; length.map_or(0, |length| length.parse().unwrap())];
        lines.read_exact(&mut body)?;
        request.body = String::from_utf8_lossy(&body).into_owned();
        Ok(Some(request))
    }
}

/// Something that holds an answer back until the test opens it. A test never waits for it, because an
/// answer that nobody wants any more may never get there.
#[derive(Clone, Default)]
pub struct Gate(Arc<OnceLock<()>>);

impl Gate {
    pub fn open(&self) {
        self.0.get_or_init(|| ());
    }
}

/// What the server says to that.
#[derive(Clone)]
pub struct Answer {
    status: u16,
    headers: Vec<(&'static str, String)>,
    /// How long it thinks before it says anything.
    pause: Duration,
    /// What it says bit by bit, and the pause before every bit.
    bits: Vec<(Duration, Vec<u8>)>,
    /// What has to open before the last bit.
    gate: Option<Gate>,
    is_whole: bool,
}

impl Answer {
    fn new(kind: &str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type", kind.to_owned())],
            pause: Duration::ZERO,
            bits: vec![(Duration::ZERO, body.into())],
            gate: None,
            is_whole: true,
        }
    }

    /// A page of ours.
    pub fn page(title: &str, body: &str) -> Self {
        Self::page_of_version(1, title, body)
    }

    /// The same from a server that has other files.
    pub fn page_of_version(version: u32, title: &str, body: &str) -> Self {
        let script = FILES[0].name;
        let page = Self::new(
            "text/html; charset=utf-8",
            format!(
                "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>{title}</title>\
                 <link rel=\"icon\" href=\"/icon\"><link rel=\"stylesheet\" href=\"/files/{version}.css\">\
                 <script type=\"module\" src=\"/files/{script}\"></script></head>\
                 <body data-wait=\"Loading.\">{body}</body></html>"
            ),
        );
        page.with("Content-Security-Policy", POLICY)
            .with("Cache-Control", "no-store")
    }

    /// HTML that is not from one of our servers.
    pub fn foreign_page(body: &str) -> Self {
        Self::new("text/html", body)
    }

    pub fn text(words: &str) -> Self {
        Self::new("text/plain", words)
    }

    pub fn json(value: &Value) -> Self {
        Self::new("application/json", value.to_string())
    }

    pub fn sound(file: Vec<u8>) -> Self {
        Self::new("audio/wav", file)
    }

    /// The way to another address, as after every change.
    pub fn leads_to(address: &str) -> Self {
        Self::text("").with_status(303).with("Location", address)
    }

    /// An answer in pieces, with so many milliseconds before each.
    pub fn in_pieces(bits: &[(u64, &str)]) -> Self {
        let bits = bits.iter();
        Self {
            bits: bits
                .map(|(pause, bit)| (Duration::from_millis(*pause), (*bit).into()))
                .collect(),
            ..Self::new("text/html; charset=utf-8", "")
        }
        .with("X-Openrunic-Stream", "1")
    }

    /// The connection breaks before anything is said.
    pub fn silence() -> Self {
        Self::text("").with_status(0)
    }

    pub fn with(mut self, header: &'static str, value: &str) -> Self {
        self.headers.push((header, value.to_owned()));
        self
    }

    pub fn with_status(self, status: u16) -> Self {
        Self { status, ..self }
    }

    pub fn after(self, milliseconds: u64) -> Self {
        Self {
            pause: Duration::from_millis(milliseconds),
            ..self
        }
    }

    /// The last bit of it waits for the test.
    pub fn held_back(self, gate: &Gate) -> Self {
        Self {
            gate: Some(gate.clone()),
            ..self
        }
    }

    /// The connection breaks before the end.
    pub fn broken_off(self) -> Self {
        Self {
            is_whole: false,
            ..self
        }
    }

    /// Waits until the test has opened the gate, if this is the last bit and there is one.
    fn wait_before(&self, bit: usize) {
        if let Some(gate) = self.gate.as_ref().filter(|_| bit + 1 == self.bits.len()) {
            gate.0.wait();
        }
    }

    fn write(&self, mut to: &TcpStream) -> io::Result<()> {
        thread::sleep(self.pause);
        // An answer of one bit is held back whole, so that the browser does not leave the page for it.
        self.wait_before(0);
        if self.status == 0 {
            return Ok(());
        }
        write!(to, "HTTP/1.1 {} Said\r\n", self.status)?;
        for (name, value) in &self.headers {
            write!(to, "{name}: {value}\r\n")?;
        }
        if self.status == 204 {
            return write!(to, "Connection: close\r\n\r\n");
        }
        write!(
            to,
            "Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
        )?;
        for (number, (pause, bit)) in self.bits.iter().enumerate() {
            thread::sleep(*pause);
            self.wait_before(number);
            if !bit.is_empty() {
                write!(to, "{:x}\r\n", bit.len())?;
                to.write_all(bit)?;
                write!(to, "\r\n")?;
                to.flush()?;
            }
        }
        match self.is_whole {
            true => write!(to, "0\r\n\r\n"),
            false => Ok(()),
        }
    }
}

/// A server on this computer.
pub struct Server {
    address: String,
    asked: Arc<Mutex<Vec<Request>>>,
}

impl Server {
    fn start(answer: impl Fn(&Request) -> Answer + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&asked);
        let answer = Arc::new(answer);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (answer, heard) = (Arc::clone(&answer), Arc::clone(&heard));
                thread::spawn(move || {
                    let Ok(Some(request)) = Request::read(&stream) else {
                        return;
                    };
                    let file = file(&request);
                    if file.is_none() {
                        heard.lock().unwrap().push(request.clone());
                    }
                    // Whoever asked may have gone in the meantime.
                    let _ = file.unwrap_or_else(|| answer(&request)).write(&stream);
                });
            }
        });
        Self { address, asked }
    }

    /// Every request for this path so far.
    pub fn asked(&self, path: &str) -> Vec<Request> {
        let asked = self.asked.lock().unwrap();
        asked
            .iter()
            .filter(|request| request.path() == path)
            .cloned()
            .collect()
    }
}

/// What every page needs, whatever it is about.
fn file(request: &Request) -> Option<Answer> {
    let path = request.path();
    let Some(name) = path.strip_prefix("/files/") else {
        // The browser asks for the second one when it shows something that is no page.
        return ["/icon", "/favicon.ico"]
            .contains(&path)
            .then(|| Answer::text("").with_status(204));
    };
    let ours = FILES.iter().find(|file| file.name == name);
    Some(match ours {
        Some(file) => Answer::new(file.content_type, file.bytes),
        None => Answer::new("text/css", STYLES),
    })
}

/// Opens `/` of a server that answers like this, waits until the program has started, and goes on with
/// the test. Afterwards nothing on the page may have gone wrong that the test did not expect.
pub fn on(
    answer: impl Fn(&Request) -> Answer + Send + Sync + 'static,
    test: impl FnOnce(&mut Page<'_>, &Server) -> Result<(), Failure>,
) {
    on_with("", answer, test);
}

/// The same, with a script that runs on every page before anything else does.
pub fn on_with(
    script: &str,
    answer: impl Fn(&Request) -> Answer + Send + Sync + 'static,
    test: impl FnOnce(&mut Page<'_>, &Server) -> Result<(), Failure>,
) {
    let server = Server::start(answer);
    let situation = Situation {
        address: server.address.clone(),
        patience: Duration::from_secs(20),
        limit: Duration::from_secs(120),
        ..Situation::default()
    };
    static TESTS: AtomicUsize = AtomicUsize::new(0);
    let turn = TESTS.fetch_add(1, Ordering::Relaxed) % BROWSERS.len();
    let mut browser = BROWSERS[turn]
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let browser =
        browser.get_or_insert_with(|| Browser::start(&Browser::installed().unwrap(), &[]).unwrap());
    let mut page = browser.open(&situation).unwrap();
    let source = json!({ "source": script });
    page.command("Page.addScriptToEvaluateOnNewDocument", source)
        .unwrap();
    measured::begin(&mut page).unwrap();
    let result = page
        .open("/")
        .and_then(|()| starts(&mut page))
        .and_then(|()| test(&mut page, &server))
        .and_then(|()| page.is_well())
        .and_then(|()| measured::end(&mut page));
    if let Err(failure) = result {
        let step = page.steps().last().cloned().unwrap_or_default();
        let words = page.words().unwrap_or_default();
        panic!("{failure}\n\nThe last step: {step}\n\nThe page says:\n{words}");
    }
}

/// Waits until the program has started on a page the browser has loaded.
pub fn starts(page: &mut Page<'_>) -> Result<(), Failure> {
    holds(page, "!!document.querySelector('[data-client]')")?;
    page.evaluate("window.isTheSame = true").map(drop)
}

/// Waits until this is so on the page.
pub fn holds(page: &mut Page<'_>, expression: &str) -> Result<(), Failure> {
    page.wait_until(expression, |page| Ok(page.evaluate(expression)? == true))
}

/// Waits until the browser has loaded another page in the place of the one the test began with.
pub fn is_loaded_anew(page: &mut Page<'_>) -> Result<(), Failure> {
    holds(
        page,
        "!window.isTheSame && document.readyState === 'complete'",
    )
}

/// Waits until something with this `id` has the focus.
pub fn has_focus(page: &mut Page<'_>, id: &str) -> Result<(), Failure> {
    holds(page, &format!("document.activeElement.id === '{id}'"))
}

/// What the program has had a screen reader say last.
pub fn is_said(page: &mut Page<'_>, words: &str) -> Result<(), Failure> {
    let said = "document.querySelector('[data-client]').textContent.trim()";
    holds(page, &format!("{said} === '{words}'"))
}

/// Somebody turns to another window, or comes back to this one.
pub fn look_away(page: &mut Page<'_>, is_hidden: bool) -> Result<(), Failure> {
    let script = format!(
        "Object.defineProperty(document, 'hidden', {{ value: {is_hidden}, configurable: true }});
         document.dispatchEvent(new Event('visibilitychange', {{ bubbles: true }}))"
    );
    page.evaluate(&script).map(drop)
}

/// Presses the mouse button at one place of the window and lets it go at another.
pub fn press_from_to(page: &mut Page<'_>, from: (u32, u32), to: (u32, u32)) -> Result<(), Failure> {
    for (kind, (x, y)) in [("mousePressed", from), ("mouseReleased", to)] {
        let event = json!({ "type": kind, "x": x, "y": y, "button": "left", "clickCount": 1 });
        page.command("Input.dispatchMouseEvent", event)?;
    }
    Ok(())
}

/// Lets some time pass, for what must not happen.
pub fn wait(milliseconds: u64) {
    thread::sleep(Duration::from_millis(milliseconds));
}
