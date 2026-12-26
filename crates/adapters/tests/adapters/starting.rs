//! An installation that cannot work is found out when it starts, with somebody watching.

use std::sync::Arc;

use openrunic_adapters::{
    AdapterError, Capability, Erx, Failure, MisconfiguredReason, Secrets,
    erx::ErxConfig,
    issue_paths,
    mock::{self, Options},
    secrets,
};
use openrunic_schema::read;
use serde_json::json;

use crate::support::{CALLBACK_SECRET, Memory, change, config, now, sent};

/// What becomes of an installation with such a prescription network.
fn start(config: &ErxConfig) -> Result<Secrets, AdapterError> {
    now(secrets::<dyn Erx>(config, &Memory::default()))
}

/// Why it does not start.
fn refused(reason: MisconfiguredReason, fields: &[&str]) -> AdapterError {
    let issue_paths = fields.iter().map(ToString::to_string).collect();
    AdapterError {
        capability: Capability::Erx,
        operation: "init",
        failure: Failure::Misconfigured {
            reason,
            issue_paths,
        },
    }
}

#[test]
fn a_configuration_has_no_room_for_a_secret() {
    let mut inline = sent(&config::<dyn Erx>());
    assert!(read::<ErxConfig>(inline.clone()).is_ok());
    change(&mut inline, json!({ "apiKey": "written out" }));
    let problems = read::<ErxConfig>(inline).unwrap_err();
    assert_eq!(issue_paths(&problems), ["$"]);
}

#[test]
fn an_adapter_starts_with_the_secrets_that_its_configuration_refers_to() {
    let found = start(&config::<dyn Erx>()).ok().unwrap();
    assert_eq!(found.credential, "synthetic-credential");
    assert_eq!(found.callback.as_deref(), Some(CALLBACK_SECRET.as_str()));

    let without_callbacks = ErxConfig {
        callback_secret_ref: None,
        ..config::<dyn Erx>()
    };
    assert_eq!(start(&without_callbacks).ok().unwrap().callback, None);
}

#[test]
fn a_configuration_that_breaks_a_rule_is_refused_by_the_names_of_its_fields() {
    let config = ErxConfig {
        timeout_ms: 0,
        base_url: Some("nowhere".to_owned()),
        ..config::<dyn Erx>()
    };
    let error = start(&config).err().unwrap();
    assert_eq!(
        error,
        refused(MisconfiguredReason::Schema, &["timeoutMs", "baseUrl"])
    );
}

#[test]
fn nothing_starts_without_a_secret_that_it_needs() {
    let lost = "secret://nobody-has-this";
    for (credential, callback, field) in [
        (lost, "secret://callback-signing", "credentialRef"),
        (
            "secret://empty",
            "secret://callback-signing",
            "credentialRef",
        ),
        ("secret://partner-credential", lost, "callbackSecretRef"),
        (
            "secret://partner-credential",
            "secret://empty",
            "callbackSecretRef",
        ),
        (lost, lost, "credentialRef"),
    ] {
        let config = ErxConfig {
            credential_ref: credential.to_owned(),
            callback_secret_ref: Some(callback.to_owned()),
            ..config::<dyn Erx>()
        };
        let error = start(&config).err().unwrap();
        assert_eq!(
            error,
            refused(MisconfiguredReason::SecretUnresolved, &[field])
        );
    }
}

#[test]
fn a_start_is_one_line_in_the_log_and_has_no_value_in_it() {
    let host = Arc::new(Memory::default());
    let config = config::<dyn Erx>();
    let started = now(mock::Erx::start(&config, host.clone(), Options::default()));
    assert!(started.is_ok());
    let expected = json!([{ "level": "info", "code": "adapter.initialized", "capability": "erx" }]);
    assert_eq!(sent(&*host.log.lock().unwrap()), expected);
}

#[test]
fn a_partner_that_does_not_start_says_so_and_writes_nothing() {
    let host = Arc::new(Memory::default());
    let config = ErxConfig {
        credential_ref: "secret://nobody-has-this".to_owned(),
        ..config::<dyn Erx>()
    };
    let started = now(mock::Erx::start(&config, host.clone(), Options::default()));
    let expected = refused(MisconfiguredReason::SecretUnresolved, &["credentialRef"]);
    assert_eq!(started.err().unwrap(), expected);
    assert!(host.log.lock().unwrap().is_empty());
}
