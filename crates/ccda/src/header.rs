//! Whose chart it is, who wrote the summary, and who answers for it.
//!
//! The standard fixes the order these come in, and a receiver that checks turns away a document that has
//! them in another one.

use std::collections::{HashMap, HashSet};

use openrunic_hl7v2::Timestamp;

use crate::Error;
use crate::datatypes::{
    HOME, MOBILE, WORK, address, code, compare_days, digits_of_day, given, id, not_stated,
    person_name, read_address, read_day, read_id, read_telecom, read_text, read_time, span,
    telecoms, template_ids, text, time, unknown,
};
use crate::domain::{Author, Confidentiality, Document, Gender, Id, Organisation, Patient, Period};
use crate::oids::{self, ADMIN_GENDER, CONFIDENTIALITY, LOINC, NPI, SSN};
use crate::xml::Element;

/// The document element with everything in it that comes before the sections.
pub(crate) fn write(document: &Document) -> Element<'_> {
    let (type_root, type_extension) = oids::CDA;
    Element::new("ClinicalDocument")
        .attr("xmlns", "urn:hl7-org:v3")
        .attr("xmlns:xsi", "http://www.w3.org/2001/XMLSchema-instance")
        .with([
            Element::new("realmCode").attr("code", "US"),
            Element::new("typeId")
                .attr("root", type_root)
                .attr("extension", type_extension),
        ])
        .with(template_ids(oids::US_REALM_HEADER))
        .with(template_ids(oids::CCD))
        .with([
            id(document.id.as_ref()),
            code("code", "34133-9", LOINC, "Summarization of Episode Note"),
            text("title", &document.title),
            time("effectiveTime", document.effective_at),
            confidentiality(document.confidentiality),
            // The language the document is in, which is not always the one the patient speaks.
            Element::new("languageCode").attr("code", "en-US"),
            record_target(&document.patient),
            author(&document.author, document.effective_at),
            custodian(&document.custodian),
            care_provided(document.covering_period),
        ])
}

fn confidentiality<'a>(known: Option<Confidentiality>) -> Element<'a> {
    let (value, display) = match known {
        Some(Confidentiality::Normal) => ("N", "normal"),
        Some(Confidentiality::Restricted) => ("R", "restricted"),
        Some(Confidentiality::VeryRestricted) => ("V", "very restricted"),
        None => return unknown("confidentialityCode"),
    };
    code("confidentialityCode", value, CONFIDENTIALITY, display)
}

/// The standard has three codes below normal, and earlier ones for a reason, such as `PSY`. Whoever wrote one
/// that is not known here meant it as a warning.
pub(crate) fn read_confidentiality(root: &Element<'_>) -> Option<Confidentiality> {
    let code = root.child("confidentialityCode")?.get("code")?;
    Some(match code {
        "N" | "U" | "L" | "M" => Confidentiality::Normal,
        "V" => Confidentiality::VeryRestricted,
        _ => Confidentiality::Restricted,
    })
}

fn record_target(patient: &Patient) -> Element<'_> {
    let language = given(patient.language.as_deref()).map(|language| {
        Element::new("languageCommunication")
            .with([Element::new("languageCode").attr("code", language)])
    });
    let person = Element::new("patient")
        .with([
            person_name(&patient.given_name, &patient.family_name),
            gender(patient.gender),
            time("birthTime", patient.birth_date),
            not_stated("raceCode"),
            not_stated("ethnicGroupCode"),
        ])
        .with(language);
    let role = Element::new("patientRole")
        // The identifier this system knows the person by, and the number a person will search for.
        .with([id(patient.id.as_ref())])
        .with(patient.mrn.as_ref().map(|mrn| id(Some(mrn))))
        .with([address(HOME, patient.address.as_ref())])
        .with(telecoms(
            MOBILE,
            patient.phone.as_deref(),
            patient.email.as_deref(),
        ))
        .with([person]);
    Element::new("recordTarget").with([role])
}

