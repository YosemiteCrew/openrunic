//! What the containers are started with is what the programs read.

use std::{collections::BTreeSet, fs, sync::Mutex};

use crate::support::{routes_of, with_an_assistant};

/// The variables of a service in the file that starts the containers, and what each is set to.
///
/// It goes by the lines, so that one that is only mentioned in a comment does not count.
fn environment(service: &str) -> Vec<(String, String)> {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docker-compose.yml");
    let file = fs::read_to_string(file).unwrap();
    let mut lines = file
        .lines()
        .skip_while(|line| *line != format!("  {service}:"));
    assert!(lines.next().is_some(), "there is no service {service}");
    let ours = lines.take_while(|line| {
        line.starts_with("    ") || line.trim().is_empty() || line.starts_with("  #")
    });
    let block = ours.skip_while(|line| *line != "    environment:").skip(1);
    let block = block.take_while(|line| line.starts_with("      "));
    let entries = block.filter_map(|line| line.strip_prefix("      ")?.split_once(':'));
    let named =
        entries.filter(|(name, _)| name.chars().all(|c| c.is_ascii_uppercase() || c == '_'));
    let found: Vec<_> = named
        .map(|(name, value)| (name.to_owned(), value.trim().to_owned()))
        .collect();
    assert!(!found.is_empty(), "{service} is given nothing");
    found
}

/// What the program reads and the file does not pass on. An installation that is started with it belongs to a practice,
/// and the program takes it for one when nobody says otherwise.
const NOT_PASSED: [&str; 1] = ["OPENRUNIC_ENV"];

/// The settings of somebody who has set up everything. Most of them are only asked for when another is there.
fn everything(name: &str) -> Option<String> {
    let value = match name {
        "OPENRUNIC_AGENT_FALLBACK_BASE_URL" => "http://another-model:8000/v1",
        "OPENRUNIC_AGENT_FALLBACK_MODEL" => "another-local-model",
        "OPENRUNIC_AGENT_PHI_EGRESS" | "OPENRUNIC_AGENT_FALLBACK_PHI_EGRESS" => "configured-baa",
        "OPENRUNIC_AGENT_PHI_EGRESS_AGREEMENT" => "The agreement of 2026",
        "OPENRUNIC_AGENT_PHI_EGRESS_RESPONSIBLE_PARTY" => "The privacy officer",
        _ => return with_an_assistant(name),
    };
    Some(value.to_owned())
}

#[tokio::test]
async fn the_api_is_given_every_setting_that_it_reads() {
    let asked = Mutex::new(BTreeSet::new());
    let source = |name: &str| {
        asked.lock().unwrap().insert(name.to_owned());
        everything(name)
    };
    routes_of(source).await;

    let given: BTreeSet<_> = environment("api")
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let asked = asked.into_inner().unwrap();
    assert!(
        asked.contains("OIDC_ISSUER") && asked.len() > 24,
        "{asked:?}"
    );
    let missing: Vec<_> = asked.difference(&given).collect();
    assert_eq!(missing, NOT_PASSED);
}

/// What the pages need for signing in. They read it where they use it, and without one of these they go on with
/// the demo people, which looks like an installation that wants to.
const FOR_SIGNING_IN: [&str; 7] = [
    "OIDC_ISSUER",
    "OIDC_CLIENT_ID",
    "OIDC_REDIRECT_URI",
    "OIDC_CLIENT_SECRET",
    "OIDC_SCOPES",
    "SESSION_COOKIE_SECRET",
    "OPENRUNIC_API_INTERNAL_URL",
];

#[test]
fn the_pages_are_given_what_they_need_for_signing_in() {
    let given = environment("web");
    for name in FOR_SIGNING_IN {
        assert!(given.iter().any(|(there, _)| there == name), "{name}");
    }
}

#[test]
fn only_what_has_no_safe_value_can_keep_an_installation_from_starting() {
    // Whoever has no provider for signing in has to be able to say so by saying nothing.
    let without_a_safe_value = ["DATABASE_URL", "SESSION_COOKIE_SECRET"];
    for service in ["api", "web"] {
        for (name, value) in environment(service) {
            let may_be_required = without_a_safe_value.contains(&name.as_str());
            assert!(
                may_be_required || !value.contains(":?"),
                "{service} insists on {name}"
            );
        }
    }
}
