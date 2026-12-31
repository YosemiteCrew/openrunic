//! Whom of the practice a question is about.
//!
//! The model says a name. Nobody has told it a number, and one that it makes up finds an empty schedule, in which every
//! time is free and nobody is booked.

use schemars::JsonSchema;
use serde::Deserialize;
use uuid::Uuid;

use super::shared::{Card, Page};
use crate::{Context, Error, Request};

/// What people say in front of the name of a colleague. No record has it in the name.
const TITLES: [&str; 6] = ["dr", "dra", "doctor", "doctora", "prof", "professor"];

/// What stands between the parts of a name, "Testberg-Placeholder" and "B. Testberg, MD", in the record and in a question.
const BETWEEN: [char; 4] = [' ', '.', ',', '-'];

/// Somebody of the practice who sees patients.
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Provider {
    pub id: Uuid,
    given_name: String,
    family_name: String,
    credential: Option<String>,
    status: String,
}

impl Provider {
    /// Whether patients can be booked with them. All the time of somebody who has left looks free.
    pub fn works_here(&self) -> bool {
        !matches!(self.status.as_str(), "SUSPENDED" | "DEACTIVATED")
    }

    pub fn card(&self) -> Card {
        let name = format!("{} {}", self.given_name, self.family_name);
        Card::new("User", self.id.to_string(), "familyName", &name)
    }

    /// Whether each of these words is like a part of their name.
    fn has(&self, words: &[&str], is_like: fn(&str, &str) -> bool) -> bool {
        let credential = self.credential.as_deref().unwrap_or_default();
        let name = format!("{} {} {credential}", self.given_name, self.family_name);
        let name = name.to_lowercase();
        let parts: Vec<_> = name.split(BETWEEN).collect();
        let is_there = |word: &&str| parts.iter().any(|part| is_like(part, &word.to_lowercase()));
        words.iter().all(is_there)
    }
}

/// The words of a name, without the titles in front of it: "Okafor" of "Dr. Okafor".
fn words(name: &str) -> Vec<&str> {
    let words = name.split(BETWEEN).filter(|word| !word.is_empty());
    let mut words: Vec<_> = words.collect();
    let is_title = |word: &&&str| TITLES.contains(&word.to_lowercase().as_str());
    let titles = words.iter().take_while(is_title).count();
    if titles < words.len() {
        words.drain(..titles);
    }
    words
}

/// Everybody who sees patients here, goes by this name and is one that `counts`.
///
/// The list also finds a word within another one and in an email address: "Lee" in "Kathleen". The free time of somebody
/// else would be the answer then, so what counts are the beginnings of names. And when somebody is called "Ng", nobody
/// means "Nguyen", also when "Ng" has left.
///
/// # Errors
///
/// When nobody does. The sentence is for whoever has asked.
pub(super) async fn providers(
    tool: &'static str,
    name: &str,
    counts: fn(&Provider) -> bool,
    context: &Context,
) -> Result<Vec<Provider>, Error> {
    let words = words(name);
    let query = vec![
        ("isProvider", true.to_string()),
        ("pageSize", 100.to_string()),
        ("q", words.join(" ")),
    ];
    let request = Request::get("/bff/v0/users", query);
    let found: Page<Provider> = context.read(tool, "a list of colleagues", request).await?;
    let mut found = found.data;
    found.retain(|one| one.has(&words, |part, word| part.starts_with(word)));
    let is_called = |one: &Provider| one.has(&words, |part, word| part == word);
    if found.iter().any(is_called) {
        found.retain(is_called);
    }
    found.retain(counts);
    if found.is_empty() {
        let nobody = "Nobody who sees patients here has this name. A title is no part of a name, \
                      and one word of the name is enough.";
        return Err(Error::Failed(nobody.to_owned()));
    }
    Ok(found)
}
