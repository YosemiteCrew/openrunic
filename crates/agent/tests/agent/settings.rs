//! What an operator can set, and what it takes before anything leaves the practice.

use openrunic_agent::{Limits, Provider, Rate, Settings};

use super::support::{AGREED, LOCAL, PRICES, REMOTE, source};

fn read(settings: &[&[(&str, &str)]]) -> Result<Option<Settings>, String> {
    Settings::read(source(&settings.concat())).map_err(|reason| reason.to_string())
}

/// The settings, when there is nothing wrong with them.
fn enabled(settings: &[&[(&str, &str)]]) -> Settings {
    read(settings).unwrap().unwrap()
}

/// What is wrong with them.
fn refused(settings: &[&[(&str, &str)]]) -> String {
    read(settings).unwrap_err()
}

#[test]
fn without_a_word_from_anybody_there_is_no_assistant() {
    assert!(read(&[]).unwrap().is_none());
    // A line somebody left empty in a file says nothing either.
    let empty = [
        ("OPENRUNIC_AGENT_BASE_URL", "  "),
        ("OPENRUNIC_AGENT_MODEL", ""),
    ];
    assert!(read(&[&empty]).unwrap().is_none());
    // Nor does a key alone.
    assert!(
        read(&[&[("OPENRUNIC_AGENT_API_KEY", "k")]])
            .unwrap()
            .is_none()
    );
}

#[test]
fn half_of_it_is_refused_and_not_completed() {
    let reason = "Both OPENRUNIC_AGENT_BASE_URL and OPENRUNIC_AGENT_MODEL are required. Half a \
                  configuration is not a configuration.";
    for half in LOCAL {
        assert_eq!(refused(&[&[half]]), reason);
    }
}

#[test]
fn a_model_on_the_practices_own_network_needs_nothing_else() {
    let Settings {
        model,
        rate,
        limits,
    } = enabled(&[&LOCAL]);
    assert_eq!(model.provider, Provider::OpenAiCompatible);
    assert_eq!(model.address, "http://model:8000/v1");
    assert_eq!(model.host, "model:8000");
    assert_eq!(model.model, "a-local-model");
    assert!(model.key.is_none());
    assert!(!model.leaves_deployment);
    assert_eq!(rate, Rate::default());
    assert_eq!((limits.daily_cents, limits.monthly_cents), (2_000, 40_000));
}

#[test]
fn what_is_around_a_value_does_not_matter() {
    let settings = [
        ("OPENRUNIC_AGENT_BASE_URL", " http://model:8000/v1// "),
        ("OPENRUNIC_AGENT_MODEL", "\u{feff}\ta-local-model\u{a0}\n"),
        ("OPENRUNIC_AGENT_PROVIDER", " anthropic "),
    ];
    let model = enabled(&[&settings]).model;
    assert_eq!(model.address, "http://model:8000/v1");
    assert_eq!(model.model, "a-local-model");
    assert_eq!(model.provider, Provider::Anthropic);
}

#[test]
fn an_address_has_to_be_one_that_can_be_asked() {
    for (address, wrong) in [
        ("not a url", "is not a URL."),
        // What is meant is a machine and a port. What it says is something else.
        ("localhost:8000/v1", "must begin with http:// or https://."),
        ("ftp://model/v1", "must begin with http:// or https://."),
    ] {
        let settings = [
            ("OPENRUNIC_AGENT_BASE_URL", address),
            ("OPENRUNIC_AGENT_MODEL", "m"),
        ];
        assert_eq!(
            refused(&[&settings]),
            format!("OPENRUNIC_AGENT_BASE_URL {wrong}")
        );
    }
}

#[test]
fn a_key_in_the_address_is_refused_and_not_repeated() {
    let told = format!("{}{}", "told", "to-nobody");
    for address in [
        format!("https://{told}@models.example.com/v1"),
        format!("https://somebody:{told}@models.example.com/v1"),
        format!("https://models.example.com/v1?key={told}"),
        format!("https://models.example.com/v1#{told}"),
    ] {
        let settings = [
            ("OPENRUNIC_AGENT_BASE_URL", address.as_str()),
            ("OPENRUNIC_AGENT_MODEL", "m"),
        ];
        let reason = refused(&[&settings, &AGREED]);
        assert_eq!(
            reason,
            "OPENRUNIC_AGENT_BASE_URL must be an address and nothing more: no user name, no password \
             and nothing after a question mark. A key goes into OPENRUNIC_AGENT_API_KEY."
        );
        assert!(!reason.contains(&told));
    }
}

