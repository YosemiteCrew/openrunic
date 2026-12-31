//! The tools there are, and which of them a person can see.

use std::{error, fmt};

use serde_json::Value;

use crate::{
    Grant, Principal, Surface, Tier, Tool,
    compartment::{CHART, ORGANISATION},
};

/// What a tool for a patient may not ask for either. The chart is the one the session is for, and
/// there is nobody to look up.
const PATIENT: [&str; 3] = [CHART, "patientMrn", "mrn"];

/// How the name of a tool that reaches the outside would begin.
///
/// The assistant sees private records and reads what outsiders wrote. If it could also send
/// something somewhere, an instruction hidden in a message could carry a record out. It cannot,
/// because no such tool can be registered.
const OUTBOUND: [&str; 13] = [
    "send", "email", "sms", "fax", "webhook", "fetch", "notify", "publish", "transmit", "dispatch",
    "share", "export", "upload",
];

/// The tools there are, and who is granted which.
pub struct Registry {
    tools: Vec<Tool>,
    grants: &'static [Grant],
}

impl Registry {
    /// Takes tools that keep the rules, in the order the model is offered them.
    ///
    /// A tool being here lets nobody use it. That takes a grant, and the permissions it names.
    ///
    /// # Errors
    ///
    /// When a tool breaks a rule, so that a program holding one does not start.
    pub fn new(tools: Vec<Tool>, grants: &'static [Grant]) -> Result<Self, RegistryError> {
        for (place, tool) in tools.iter().enumerate() {
            let id = tool.definition.id;
            if tools
                .iter()
                .skip(place + 1)
                .any(|other| other.definition.id == id)
            {
                return Err(RegistryError::Duplicate(id));
            }
            keeps_the_rules(tool)?;
        }
        Ok(Self { tools, grants })
    }

    /// The tools that exist for a person, in the order they are offered.
    ///
    /// A tool somebody may not use is not refused to them, it is not there. A refusal would say
    /// that there is such a thing, and a model spends turns on what it knows the name of. So a name
    /// that is not in here and a name nobody ever gave a tool have to be answered alike.
    pub fn visible<'a>(&'a self, principal: &'a Principal) -> impl Iterator<Item = &'a Tool> {
        self.tools.iter().filter(|tool| {
            let tool = &tool.definition;
            let granted = self.grants.iter().any(|grant| {
                grant.surface == principal.surface
                    && principal.roles.iter().any(|role| role == grant.role)
                    && grant.tools.contains(&tool.id)
            });
            granted
                && tool.surface == principal.surface
                && tool
                    .scopes
                    .iter()
                    .all(|scope| principal.scopes.iter().any(|held| held == scope))
        })
    }

    /// The tool of a name, whether or not anybody may use it. Ask [`Registry::visible`] for that.
    #[must_use]
    pub fn by_id(&self, id: &str) -> Option<&Tool> {
        self.tools.iter().find(|tool| tool.definition.id == id)
    }
}

/// Refuses a tool that asks for something no tool may have, or leaves out what it has to say.
fn keeps_the_rules(tool: &Tool) -> Result<(), RegistryError> {
    let declared = &tool.definition;
    let id = declared.id;
    let Some(verb) = verb(id) else {
        return Err(RegistryError::Name(id));
    };
    let verb = verb.to_ascii_lowercase();
    if let Some(sends) = OUTBOUND.into_iter().find(|sends| verb.starts_with(sends)) {
        return Err(RegistryError::Outbound(id, sends));
    }
    if declared.most_rows == 0 {
        return Err(RegistryError::NoRows(id));
    }
    if declared.tier == Tier::Draft && declared.scopes.is_empty() {
        return Err(RegistryError::NoPermission(id));
    }
    let asks_for = |name: &&str| has_field(&tool.parameters, name);
    if let Some(name) = ORGANISATION.into_iter().find(asks_for) {
        return Err(RegistryError::AsksForOrganisation(id, name));
    }
    if declared.surface == Surface::Patient {
        if let Some(name) = PATIENT.into_iter().find(asks_for) {
            return Err(RegistryError::AsksForPatient(id, name));
        }
        // The check on whose rows come back compares this field, so without it nothing is checked.
        if !has_field(&tool.gives, CHART) {
            return Err(RegistryError::UnnamedChart(id));
        }
    }
    Ok(())
}

/// What a tool does, from an id such as `chart.search`: two words in lower camel case.
fn verb(id: &str) -> Option<&str> {
    let (aggregate, verb) = id.split_once('.')?;
    let is_word = |word: &str, may_hold: fn(&char) -> bool| {
        word.starts_with(|first: char| first.is_ascii_lowercase())
            && word.chars().all(|letter| may_hold(&letter))
    };
    let lower = |letter: &char| letter.is_ascii_lowercase() || letter.is_ascii_digit();
    let named = is_word(aggregate, lower) && is_word(verb, char::is_ascii_alphanumeric);
    named.then_some(verb)
}

/// Whether a JSON Schema has a field of this name, however deep.
fn has_field(schema: &Value, name: &str) -> bool {
    match schema {
        Value::Array(items) => items.iter().any(|item| has_field(item, name)),
        Value::Object(words) => {
            let fields = words.get("properties").and_then(Value::as_object);
            fields.is_some_and(|fields| fields.contains_key(name))
                || words.values().any(|word| has_field(word, name))
        }
        _ => false,
    }
}

/// The rule a tool breaks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RegistryError {
    /// Its id is not two words with a dot between them.
    Name(&'static str),
    /// Another tool has the same id.
    Duplicate(&'static str),
    /// What it does begins with a word for sending something out.
    Outbound(&'static str, &'static str),
    /// It may not give back a single row.
    NoRows(&'static str),
    /// It changes something and names no permission for it.
    NoPermission(&'static str),
    /// It lets the model name an organisation, in this field.
    AsksForOrganisation(&'static str, &'static str),
    /// It is for patients and lets the model name one, in this field.
    AsksForPatient(&'static str, &'static str),
    /// It is for patients and its rows do not say whose chart they are from.
    UnnamedChart(&'static str),
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name(id) => write!(
                f,
                "Tool id \"{id}\" must be aggregate.verb, lower camel on both sides."
            ),
            Self::Duplicate(id) => write!(f, "Duplicate tool id: {id}"),
            Self::Outbound(id, verb) => write!(
                f,
                "Tool \"{id}\" looks like outbound communication (\"{verb}\"). ADR-0005: the agent \
                 has no outbound-communication tool of any kind, ever."
            ),
            Self::NoRows(id) => write!(
                f,
                "Tool \"{id}\" must declare a minimum-necessary row cap of at least 1."
            ),
            Self::NoPermission(id) => write!(
                f,
                "Tool \"{id}\" changes state and must name the permission the human holds."
            ),
            Self::AsksForOrganisation(id, name) => write!(
                f,
                "Tool \"{id}\" accepts \"{name}\". The runtime supplies the compartment; the model \
                 never names one."
            ),
            Self::AsksForPatient(id, name) => write!(
                f,
                "Tool \"{id}\" is patient-facing and accepts \"{name}\". On the patient surface the \
                 chart is bound from the session and there is no lookup."
            ),
            Self::UnnamedChart(id) => write!(
                f,
                "Tool \"{id}\" is patient-facing and its rows have no \"{CHART}\", so nothing could \
                 check whose they are."
            ),
        }
    }
}

impl error::Error for RegistryError {}
