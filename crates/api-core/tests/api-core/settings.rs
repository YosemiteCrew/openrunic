//! What whoever installs this has to say, and what they are told when it is wrong.

use std::collections::HashMap;

use openrunic_api_core::settings::{Authority, Launch, Mode, Oidc, Settings, Variables};

const DATABASE: (&str, &str) = (
    "DATABASE_URL",
    "postgres://openrunic@db.example.org/openrunic",
);
const PROVIDER: [(&str, &str); 3] = [
    ("OIDC_ISSUER", "https://id.example.org/practice"),
    ("OIDC_AUDIENCE", "openrunic-api"),
    ("OIDC_JWKS_URI", "https://id.example.org/practice/keys"),
];

/// What is said about an address at which the provider cannot be asked.
const NOT_A_PROVIDER: &str = "must be a URL that starts with https://, or with http:// on your own network: a name \
                              without a dot, .local, .internal, a private address or this computer";

/// The settings, or everything that is wrong with them.
fn read(set: &[(&str, &str)]) -> Result<Settings, String> {
    let set: HashMap<_, _> = set.iter().copied().collect();
    let mut variables = Variables::new(|name| set.get(name).map(|&value| value.to_owned()));
    let settings = Settings::read(&mut variables);
    variables
        .finish()
        .map(|()| settings)
        .map_err(|wrong| wrong.to_string())
}

/// A practice with a provider and these on top of it.
fn practice(set: &[(&'static str, &'static str)]) -> Result<Settings, String> {
    read(&[&[DATABASE], &PROVIDER[..], set].concat())
}

/// What is said when these variables are wrong, and in this way.
fn wrong(said: &[(&str, &str)]) -> String {
    let mut names: Vec<_> = said.iter().map(|(name, _)| *name).collect();
    names.dedup();
    let lines: String = said
        .iter()
        .map(|(name, what)| format!("\n  {name} {what}"))
        .collect();
    let names = names.join(", ");
    format!("Invalid environment configuration. Fix these variables and restart: {names}{lines}")
}

#[test]
fn what_nobody_says_has_a_usual_value() {
    let settings = practice(&[]).ok().unwrap();
    assert_eq!((settings.mode, settings.port), (Mode::Production, 4000));
    assert_eq!(settings.database, DATABASE.1);
    let oidc = Oidc {
        issuer: PROVIDER[0].1.to_owned(),
        audience: vec!["openrunic-api".to_owned()],
        keys: PROVIDER[2].1.to_owned(),
        clock_skew: 60,
    };
    assert_eq!(settings.authority, Authority::Issuer(oidc));
    assert_eq!((settings.launch, settings.fhir_base), (None, None));
    assert_eq!(settings.origins, Vec::<String>::new());
}

#[test]
fn everything_can_be_said() {
    let settings = practice(&[
        ("OPENRUNIC_ENV", "development"),
        ("PORT", " 8080 "),
        ("OIDC_AUDIENCE", "openrunic-api, https://api.example.org ,,"),
        ("OIDC_CLOCK_SKEW_SECONDS", "0"),
        (
            "OIDC_AUTHORIZATION_ENDPOINT",
            "https://id.example.org/authorize",
        ),
        ("OIDC_TOKEN_ENDPOINT", "https://id.example.org/token"),
        ("OPENRUNIC_FHIR_BASE_URL", "https://emr.example.org/fhir//"),
        (
            "OPENRUNIC_ALLOWED_ORIGINS",
            "https://emr.example.org, http://localhost:3000",
        ),
        // The provider counts when both are there.
        ("OPENRUNIC_AUTH_MODE", "demo-tokens"),
    ]);
    let settings = settings.ok().unwrap();
    assert_eq!((settings.mode, settings.port), (Mode::Development, 8080));
    let Authority::Issuer(oidc) = &settings.authority else {
        panic!("the provider was forgotten");
    };
    assert_eq!(oidc.audience, ["openrunic-api", "https://api.example.org"]);
    assert_eq!(oidc.clock_skew, 0);
    let launch = Launch {
        authorization_endpoint: "https://id.example.org/authorize".to_owned(),
        token_endpoint: "https://id.example.org/token".to_owned(),
    };
    assert_eq!(settings.launch, Some(launch));
    assert_eq!(
        settings.fhir_base.as_deref(),
        Some("https://emr.example.org/fhir")
    );
    assert_eq!(
        settings.origins,
        ["https://emr.example.org", "http://localhost:3000"]
    );
}

