//! Addresses: how a link is written, and where somebody may be sent.

use serde::Serialize;
use serde_json::{Map, Value};

/// The page for signing in, the same in both apps.
pub const SIGN_IN: &str = "/sign-in";

/// An address with a query, for a link and for the API alike.
///
/// What is `None` is left out, a flag is `true` or `false`, and a list is written with commas between
/// its entries. Every value is escaped, so what somebody typed stays one value.
///
/// ```
/// use serde::Serialize;
///
/// #[derive(Serialize)]
/// struct Shown<'a> {
///     view: Option<&'a str>,
///     q: &'a str,
/// }
///
/// let next = Shown { view: None, q: "O'Shea & Söhne" };
/// assert_eq!(
///     openrunic_app_core::address("/patients", &next),
///     "/patients?q=O%27Shea+%26+S%C3%B6hne"
/// );
/// ```
pub fn address(path: &str, query: &impl Serialize) -> String {
    let query = self::query(query);
    match (query.is_empty(), path.contains('?')) {
        (true, _) => path.to_owned(),
        (false, false) => format!("{path}?{query}"),
        (false, true) => format!("{path}&{query}"),
    }
}

/// The most rows the API gives at once.
pub(crate) const ROWS: usize = 100;

/// Everything that fits `filter`, as many rows of it as there can be on one page, and this page of them. It can be without
/// what is in charts that are closed to whoever asks.
pub(crate) fn nth_page(path: &str, filter: &impl Serialize, page: u64, open_only: bool) -> String {
    let mut query = match serde_json::to_value(filter) {
        Ok(Value::Object(fields)) => fields,
        _ => Map::new(),
    };
    query.insert("page".to_owned(), page.into());
    query.insert("pageSize".to_owned(), ROWS.into());
    if open_only {
        query.insert("leaveOutClosed".to_owned(), true.into());
    }
    address(path, &query)
}

/// The query by itself, which is also how a form is written.
pub(crate) fn query(query: &impl Serialize) -> String {
    let mut written = form_urlencoded::Serializer::new(String::new());
    if let Ok(Value::Object(fields)) = serde_json::to_value(query) {
        let texts = fields
            .iter()
            .filter_map(|(name, value)| Some((name, text(value)?)));
        written.extend_pairs(texts);
    }
    written.finish()
}

/// A value as a browser sends it, or `None` for what is not there.
pub(crate) fn text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Array(entries) => {
            let entries: Vec<_> = entries.iter().filter_map(text).collect();
            Some(entries.join(","))
        }
        other => Some(other.to_string()),
    }
}

/// A path on this server as it has to look in a header: letters of other alphabets and spaces are
/// escaped, and what is escaped already stays as it is.
pub(crate) fn for_header(path: &str) -> String {
    let mut written = String::with_capacity(path.len());
    for byte in path.bytes() {
        match byte {
            b'!'..=b'~' => written.push(char::from(byte)),
            _ => written.push_str(&format!("%{byte:02X}")),
        }
    }
    written
}

/// Takes `next` for what it says it is, or not at all.
///
/// It stands in an address somebody can be sent, so it is only accepted as a path on this server.
/// `//host` and `/\host` are how a browser is told to go to another one: a link that says "sign in and
/// go on" would lead to a page that asks for the same credentials again. Control characters are refused
/// because this ends up in a header, and because browsers leave some of them out before they read
/// an address.
pub(crate) fn safe(next: &str) -> Option<&str> {
    let ours = next.starts_with('/') && !next.starts_with("//") && !next.starts_with("/\\");
    (ours && !next.contains(|c: char| c.is_ascii_control())).then_some(next)
}

/// The address with one slash between the parts of its path and none at the end, if it is written in another way.
/// People write one too many, and mean the same page.
pub(crate) fn tidied(address: &str) -> Option<String> {
    let path = address.split('?').next()?;
    let query = address.strip_prefix(path)?;
    let parts: Vec<_> = path.split('/').filter(|part| !part.is_empty()).collect();
    let tidy = format!("/{}", parts.join("/"));
    if tidy == path {
        return None;
    }
    safe(&format!("{tidy}{query}")).map(str::to_owned)
}

/// Where to go after signing in. Going back to the page for signing in would ask again.
pub(crate) fn landing<'a>(next: Option<&'a str>, home: &'a str) -> &'a str {
    next.and_then(safe)
        .filter(|next| !next.starts_with(SIGN_IN))
        .unwrap_or(home)
}

/// Why somebody is at the page for signing in, so that it can say so.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Reason {
    /// Nobody was there for a quarter of an hour.
    Idle,
    /// The session is over, or there never was one.
    Expired,
    /// They broke off at the sign-in server, or what came back from there did not let them in.
    Failed,
    /// The sign-in server did not answer.
    Unreachable,
}

/// The address for signing in, and for coming back to `next` afterwards.
pub(crate) fn sign_in(next: Option<&str>, reason: Option<Reason>) -> String {
    #[derive(Serialize)]
    struct Query<'a> {
        next: Option<&'a str>,
        reason: Option<Reason>,
    }
    let next = next
        .and_then(safe)
        .filter(|next| !next.starts_with(SIGN_IN));
    address(SIGN_IN, &Query { next, reason })
}
