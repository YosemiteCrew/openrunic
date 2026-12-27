//! What an operator has decided about the assistant.
//!
//! **Without a word from them there is no assistant.** [`Settings::read`] then gives back nothing, the
//! API has no address for it, no screen shows it, and everything else works as it always does. That
//! is how openrunic comes, and it is an ordinary state and not a failure.
//!
//! **A model outside the practice's own network takes two decisions.** The address with its key is
//! one. The other names the agreement that was signed for it and who answers for that. No single
//! setting can start sending health records to anybody.

use std::{error, fmt, time::Duration};

use url::{Host, Position, Url};

use crate::Rate;

/// Where the model is.
pub(crate) const ADDRESS: &str = "OPENRUNIC_AGENT_BASE_URL";
/// The key its endpoint wants.
pub(crate) const KEY: &str = "OPENRUNIC_AGENT_API_KEY";
/// What confirmations are signed with.
pub(crate) const SECRET: &str = "OPENRUNIC_AGENT_APPROVAL_SECRET";

const AGREEMENT: &str = "OPENRUNIC_AGENT_PHI_EGRESS_AGREEMENT";
const PARTY: &str = "OPENRUNIC_AGENT_PHI_EGRESS_RESPONSIBLE_PARTY";
const READING: &str = "OPENRUNIC_AGENT_INPUT_PRICE_CENTS";
const WRITING: &str = "OPENRUNIC_AGENT_OUTPUT_PRICE_CENTS";
const DAILY: &str = "OPENRUNIC_AGENT_DAILY_BUDGET_CENTS";
const MONTHLY: &str = "OPENRUNIC_AGENT_MONTHLY_BUDGET_CENTS";

/// What the settings of one endpoint are called.
struct Names {
    address: &'static str,
    model: &'static str,
    key: &'static str,
    egress: &'static str,
    /// Which format it speaks. Not every endpoint has a choice.
    provider: Option<&'static str>,
}

const MODEL: Names = Names {
    address: ADDRESS,
    model: "OPENRUNIC_AGENT_MODEL",
    key: KEY,
    egress: "OPENRUNIC_AGENT_PHI_EGRESS",
    provider: Some("OPENRUNIC_AGENT_PROVIDER"),
};

const SPARE: Names = Names {
    address: "OPENRUNIC_AGENT_FALLBACK_BASE_URL",
    model: "OPENRUNIC_AGENT_FALLBACK_MODEL",
    key: "OPENRUNIC_AGENT_FALLBACK_API_KEY",
    egress: "OPENRUNIC_AGENT_FALLBACK_PHI_EGRESS",
    provider: None,
};

/// Everything an operator has decided about the assistant.
#[derive(Clone, Debug)]
pub struct Settings {
    /// The model that answers.
    pub model: ModelSettings,
    /// What it costs.
    pub rate: Rate,
    /// How much of everything it may take.
    pub limits: Limits,
}

/// Which model answers, and where it is.
#[derive(Clone, Debug)]
pub struct ModelSettings {
    /// The format its endpoint speaks.
    pub provider: Provider,
    /// The address everything is sent under, without a slash at the end.
    pub address: String,
    /// The host of that address, with the port if it has one.
    pub host: String,
    /// What the endpoint calls the model.
    pub model: String,
    /// The key the endpoint wants, if any.
    pub key: Option<Key>,
    /// Whether what is asked leaves the practice's own network.
    pub leaves_deployment: bool,
}

/// The format an endpoint speaks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Provider {
    /// Chat completions, which local servers and most providers offer.
    OpenAiCompatible,
    /// The Anthropic Messages API.
    Anthropic,
}

/// The key of an endpoint. It does not print.
#[derive(Clone)]
pub struct Key(String);

impl Key {
    pub(crate) fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key")
    }
}

