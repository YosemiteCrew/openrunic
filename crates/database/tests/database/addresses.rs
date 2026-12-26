//! Which addresses are understood, and that none is ever repeated.

use std::net::TcpListener;

use deadpool_postgres::{PoolError, TimeoutType};
use openrunic_database::{Database, Error, testing};
use uuid::Uuid;

use crate::support::connect;

fn refused(address: &str) -> String {
    match Database::at(address) {
        Ok(_) => panic!("{address} was accepted"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn an_address_may_say_these_things() {
    // The password is an `@`, written the way an address should have it.
    let server = "postgresql://openrunic_app:%40@db.example.com:5432/openrunic";
    for options in [
        "",
        "?",
        "?schema=public",
        "?schema=public&sslmode=disable",
        "?options=-c%20openrunic.app_role%3Dmy_role&application_name=api",
        "?connect_timeout=3",
    ] {
        assert!(
            Database::at(&format!("{server}{options}")).is_ok(),
            "{options}"
        );
    }
    assert!(Database::at("postgres://localhost/openrunic").is_ok());
}

#[tokio::test]
async fn a_password_may_be_pasted_into_an_address_as_it_is() {
    let administrator = connect(testing::OWNER).await;
    let role = format!("openrunic_test_{}", Uuid::now_v7().simple());
    let create = format!("SET ROLE NONE; CREATE ROLE {role} LOGIN PASSWORD 'p@s:s@'");
    administrator.batch_execute(&create).await.unwrap();
    let address = testing::address(&role).await.unwrap();
    let (_, host) = address.rsplit_once('@').unwrap();
    // The second is the same password the way an address should have it.
    for password in ["p@s:s@", "p%40s%3As%40"] {
        let address = format!("postgresql://{role}:{password}@{host}");
        let answer = Database::at(&address).unwrap().ping().await;
        assert!(answer.is_ok(), "{password}: {answer:?}");
    }
    let drop = format!("DROP ROLE {role}");
    administrator.batch_execute(&drop).await.unwrap();
}

#[test]
fn an_address_that_cannot_be_used_says_why_without_repeating_it() {
    let known = "the address of the database has an option that is not known; those that are: \
                 application_name, connect_timeout, options, schema=public, sslmode, sslrootcert";
    let mode = "the address of the database has an sslmode that is not known; use disable or \
                verify-full";
    for (address, expected) in [
        (
            "",
            "the address of the database has to start with postgres:// or postgresql://",
        ),
        (
            "mysql://root:secret@db/openrunic",
            "the address of the database has to start with postgres:// or postgresql://",
        ),
        (
            "postgres://user:secret@db:port/openrunic",
            "the address of the database is not one",
        ),
        ("postgres://user:secret@db/openrunic?sslcert=secret", known),
        ("postgres://user:secret@db/openrunic?schema=secret", known),
        // A question mark that nobody escaped cuts the password in two.
        ("postgres://user:a?b@db/openrunic", known),
        // It would encrypt without knowing for whom.
        (
            "postgres://user:secret@db/openrunic?sslmode=no-verify",
            mode,
        ),
        (
            "postgres://user:secret@db/openrunic?sslrootcert=/no/secret.pem",
            "the address of the database names a sslrootcert without a certificate in it",
        ),
    ] {
        let refused = refused(address);
        assert_eq!(refused, expected);
        assert!(!refused.contains("cret"), "{refused}");
    }
}

#[tokio::test]
async fn a_database_that_is_not_there_is_not_a_reason_to_stop() {
    // Nothing listens on this port, and that is noticed when something is asked for.
    let database = Database::at("postgres://user:secret@127.0.0.1:1/openrunic").unwrap();
    let error = database.ping().await.unwrap_err();
    assert!(matches!(error, Error::Unavailable(_)), "{error}");
    assert!(!error.to_string().contains("secret"), "{error}");
    let expected = "no connection to the database: error connecting to server: ";
    assert!(error.to_string().starts_with(expected), "{error}");
    let error = database.practice(Uuid::now_v7()).await.err().unwrap();
    assert!(matches!(error, Error::Unavailable(_)), "{error}");

    testing::database().await.unwrap().ping().await.unwrap();
}

#[tokio::test]
async fn a_database_that_does_not_answer_is_not_waited_for_for_ever() {
    // The system lets everybody in who comes to this port, and then nobody says a word to them.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("postgres://user@{}/openrunic", silent.local_addr().unwrap());
    let error = Database::at(&address).unwrap().ping().await.unwrap_err();
    let expected = "no connection to the database: it did not answer in time";
    assert_eq!(error.to_string(), expected);
}

#[test]
fn a_busy_application_is_told_apart_from_a_database_that_is_away() {
    let error = Error::from(PoolError::Timeout(TimeoutType::Wait));
    let expected = "no connection to the database: all are in use";
    assert_eq!(error.to_string(), expected);
}

#[tokio::test]
async fn encryption_that_was_asked_for_is_never_left_out() {
    // The server for tests has no certificate, so there is no connection rather than an open one.
    let address = testing::address(testing::APPLICATION).await.unwrap();
    for mode in ["prefer", "require", "verify-ca", "verify-full"] {
        let database = Database::at(&format!("{address}&sslmode={mode}")).unwrap();
        let error = database.ping().await.unwrap_err().to_string();
        assert!(error.contains("TLS"), "{mode}: {error}");
    }
}