#[test]
fn a_variable_that_is_blank_has_not_been_set() {
    let blank = [
        ("OPENRUNIC_ENV", ""),
        ("PORT", " "),
        ("OIDC_CLOCK_SKEW_SECONDS", ""),
        ("OIDC_AUTHORIZATION_ENDPOINT", ""),
        ("OIDC_TOKEN_ENDPOINT", "  "),
        ("OPENRUNIC_FHIR_BASE_URL", "\t"),
        ("OPENRUNIC_ALLOWED_ORIGINS", " , "),
        ("OPENRUNIC_AUTH_MODE", ""),
    ];
    let settings = practice(&blank).ok().unwrap();
    assert_eq!((settings.mode, settings.port), (Mode::Production, 4000));
    assert_eq!((settings.launch, settings.fhir_base), (None, None));
    assert_eq!(settings.origins, Vec::<String>::new());
    // A provider that is only half there is a mistake, and three blank lines are none.
    let blank = [
        DATABASE,
        ("OIDC_ISSUER", ""),
        ("OIDC_AUDIENCE", ","),
        ("OIDC_JWKS_URI", " "),
    ];
    let demo = [&blank[..], &[("OPENRUNIC_AUTH_MODE", "demo-tokens")]].concat();
    assert_eq!(read(&demo).ok().unwrap().authority, Authority::DemoTokens);
}

#[test]
fn the_api_does_not_start_without_a_database() {
    let refused = wrong(&[("DATABASE_URL", "must be set for the API to reach Postgres")]);
    assert_eq!(read(&PROVIDER).err().unwrap(), refused);
    let blank = practice(&[("DATABASE_URL", "  ")]);
    assert_eq!(blank.err().unwrap(), refused);
}

#[test]
fn everything_that_is_wrong_is_said_at_once_and_never_the_value() {
    let set = [
        ("OPENRUNIC_ENV", "prod"),
        ("PORT", "0"),
        ("DATABASE_URL", "mysql://db.example.org/practice-7391"),
        ("OIDC_ISSUER", "id.example.org"),
        ("OIDC_AUDIENCE", "openrunic-api"),
        ("OIDC_JWKS_URI", "ftp://id.example.org/keys"),
        ("OIDC_CLOCK_SKEW_SECONDS", "601"),
        ("OPENRUNIC_AUTH_MODE", "none"),
        ("OPENRUNIC_FHIR_BASE_URL", "/fhir"),
        ("OPENRUNIC_ALLOWED_ORIGINS", "*"),
    ];
    let url = "must be a URL that starts with http:// or https://";
    let origins = "must be addresses such as https://emr.example.org, with commas between them and \
                   without a path, a slash at the end or a *";
    let expected = wrong(&[
        ("OPENRUNIC_ENV", "must be production or development"),
        ("PORT", "must be a whole number from 1 to 65535"),
        (
            "DATABASE_URL",
            "must be a postgres:// or postgresql:// connection string",
        ),
        ("OIDC_ISSUER", url),
        ("OIDC_JWKS_URI", NOT_A_PROVIDER),
        (
            "OIDC_CLOCK_SKEW_SECONDS",
            "must be a whole number from 0 to 600",
        ),
        ("OPENRUNIC_AUTH_MODE", "can only be demo-tokens"),
        ("OPENRUNIC_FHIR_BASE_URL", url),
        ("OPENRUNIC_ALLOWED_ORIGINS", origins),
    ]);
    let said = read(&set).err().unwrap();
    assert_eq!(said, expected);
    assert!(!said.contains("7391"), "{said}");
}

