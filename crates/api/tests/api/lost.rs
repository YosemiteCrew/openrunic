//! A database can go away at any moment: it is started again, or a cable is pulled. Whoever asked is told that
//! it did not work, nothing is half written, and the log says why.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use openrunic_api::testing;
use openrunic_database::testing::{APPLICATION, address};
use tokio::{
    io::{self, AsyncReadExt as _, AsyncWriteExt as _},
    net::{TcpListener, TcpStream},
    select, spawn,
};
use url::Url;

use crate::{
    asks::{Ask, Chart},
    support::{Books, OKAFOR, everything},
};

/// What still gets through to the database.
#[derive(Default)]
struct Line {
    statements: usize,
    broke: Option<Instant>,
    /// How long it stays broken.
    away: Duration,
}

impl Line {
    fn is_there(&self) -> bool {
        self.broke.is_none_or(|broke| broke.elapsed() >= self.away)
    }

    /// Whether one more statement gets through. The first one too many breaks the line.
    fn takes_another(&mut self) -> bool {
        if self.statements == 0 && self.broke.is_none() {
            self.broke = Some(Instant::now());
            return false;
        }
        self.statements = self.statements.saturating_sub(1);
        self.is_there()
    }
}

/// Stands between a server and its database, and hangs up when a test says so.
struct Wire {
    address: String,
    line: Arc<Mutex<Line>>,
}

impl Wire {
    async fn new() -> Self {
        let mut address = Url::parse(&address(APPLICATION).await.unwrap()).unwrap();
        let host = address.host_str().unwrap().to_owned();
        let database = (host, address.port().unwrap_or(5432));
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        address.set_host(Some("127.0.0.1")).unwrap();
        address.set_port(Some(port)).unwrap();
        let line: Arc<Mutex<Line>> = Arc::default();
        let of_all = Arc::clone(&line);
        spawn(async move {
            while let Ok((server, _)) = listener.accept().await {
                if !of_all.lock().unwrap().is_there() {
                    continue;
                }
                let database = TcpStream::connect(&database).await.unwrap();
                let line = Arc::clone(&of_all);
                spawn(async move {
                    let (asks, mut hears) = server.into_split();
                    let (mut answers, takes) = database.into_split();
                    // Whichever ends first ends the other, so both sides see that nobody is there any more.
                    select! {
                        _ = carry(asks, takes, &line) => {}
                        _ = io::copy(&mut answers, &mut hears) => {}
                    }
                });
            }
        });
        Self {
            address: address.into(),
            line,
        }
    }

    /// Lets as many statements through from now on, and none after that for a while.
    fn allow(&self, statements: usize, away: Duration) {
        *self.line.lock().unwrap() = Line {
            statements,
            broke: None,
            away,
        };
    }

    fn broke(&self) -> bool {
        self.line.lock().unwrap().broke.is_some()
    }
}

/// Carries what a server says to its database, message by message. A `Q` is a whole statement, and an `S` ends
/// one that was sent in parts, of which nothing is done without it.
async fn carry(
    mut asks: impl io::AsyncRead + Unpin,
    mut takes: impl io::AsyncWrite + Unpin,
    line: &Mutex<Line>,
) -> io::Result<()> {
    // The first message has no letter in front of it.
    let mut letter = Vec::new();
    loop {
        let length = asks.read_u32().await?;
        let mut rest = vec![0; length as usize - 4];
        asks.read_exact(&mut rest).await?;
        // What is undone is undone in the background, and can belong to the request before this one.
        let counts = letter == b"S" || letter == b"Q" && !rest.starts_with(b"ROLLBACK");
        if counts && !line.lock().unwrap().takes_another() {
            return Ok(());
        }
        let message = [letter, length.to_be_bytes().to_vec(), rest].concat();
        takes.write_all(&message).await?;
        letter = vec![asks.read_u8().await?];
    }
}

/// What is asked with a POST and changes nothing.
const ONLY_LOOKED_UP: [&str; 4] = [
    "/coverage/{id}/eligibility",
    "/immunisations/registry/message",
    "/medications/screen",
    "/telehealth/{id}/join",
];

/// Asks for the same again and again, and each time the database goes away one statement later, until that no
/// longer matters.
async fn whenever_it_goes_away(away: Duration, asks: impl Fn(&Ask) -> bool) {
    let api = testing::start().await.unwrap();
    let wire = Wire::new().await;
    wire.allow(usize::MAX, away);
    let routes = testing::routes().await.unwrap();
    let far = api.reaching(&wire.address, routes).await.unwrap().quietly();
    let chart = Chart::new(&far, everything(&api, api.practice, OKAFOR).await).await;
    let books = Books::of(&[api.practice]).await;
    let mut before = books.read().await;
    let mut wrong = Vec::new();
    for ask in chart.asks().into_iter().filter(asks) {
        let person = far.signed_in(chart.whoever_may(&ask).clone());
        let looks = ask.method == "GET" || ONLY_LOOKED_UP.contains(&ask.route.as_str());
        for statements in 0.. {
            let lines = far.log().len();
            wire.allow(statements, away);
            let answer = ask.of(&person).await;
            let after = books.read().await;
            let (broke, changed) = (wire.broke(), after != before);
            before = after;
            let is_right = match answer.status {
                200..400 => changed || looks || !broke,
                _ => !changed,
            };
            let mut log = far.log().split_off(lines).into_iter();
            if !is_right || broke && !log.any(|line| line.contains("connection")) {
                wrong.push(format!("{} {statements}: {answer}", ask.name()));
            }
            if answer.status < 500 || !broke {
                break;
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[tokio::test]
async fn nothing_is_half_written_when_a_connection_to_the_database_is_lost() {
    whenever_it_goes_away(Duration::ZERO, |ask| ask.method != "GET").await;
}

#[tokio::test]
async fn nothing_is_shown_by_halves_when_the_database_goes_away() {
    whenever_it_goes_away(Duration::from_secs(1), |ask| ask.method == "GET").await;
}
