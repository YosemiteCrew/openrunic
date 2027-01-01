//! What whoever installs this has to say, in environment variables.
//!
//! Everything that is wrong is named at once, so that one restart is enough to fix it. A value is
//! never repeated: the address of the database has a password in it.

use std::{collections::BTreeSet, error::Error, fmt, ops::RangeInclusive, str::FromStr};

use openrunic_database::Database;
use openrunic_schema::{Place, is_https_or_within};
use url::Url;

/// Finds what is written under a name.
type Source<'a> = Box<dyn Fn(&str) -> Option<String> + 'a>;

/// The variables as somebody wrote them, and what is wrong with them so far.
///
/// A group of routes with settings of its own reads them from here too, and says what is wrong in the
/// same place. One that is empty or only spaces counts as not set, because that is what a line looks
/// like that nobody filled in.
pub struct Variables<'a> {
    source: Source<'a>,
    wrong: Vec<(&'static str, String)>,
}

impl<'a> Variables<'a> {
    /// Reads from the environment, `|name| std::env::var(name).ok()`, or from a test.
    pub fn new(source: impl Fn(&str) -> Option<String> + 'a) -> Self {
        Self {
            source: Box::new(source),
            wrong: Vec::new(),
        }
    }

    /// What is written there.
    #[must_use]
    pub fn text(&self, name: &str) -> Option<String> {
        let text = (self.source)(name)?;
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }

    /// A whole number between two others, or this one when nothing is written there.
    pub fn number<N: Copy + FromStr + PartialOrd + fmt::Display>(
        &mut self,
        name: &'static str,
        range: RangeInclusive<N>,
        default: N,
    ) -> N {
        let Some(text) = self.text(name) else {
            return default;
        };
        text.parse()
            .ok()
            .filter(|number| range.contains(number))
            .unwrap_or_else(|| {
                let (least, most) = (range.start(), range.end());
                self.wrong(
                    name,
                    format!("must be a whole number from {least} to {most}"),
                );
                default
            })
    }

    /// An address on the web.
    pub fn url(&mut self, name: &'static str) -> Option<String> {
        let text = self.text(name)?;
        let known = Url::parse(&text).is_ok_and(|url| matches!(url.scheme(), "http" | "https"));
        if !known {
            self.wrong(name, "must be a URL that starts with http:// or https://");
        }
        Some(text)
    }

    /// An address of the provider.
    fn provider_url(&mut self, name: &'static str) -> Option<String> {
        let text = self.text(name)?;
        if !is_for_a_provider(&text) {
            let what = "must be a URL that starts with https://, or with http:// on your own network: \
                        a name without a dot, .local, .internal, a private address or this computer";
            self.wrong(name, what);
        }
        Some(text)
    }

    /// What is written there, between commas.
    #[must_use]
    pub fn list(&self, name: &str) -> Vec<String> {
        let text = self.text(name).unwrap_or_default();
        let entries = text.split(',').map(str::trim);
        let entries = entries.filter(|entry| !entry.is_empty());
        entries.map(str::to_owned).collect()
    }

    /// Notes that something is wrong with a variable. The sentence goes on after its name.
    pub fn wrong(&mut self, name: &'static str, what: impl Into<String>) {
        self.wrong.push((name, what.into()));
    }

    /// Everything that was wrong, once everybody has read their settings.
    ///
    /// # Errors
    ///
    /// When anything was.
    pub fn finish(self) -> Result<(), Misconfigured> {
        if self.wrong.is_empty() {
            Ok(())
        } else {
            Err(Misconfigured(self.wrong))
        }
    }
}

/// Whether the provider may be at this address. What it says there decides who somebody is, so nobody outside may read or
/// change it on the way. In a practice it is often another container, and has no https there.
pub(crate) fn is_for_a_provider(address: &str) -> bool {
    is_https_or_within(address, Place::OwnNetwork)
}

/// What is wrong with the settings.
#[derive(Debug)]
pub struct Misconfigured(Vec<(&'static str, String)>);

impl fmt::Display for Misconfigured {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut named = BTreeSet::new();
        let names = self.0.iter().map(|(name, _)| *name);
        let names: Vec<_> = names.filter(|name| named.insert(*name)).collect();
        write!(
            f,
            "Invalid environment configuration. Fix these variables and restart: {}",
            names.join(", ")
        )?;
        self.0
            .iter()
            .try_for_each(|(name, what)| write!(f, "\n  {name} {what}"))
    }
}

impl Error for Misconfigured {}

/// What kind of installation this is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    /// For a practice. It says explicitly what it talks to, or does not start.
    Production,
    /// For somebody who works on the software: signs in with the demo tokens, and has partners that
    /// only pretend.
    Development,
}

