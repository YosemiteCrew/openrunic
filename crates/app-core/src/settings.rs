//! What an operator decides, read from the environment once, when the server starts.

use std::fmt;

use crate::oidc::{SignInServer, random};

/// What stands in `.env.example` until somebody generates a value. Everybody can read it there, so it is no key.
const NOT_GENERATED: &str = "generate-me";

/// The settings of one server.
pub struct Settings {
    /// `HOSTNAME`: where the server listens. Everywhere, unless somebody says otherwise.
    pub host: String,
    /// `PORT`.
    pub port: u16,
    /// `OPENRUNIC_ENV`: whether this is a checkout on somebody's desk. Then, and only then, a cookie may
    /// travel over plain http, people to sign in as are offered, and a server makes up the session key that nobody has
    /// set.
    pub development: bool,
    /// `OPENRUNIC_DEMO_MODE`: whether this installation is there to be looked at.
    pub demonstration: bool,
    /// `OPENRUNIC_API_INTERNAL_URL`: where this server finds the API. No slash at the end.
    pub api: String,
    /// `OPENRUNIC_HOSTED_VOICE_...`: who reads texts aloud when the browser cannot.
    pub voice: Option<Voice>,
    /// What somebody reading the log should know: settings that are there and have no effect.
    pub remarks: Vec<String>,
    /// `SESSION_COOKIE_SECRET`, with which the cookies are sealed.
    pub(crate) secret: String,
    /// `OIDC_...`.
    pub(crate) sign_in_server: Option<SignInServer>,
}

/// A service that reads texts aloud, and the agreement under which it may be given them.
#[derive(Clone, Debug)]
pub struct Voice {
    /// The address the browser sends a text to.
    pub endpoint: String,
    /// The reference of the agreement with whoever runs it. Without one there is no such service.
    pub agreement: String,
    /// The languages it reads.
    pub languages: Vec<String>,
}

impl Settings {
    /// Reads the settings. `variable` gives what one of them is set to, `port` is what counts when none
    /// is named.
    ///
    /// A variable that is set to nothing is not set: a compose file passes on every name it knows.
    ///
    /// # Errors
    ///
    /// When the server cannot work with what it was given. The message names each variable and never
    /// what it was set to.
    pub fn read(
        port: u16,
        variable: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, SettingsError> {
        let given = |name: &str| {
            let value = variable(name)?.trim().to_owned();
            (!value.is_empty()).then_some(value)
        };
        let (mut wrong, mut remarks) = (Vec::new(), Vec::new());

        let port = match given("PORT").map(|port| port.parse()) {
            None => port,
            Some(Ok(port)) => port,
            Some(Err(_)) => {
                wrong.push(("PORT", "has to be a number up to 65535"));
                port
            }
        };
        let development = match given("OPENRUNIC_ENV").as_deref() {
            None | Some("production") => false,
            Some("development") => true,
            Some(_) => {
                wrong.push(("OPENRUNIC_ENV", "has to be production or development"));
                false
            }
        };
        let api = given("OPENRUNIC_API_INTERNAL_URL")
            .unwrap_or_else(|| "http://localhost:4000".to_owned());
        if !is_web_address(&api) {
            wrong.push((
                "OPENRUNIC_API_INTERNAL_URL",
                "has to begin with http:// or https:// and hold no password",
            ));
        }
        let mut secret = given("SESSION_COOKIE_SECRET").filter(|secret| secret != NOT_GENERATED);
        if secret.is_none() && development {
            remarks.push(
                "SESSION_COOKIE_SECRET is not set, so this server has made up a key, and every session ends when it \
                 is stopped"
                    .to_owned(),
            );
            secret = random();
        }
        let secret = secret.unwrap_or_else(|| {
            wrong.push((
                "SESSION_COOKIE_SECRET",
                "has to be set to a generated value",
            ));
            String::new()
        });
        if !wrong.is_empty() {
            return Err(SettingsError(wrong));
        }

        let sign_in_server = SignInServer::read(given, &mut remarks);
        let voice = Voice::read(given, &mut remarks);
        Ok(Self {
            host: given("HOSTNAME").unwrap_or_else(|| "0.0.0.0".to_owned()),
            port,
            development,
            demonstration: given("OPENRUNIC_DEMO_MODE").as_deref() == Some("true"),
            api: api.trim_end_matches('/').to_owned(),
            voice,
            remarks,
            secret,
            sign_in_server,
        })
    }

    /// Whether people can sign in with the sign-in server of the practice.
    #[must_use]
    pub fn has_sign_in_server(&self) -> bool {
        self.sign_in_server.is_some()
    }
}

/// Whether requests can go there. A password in an address would end up in messages.
pub(crate) fn is_web_address(address: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        address.strip_prefix(scheme).is_some_and(|rest| {
            let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
            !host.is_empty() && !host.contains('@') && !host.contains(char::is_whitespace)
        })
    })
}

impl Voice {
    /// Texts of a chart go to this service, so it needs an address and an agreement, or there is none.
    fn read(given: impl Fn(&str) -> Option<String>, remarks: &mut Vec<String>) -> Option<Self> {
        let endpoint = given("OPENRUNIC_HOSTED_VOICE_ENDPOINT");
        let agreement = given("OPENRUNIC_HOSTED_VOICE_AGREEMENT");
        let languages = given("OPENRUNIC_HOSTED_VOICE_LANGUAGES");
        if endpoint.is_none() && agreement.is_none() && languages.is_none() {
            return None;
        }
        let (Some(endpoint), Some(agreement)) = (endpoint, agreement) else {
            remarks.push(
                "OPENRUNIC_HOSTED_VOICE_ENDPOINT and OPENRUNIC_HOSTED_VOICE_AGREEMENT have to be set \
                 together, so no hosted voice is used"
                    .to_owned(),
            );
            return None;
        };
        let languages = match languages {
            None => vec!["en-GB".to_owned()],
            Some(languages) => languages
                .split(',')
                .map(str::trim)
                .filter(|language| !language.is_empty())
                .map(str::to_owned)
                .collect(),
        };
        Some(Self {
            endpoint,
            agreement,
            languages,
        })
    }
}

/// Settings a server cannot start with.
#[derive(Debug)]
pub struct SettingsError(Vec<(&'static str, &'static str)>);

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Invalid environment configuration. Fix these variables and restart: ")?;
        for (place, (name, problem)) in self.0.iter().enumerate() {
            let before = if place == 0 { "" } else { ", " };
            write!(f, "{before}{name} ({problem})")?;
        }
        Ok(())
    }
}

impl std::error::Error for SettingsError {}