#[test]
fn a_number_is_a_whole_one_within_its_limits() {
    for (port, is_one) in [
        ("1", true),
        ("65535", true),
        ("65536", false),
        ("-1", false),
        ("80.5", false),
        ("0x50", false),
        ("eighty", false),
    ] {
        assert_eq!(practice(&[("PORT", port)]).is_ok(), is_one, "{port}");
    }
    assert!(practice(&[("OIDC_CLOCK_SKEW_SECONDS", "600")]).is_ok());
}

/// Otherwise a practice would be open to everybody who has read the list of demo tokens.
#[test]
fn an_installation_says_who_signs_its_people_in() {
    let said = read(&[DATABASE]).err().unwrap();
    let what = "must be demo-tokens for an installation without real patients, unless the OIDC_* \
                settings name an identity provider";
    assert_eq!(said, wrong(&[("OPENRUNIC_AUTH_MODE", what)]));
    let demo = read(&[DATABASE, ("OPENRUNIC_AUTH_MODE", "demo-tokens")])
        .ok()
        .unwrap();
    assert_eq!(
        (demo.authority, demo.mode),
        (Authority::DemoTokens, Mode::Production)
    );
    let development = read(&[DATABASE, ("OPENRUNIC_ENV", "development")])
        .ok()
        .unwrap();
    assert_eq!(development.authority, Authority::DemoTokens);

    // Half of a provider is not one, and the demo tokens do not step in for it.
    let missing = "is missing: OIDC_ISSUER, OIDC_AUDIENCE, OIDC_JWKS_URI are set together or not at \
                   all";
    for (left_out, (name, _)) in PROVIDER.iter().enumerate() {
        let mut set = vec![DATABASE, ("OPENRUNIC_AUTH_MODE", "demo-tokens")];
        set.extend(
            PROVIDER
                .iter()
                .enumerate()
                .filter(|(at, _)| *at != left_out)
                .map(|(_, set)| *set),
        );
        assert_eq!(read(&set).err().unwrap(), wrong(&[(name, missing)]));
    }
    let only = [DATABASE, PROVIDER[1], ("OPENRUNIC_ENV", "development")];
    let said = read(&only).err().unwrap();
    assert_eq!(
        said,
        wrong(&[("OIDC_ISSUER", missing), ("OIDC_JWKS_URI", missing)])
    );
}

#[test]
fn a_program_can_only_be_started_from_a_chart_with_both_addresses_and_a_provider() {
    let authorization = (
        "OIDC_AUTHORIZATION_ENDPOINT",
        "https://id.example.org/authorize",
    );
    let token = ("OIDC_TOKEN_ENDPOINT", "https://id.example.org/token");
    let missing = "is missing: OIDC_AUTHORIZATION_ENDPOINT and OIDC_TOKEN_ENDPOINT are set together \
                   or not at all";
    assert_eq!(
        practice(&[authorization]).err().unwrap(),
        wrong(&[(token.0, missing)])
    );
    assert_eq!(
        practice(&[token]).err().unwrap(),
        wrong(&[(authorization.0, missing)])
    );
    let demo = [
        DATABASE,
        ("OPENRUNIC_AUTH_MODE", "demo-tokens"),
        authorization,
        token,
    ];
    let needs = "needs OIDC_ISSUER, OIDC_AUDIENCE, OIDC_JWKS_URI as well";
    assert_eq!(
        read(&demo).err().unwrap(),
        wrong(&[(authorization.0, needs)])
    );
}

/// Everybody's token is judged by what the provider says there, and other programs send people to the other two.
#[test]
fn a_provider_is_reached_over_https_or_in_the_own_network() {
    let names = [
        "OIDC_JWKS_URI",
        "OIDC_AUTHORIZATION_ENDPOINT",
        "OIDC_TOKEN_ENDPOINT",
    ];
    for (address, is_one) in [
        ("https://id.example.org/there", true),
        ("https://localhost:8443/there", true),
        ("http://localhost:8080/there", true),
        ("http://127.0.0.1:8080/there", true),
        ("http://[::1]:8080/there", true),
        // Another container, which is where it is most often when it has no https.
        ("http://identity:8080/there", true),
        ("http://id.internal/there", true),
        ("http://10.0.0.5/there", true),
        ("http://id.example.org/there", false),
        ("http://localhost.example.org/there", false),
        ("http://192.0.2.7/there", false),
        ("ftp://localhost/there", false),
        ("localhost:8080/there", false),
        ("id.example.org/there", false),
    ] {
        let said = practice(&names.map(|name| (name, address))).err();
        let expected = (!is_one).then(|| wrong(&names.map(|name| (name, NOT_A_PROVIDER))));
        assert_eq!(said, expected, "{address}");
    }
}