/// Who says that a token is good.
#[derive(Clone, Debug, PartialEq)]
pub enum Authority {
    /// An identity provider that signs them.
    Issuer(Oidc),
    /// Nobody: a short list of tokens that everybody knows, for the demo practice.
    DemoTokens,
}

/// The identity provider.
#[derive(Clone, Debug, PartialEq)]
pub struct Oidc {
    /// Its name, which every token has to carry exactly.
    pub issuer: String,
    /// The names this API answers to. A token has to be for one of them.
    pub audience: Vec<String>,
    /// Where its keys are published.
    pub keys: String,
    /// By how many seconds its clock may differ from the one here.
    pub clock_skew: u32,
}

/// Where a program that somebody starts from a chart signs in.
#[derive(Clone, Debug, PartialEq)]
pub struct Launch {
    /// The page on which the person agrees.
    pub authorization_endpoint: String,
    /// Where the program gets its token.
    pub token_endpoint: String,
}

/// What every group of routes needs to know about this installation.
///
/// It cannot be printed, because the address of the database is in it.
pub struct Settings {
    /// `OPENRUNIC_ENV`: `production` unless it says `development`.
    pub mode: Mode,
    /// `PORT`: where to listen. 4000 unless it says otherwise.
    pub port: u16,
    /// `DATABASE_URL`: where the records are.
    pub database: String,
    /// `OIDC_ISSUER`, `OIDC_AUDIENCE`, `OIDC_JWKS_URI`, `OIDC_CLOCK_SKEW_SECONDS`, or
    /// `OPENRUNIC_AUTH_MODE`. The provider counts when both are there.
    pub authority: Authority,
    /// `OIDC_AUTHORIZATION_ENDPOINT` and `OIDC_TOKEN_ENDPOINT`.
    pub launch: Option<Launch>,
    /// `OPENRUNIC_FHIR_BASE_URL`: the address other programs know this server by, without a slash at
    /// the end.
    pub fhir_base: Option<String>,
    /// `OPENRUNIC_ALLOWED_ORIGINS`: the web addresses whose pages may call this from a browser, as a
    /// browser writes them.
    pub origins: Vec<String>,
}

const VERIFICATION: [&str; 3] = ["OIDC_ISSUER", "OIDC_AUDIENCE", "OIDC_JWKS_URI"];

impl Settings {
    /// Reads them. What is wrong is in `variables` afterwards, and then this is not to be used.
    pub fn read(variables: &mut Variables<'_>) -> Self {
        let mode = match variables.text("OPENRUNIC_ENV").as_deref() {
            None | Some("production") => Mode::Production,
            Some("development") => Mode::Development,
            Some(_) => {
                variables.wrong("OPENRUNIC_ENV", "must be production or development");
                Mode::Production
            }
        };
        let port = variables.number("PORT", 1..=u16::MAX, 4000);
        let database = variables.text("DATABASE_URL").unwrap_or_default();
        if database.is_empty() {
            variables.wrong("DATABASE_URL", "must be set for the API to reach Postgres");
        } else if let Err(problem) = Database::at(&database) {
            // It is said with everything else, and under the name of the variable.
            let what = match problem {
                openrunic_database::Error::Address(what) => what,
                other => format!("cannot be used: {other}"),
            };
            variables.wrong("DATABASE_URL", what);
        }
        let authority = authority(variables, mode);
        let launch = launch(variables, matches!(authority, Authority::Issuer(_)));
        let fhir_base = variables.url("OPENRUNIC_FHIR_BASE_URL");
        Self {
            mode,
            port,
            database,
            authority,
            launch,
            fhir_base: fhir_base.map(|base| base.trim_end_matches('/').to_owned()),
            origins: origins(variables),
        }
    }

