//! How far away an address is, as far as it says so itself.

use openrunic_schema::{Place, is_https_or_within};
use url::Url;

#[test]
fn what_cannot_be_shown_to_be_inside_is_outside() {
    for (place, hosts) in [
        (
            Place::ThisComputer,
            &["localhost", "LOCALHOST", "127.0.0.1", "127.8.0.1", "[::1]"][..],
        ),
        (
            Place::OwnNetwork,
            &[
                "identity",
                "10.0.0.7",
                "172.16.0.1",
                "172.31.255.254",
                "192.168.1.20",
            ],
        ),
        (
            Place::Outside,
            &[
                "id.example.org",
                "localhost.example.org",
                "local.example.org",
                "idlocal.example",
                "10.0.0.7.example.org",
                "0.0.0.0",
                "11.0.0.1",
                "169.254.1.1",
                "172.15.255.255",
                "172.32.0.1",
                "192.0.2.7",
                "192.169.0.1",
                "[2001:db8::1]",
            ],
        ),
    ] {
        for host in hosts {
            let address = Url::parse(&format!("http://{host}:8080/there")).unwrap();
            assert_eq!(Place::of(&address), place, "{host}");
        }
    }
    for ending in ["local", "internal"] {
        let address = Url::parse(&format!("http://id.{ending}:8080/there")).unwrap();
        assert_eq!(Place::of(&address), Place::OwnNetwork, "{ending}");
    }
}

#[test]
fn without_https_an_address_leads_no_further_than_it_may() {
    for (address, on_this_computer, in_the_network) in [
        ("https://id.example.org/there", true, true),
        ("HTTPS://id.example.org/there", true, true),
        ("http://localhost:8080/there", true, true),
        ("http://identity:8080/there", false, true),
        ("http://id.example.org/there", false, false),
        ("ftp://localhost/there", false, false),
        ("localhost:8080/there", false, false),
        ("id.example.org/there", false, false),
        ("https://", false, false),
        ("", false, false),
    ] {
        let within = |place| is_https_or_within(address, place);
        assert_eq!(within(Place::ThisComputer), on_this_computer, "{address}");
        assert_eq!(within(Place::OwnNetwork), in_the_network, "{address}");
    }
}
