//! What every connection is set to, how long anybody waits for it, and what becomes of a dead one.

use std::{
    env,
    future::pending,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    time::Duration,
};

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
    io::{AsyncReadExt, AsyncWriteExt, copy, copy_bidirectional},
    net::{TcpListener, TcpStream},
    sync::Notify,
    time::{Instant, pause, resume, sleep, timeout},
};
use uuid::Uuid;

use crate::{
    audit::registered,
    support::{Opened, ask, connect_to, new_patient},
};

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
        let (listener, address, server) = in_between(&address).await;
        let forget = Arc::new(Notify::new());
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
        let database = Database::at(&address).unwrap();
        Self { database, forget }
    }
}

/// Somewhere to connect to in place of the Postgres at an address, the address that leads there, and
/// where that Postgres is.
async fn in_between(address: &str) -> (TcpListener, String, String) {
    let (login, rest) = address.split_once('@').unwrap();
    let (server, name) = rest.split_once('/').unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let near = listener.local_addr().unwrap();
    let address = format!("{login}@{near}/{name}");
    (listener, address, server.to_owned())
}

/// The Postgres at an address, behind a network that breaks when it has carried so many messages from
/// us, and is whole again for the next connection only when there were not that many.
async fn breaking_after(address: &str, messages: usize) -> Database {
    let (listener, address, server) = in_between(address).await;
    let left = Arc::new(AtomicUsize::new(messages));
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let server = TcpStream::connect(&server).await.unwrap();
            let left = Arc::clone(&left);
            tokio::spawn(async move {
                let (mut from_us, mut to_us) = client.into_split();
                let (mut from_it, mut to_it) = server.into_split();
                let ask = async {
                    let mut message = vec![0; 1 << 20];
                    while let Ok(length @ 1..) = from_us.read(&mut message).await {
                        let one_less = |left: usize| left.checked_sub(1);
                        if left.try_update(SeqCst, SeqCst, one_less).is_err() {
                            break;
                        }
                        to_it.write_all(&message[..length]).await.unwrap();
                    }
                };
                tokio::select! {
                    () = ask => {}
                    _ = copy(&mut from_it, &mut to_us) => {}
                }
            });
        }
    });
    Database::at(&address).unwrap()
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
async fn whoever_waits_too_long_for_a_row_hears_that_somebody_is_busy_with_it() {
    let opened = Opened::new().await;
    let (busy, waiting) = (opened.open().await, opened.open().await);
    change(&busy).await.unwrap();
    let refused = change(&waiting).await.unwrap_err();
    assert!(refused.busy());
    let expected = "the database refused: canceling statement due to lock timeout (55P03)";
    assert_eq!(refused.to_string(), expected);
}

/// Everybody before them is quick enough, and all of them together are not.
#[tokio::test]
async fn whoever_is_too_far_back_in_the_queue_for_a_row_hears_the_same() {
    let opened = Opened::new().await;
    let this = Filter::default().is("id", opened.patient.id);
    let first = opened.open().await;
    let (second, last) = (opened.open().await, opened.open().await);
    first.hold::<Patient>(&this).await.unwrap();
    let first = async {
        sleep(Duration::from_secs(3)).await;
        first.commit().await
    };
    let last = async {
        // The other one is in the queue by then.
        sleep(Duration::from_millis(500)).await;
        last.hold::<Patient>(&this).await
    };
    let (first, held, refused) = tokio::join!(first, second.hold::<Patient>(&this), last);
    first.unwrap();
    held.unwrap();
    assert!(refused.unwrap_err().busy());
    let expected = "somebody else had the row all the time";
    assert_eq!(Error::Busy.to_string(), expected);
}

#[tokio::test]
async fn one_of_two_who_wait_for_each_other_hears_the_same() {
    let opened = Opened::new().await;
    let (one, other) = (opened.open().await, opened.open().await);
    let second = new_patient("OR-100483");
    let second = other.insert::<Patient>(&second).await.unwrap().id;
    other.commit().await.unwrap();
    let other = opened.open().await;
    let [this, that] = [opened.patient.id, second].map(|id| Filter::default().is("id", id));
    one.hold::<Patient>(&this).await.unwrap();
    other.hold::<Patient>(&that).await.unwrap();
    let (first, last) = tokio::join!(one.hold::<Patient>(&that), other.hold::<Patient>(&this));
    let refused = first.err().or(last.err()).unwrap();
    assert!(refused.busy());
    let expected = "the database refused: deadlock detected (40P01)";
    assert_eq!(refused.to_string(), expected);
}