#[test]
fn a_key_does_not_print() {
    let told = format!("{}{}", "told", "to-nobody");
    let settings = enabled(&[&LOCAL, &[("OPENRUNIC_AGENT_API_KEY", &told)]]);
    assert!(settings.model.key.is_some());
    let printed = format!("{settings:?}");
    assert!(printed.contains("Key"), "{printed}");
    assert!(!printed.contains(&told), "{printed}");
}

#[test]
fn only_two_formats_are_spoken() {
    assert_eq!(
        refused(&[&LOCAL, &[("OPENRUNIC_AGENT_PROVIDER", "Anthropic")]]),
        "OPENRUNIC_AGENT_PROVIDER must be one of openai-compatible, anthropic."
    );
}

#[test]
fn a_model_outside_the_practice_needs_an_agreement_and_somebody_who_answers_for_it() {
    assert_eq!(
        refused(&[&REMOTE]),
        "https://models.example.com/v1 is not on this deployment's own network, so it must declare \
         OPENRUNIC_AGENT_PHI_EGRESS=configured-baa and name the agreement. The agent subsystem will \
         not start; nothing else is affected."
    );
    // Each of the three is needed, and the key makes no difference.
    let key = [("OPENRUNIC_AGENT_API_KEY", "k")];
    let names = "Sending health data to https://models.example.com/v1 requires \
                 OPENRUNIC_AGENT_PHI_EGRESS_AGREEMENT and \
                 OPENRUNIC_AGENT_PHI_EGRESS_RESPONSIBLE_PARTY. One variable must not be able to start \
                 health data flowing.";
    assert_eq!(refused(&[&REMOTE, &key, &AGREED[..1]]), names);
    assert_eq!(refused(&[&REMOTE, &key, &AGREED[..2]]), names);
    assert_eq!(refused(&[&REMOTE, &AGREED[..1], &AGREED[2..]]), names);
    assert_ne!(refused(&[&REMOTE, &AGREED[1..]]), names);

    let model = enabled(&[&REMOTE, &AGREED, &PRICES]).model;
    assert!(model.leaves_deployment);
    assert_eq!(model.host, "models.example.com");
}

#[test]
fn nobody_can_say_that_a_public_address_is_their_own() {
    assert_eq!(
        refused(&[&REMOTE, &[("OPENRUNIC_AGENT_PHI_EGRESS", "none")]]),
        "OPENRUNIC_AGENT_PHI_EGRESS=none claims data never leaves the deployment, but \
         https://models.example.com/v1 is not on this deployment's own network."
    );
    assert_eq!(
        refused(&[&LOCAL, &[("OPENRUNIC_AGENT_PHI_EGRESS", "maybe")]]),
        "OPENRUNIC_AGENT_PHI_EGRESS must be one of none, configured-baa, unreviewed."
    );
    // Somebody may say that even their own endpoint sends things on. Then they need the agreement too.
    assert!(refused(&[&LOCAL, &AGREED[..1]]).starts_with("Sending health data to"));
    let model = enabled(&[&LOCAL, &AGREED, &PRICES]).model;
    assert!(model.leaves_deployment);
    // And somebody may leave it open. Then nobody has decided, wherever the endpoint is.
    let open = [("OPENRUNIC_AGENT_PHI_EGRESS", "unreviewed")];
    assert_eq!(
        refused(&[&LOCAL, &open]),
        "OPENRUNIC_AGENT_PHI_EGRESS=unreviewed says that nobody has decided yet whether data may go \
         to http://model:8000/v1. The agent subsystem will not start; nothing else is affected."
    );
    assert_eq!(refused(&[&REMOTE, &open]), refused(&[&REMOTE]));
}

#[test]
fn what_cannot_be_shown_to_be_on_the_own_network_is_outside() {
    let is_local = |host: &str| {
        let address = format!("http://{host}:8000/v1");
        let settings = [
            ("OPENRUNIC_AGENT_BASE_URL", address.as_str()),
            ("OPENRUNIC_AGENT_MODEL", "m"),
        ];
        read(&[&settings]).is_ok()
    };
    // The two endings that are only ever given out inside a network.
    for ending in ["local", "internal"] {
        assert!(is_local(&format!("model.{ending}")), "{ending}");
    }
    for host in [
        "localhost",
        "LOCALHOST",
        "model",
        "127.0.0.1",
        "127.8.0.1",
        "10.0.0.7",
        "192.168.1.20",
        "172.16.0.1",
        "172.31.255.254",
        "[::1]",
    ] {
        assert!(is_local(host), "{host}");
    }
    for host in [
        "models.example.com",
        "local.example.com",
        "modellocal.example",
        "8.8.8.8",
        "11.0.0.1",
        "192.169.0.1",
        "172.15.255.255",
        "172.32.0.1",
        "169.254.1.1",
        "0.0.0.0",
        "[2001:db8::1]",
        "10.0.0.7.example.com",
    ] {
        assert!(!is_local(host), "{host}");
    }
}