/// Everybody whom the header names as the one the document is about.
fn roles<'s, 'a>(root: &'s Element<'a>) -> impl Iterator<Item = &'s Element<'a>> {
    let targets = root.children("recordTarget");
    targets.flat_map(|target| target.children("patientRole"))
}

/// Whose chart it is, and every record number they have, whoever gave it out.
///
/// Somebody whom two organisations know can stand in the header twice, with the number and the address that
/// each of them has. Everything but the numbers is taken from the first.
pub(crate) fn read_patient(root: &Element<'_>) -> Result<(Patient, Vec<Id>), Error> {
    refuse_a_second_person(root)?;
    let numbers = roles(root).flat_map(|role| read_ids(Some(role)));
    let record_numbers: Vec<_> = numbers
        .filter(|id| id.extension.is_some() && id.root != SSN)
        .collect();
    let role = roles(root).next();
    let person = role.and_then(|role| role.child("patient"));
    let name = person.and_then(|person| person.child("name"));
    let patient = Patient {
        id: read_ids(role).find(|id| id.extension.is_none()),
        mrn: record_numbers.first().cloned(),
        given_name: read_text(name, "given").unwrap_or_default(),
        family_name: read_text(name, "family").unwrap_or_default(),
        birth_date: read_day(birth_time(role))?,
        gender: read_gender(person),
        language: person
            .and_then(|person| person.at(&["languageCommunication", "languageCode"]))
            .and_then(|language| language.get("code"))
            .map(str::to_owned),
        address: read_address(role.and_then(|role| role.child("addr"))),
        phone: read_telecom(role, "tel"),
        email: read_telecom(role, "mailto"),
    };
    Ok((patient, record_numbers))
}

/// Makes sure that whoever stands in the header is one person. The problems and medicines of two would be in
/// the same lists, and nobody could say whose is whose.
///
/// Two people are told apart by their name, by the day they were born, and by the numbers that one practice
/// has for them. Another practice gives the same person another number, and may know another address.
fn refuse_a_second_person(root: &Element<'_>) -> Result<(), Error> {
    let mut known_name = None;
    let mut known_birth = "";
    let mut known_numbers: HashMap<&str, HashSet<&str>> = HashMap::new();
    for role in roles(root) {
        let name = role.at(&["patient", "name"]);
        let name = ["given", "family"].map(|part| read_text(name, part).unwrap_or_default());
        let name = name.map(|part| part.to_lowercase());
        read_day(birth_time(Some(role)))?;
        let birth = digits_of_day(birth_time(Some(role)));
        let mut numbers: HashMap<&str, HashSet<&str>> = HashMap::new();
        for id in role.children("id") {
            let number = given(id.get("extension").map(str::trim));
            if let Some((issuer, number)) = id.get("root").zip(number) {
                numbers.entry(issuer).or_default().insert(number);
            }
        }

        let is_same_name = *known_name.get_or_insert_with(|| name.clone()) == name;
        let is_same_birth = compare_days(known_birth, birth).is_eq();
        let is_same_number = numbers.iter().all(|(issuer, numbers)| {
            let known = known_numbers.get(issuer);
            known.is_none_or(|known| !known.is_disjoint(numbers))
        });
        if !(is_same_name && is_same_birth && is_same_number) {
            let message = "The document is about more than one person";
            return Err(Error::new(message, role.offset));
        }

        if birth.len() > known_birth.len() {
            known_birth = birth;
        }
        for (issuer, numbers) in numbers {
            known_numbers.entry(issuer).or_default().extend(numbers);
        }
    }
    Ok(())
}

fn birth_time<'s, 'a>(role: Option<&'s Element<'a>>) -> Option<&'s Element<'a>> {
    role?.at(&["patient", "birthTime"])
}

/// Whether the date of birth was given to the day. `199403` is read as the first of March, which is
/// enough to show and not enough to tell two people apart by.
pub(crate) fn has_whole_birth_date(root: &Element<'_>) -> bool {
    digits_of_day(birth_time(roles(root).next())).len() == "YYYYMMDD".len()
}

