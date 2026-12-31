//! Cookies: how they are written, and how they are found again.

use axum::http::header::{COOKIE, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue};
use jiff::SignedDuration;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::seal::Seal;

/// Browsers drop a cookie that is longer than 4,096 bytes with its name and its attributes, and say
/// nothing. What is longer than this is therefore written in several parts.
const LONGEST: usize = 3800;

/// Enough for an access token of eleven thousand characters. Some sign-in servers write every group
/// of a person into it.
const MOST: usize = 4;

/// One kind of cookie: its name, how long it lasts, and what seals it.
pub(crate) struct Cookie {
    pub name: String,
    pub lasts: SignedDuration,
    pub seal: Seal,
}

/// How the browser reaches this server, as far as cookies care.
#[derive(Clone, Copy)]
pub(crate) struct Way {
    /// The address in the browser begins with `https`.
    pub https: bool,
    /// Whether a cookie may only travel encrypted. Development is the one place where it need not.
    pub secure: bool,
}

impl Cookie {
    /// Over https the name begins with `__Host-`. A browser takes such a cookie only from this very
    /// host, so a server on a neighbouring name cannot put a session of its own in its place.
    fn name(&self, way: Way, part: usize) -> String {
        let prefix = if way.https && way.secure {
            "__Host-"
        } else {
            ""
        };
        let name = &self.name;
        match part {
            0 => format!("{prefix}{name}"),
            part => format!("{prefix}{name}.{part}"),
        }
    }

    /// What the cookie holds, when it is one this server wrote.
    ///
    /// It begins with the number of its parts, so what a longer one left behind in the browser is not
    /// taken for the end of this one.
    pub fn read<T: DeserializeOwned>(&self, asked: &HeaderMap, way: Way) -> Option<T> {
        let first = find(asked, &self.name(way, 0))?;
        let (parts, mut value) = first.split_at_checked(1).map(|(parts, start)| {
            let parts = parts.parse().unwrap_or(0);
            (parts, start.to_owned())
        })?;
        for part in 1..parts {
            value.push_str(find(asked, &self.name(way, part))?);
        }
        self.seal.open(&value)
    }

    /// Whether a browser keeps all of it.
    pub fn fits(&self, content: &impl Serialize) -> bool {
        self.seal
            .close(content)
            .is_some_and(|value| value.len() <= MOST * LONGEST)
    }

    /// Writes it. `None` when it is too long for any browser.
    pub fn write(&self, answer: &mut HeaderMap, way: Way, content: &impl Serialize) -> Option<()> {
        let value = self.seal.close(content)?;
        // The seal writes ASCII only, so no part begins inside a character.
        let parts: Vec<_> = value
            .as_bytes()
            .chunks(LONGEST)
            .filter_map(|part| std::str::from_utf8(part).ok())
            .collect();
        if parts.len() > MOST {
            return None;
        }
        let count = parts.len().to_string();
        for (part, value) in parts.iter().enumerate() {
            let count = if part == 0 { count.as_str() } else { "" };
            let seconds = self.lasts.as_secs();
            self.set(answer, way, part, &format!("{count}{value}"), seconds)?;
        }
        Some(())
    }

    /// Takes it away, with every part the browser sent.
    pub fn clear(&self, asked: &HeaderMap, answer: &mut HeaderMap, way: Way) {
        for part in 0..MOST {
            if part == 0 || find(asked, &self.name(way, part)).is_some() {
                self.set(answer, way, part, "", 0);
            }
        }
    }

    /// `Lax` and not `Strict`: whoever comes back from the sign-in server follows a link from another
    /// site, and the page they arrive at has to find the cookie.
    fn set(
        &self,
        answer: &mut HeaderMap,
        way: Way,
        part: usize,
        value: &str,
        seconds: i64,
    ) -> Option<()> {
        let secure = if way.secure { "; Secure" } else { "" };
        let cookie = format!(
            "{}={value}; Path=/; Max-Age={seconds}; HttpOnly; SameSite=Lax{secure}",
            self.name(way, part)
        );
        answer.append(SET_COOKIE, HeaderValue::from_str(&cookie).ok()?);
        Some(())
    }
}

/// The value of a cookie in what the browser sent.
///
/// The header is read as bytes. A cookie of another program on the same host may hold anything, and
/// it must not hide ours.
pub(crate) fn find<'a>(asked: &'a HeaderMap, name: &str) -> Option<&'a str> {
    asked
        .get_all(COOKIE)
        .iter()
        .flat_map(|header| header.as_bytes().split(|byte| *byte == b';'))
        .filter_map(|pair| std::str::from_utf8(pair).ok()?.split_once('='))
        .find_map(|(found, value)| (found.trim() == name).then_some(value.trim()))
}
