//! The cookies of a browser, as "Cookies: HTTP State Management Mechanism" (RFC 6265bis) keeps them.

use jiff::{SignedDuration, Timestamp};

/// A browser forgets a cookie that is longer than this, and tells nobody.
const LONGEST: usize = 4096;

/// What a browser keeps for one server.
#[derive(Clone, Default)]
pub(super) struct Jar(Vec<Kept>);

#[derive(Clone)]
struct Kept {
    name: String,
    value: String,
    is_secure: bool,
    until: Option<Timestamp>,
}

impl Jar {
    /// Takes what an answer sets.
    ///
    /// # Errors
    ///
    /// When a browser would not keep it. It would say nothing, and somebody would be signed out for no reason
    /// that anybody can see.
    pub fn take(&mut self, set: &str, is_https: bool, now: Timestamp) -> Result<(), String> {
        let mut parts = set.split(';').map(str::trim);
        let (name, value) = parts
            .next()
            .and_then(|pair| pair.split_once('='))
            .unwrap_or_default();
        let attributes: Vec<_> = parts
            .map(|attribute| attribute.split_once('=').unwrap_or((attribute, "")))
            .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim()))
            .collect();
        let attribute = |wanted: &str| {
            let found = attributes.iter().rev().find(|(name, _)| name == wanted);
            found.map(|(_, value)| *value)
        };
        let is_secure = attribute("secure").is_some();
        let is_of_this_host =
            is_secure && attribute("path") == Some("/") && attribute("domain").is_none();
        let why = if name.is_empty() {
            "it has no name"
        } else if name.len() + value.len() > LONGEST {
            "it is too long"
        } else if is_secure && !is_https {
            "it is `Secure`, and the address begins with http"
        } else if name.starts_with("__Host-") && !is_of_this_host {
            "its name begins with `__Host-`, which needs `Secure`, `Path=/` and no `Domain`"
        } else if name.starts_with("__Secure-") && !is_secure {
            "its name begins with `__Secure-`, and it is not"
        } else if attribute("path") != Some("/") || attribute("domain").is_some() {
            "this visitor only knows cookies for all pages of one host"
        } else {
            ""
        };
        if !why.is_empty() {
            return Err(format!("a browser does not keep the cookie {name}: {why}"));
        }
        let seconds = attribute("max-age").and_then(|seconds| seconds.parse().ok());
        self.0.retain(|kept| kept.name != name);
        let until = seconds.map(|seconds| now + SignedDuration::from_secs(seconds));
        if until.is_none_or(|until| until > now) {
            self.0.push(Kept {
                name: name.to_owned(),
                value: value.to_owned(),
                is_secure,
                until,
            });
        }
        Ok(())
    }

    /// The header `Cookie`, or nothing when there is none to send.
    pub fn header(&self, is_https: bool, now: Timestamp) -> Option<String> {
        let sent = self.0.iter().filter(|kept| {
            kept.until.is_none_or(|until| until > now) && (is_https || !kept.is_secure)
        });
        let sent: Vec<_> = sent
            .map(|kept| format!("{}={}", kept.name, kept.value))
            .collect();
        (!sent.is_empty()).then(|| sent.join("; "))
    }

    /// Puts a cookie there, whoever it is from.
    pub fn put(&mut self, name: &str, value: &str) {
        self.0.retain(|kept| kept.name != name);
        self.0.push(Kept {
            name: name.to_owned(),
            value: value.to_owned(),
            is_secure: false,
            until: None,
        });
    }

    /// The names and values that there are.
    pub fn all(&self) -> Vec<(String, String)> {
        self.0
            .iter()
            .map(|kept| (kept.name.clone(), kept.value.clone()))
            .collect()
    }
}