/// How much of everything the assistant may take.
///
/// What a provider shows about its bill comes late and counts every practice together. These are
/// counted here, before the model is asked.
#[derive(Clone, Debug)]
pub struct Limits {
    /// What one practice may spend in a day, in cents.
    pub daily_cents: u64,
    /// What it may spend in a month, in cents.
    pub monthly_cents: u64,
    /// How many tools the model may call in each half of a turn. After the last one it is asked once more, for its
    /// answer.
    pub tool_calls: usize,
    /// How many tools it is offered. A small model does badly with more than about ten.
    pub tools: usize,
    /// How much it may write at once, in tokens.
    pub output_tokens: u32,
    /// How long a message may be, in characters. A longer one is refused and never cut: an answer to
    /// half of a question is a wrong answer.
    pub input_characters: usize,
    /// How many turns a conversation may have.
    pub turns: u32,
    /// How long a turn may take. It is looked at before the model is asked again.
    pub wall_clock: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            daily_cents: 2_000,
            monthly_cents: 40_000,
            tool_calls: 5,
            tools: 10,
            output_tokens: 2_048,
            input_characters: 8_000,
            turns: 40,
            wall_clock: Duration::from_secs(60),
        }
    }
}

impl Settings {
    /// Reads the settings from wherever `source` finds them, by their names in the environment. None
    /// when nobody has asked for an assistant.
    ///
    /// # Errors
    ///
    /// When somebody has, and what they set cannot be used. Everything but the assistant works on.
    pub fn read(source: impl Fn(&str) -> Option<String>) -> Result<Option<Self>, Misconfigured> {
        let get = |name: &str| {
            let value = source(name)?;
            Some(trimmed(&value).to_owned()).filter(|value| !value.is_empty())
        };
        let Some(model) = ModelSettings::read(&get, &MODEL)? else {
            return Ok(None);
        };

        // The spare is looked at and never used on its own account: a practice whose own model does
        // not answer has no assistant for a while, and no record goes to somebody else instead.
        let spare = ModelSettings::read(&get, &SPARE)?;
        if spare.is_some_and(|spare| spare.leaves_deployment != model.leaves_deployment) {
            return Err(Misconfigured::new(
                "The fallback endpoint has a different egress posture from the primary one. Failing \
                 over from a local endpoint to a hosted one turns an outage into a breach, so it must \
                 be configured and acknowledged as its own decision.",
            ));
        }

        let cents = |name: &str| -> Result<Option<u64>, Misconfigured> {
            let Some(text) = get(name) else {
                return Ok(None);
            };
            let cents = text.parse().ok();
            let cents = cents.filter(|cents: &u64| cents.to_string() == text);
            cents
                .map(Some)
                .ok_or_else(|| Misconfigured(format!("{name} must be a whole number of cents.")))
        };
        let rate = match (cents(READING)?, cents(WRITING)?) {
            (Some(input), Some(output)) => Rate { input, output },
            (None, None) if !model.leaves_deployment => Rate::default(),
            _ => {
                return Err(Misconfigured(format!(
                    "Both {READING} and {WRITING} are required with {}: what a million tokens cost, in \
                     whole cents. Without them no budget would ever be used up.",
                    model.address
                )));
            }
        };
        let limits = Limits::default();
        let limits = Limits {
            daily_cents: cents(DAILY)?.unwrap_or(limits.daily_cents),
            monthly_cents: cents(MONTHLY)?.unwrap_or(limits.monthly_cents),
            ..limits
        };
        Ok(Some(Self {
            model,
            rate,
            limits,
        }))
    }
}

/// A value without the blanks around it. A byte order mark is one, and nobody sees that it is there.
pub(crate) fn trimmed(value: &str) -> &str {
    value.trim_matches(|sign: char| sign.is_whitespace() || sign == '\u{feff}')
}

