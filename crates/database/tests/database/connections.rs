//! What every connection is set to, how long anybody waits for it, and what becomes of a dead one.

use std::{future::pending, sync::Arc, time::Duration};

use openrunic_database::{
    Database, Error, Filter, Practice,
    tables::{
        practice::Organisation,
        records::{ConsentGrant, ConsentScope},
        registration::Patient,
    },
    testing::{self, APPLICATION},
};
use serde_json::json;
use tokio::{
    io::copy_bidirectional,
    net::{TcpListener, TcpStream},
    sync::Notify,
    time::{Instant, pause, resume, sleep, timeout},
};
use uuid::Uuid;

use crate::support::{Opened, connect_to};

/// Longer than anything here may take.
const HOUR: Duration = Duration::from_secs(3600);

/// The Postgres for tests with a network in between that can forget its connections. It tells
/// neither side, so they stay open and nothing comes through any more.
struct Network {
    database: Database,
    forget: Arc<Notify>,
}

impl Network {
    async fn new() -> Self {
        let address = testing::address(APPLICATION).await.unwrap();
        let (login, rest) = address.split_once('@').unwrap();
        let (server, name) = rest.split_once('/').unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let near = listener.local_addr().unwrap();
        let (server, forget) = (server.to_owned(), Arc::new(Notify::new()));
        let is_forgotten = Arc::clone(&forget);
        tokio::spawn(async move {
            while let Ok((mut client, _)) = listener.accept().await {
                let mut server = TcpStream::connect(&server).await.unwrap();
                let is_forgotten = Arc::clone(&is_forgotten);
                tokio::spawn(async move {
                    tokio::select! {
                        _ = copy_bidirectional(&mut client, &mut server) => {}
                        () = is_forgotten.notified() => pending().await,
                    }
                });
            }
        });
        let database = Database::at(&format!("{login}@{near}/{name}")).unwrap();
        Self { database, forget }
    }
}

async fn count(practice: &Practice) -> Result<u64, Error> {
    practice.count::<Patient>(&Filter::default()).await
}

/// Changes the patient of a practice, which nobody else can do until that is over.
async fn change(practice: &Practice) -> Result<Vec<Patient>, Error> {
    let change = json!({ "preferredName": "Tess" });
    practice.update(&Filter::default(), &change).await
}

#[tokio::test]
async fn what_a_server_is_set_to_makes_no_difference() {
    let opened = Opened::new().await;
    let set = "%20-c%20timezone%3DAsia/Kolkata%20-c%20search_path%3Dnowhere";
    let address = async |role| testing::address(role).await.unwrap() + set;
    let open = Database::at(&address(APPLICATION).await).unwrap();
    let open = open.practice(opened.id).await.unwrap();
    let grant = json!({ "patientId": opened.patient.id, "scope": ConsentScope::Research });
    let grant: ConsentGrant = open.insert(&grant).await.unwrap();
    // The database filled in the first and this crate the second.
    let apart = grant.effective_from.duration_since(*grant.created_at);
    assert!(apart.abs() < jiff::SignedDuration::from_secs(30), "{apart}");
    // Whoever administers the server may count the practices in it.
    let administrator = Database::at(&address("none").await).unwrap();
    assert!(administrator.practices().await.unwrap() > 0);
}

#[tokio::test]
async fn a_statement_that_takes_too_long_is_refused() {
    let opened = Opened::new().await;
    let (busy, waiting) = (opened.open().await, opened.open().await);
    change(&busy).await.unwrap();
    let refused = change(&waiting).await.unwrap_err().to_string();
    let expected = "the database refused: canceling statement due to statement timeout (57014)";
    assert_eq!(refused, expected);
}

