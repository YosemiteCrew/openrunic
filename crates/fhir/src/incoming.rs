//! A patient that another program sends.
//!
//! FHIR says more about a person than there are columns for, and what has none is passed over: a third
//! given name, the telephone number at work, a code from a list that is not the one kept here. What is
//! in the wrong shape is refused, because nobody would notice that a number is missing until somebody
//! wants to call.

use std::{cmp::Ordering, fmt, sync::LazyLock};

use openrunic_database::tables::registration::AdministrativeGender;
use openrunic_schema::{Day, Instant, Issue, Reader};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{code::Coded, element::content, patient::birth_sex, system};

/// Why a document is not a patient this practice can take on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatientError {
    /// It is not a `Patient`.
    NotAPatient,
    /// It has no medical record number, which is what a patient is found by. Making one up would leave
    /// whoever sent this with a second chart for the same person.
    NoRecordNumber,
    /// It says something that cannot be kept, and keeping the rest would give it another meaning.
    Refused(Vec<Issue>),
}

impl fmt::Display for PatientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAPatient => f.write_str("a FHIR Patient resource is required"),
            Self::NoRecordNumber => {
                write!(f, "an identifier with system {} is required", system::MRN)
            }
            Self::Refused(issues) => {
                let issues: Vec<_> = issues.iter().map(Issue::to_string).collect();
                f.write_str(&issues.join("; "))
            }
        }
    }
}

impl std::error::Error for PatientError {}

static SHAPE: LazyLock<Reader<Incoming>> = LazyLock::new(Reader::default);

/// As much of a patient as there are columns for, the way FHIR has it.
#[derive(Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
struct Incoming {
    identifier: Vec<Identifier>,
    active: Option<bool>,
    name: Vec<Name>,
    telecom: Vec<Contact>,
    gender: Option<String>,
    birth_date: Option<String>,
    deceased_boolean: Option<bool>,
    deceased_date_time: Option<String>,
    address: Vec<Address>,
    marital_status: Concept,
    communication: Vec<Communication>,
    link: Vec<Link>,
    extension: Vec<Extension>,
    modifier_extension: Vec<Value>,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(default)]
struct Identifier {
    r#use: Option<String>,
    r#type: Concept,
    system: Option<String>,
    value: Option<String>,
    period: Period,
}

/// In a list of names FHIR has null for one that is not known, so that the next keeps its place.
#[derive(Default, Deserialize, JsonSchema)]
#[serde(default)]
struct Name {
    r#use: Option<String>,
    text: Option<String>,
    family: Option<String>,
    given: Vec<Option<String>>,
    prefix: Vec<Option<String>>,
    suffix: Vec<Option<String>>,
    period: Period,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(default)]
struct Contact {
    r#use: Option<String>,
    system: Option<String>,
    value: Option<String>,
    period: Period,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
struct Address {
    r#use: Option<String>,
    line: Vec<Option<String>>,
    city: Option<String>,
    state: Option<String>,
    postal_code: Option<String>,
    country: Option<String>,
    period: Period,
}

/// During which time something is true.
#[derive(Default, Deserialize, JsonSchema)]
#[serde(default)]
struct Period {
    start: Option<String>,
    end: Option<String>,
}

impl Period {
    /// Whether it had ended by this moment. An end can be known to the year, the month or the day, and all of that is still
    /// within the period.
    fn is_over(&self, now: Instant) -> bool {
        self.end.as_deref().and_then(|end| compared(end, now)) == Some(Ordering::Less)
    }