impl ModelSettings {
    fn read(
        get: &impl Fn(&str) -> Option<String>,
        names: &Names,
    ) -> Result<Option<Self>, Misconfigured> {
        let (address, model) = match (get(names.address), get(names.model)) {
            (None, None) => return Ok(None),
            (Some(address), Some(model)) => (address, model),
            _ => {
                return Err(Misconfigured(format!(
                    "Both {} and {} are required. Half a configuration is not a configuration.",
                    names.address, names.model
                )));
            }
        };
        let url = plain(&address, names)?;
        let address = address.trim_end_matches('/');

        let provider = names.provider.and_then(get);
        let provider = match provider.as_deref() {
            None | Some("openai-compatible") => Provider::OpenAiCompatible,
            Some("anthropic") => Provider::Anthropic,
            Some(_) => {
                return Err(Misconfigured(format!(
                    "{} must be one of openai-compatible, anthropic.",
                    names.provider.unwrap_or_default()
                )));
            }
        };

        Ok(Some(Self {
            provider,
            leaves_deployment: leaves_deployment(get, names, address, is_local(&url))?,
            address: address.to_owned(),
            host: url[Position::BeforeHost..Position::AfterPort].to_owned(),
            model,
            key: get(names.key).map(Key),
        }))
    }
}

/// An address that can be asked, and that can be shown to somebody.
///
/// A key belongs where it is not printed. One written into the address would be in every message that
/// names it, and such an address does not work anyway: a path is put behind it.
fn plain(address: &str, names: &Names) -> Result<Url, Misconfigured> {
    let name = names.address;
    let url = Url::parse(address).map_err(|_| Misconfigured(format!("{name} is not a URL.")))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Misconfigured(format!(
            "{name} must begin with http:// or https://."
        )));
    }
    let bare = url.username().is_empty() && url.password().is_none();
    if !bare || url.query().is_some() || url.fragment().is_some() {
        return Err(Misconfigured(format!(
            "{name} must be an address and nothing more: no user name, no password and nothing after \
             a question mark. A key goes into {}.",
            names.key
        )));
    }
    Ok(url)
}

/// Whether what is asked leaves the practice's own network, as the operator says and as the address
/// allows them to say.
fn leaves_deployment(
    get: &impl Fn(&str) -> Option<String>,
    names: &Names,
    address: &str,
    local: bool,
) -> Result<bool, Misconfigured> {
    let egress = names.egress;
    let declared = get(egress);
    let declared = declared.as_deref();
    Err(Misconfigured(
        match declared.unwrap_or(if local { "none" } else { "unreviewed" }) {
            "none" if local => return Ok(false),
            "none" => format!(
                "{egress}=none claims data never leaves the deployment, but {address} is not on this \
                 deployment's own network."
            ),
            "configured-baa" if get(AGREEMENT).is_some() && get(PARTY).is_some() => {
                return Ok(true);
            }
            "configured-baa" => format!(
                "Sending health data to {address} requires {AGREEMENT} and {PARTY}. One variable must \
                 not be able to start health data flowing."
            ),
            "unreviewed" if local => format!(
                "{egress}=unreviewed says that nobody has decided yet whether data may go to {address}. \
                 The agent subsystem will not start; nothing else is affected."
            ),
            "unreviewed" => format!(
                "{address} is not on this deployment's own network, so it must declare \
                 {egress}=configured-baa and name the agreement. The agent subsystem will not start; \
                 nothing else is affected."
            ),
            _ => format!("{egress} must be one of none, configured-baa, unreviewed."),
        },
    ))
}

/// Whether an address is on the practice's own network.
///
/// What cannot be shown to be is taken to be outside, and then the operator has to say something about
/// it. The other way round, a public address could pass for one that needs no agreement.
fn is_local(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(address)) => address.is_loopback() || address.is_private(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        // A name without a dot is another container, or another machine in the same building.
        Some(Host::Domain(name)) => {
            !name.contains('.') || name.ends_with(".local") || name.ends_with(".internal")
        }
        None => false,
    }
}

/// Why there is no assistant although somebody asked for one, as a sentence for the operator. It
/// names settings and addresses, and never a key.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Misconfigured(String);

impl Misconfigured {
    pub(crate) fn new(reason: impl Into<String>) -> Self {
        Self(reason.into())
    }
}

impl fmt::Display for Misconfigured {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl error::Error for Misconfigured {}