#[test]
fn a_website_is_named_the_way_a_browser_names_it() {
    for (written, read) in [
        ("https://emr.example.org", "https://emr.example.org"),
        ("https://emr.example.org:443", "https://emr.example.org"),
        ("http://emr.example.org:80", "http://emr.example.org"),
        (
            "https://emr.example.org:8443",
            "https://emr.example.org:8443",
        ),
    ] {
        let settings = practice(&[("OPENRUNIC_ALLOWED_ORIGINS", written)])
            .ok()
            .unwrap();
        assert_eq!(settings.origins, [read]);
    }
    for written in [
        "https://emr.example.org/",
        "https://emr.example.org/app",
        "https://EMR.example.org",
        "https://*.example.org",
        "emr.example.org",
        "null",
        "ftp://emr.example.org",
        "https://emr.example.org, https://portal.example.org/",
    ] {
        assert!(
            practice(&[("OPENRUNIC_ALLOWED_ORIGINS", written)]).is_err(),
            "{written}"
        );
    }
}

#[test]
fn the_log_says_who_may_sign_in_unless_everybody_expects_it() {
    let said = practice(&[]).ok().unwrap().announcement().unwrap();
    let issuer = "https://id.example.org/practice";
    assert_eq!(
        said,
        format!("  openrunic-api: bearer tokens are verified against {issuer}\n")
    );
    let demo = [DATABASE, ("OPENRUNIC_AUTH_MODE", "demo-tokens")];
    let said = read(&demo).ok().unwrap().announcement().unwrap();
    assert!(said.contains("OPENRUNIC_AUTH_MODE=demo-tokens"), "{said}");
    assert!(
        said.contains("This deployment has NO authentication."),
        "{said}"
    );
    let development = [DATABASE, ("OPENRUNIC_ENV", "development")];
    assert_eq!(read(&development).ok().unwrap().announcement(), None);
}

#[test]
fn the_log_says_when_the_keys_come_over_http_from_another_computer() {
    let who =
        "  openrunic-api: bearer tokens are verified against https://id.example.org/practice\n";
    let how = "  openrunic-api: its keys (OIDC_JWKS_URI) come over http from another computer in your own \
               network\n";
    for (keys, is_said) in [
        ("https://id.example.org/keys", false),
        ("https://identity:8443/keys", false),
        ("http://127.0.0.1:8080/keys", false),
        ("http://localhost:8080/keys", false),
        ("http://identity:8080/keys", true),
        ("http://10.0.0.5/keys", true),
    ] {
        let settings = practice(&[("OIDC_JWKS_URI", keys)]).ok().unwrap();
        let expected = [who, how][..=usize::from(is_said)].concat();
        assert_eq!(settings.announcement(), Some(expected), "{keys}");
    }
}

#[test]
fn a_group_of_routes_reads_its_own_settings_from_the_same_place() {
    let mut variables = Variables::new(|name| (name == "SHOP_URL").then(|| "shop".to_owned()));
    assert_eq!(variables.url("SHOP_URL").as_deref(), Some("shop"));
    assert_eq!(variables.number("SHOP_SHEETS", 1..=9, 4), 4);
    assert_eq!(variables.text("SHOP_NAME"), None);
    assert_eq!(variables.list("SHOP_COLOURS"), Vec::<String>::new());
    variables.wrong("SHOP_NAME", "must be set when SHOP_URL is");
    let said = variables.finish().unwrap_err().to_string();
    let url = "must be a URL that starts with http:// or https://";
    let name = "must be set when SHOP_URL is";
    assert_eq!(said, wrong(&[("SHOP_URL", url), ("SHOP_NAME", name)]));
}