/// The database sees to that when it is told to. Waiting for it would take as long as all the other
/// tests, so this only makes sure that it is told, with a row that says so.
#[tokio::test]
async fn a_practice_that_is_left_open_does_not_keep_anybody_waiting_for_good() {
    let address = testing::empty().await.unwrap();
    let database = Database::at(&address).unwrap();
    database.migrate(APPLICATION).await.unwrap();
    let says = r#"ALTER TABLE "Organisation" ALTER COLUMN "slug"
        SET DEFAULT current_setting('idle_in_transaction_session_timeout')"#;
    let owner = connect_to(&address).await;
    owner.batch_execute(says).await.unwrap();
    let open = database.practice(Uuid::now_v7()).await.unwrap();
    let practice = json!({ "name": "Testville Clinic" });
    let practice: Organisation = open.insert(&practice).await.unwrap();
    assert_eq!(practice.slug, "30s");
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn a_connection_that_does_not_answer_makes_room_for_another() {
    let (opened, network) = (Opened::new().await, Network::new().await);
    let mut all = Vec::new();
    // As many as there can be.
    for _ in 0..10 {
        all.push(network.database.practice(opened.id).await.unwrap());
    }
    network.forget.notify_waiters();
    pause();
    let answer = timeout(HOUR, count(all.last().unwrap())).await;
    let refused = answer.expect("an answer").unwrap_err().to_string();
    assert_eq!(refused, "no connection to the database: it does not answer");
    drop(all);
    sleep(Duration::from_secs(11)).await;
    resume();
    let open = network.database.practice(opened.id).await.unwrap();
    assert_eq!(count(&open).await.unwrap(), 1);
}

#[tokio::test]
async fn a_dead_connection_is_not_asked_twice_whether_the_database_answers() {
    let network = Network::new().await;
    network.database.ping().await.unwrap();
    network.forget.notify_waiters();
    pause();
    let answer = timeout(HOUR, network.database.ping()).await;
    assert!(answer.expect("an answer").is_err());
    resume();
    network.database.ping().await.unwrap();
}

#[tokio::test]
async fn whoever_counts_the_practices_gets_an_answer_as_well() {
    let network = Network::new().await;
    network.database.ping().await.unwrap();
    network.forget.notify_waiters();
    pause();
    let answer = timeout(HOUR, network.database.practices()).await;
    assert!(answer.expect("an answer").is_err());
}

#[tokio::test]
async fn a_connection_that_nobody_used_for_a_while_is_not_used_again() {
    let network = Network::new().await;
    network.database.ping().await.unwrap();
    network.forget.notify_waiters();
    sleep(Duration::from_secs(10)).await;
    let answer = timeout(HOUR, network.database.ping()).await;
    answer.expect("an answer").unwrap();
}

#[tokio::test]
async fn an_address_may_say_how_long_to_wait_for_a_connection() {
    // It takes a connection, and never says anything on it.
    let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = silent.local_addr().unwrap();
    for (option, seconds) in [
        ("", 5),
        ("?connect_timeout=4", 4),
        ("?connect_timeout=60", 60),
    ] {
        let database = Database::at(&format!("postgres://user@{address}/openrunic{option}"));
        let database = database.unwrap();
        let start = Instant::now();
        let answer = tokio::spawn(async move { database.ping().await });
        // A clock that is stopped runs ahead as soon as there is nothing to do, so not before this.
        let _connection = silent.accept().await.unwrap();
        pause();
        let error = answer.await.unwrap().unwrap_err();
        assert!(matches!(error, Error::Unavailable(_)), "{error}");
        assert_eq!(start.elapsed().as_secs(), seconds, "{option}");
        resume();
    }
}

/// The first is an address for documentation, where nobody ever answers.
#[tokio::test]
async fn a_server_is_reached_at_its_other_address_when_one_is_dead() {
    let address = testing::address(APPLICATION).await.unwrap();
    let address = address.replacen('@', "@192.0.2.1,", 1);
    let address = address.replace("connect_timeout=60", "connect_timeout=8");
    Database::at(&address).unwrap().ping().await.unwrap();
}

#[tokio::test]
async fn whoever_keeps_a_change_is_not_left_waiting_for_good_either() {
    let (opened, network) = (Opened::new().await, Network::new().await);
    let open = network.database.practice(opened.id).await.unwrap();
    network.forget.notify_waiters();
    pause();
    let start = Instant::now();
    let answer = timeout(HOUR, open.commit()).await;
    assert!(answer.expect("an answer").is_err());
    // Not earlier, because nobody knows then whether it was kept.
    assert_eq!(start.elapsed().as_secs(), 60);
}