    /// Whether it had not begun by this moment.
    fn is_to_come(&self, now: Instant) -> bool {
        self.start.as_deref().and_then(|start| compared(start, now)) == Some(Ordering::Greater)
    }
}

/// Whether a date is before, at or after this moment, as exactly as it is known: to the year, the month, the day or the
/// second. Nothing when it is no date of FHIR, such as one in a thirteenth month, because then nobody can say.
fn compared(date: &str, now: Instant) -> Option<Ordering> {
    // FHIR has no year 0000.
    let known = Some(date).filter(|date| !date.starts_with("0000"));
    let first = first_moment(known?);
    let today = now.day().to_string();
    match today.get(..date.len()) {
        // The last day of the calendar begins after the last moment there is, and many a program writes it for never.
        Some(today) => first
            .get(..10)?
            .parse::<Day>()
            .ok()
            .map(|_| date.cmp(today)),
        None => first.parse::<Instant>().ok().map(|first| first.cmp(&now)),
    }
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(default)]
struct Communication {
    language: Concept,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(default)]
struct Link {
    r#type: Option<String>,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
struct Extension {
    url: Option<String>,
    value_code: Option<String>,
    value_codeable_concept: Concept,
    extension: Vec<Part>,
}

/// One part of an extension that has several, such as one race of somebody who has two.
#[derive(Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
struct Part {
    url: Option<String>,
    value_coding: Coding,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(default)]
struct Concept {
    coding: Vec<Coding>,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(default)]
struct Coding {
    system: Option<String>,
    code: Option<String>,
}

/// What a FHIR patient says, in the columns a patient is kept in.
///
/// A name can be missing and a birth date can be no date, and it is for whoever stores it to say so, by
/// the same rules as for a patient who was typed in. A name that is missing is empty here, so that those
/// rules have something to refuse.
///
/// FHIR has lists where we have one column. The first that is true at this moment counts: not a maiden name, nor
/// an address that somebody moved away from. One that is only for a time, such as the name a newborn is
/// given on the ward, counts when there is no other, and so does one that is still to come, such as the next address.
///
/// The record number is the exception, because everything else on a chart is found by it. Two that could
/// both be the one are refused, whichever comes first. One that is still to come is only taken when there is no other.
///
/// # Errors
///
/// When the document is not a patient at all, or says what a chart cannot. All that is wrong with it is
/// reported at once, and by where it is in the document.
pub fn read_patient(mut resource: Value, now: Instant) -> Result<Value, PatientError> {
    if resource.get("resourceType").and_then(Value::as_str) != Some("Patient") {
        return Err(PatientError::NotAPatient);
    }
    leave_out_nothing(&mut resource);
    let mut sent = SHAPE.read(resource).map_err(PatientError::Refused)?;
    sent.keep_what_is_true(now);
    let numbers = sent.record_numbers(now);
    let mrn = *numbers.first().ok_or(PatientError::NoRecordNumber)?;
    let problems = sent.problems(now);
    if !problems.is_empty() {
        return Err(PatientError::Refused(problems));
    }

    let (nobody, nowhere) = (Name::default(), Address::default());
    let is_nickname = |name: &&Name| is(&name.r#use, "nickname");
    let mut names = sent.name.iter();
    let name = names.find(|name| !is_nickname(name)).unwrap_or(&nobody);
    let nickname = sent.name.iter().find(is_nickname).unwrap_or(&nobody);
    let place = sent.address.first().unwrap_or(&nowhere);
    let identity = sent.extensions(system::extension::GENDER_IDENTITY);

    let mut columns = json!({
        "mrn": mrn,
        "givenName": name.given.first().cloned().flatten().unwrap_or_default(),
        "familyName": name.family.as_deref().unwrap_or_default(),
    });
    let known = content(json!({
        "middleName": name.given.get(1),
        "prefix": name.prefix.first(),
        "suffix": name.suffix.first(),
        "preferredName": nickname.text,
        "birthDate": sent.birth_date,
        "deceasedAt": sent.deceased_date_time.as_deref().map(first_moment),
        "maritalStatusCode": sent.marital_status.code_from(system::MARITAL_STATUS),
        "languageCode": sent
            .communication
            .first()
            .and_then(|spoken| spoken.language.code_from(system::LANGUAGE)),
        "active": sent.active,
        "sexAtBirth": sent.sex_at_birth(),
        "genderIdentityCode": identity
            .flat_map(|identity| &identity.value_codeable_concept.coding)
            .find_map(|coding| coding.code.as_ref()),
        "raceCodes": sent.background(system::extension::RACE),
        "ethnicityCodes": sent.background(system::extension::ETHNICITY),
        "email": sent.contact("email", None),
        "phoneMobile": sent.contact("phone", Some("mobile")),
        "phoneHome": sent.contact("phone", Some("home")),
        "addressLine1": place.line.first(),
        "addressLine2": place.line.get(1),
        "city": place.city,
        "state": place.state,
        "postalCode": place.postal_code,
        "country": place.country,
    }));
    if let (Some(columns), Some(Value::Object(known))) = (columns.as_object_mut(), known) {
        columns.extend(known);
    }
    Ok(columns)
}

impl Incoming {
    /// Leaves out what is no longer true, and puts last what is only true for a time, and after that what is not true yet.
    /// FHIR says so in the `use` of a name, a number or an address or with its period, and one that says neither can be
    /// relied on.
    fn keep_what_is_true(&mut self, now: Instant) {
        let is_true = |purpose: &Option<String>, period: &Period| {
            !is(purpose, "old") && !is(purpose, "maiden") && !period.is_over(now)
        };
        let rank = |purpose: &Option<String>, period: &Period| {
            (period.is_to_come(now), is(purpose, "temp"))
        };
        self.identifier
            .retain(|one| is_true(&one.r#use, &one.period));
        self.name.retain(|one| is_true(&one.r#use, &one.period));
        self.telecom.retain(|one| is_true(&one.r#use, &one.period));
        self.address.retain(|one| is_true(&one.r#use, &one.period));
        self.identifier
            .sort_by_key(|one| rank(&one.r#use, &one.period));
        self.name.sort_by_key(|one| rank(&one.r#use, &one.period));
        self.telecom
            .sort_by_key(|one| rank(&one.r#use, &one.period));
        self.address
            .sort_by_key(|one| rank(&one.r#use, &one.period));
    }

    /// Every number that could be the record number, which is one unless whoever sent this left it open.
    ///
    /// It is known by its system, or else by what kind of number it says it is: whoever sends us a
    /// patient has no way to know what we call our own numbers. Of those, one that is only for a time or
    /// comes second to another counts when there is no other. One that is not true yet comes after all that are.
    fn record_numbers(&self, now: Instant) -> Vec<&str> {
        let rank = |number: &Identifier| {
            let is_ours = is(&number.system, system::MRN);
            let mut kinds = number.r#type.coding.iter();
            let is_one = is_ours || kinds.any(|kind| is(&kind.code, "MR"));
            let is_lesser = is(&number.r#use, "temp") || is(&number.r#use, "secondary");
            is_one.then_some((number.period.is_to_come(now), !is_ours, is_lesser))
        };
        let numbers = self.identifier.iter();
        let numbers = numbers.filter_map(|number| rank(number).zip(number.value.as_deref()));
        let numbers: Vec<_> = numbers.collect();
        let best = numbers.iter().map(|(rank, _)| *rank).min();
        let numbers = numbers.iter().filter(|(rank, _)| Some(*rank) == best);
        numbers.map(|(_, number)| *number).collect()
    }

    /// What cannot be kept, and would change what the rest of it says.
    fn problems(&self, now: Instant) -> Vec<Issue> {
        let numbers = self.record_numbers(now);
        let is_open = numbers.iter().any(|number| Some(number) != numbers.first());
        let only_one = format!(
            "more than one record number, and a chart has one: only that one may have the system {}",
            system::MRN
        );
        let died = self.deceased_boolean == Some(true) && self.deceased_date_time.is_none();
        let lives = self.deceased_boolean == Some(false) && self.deceased_date_time.is_some();
        let replaced = self.link.iter().any(|link| is(&link.r#type, "replaced-by"));
        [
            (is_open, "identifier", only_one.as_str()),
            // The chart has a place for the day and none for the fact alone, and one that does not say
            // so is the chart of somebody alive.
            (
                died,
                "deceasedDateTime",
                "a patient who has died needs a date here",
            ),
            (
                lives,
                "deceasedBoolean",
                "this says that the patient is alive, and there is a date of death",
            ),
            (
                replaced,
                "link",
                "another record replaced this one, and that is the one to send",
            ),
            (
                !self.modifier_extension.is_empty(),
                "modifierExtension",
                "this changes what the rest of the patient says in a way that is not known here",
            ),
        ]
        .into_iter()
        .filter(|(is_wrong, ..)| *is_wrong)
        .map(|(_, path, message)| Issue {
            path: path.to_owned(),
            message: message.to_owned(),
        })
        .collect()
    }

    /// The sex somebody was born with, which is what the chart keeps. FHIR has an extension for it, and an
    /// element for the gender, which can be another. That one counts when nobody has said the first.
    fn sex_at_birth(&self) -> Option<AdministrativeGender> {
        let mut said = self.extensions(system::extension::BIRTH_SEX);
        let said = said.find_map(|extension| extension.value_code.as_deref());
        let at_birth = said.and_then(|code| {
            let mut all = AdministrativeGender::ALL.iter().copied();
            all.find(|sex| birth_sex(*sex) == code)
        });
        let gender = self.gender.as_deref();
        let gender = gender.and_then(|code| AdministrativeGender::with_code(code).next());
        at_birth
            .filter(|sex| *sex != AdministrativeGender::Unknown)
            .or(gender)
            .or(at_birth)
    }

    /// The codes for somebody's race or ethnicity, which are all in one extension.
    fn background(&self, url: &str) -> Vec<&str> {
        self.extensions(url)
            .take(1)
            .flat_map(|extension| &extension.extension)
            .filter(|part| is(&part.url, "ombCategory") || is(&part.url, "detailed"))
            .filter_map(|part| part.value_coding.code.as_deref())
            .collect()
    }

    /// Where to reach somebody, for one purpose or for any.
    fn contact(&self, system: &str, purpose: Option<&str>) -> Option<&str> {
        self.telecom
            .iter()
            .filter(|contact| is(&contact.system, system))
            .filter(|contact| purpose.is_none_or(|purpose| is(&contact.r#use, purpose)))
            .find_map(|contact| contact.value.as_deref())
    }

    fn extensions(&self, url: &str) -> impl Iterator<Item = &Extension> {
        self.extension
            .iter()
            .filter(move |extension| is(&extension.url, url))
    }
}

impl Concept {
    fn code_from(&self, system: &str) -> Option<&str> {
        self.coding
            .iter()
            .filter(|coding| is(&coding.system, system))
            .find_map(|coding| coding.code.as_deref())
    }
}

fn is(text: &Option<String>, expected: &str) -> bool {
    text.as_deref() == Some(expected)
}

/// FHIR lets a date be known to the year, the month or the day. The column holds a moment, and that is
/// the first one of it.
fn first_moment(date: &str) -> String {
    match date.len() {
        4 => format!("{date}-01-01T00:00:00Z"),
        7 => format!("{date}-01T00:00:00Z"),
        10 => format!("{date}T00:00:00Z"),
        _ => date.to_owned(),
    }
}

/// Takes out members that are null or empty text. FHIR has neither, and many programs send them for
/// what they do not know. What is in a list stays, because its place there means something.
fn leave_out_nothing(value: &mut Value) {
    match value {
        Value::Object(members) => {
            members.retain(|_, value| !value.is_null() && value != "");
            members.values_mut().for_each(leave_out_nothing);
        }
        Value::Array(items) => items.iter_mut().for_each(leave_out_nothing),
        _ => {}
    }
}