/// There is nobody else here: the statement itself takes that long.
#[tokio::test]
async fn a_statement_that_takes_too_long_is_refused() {
    let address = testing::empty().await.unwrap();
    let database = Database::at(&address).unwrap();
    database.migrate(APPLICATION).await.unwrap();
    let slow = r#"ALTER TABLE "Organisation" ALTER COLUMN "slug" SET DEFAULT pg_sleep(60)::text"#;
    let owner = connect_to(&address).await;
    owner.batch_execute(slow).await.unwrap();
    let open = database.practice(Uuid::now_v7()).await.unwrap();
    let practice = json!({ "name": "Testville Clinic" });
    let refused = open.insert::<Organisation>(&practice).await.unwrap_err();
    assert!(!refused.busy());
    let expected = "the database refused: canceling statement due to statement timeout (57014)";
    assert_eq!(refused.to_string(), expected);
    drop(open);
    testing::discard(&address).await.unwrap();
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

/// A network breaks when it likes. Each of these is asked again and again, and gets one message further
/// each time, so that it breaks at every point there is.
#[tokio::test]
async fn whoever_loses_the_database_hears_so_and_leaves_nothing_half_done() {
    let address = testing::empty().await.unwrap();
    let owner = connect_to(&address).await;
    let is_lost = |error: Error| {
        let text = error.to_string();
        let lost = ["no connection to the", "the connection to the"];
        assert!(lost.iter().any(|lost| text.contains(lost)), "{text}");
        // None of what an answer to somebody could be made of, because nothing was refused.
        assert_eq!((error.taken(), error.dangling()), (None, None));
        assert!(!error.busy() && !error.unfit());
    };

    let ledger = r#"SELECT "migration_name" FROM "_prisma_migrations" ORDER BY 1"#;
    let mut migrated = 0;
    let steps = async {
        for messages in 0.. {
            let database = breaking_after(&address, messages).await;
            match database.migrate(APPLICATION).await {
                Ok(_) => return messages,
                Err(error) => is_lost(error),
            }
            // What is written down as finished is there, and nothing that is not.
            let done = ask(&owner, ledger).await.unwrap_or_default().len();
            assert!(done >= migrated, "{done} after {migrated}");
            migrated = done;
        }
        unreachable!()
    };
    assert!(steps.await > 10);

    for messages in 0.. {
        let database = breaking_after(&address, messages).await;
        match database.practices().await {
            Ok(practices) => {
                assert_eq!(practices, 0);
                break;
            }
            Err(error) => is_lost(error),
        }
    }

    let practices = r#"SELECT count(*) FROM "Organisation""#;
    for messages in 0.. {
        let database = breaking_after(&address, messages).await;
        let id = Uuid::now_v7();
        let everything = async {
            let open = database.practice(id).await?;
            let practice = json!({ "id": id, "name": "Testville Clinic", "slug": "testville" });
            open.insert::<Organisation>(&practice).await?;
            let patient: Patient = open.insert(&new_patient("OR-100482")).await?;
            change(&open).await?;
            open.hold::<Patient>(&Filter::default()).await?;
            open.values::<Patient, String>("mrn", &Filter::default())
                .await?;
            assert_eq!(count(&open).await?, 1);
            open.record([&registered(&patient)]).await?;
            open.commit().await
        };
        match everything.await {
            Ok(()) => break,
            Err(error) => is_lost(error),
        }
        let kept = ask(&owner, practices).await.unwrap();
        assert_eq!(kept, [Some("0".to_owned())], "after {messages}");
    }
    testing::discard(&address).await.unwrap();
}

/// Whoever works on this runs the tests a hundred times a day, and every one of them leaves a practice
/// behind.
#[tokio::test]
async fn a_test_database_is_made_anew_when_it_is_full_and_nobody_uses_it() {
    let address = testing::empty().await.unwrap();
    let is_there = async || Database::at(&address).unwrap().ping().await.is_ok();

    testing::discard_above(&address, 1 << 30).await.unwrap();
    assert!(is_there().await, "it has room");

    let database = Database::at(&address).unwrap();
    database.ping().await.unwrap();
    testing::discard_above(&address, 0).await.unwrap();
    database.ping().await.unwrap();

    drop(database);
    // Postgres takes a moment to notice that somebody has gone.
    timeout(Duration::from_secs(60), async {
        while is_there().await {
            sleep(Duration::from_millis(50)).await;
            testing::discard_above(&address, 0).await.unwrap();
        }
    })
    .await
    .unwrap();
}

/// Tests that were left out would look as if they had passed.
#[test]
fn without_a_postgres_for_tests_they_fail_and_say_what_is_missing() {
    let one = "connections::a_server_is_reached_at_its_other_address_when_one_is_dead";
    let ended = Command::new(env::current_exe().unwrap())
        .args(["--exact", one])
        .env_remove("DATABASE_URL")
        .output()
        .unwrap();
    assert!(!ended.status.success());
    let said = String::from_utf8(ended.stdout).unwrap();
    assert!(said.contains("set DATABASE_URL"), "{said}");
}