#[test]
fn a_spare_has_to_be_where_the_first_one_is() {
    let spare = [
        ("OPENRUNIC_AGENT_FALLBACK_BASE_URL", "http://spare:8000/v1"),
        ("OPENRUNIC_AGENT_FALLBACK_MODEL", "a-spare-model"),
    ];
    // It is looked at, and the first one stays the one that is asked.
    assert_eq!(enabled(&[&LOCAL, &spare]).model.host, "model:8000");

    let hosted = [
        (
            "OPENRUNIC_AGENT_FALLBACK_BASE_URL",
            "https://b.example.com/v1",
        ),
        spare[1],
        ("OPENRUNIC_AGENT_FALLBACK_PHI_EGRESS", "configured-baa"),
    ];
    let differs = "The fallback endpoint has a different egress posture from the primary one. Going \
                   from a local endpoint to a hosted one because of an outage would be a breach. Name one \
                   of the same kind, or leave it out: it is checked and not asked yet.";
    assert_eq!(refused(&[&LOCAL, &AGREED[1..], &hosted]), differs);
    assert_eq!(refused(&[&REMOTE, &AGREED, &spare]), differs);
    assert!(
        enabled(&[&REMOTE, &AGREED, &PRICES, &hosted])
            .model
            .leaves_deployment
    );

    // Everything that is asked of the first one is asked of it.
    let half =
        "Both OPENRUNIC_AGENT_FALLBACK_BASE_URL and OPENRUNIC_AGENT_FALLBACK_MODEL are required.";
    assert!(refused(&[&LOCAL, &spare[1..]]).starts_with(half));
    assert!(refused(&[&LOCAL, &spare[..1]]).starts_with(half));
    let broken = [("OPENRUNIC_AGENT_FALLBACK_BASE_URL", "nowhere"), spare[1]];
    assert_eq!(
        refused(&[&LOCAL, &broken]),
        "OPENRUNIC_AGENT_FALLBACK_BASE_URL is not a URL."
    );
    assert!(
        refused(&[&REMOTE, &AGREED, &hosted[..2]])
            .contains("must declare OPENRUNIC_AGENT_FALLBACK_PHI_EGRESS=configured-baa")
    );
}

#[test]
fn a_model_of_somebody_else_does_not_run_without_its_price() {
    let reason = |address: &str| {
        format!(
            "Both OPENRUNIC_AGENT_INPUT_PRICE_CENTS and OPENRUNIC_AGENT_OUTPUT_PRICE_CENTS are \
             required with {address}: what a million tokens cost, in whole cents. Without them no \
             budget would ever be used up."
        )
    };
    let [input, output] = PRICES;
    for prices in [&[][..], &[input], &[output]] {
        let remote = refused(&[&REMOTE, &AGREED, prices]);
        assert_eq!(remote, reason("https://models.example.com/v1"));
    }
    let rate = Rate {
        input: 300,
        output: 1_500,
    };
    assert_eq!(enabled(&[&REMOTE, &AGREED, &PRICES]).rate, rate);
    // One of the practice's own can have a price too, but not half of one.
    assert_eq!(enabled(&[&LOCAL, &PRICES]).rate, rate);
    for price in PRICES {
        let local = refused(&[&LOCAL, &[price]]);
        assert_eq!(local, reason("http://model:8000/v1"));
    }
}

#[test]
fn a_price_and_a_budget_are_whole_numbers_of_cents() {
    let settings = [
        ("OPENRUNIC_AGENT_DAILY_BUDGET_CENTS", "150"),
        ("OPENRUNIC_AGENT_MONTHLY_BUDGET_CENTS", "0"),
    ];
    let Limits {
        daily_cents,
        monthly_cents,
        tool_calls,
        tools,
        output_tokens,
        input_characters,
        turns,
        wall_clock,
    } = enabled(&[&LOCAL, &settings]).limits;
    assert_eq!((daily_cents, monthly_cents), (150, 0));
    assert_eq!((tool_calls, tools), (5, 10));
    assert_eq!((output_tokens, input_characters, turns), (2048, 8000, 40));
    assert_eq!(wall_clock.as_secs(), 60);

    for budget in ["1.5", "-1", "+5", "1e3", "0x10", "ten", "007", "5 000"] {
        for name in [settings[0].0, settings[1].0, PRICES[0].0, PRICES[1].0] {
            let reason = refused(&[&LOCAL, &[(name, budget)]]);
            assert_eq!(reason, format!("{name} must be a whole number of cents."));
        }
    }
}
