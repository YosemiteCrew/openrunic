//! Which language somebody reads.

use crate::Language;

/// The cookie that holds the language somebody chose. Both apps read the same one: a patient who
/// chose Spanish on the public pages has chosen once, and not once for each app.
pub const LANGUAGE_COOKIE: &str = "or_locale";

impl Language {
    /// The language for a request, from its headers `Cookie` and `Accept-Language`.
    ///
    /// What somebody chose comes before what their browser asks for, because it is a person who
    /// says so and not a setting. Where neither names a language there is, it is the one the others
    /// are translated from.
    pub fn for_request(cookie: Option<&str>, accept_language: Option<&str>) -> Self {
        let chosen = cookie.and_then(chosen);
        chosen.unwrap_or_else(|| {
            let tags = Self::ALL.map(Self::tag);
            let asked_for = accept_language.and_then(|header| best(header, &tags));
            asked_for.and_then(Self::from_tag).unwrap_or_default()
        })
    }
}

/// The language in the cookie.
///
/// Anybody can write anything into a cookie, and this one ends up in an attribute of the page. So
/// its value only finds a language and is never used itself. The first cookie of the name counts,
/// also when its value is nonsense.
fn chosen(header: &str) -> Option<Language> {
    let mut cookies = header.split(';').map(|cookie| {
        let cookie = cookie.trim();
        cookie.split_once('=').unwrap_or((cookie, ""))
    });
    let (_, value) = cookies.find(|(name, _)| *name == LANGUAGE_COOKIE)?;
    Language::from_tag(&decoded(value)?)
}

/// A text without its percent signs: `%65%73` is `es`. Nothing if a percent sign has no two
/// hexadecimal digits behind it, or if the bytes are no text.
fn decoded(text: &str) -> Option<String> {
    let mut parts = text.split('%');
    let mut bytes = parts.next()?.as_bytes().to_vec();
    for part in parts {
        let mut characters = part.chars();
        let high = characters.next()?.to_digit(16)?;
        let low = characters.next()?.to_digit(16)?;
        bytes.push(u8::try_from(high * 16 + low).ok()?);
        bytes.extend(characters.as_str().bytes());
    }
    String::from_utf8(bytes).ok()
}

/// The best of the languages there are for a header like `es-MX,es;q=0.9,en;q=0.8`.
///
/// The weights count and not the order, because `en;q=0.8,es` is somebody who reads Spanish and
/// gets along in English. For each language that is asked for, the region counts first and then the
/// language without it.
fn best<'tags>(header: &str, tags: &[&'tags str]) -> Option<&'tags str> {
    let mut asked_for: Vec<_> = header.split(',').filter_map(asked).collect();
    asked_for.sort_by(|(_, left), (_, right)| right.total_cmp(left));
    let find = |wanted: &str| {
        tags.iter()
            .find(|tag| tag.eq_ignore_ascii_case(wanted))
            .copied()
    };
    for (tag, _) in asked_for {
        // Anything will do, so it is the language openrunic is written in.
        if tag == "*" {
            return None;
        }
        let bare = tag.split_once('-').map_or(tag, |(bare, _)| bare);
        if let Some(found) = find(tag).or_else(|| find(bare)) {
            return Some(found);
        }
    }
    None
}

/// A language in the header with its weight, unless nobody can read it.
fn asked(entry: &str) -> Option<(&str, f64)> {
    let mut parts = entry.split(';');
    let tag = parts.next()?.trim();
    let mut weights = parts.filter_map(|part| part.trim().strip_prefix("q="));
    let is_weight = |weight: &&str| {
        !weight.is_empty()
            && weight
                .chars()
                .all(|sign| sign.is_ascii_digit() || sign == '.')
    };
    let weight = weights
        .find(is_weight)
        .map_or(Some(1.0), |weight| weight.parse().ok())?;
    // A weight of nought means "not this one", which is no weak wish but a refusal.
    (weight > 0.0).then_some((tag, weight))
}

#[cfg(test)]
mod tests {
    use super::best;

    /// There is no language with a region yet, and the first one must not need a change in here.
    #[test]
    fn the_region_somebody_asks_for_counts_before_the_language_without_it() {
        let tags = ["en", "es", "es-MX"];
        assert_eq!(best("es-MX,es;q=0.9", &tags), Some("es-MX"));
        assert_eq!(best("es-mx", &tags), Some("es-MX"));
        assert_eq!(best("es-AR,en;q=0.9", &tags), Some("es"));
        assert_eq!(best("es;q=0.9,es-MX;q=0.8", &tags), Some("es"));
    }
}
