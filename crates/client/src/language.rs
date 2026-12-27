//! Whether something speaks the language of the page.

/// The part of a language tag that says which language it is: `es` for `es-MX`.
#[must_use]
pub fn main_language(tag: &str) -> String {
    tag.split('-').next().unwrap_or_default().to_lowercase()
}

/// Whether one of the languages is the wanted one. A voice from Mexico can read a page for Spain,
/// so only the language itself is compared.
#[must_use]
pub fn speaks<'a>(languages: impl IntoIterator<Item = &'a str>, wanted: &str) -> bool {
    let wanted = main_language(wanted);
    languages
        .into_iter()
        .any(|language| main_language(language) == wanted)
}
