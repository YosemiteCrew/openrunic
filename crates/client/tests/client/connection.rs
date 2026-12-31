use openrunic_client::connection::Connection::{self, Degraded, Offline, Online};

#[test]
fn a_server_that_answers_is_online() {
    assert_eq!(Connection::read(true, Some(200)), Online);
    assert_eq!(Connection::read(true, Some(204)), Online);
}

#[test]
fn a_server_that_answers_and_cannot_work_is_degraded() {
    assert_eq!(Connection::read(true, Some(503)), Degraded);
}

#[test]
fn whatever_did_not_come_from_the_server_counts_as_no_answer() {
    for status in [
        None,
        Some(0),
        Some(302),
        Some(404),
        Some(500),
        Some(502),
        Some(504),
    ] {
        assert_eq!(Connection::read(true, status), Offline, "{status:?}");
    }
}

#[test]
fn a_browser_without_a_network_is_offline_whatever_the_last_answer_was() {
    for status in [Some(200), Some(503), None] {
        assert_eq!(Connection::read(false, status), Offline, "{status:?}");
    }
}

#[test]
fn every_state_has_the_name_the_pages_use() {
    assert_eq!(
        [Online, Degraded, Offline].map(Connection::name),
        ["online", "degraded", "offline"]
    );
}