    /// What the log says at the start: who may sign in, and that the keys for it come over http from another computer,
    /// if they do. Nothing in development, where the demo tokens are what everybody expects.
    #[must_use]
    pub fn announcement(&self) -> Option<String> {
        if self.mode == Mode::Development {
            return None;
        }
        Some(match &self.authority {
            Authority::Issuer(Oidc { issuer, keys, .. }) => {
                let how = if is_https_or_within(keys, Place::ThisComputer) {
                    ""
                } else {
                    "  openrunic-api: its keys (OIDC_JWKS_URI) come over http from another computer in \
                     your own network\n"
                };
                format!("  openrunic-api: bearer tokens are verified against {issuer}\n{how}")
            }
            Authority::DemoTokens => BANNER.to_owned(),
        })
    }
}

const BANNER: &str = "
  ###############################################################
  #  OPENRUNIC_AUTH_MODE=demo-tokens                           #
  #                                                             #
  #  This deployment has NO authentication. Access is granted   #
  #  by a short list of public tokens that are printed in the   #
  #  source and grant full access to the demo tenant.           #
  #                                                             #
  #  Safe for: a laptop, an isolated evaluation network.        #
  #  Not safe for: real patient data, or any reachable network. #
  ###############################################################
";

/// The provider, when it is described completely. Half of it is a mistake: a token could then not be
/// checked, and falling back to the tokens everybody knows would open the doors.
fn authority(variables: &mut Variables<'_>, mode: Mode) -> Authority {
    let issuer = variables.url("OIDC_ISSUER");
    let audience = variables.list("OIDC_AUDIENCE");
    let keys = variables.provider_url("OIDC_JWKS_URI");
    let clock_skew = variables.number("OIDC_CLOCK_SKEW_SECONDS", 0..=600, 60);
    let set = [issuer.is_some(), !audience.is_empty(), keys.is_some()];
    let demo = match variables.text("OPENRUNIC_AUTH_MODE").as_deref() {
        None => mode == Mode::Development,
        Some("demo-tokens") => true,
        Some(_) => {
            variables.wrong("OPENRUNIC_AUTH_MODE", "can only be demo-tokens");
            true
        }
    };
    if set.contains(&true) {
        for (name, _) in VERIFICATION.iter().zip(set).filter(|(_, set)| !set) {
            let together = VERIFICATION.join(", ");
            variables.wrong(
                name,
                format!("is missing: {together} are set together or not at all"),
            );
        }
    } else if !demo {
        let what = "must be demo-tokens for an installation without real patients, unless the \
                    OIDC_* settings name an identity provider";
        variables.wrong("OPENRUNIC_AUTH_MODE", what);
    }
    match (issuer, keys) {
        (Some(issuer), Some(keys)) => Authority::Issuer(Oidc {
            issuer,
            audience,
            keys,
            clock_skew,
        }),
        _ => Authority::DemoTokens,
    }
}

/// Both addresses or neither, and only with a provider: nobody could check the token a program gets
/// there otherwise.
fn launch(variables: &mut Variables<'_>, provider: bool) -> Option<Launch> {
    let names = ["OIDC_AUTHORIZATION_ENDPOINT", "OIDC_TOKEN_ENDPOINT"];
    let [authorization, token] = names.map(|name| variables.provider_url(name));
    if authorization.is_some() != token.is_some() {
        let missing = if token.is_none() { names[1] } else { names[0] };
        let what = format!(
            "is missing: {} are set together or not at all",
            names.join(" and ")
        );
        variables.wrong(missing, what);
    }
    let launch = Launch {
        authorization_endpoint: authorization?,
        token_endpoint: token?,
    };
    if !provider {
        let needs = format!("needs {} as well", VERIFICATION.join(", "));
        variables.wrong(names[0], needs);
    }
    Some(launch)
}

/// The addresses, exactly as a browser sends them. A path, a slash at the end or a `*` would look as if
/// it did something.
fn origins(variables: &mut Variables<'_>) -> Vec<String> {
    let name = "OPENRUNIC_ALLOWED_ORIGINS";
    let exact = |entry: &String| {
        let url = Url::parse(entry).ok()?;
        let port = match url.scheme() {
            "http" => 80,
            "https" => 443,
            _ => return None,
        };
        let origin = url.origin().ascii_serialization();
        let same = *entry == origin || *entry == format!("{origin}:{port}");
        (same && !entry.contains('*')).then_some(origin)
    };
    let entries = variables.list(name);
    let origins: Option<Vec<_>> = entries.iter().map(exact).collect();
    origins.unwrap_or_else(|| {
        let what = "must be addresses such as https://emr.example.org, with commas between them and \
                    without a path, a slash at the end or a *";
        variables.wrong(name, what);
        Vec::new()
    })
}
