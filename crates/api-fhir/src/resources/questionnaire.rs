//! The forms of the practice.

use openrunic_api_core::{Permission, Problem};
use openrunic_database::{
    Filter, Order,
    tables::forms::{FormDefinition, FormStatus},
};
use openrunic_fhir::{form, questionnaire};
use serde_json::Value;

use crate::{
    Installation,
    parameter::{Kind, Parameter},
    resource::{Parts, Records, Resource},
};

impl Resource for FormDefinition {
    const KIND: &str = "Questionnaire";
    const PROFILE: Option<&str> = None;
    const NEEDS: Permission = Permission::FormRead;
    const PARAMETERS: &[Parameter] = &[Parameter::by(
        "name",
        Kind::String,
        "The form's stable key, for example `intake`.",
        name,
    )];
    const ORDER: &[Order] = &[Order::Falling("version")];
    type Parts = Address;

    /// A draft can still change under whoever has its address. Once a form is published it cannot.
    fn only() -> Filter {
        Filter::default().is("status", FormStatus::Published)
    }

    fn write(&self, Address(address): &Address) -> Result<Value, String> {
        // A form without its questions would look like one that asks nothing.
        let form = form(self);
        let form = form.map_err(|why| format!("Questionnaire/{} is left out. {why}", self.id))?;
        // What FHIR cannot say about the form stands in the resource, at the question it is about.
        let (questionnaire, _) = questionnaire(self, &form, address);
        Ok(questionnaire)
    }
}

/// The address that the forms are published under.
pub struct Address(String);

impl Parts<FormDefinition> for Address {
    async fn of(_: &[FormDefinition], records: &mut Records<'_>) -> Result<Self, Problem> {
        Ok(Self(address(records.installation)))
    }
}

/// The address that forms go by, here and in the answers to them. An installation that says none of its
/// own has the one of the project, which nobody can open.
pub(super) fn address(installation: &Installation) -> String {
    let own = installation.base.as_deref();
    own.unwrap_or("https://openrunic.org/fhir").to_owned()
}

/// A form is known by its key, `intake-vitals`, and the resource has it as a name, `IntakeVitals`. Either
/// finds the form when it is all there. Part of a key does not, because whoever sends a key means that
/// form and not another one that begins like it.
fn name(filter: Filter, sought: &str) -> Result<Filter, String> {
    let is_a_name = sought.starts_with(|first: char| first.is_ascii_uppercase());
    Ok(if is_a_name {
        filter.is_one_of("key", keys(sought))
    } else {
        filter.is("key", sought)
    })
}

/// The keys that have this name. A word begins with a capital there, or with a digit, and then nobody can
/// see whether a hyphen stood before it: `Phq9` can be `phq9` and `phq-9`. One with two hyphens in a row, or
/// with one at its end, is found by the key alone.
fn keys(name: &str) -> Vec<String> {
    /// A key is no longer than this, and a name is no longer than its key.
    const LONGEST: usize = 64;
    /// So many are tried. A form with more digits in its key than that takes is found by the key.
    const MOST: usize = 256;

    let mut keys = vec![String::new()];
    if name.len() > LONGEST {
        keys.clear();
    }
    for (place, letter) in name.char_indices() {
        let small = letter.to_ascii_lowercase();
        let joined = |key: &String| format!("{key}{small}");
        let apart = |key: &String| format!("{key}-{small}");
        keys = match letter {
            'A'..='Z' if place > 0 => keys.iter().map(apart).collect(),
            '0'..='9' if keys.len() < MOST => {
                let both = |key: &String| [joined(key), apart(key)];
                keys.iter().flat_map(both).collect()
            }
            _ => keys.iter().map(joined).collect(),
        };
    }
    keys
}