fn read_ids<'s>(holder: Option<&'s Element<'_>>) -> impl Iterator<Item = Id> + use<'s> {
    holder
        .into_iter()
        .flat_map(|holder| holder.elements())
        .filter(|element| element.name == "id")
        .filter_map(read_id)
}

/// `UN` is an answer that is neither of the two, and no code at all is no answer.
fn gender<'a>(gender: Gender) -> Element<'a> {
    let (value, display) = match gender {
        Gender::Male => ("M", "Male"),
        Gender::Female => ("F", "Female"),
        Gender::Other => ("UN", "Undifferentiated"),
        Gender::Unknown => return unknown("administrativeGenderCode"),
    };
    code("administrativeGenderCode", value, ADMIN_GENDER, display)
}

fn read_gender(person: Option<&Element<'_>>) -> Gender {
    match person
        .and_then(|person| person.child("administrativeGenderCode"))
        .and_then(|gender| gender.get("code"))
    {
        Some("M") => Gender::Male,
        Some("F") => Gender::Female,
        Some("UN") => Gender::Other,
        _ => Gender::Unknown,
    }
}

fn author(author: &Author, at: Option<Timestamp>) -> Element<'_> {
    let npi = given(author.npi.as_deref())
        .map(|npi| Element::new("id").attr("root", NPI).attr("extension", npi));
    let person =
        Element::new("assignedPerson").with([person_name(&author.given_name, &author.family_name)]);
    Element::new("author").with([
        time("time", at),
        Element::new("assignedAuthor")
            .with([id(author.id.as_ref())])
            .with(npi)
            .with([not_stated("addr"), not_stated("telecom"), person]),
    ])
}

pub(crate) fn read_author(root: &Element<'_>) -> Author {
    let assigned = root.at(&["author", "assignedAuthor"]);
    let name = assigned.and_then(|author| author.at(&["assignedPerson", "name"]));
    Author {
        id: read_ids(assigned).find(|id| id.root != NPI),
        given_name: read_text(name, "given").unwrap_or_default(),
        family_name: read_text(name, "family").unwrap_or_default(),
        npi: read_ids(assigned)
            .find(|id| id.root == NPI)
            .and_then(|id| id.extension),
    }
}

fn custodian(practice: &Organisation) -> Element<'_> {
    let organisation = Element::new("representedCustodianOrganization")
        .with([id(practice.id.as_ref()), text("name", &practice.name)])
        .with(telecoms(WORK, practice.phone.as_deref(), None))
        .with([address(WORK, practice.address.as_ref())]);
    Element::new("custodian").with([Element::new("assignedCustodian").with([organisation])])
}

pub(crate) fn read_custodian(root: &Element<'_>) -> Organisation {
    let practice = root.at(&[
        "custodian",
        "assignedCustodian",
        "representedCustodianOrganization",
    ]);
    Organisation {
        id: read_ids(practice).next(),
        name: read_text(practice, "name").unwrap_or_default(),
        phone: read_telecom(practice, "tel"),
        address: read_address(practice.and_then(|practice| practice.child("addr"))),
    }
}

/// The care the document is about. The standard asks for both ends of it.
fn care_provided<'a>(period: Option<Period>) -> Element<'a> {
    let start = period.map(|period| period.start);
    let end = period.and_then(|period| period.end);
    Element::new("documentationOf").with([Element::new("serviceEvent")
        .attr("classCode", "PCPR")
        .with([span(start, end, true)])])
}

pub(crate) fn read_period(root: &Element<'_>) -> Result<Option<Period>, Error> {
    let time = root.at(&["documentationOf", "serviceEvent", "effectiveTime"]);
    let bound = |name| read_time(time.and_then(|time| time.child(name)));
    let end = bound("high")?;
    Ok(bound("low")?.map(|start| Period { start, end }))
}
