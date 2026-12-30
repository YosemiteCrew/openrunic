//! A database can go away at any moment: it is started again, or a cable is pulled. Whoever asked is told that
//! it did not work, nothing is half written, and the log says why.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use openrunic_api::testing;
use openrunic_api_core::{
    Principal,
    testing::{Answered, Demo},
};
use openrunic_database::{
    Filter,
    tables::financial::Statement,
    testing::{APPLICATION, address},
};
use openrunic_schema::Instant as Moment;
use serde_json::{Value, json};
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

/// A practice whose server finds the database at the other end of a wire.
struct Practice {
    far: Demo,
    wire: Wire,
    books: Books,
    /// Everything that is written down there by now.
    written: Vec<String>,
    /// What should not have happened.
    wrong: Vec<String>,
}

impl Practice {
    async fn of(api: &Demo) -> Self {
        let wire = Wire::new().await;
        wire.allow(usize::MAX, Duration::ZERO);
        let routes = testing::routes().await.unwrap();
        let far = api.reaching(&wire.address, routes).await.unwrap().quietly();
        let books = Books::of(&[api.practice]).await;
        Self {
            far,
            wire,
            written: books.read().await,
            books,
            wrong: Vec::new(),
        }
    }

    /// Asks for the same again and again, and each time the database goes away one statement later, until that no
    /// longer matters. This is the last answer.
    async fn asked(&mut self, ask: &Ask, who: &Principal, away: Duration) -> Answered {
        let person = self.far.signed_in(who.clone());
        let looks = ask.method == "GET" || ONLY_LOOKED_UP.contains(&ask.route.as_str());
        let mut statements = 0;
        loop {
            let lines = self.far.log().len();
            self.wire.allow(statements, away);
            let answer = ask.of(&person).await;
            let after = self.books.read().await;
            let (broke, changed) = (self.wire.broke(), after != self.written);
            self.written = after;
            let is_right = match answer.status {
                200..400 => changed || looks || !broke,
                _ => !changed,
            };
            let mut log = self.far.log().split_off(lines).into_iter();
            if !is_right || broke && !log.any(|line| line.contains("connection")) {
                let wrong = format!("{} {statements}: {answer}", ask.name());
                self.wrong.push(wrong);
            }
            if answer.status < 500 || !broke {
                return answer;
            }
            statements += 1;
        }
    }
}

/// Asks every one of these routes while the database goes away for so long.
async fn whenever_it_goes_away(away: Duration, asks: impl Fn(&Ask) -> bool) {
    let api = testing::start().await.unwrap();
    let mut practice = Practice::of(&api).await;
    let doctor = everything(&api, api.practice, OKAFOR).await;
    let chart = Chart::new(&practice.far, doctor).await;
    practice.written = practice.books.read().await;
    for ask in chart.asks().into_iter().filter(asks) {
        practice.asked(&ask, chart.whoever_may(&ask), away).await;
    }
    assert!(practice.wrong.is_empty(), "{}", practice.wrong.join("\n"));
}

#[tokio::test]
async fn nothing_is_half_written_when_a_connection_to_the_database_is_lost() {
    whenever_it_goes_away(Duration::ZERO, |ask| ask.method != "GET").await;
}

#[tokio::test]
async fn nothing_is_shown_by_halves_when_the_database_goes_away() {
    whenever_it_goes_away(Duration::from_secs(1), |ask| ask.method == "GET").await;
}

/// A payment and the balance of its statement belong together, and so do a service that comes back, or costs more, and that
/// balance. An earlier version made this statement, so it is worked out first what it asked for, from everything that was
/// entered since.
#[tokio::test]
async fn a_balance_is_written_together_with_what_changes_it() {
    let api = testing::start_on(Moment::now().day(), &|_| None);
    let api = api.await.unwrap();
    let filter = Filter::default().is("balanceCents", 7_500);
    let statement = api.rows::<Statement>(&filter).await.unwrap().remove(0);
    let lines = format!("/bff/v0/statements/{}/lines", statement.id);
    let biller = api.principal("biller");
    let lines = api.signed_in(biller.clone()).get(&lines).await;
    let lines: Value = lines.json().unwrap();
    let [paid, removed] = [0, 1].map(|place| &lines["data"][0]["open"][place]["chargeItemId"]);

    // The last notice was long ago, so the next one is due.
    let there = api.open().await.unwrap();
    let same = Filter::default().is("id", statement.id);
    let last = json!({ "dunningCycle": 1, "lastNoticeAt": "2026-01-01T00:00:00.000Z" });
    there.update::<Statement>(&same, &last).await.unwrap();
    there.commit().await.unwrap();

    let mut practice = Practice::of(&api).await;
    let mut done = async |method: &str, route: &str, id: &Value, body: Value| {
        let ask = Ask {
            method: method.to_owned(),
            route: route.to_owned(),
            path: format!("/bff/v0{route}").replace("{id}", id.as_str().unwrap_or_default()),
            body: Some(body),
        };
        let answer = practice.asked(&ask, &biller, Duration::ZERO).await;
        let wrong = practice.wrong.join("\n");
        assert!(wrong.is_empty(), "{wrong}");
        assert!([200, 201].contains(&answer.status), "{route}: {answer}");
        let answer: Value = answer.json().unwrap();
        let now = api.rows::<Statement>(&same).await.unwrap().remove(0);
        (answer["id"].clone(), now.balance_cents)
    };
    let reason = json!({ "voidReason": "Entered twice." });
    let (_, says) = done("POST", "/charges/{id}/void", removed, reason).await;
    assert_eq!(says, 7_500);
    let payment = json!({
        "patientId": statement.patient_id, "source": "PATIENT", "method": "CASH", "status": "POSTED",
        "amountCents": 300, "settles": true, "allocations": [{
            "patientId": statement.patient_id, "chargeItemId": paid, "amountCents": 300,
        }],
    });
    let (payment, says) = done("POST", "/payments", &Value::Null, payment).await;
    assert_eq!(says, 5_000);
    let (_, says) = done("POST", "/charges/{id}/restore", removed, json!({})).await;
    assert_eq!(says, 7_200);
    // It had cost 78 dollars. What it costs more now waits for the next statement.
    let price = json!({ "unitPriceCents": 7_900, "totalPriceCents": 7_900 });
    let (_, says) = done("PATCH", "/charges/{id}", paid, price).await;
    assert_eq!(says, 7_200);
    let by_mail = json!({ "deliveredVia": "PRINT" });
    let bill = json!(statement.id);
    let (_, says) = done("POST", "/statements/{id}/notice", &bill, by_mail).await;
    assert_eq!(says, 7_200);
    let back = json!({ "settles": true });
    let (_, says) = done("POST", "/payments/{id}/void", &payment, back).await;
    assert_eq!(says, 7_500);
}
