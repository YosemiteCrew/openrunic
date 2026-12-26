//! Whose chart it is, who wrote the summary, and who answers for it.
//!
//! The standard fixes the order these come in, and a receiver that checks turns away a document that has
//! them in another one.

use chrono::NaiveDate;
use openrunic_hl7v2::Timestamp;

use crate::Error;
use crate::datatypes::{
    HOME, MOBILE, WORK, address, code, given, id, not_stated, person_name, read_address, read_day,
    read_id, read_telecom, read_text, read_time, span, telecoms, template_ids, text, time, unknown,
};
use crate::domain::{Author, Document, Gender, Id, Organisation, Patient, Period};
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
            code("confidentialityCode", "N", CONFIDENTIALITY, "normal"),
            // The language the document is in, which is not always the one the patient speaks.
            Element::new("languageCode").attr("code", "en-US"),
            record_target(&document.patient),
            author(&document.author, document.effective_at),
            custodian(&document.custodian),
            care_provided(document.covering_period),
        ])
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

pub(crate) fn read_patient(root: &Element<'_>) -> Result<Patient, Error> {
    let role = root.at(&["recordTarget", "patientRole"]);
    let person = role.and_then(|role| role.child("patient"));
    let name = person.and_then(|person| person.child("name"));
    let ids = || read_ids(role);
    Ok(Patient {
        id: ids().find(|id| id.extension.is_none()),
        // The first number a practice gave out, wherever in the list it stands.
        mrn: ids().find(|id| id.extension.is_some() && id.root != SSN),
        given_name: read_text(name, "given").unwrap_or_default(),
        family_name: read_text(name, "family").unwrap_or_default(),
        birth_date: read_birth_date(person)?,
        gender: read_gender(person),
        language: person
            .and_then(|person| person.at(&["languageCommunication", "languageCode"]))
            .and_then(|language| language.get("code"))
            .map(str::to_owned),
        address: read_address(role.and_then(|role| role.child("addr"))),
        phone: read_telecom(role, "tel"),
        email: read_telecom(role, "mailto"),
    })
}

fn read_birth_date(person: Option<&Element<'_>>) -> Result<Option<NaiveDate>, Error> {
    read_day(person.and_then(|person| person.child("birthTime")))
}

/// Whether the date of birth was given to the day. `199403` is read as the first of March, which is
/// enough to show and not enough to tell two people apart by. What follows the digits is not the date.
pub(crate) fn has_whole_birth_date(root: &Element<'_>) -> bool {
    root.at(&["recordTarget", "patientRole", "patient", "birthTime"])
        .and_then(|birth| birth.get("value"))
        .map(|value| value.trim().bytes().take_while(u8::is_ascii_digit))
        .is_some_and(|digits| digits.count() >= "YYYYMMDD".len())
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
