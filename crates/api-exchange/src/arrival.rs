//! A chart summary that another practice has sent: what is in it, for somebody to go through.
//!
//! Nothing of it is written into a chart. Which of these problems are on our list already, which of these
//! medicines we have stopped and whether this is the same allergy under another name is for a person to
//! decide. So the answer has everything that person needs for it, and that includes what could not be read.

use std::collections::BTreeMap;

use openrunic_api_core::{
    About, Body, Caller, Event, Json, Method, Paging, Permission, Problem, Purpose, Route, needs,
};
use openrunic_ccda as ccda;
use openrunic_database::{
    Filter, Order,
    tables::{
        Table,
        clinical::AllergyCriticality,
        practice::Facility,
        registration::{Document, Patient, SensitivityClass},
    },
};
use openrunic_schema::{Day, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{path, readable};

/// A document to look into.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct ArrivedDocument {
    /// The document itself, as XML, and never where it is. This server fetches nothing.
    #[schemars(length(min = 1, max = ccda::MAX_LENGTH))]
    pub document: String,
}

impl Rules for ArrivedDocument {}

/// What is in a document from another practice.
///
/// It is the same however often the same document is looked into, and nobody keeps it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentPreview {
    /// Which document this is about.
    pub source: Source,
    /// Who says so.
    pub provenance: Provenance,
    /// Whom the document is about, in its own words.
    pub patient: DescribedPatient,
    /// The practice that sent it.
    pub custodian: String,
    /// When the practice that sent it says that all this was so.
    pub effective_at: String,
    /// How confidential the document says that it is, if it says so. What is taken over from it has to be kept
    /// like that here as well.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sensitivity_class: Option<SensitivityClass>,
    /// How many entries of each kind were read, by the name of the section.
    pub counts: BTreeMap<String, usize>,
    /// The numbers of all sections added up.
    pub totals: Totals,
    /// Every section: those that were read, those that were not, and those that are missing.
    pub sections: Vec<SectionPreview>,
    /// What was not read.
    pub rejections: Vec<Rejection>,
    /// Whether this is a patient of this practice.
    pub identity: Identity,
    /// The allergies, to decide about one by one.
    pub allergies: Vec<ArrivedAllergy>,
    /// The medicines.
    pub medications: Vec<ArrivedMedicine>,
    /// The problems.
    pub problems: Vec<ArrivedProblem>,
    /// The entries that do not say what they are about. They are named and not just counted, because
    /// somebody has to look at each of them.
    pub unidentified: Vec<Unidentified>,
}

/// Which document it is.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Source {
    /// The SHA-256 digest of its text.
    pub sha256: String,
}

/// Who says what is in a document, and since when. What the document does not say is empty.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Provenance {
    /// What the document calls itself.
    pub document_id: String,
    /// The identifier of the practice that sent it.
    pub custodian_id: String,
    /// The name of that practice.
    pub custodian_name: String,
    /// The identifier of whoever put it together.
    pub author_id: String,
    /// Their name.
    pub author_name: String,
    /// When the document says that all this was so.
    pub effective_at: String,
}

/// Whom a document is about.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DescribedPatient {
    /// Their number: the one that was compared, or else the first in the document. What another practice has given
    /// out can be the number of somebody else here.
    pub mrn: String,
    /// The first name.
    pub given_name: String,
    /// The family name.
    pub family_name: String,
    /// The day of birth. When only the month or the year was said it is the first day of that, and
    /// `hasWholeBirthDate` is false: nobody has said that they were born on it.
    pub birth_date: String,
    /// Whether the document says on which day they were born.
    pub has_whole_birth_date: bool,
}

/// The numbers of all sections of a document added up.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    /// The sections in the document.
    pub source_sections: usize,
    /// Those of them that this server knows.
    pub supported_sections: usize,
    /// Those that a summary usually has and this one does not.
    pub absent_sections: usize,
    /// Those that this server does not know, or that are about somebody else than the patient.
    pub unsupported_sections: usize,
    /// Those that were there twice.
    pub duplicate_sections: usize,
    /// The entries in the document.
    pub source_entries: usize,
    /// Those of them that were read.
    pub mapped_entries: usize,
    /// Those that were not.
    pub rejected_entries: usize,
    /// Those that were read and do not say what they are about.
    pub unidentified_entries: usize,
}

/// What became of one section of a document.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionPreview {
    /// Which section it is.
    pub name: String,
    /// What the document calls it.
    pub title: String,
    /// Its LOINC code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Whether it was read.
    pub status: SectionStatus,
    /// Where in the document it begins.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_offset: Option<usize>,
    /// How many entries it has.
    pub source_entries: usize,
    /// How many of them were read.
    pub mapped_entries: usize,
    /// How many were not.
    pub rejected_entries: usize,
    /// What it says in words, when it has no entries. The row of a table is one line, with its cells as in
    /// `Latex | Hives`. One that is `unsupported` or `duplicate` is only named.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// Whether a section was read.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SectionStatus {
    /// The document does not have it.
    Absent,
    /// It is there, and has nothing in it, or is marked as having no information and has no table with rows. What it says
    /// all the same is in `text`.
    Empty,
    /// Every entry was read. A part of one can still be among the rejections.
    Mapped,
    /// Some entries were read.
    Partial,
    /// None of it could be read. When it is only written in words, they are in `text`.
    Rejected,
    /// This server does not know it, or it is about somebody else than the patient.
    Unsupported,
    /// It was there already.
    Duplicate,
}

/// Something in a document that was not read.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rejection {
    /// Whether it is a whole section or one entry.
    pub kind: RejectionKind,
    /// In which section.
    pub section: String,
    /// Why it was not read.
    pub reason: RejectionReason,
    /// Where in the document it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_offset: Option<usize>,
}

/// How much was not read.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RejectionKind {
    /// A section.
    Section,
    /// One entry, or a part of one of which the rest was read.
    Entry,
}

/// Why something was not read.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RejectionReason {
    /// This server does not know the section.
    UnsupportedSection,
    /// The section was there already.
    DuplicateSection,
    /// The section is only written in words, and somebody has to read them.
    TextOnlySection,
    /// It is about somebody else than the patient, such as the newborn in the summary of a mother.
    OtherPerson,
    /// The other practice has taken the entry back: it was cancelled, struck out or replaced.
    WithdrawnEntry,
    /// Nothing could be made of the entry.
    UnmappedEntry,
}

/// Whether the document is about a patient of this practice, as far as that can be said. Which patient that
/// would be is not in it, because a number that is the same is no proof.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    /// What came of the comparison.
    pub status: IdentityStatus,
    /// What was compared.
    pub compared_by: ComparedBy,
    /// What is different about the patient with the same number.
    pub differences: Vec<IdentityDifference>,
}

/// What came of comparing the patient of a document with those of this practice.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum IdentityStatus {
    /// Whoever asked may not see every patient, so nobody has looked.
    NotChecked,
    /// The document does not say enough: no number of this practice, or no whole day of birth.
    Insufficient,
    /// Nobody here has that number.
    NoMatch,
    /// Somebody has it, with the same name and day of birth.
    Match,
    /// Somebody has it, and is somebody else by name or day of birth.
    Conflict,
    /// The document has several numbers of this practice, and they are those of several patients.
    Ambiguous,
}

/// What two patients were compared by.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ComparedBy {
    /// Nothing.
    None,
    /// The number of the chart.
    Mrn,
}

/// Something that is different about two patients with the same number.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum IdentityDifference {
    /// The first name.
    GivenName,
    /// The family name.
    FamilyName,
    /// The day of birth.
    BirthDate,
}

/// Something with a name, and with a code when the document has one.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArrivedValue {
    /// The code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The OID of the system it comes from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_system: Option<String>,
    /// What a person reads.
    pub display: String,
}

/// An allergy in a document.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct ArrivedAllergy {
    /// To what.
    pub substance: ArrivedValue,
    /// What happens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reaction: Option<String>,
    /// How bad it could get.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub criticality: Option<AllergyCriticality>,
    /// Whether it goes on: `active`, `completed`, `aborted` or `suspended`.
    pub status: String,
    /// The day it began, or the first day of the month or the year when no more was said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub onset: Option<Day>,
}

/// A medicine in a document.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct ArrivedMedicine {
    /// Which one.
    pub medication: ArrivedValue,
    /// How it is taken.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sig: Option<String>,
    /// Whether it goes on: `active`, `completed`, `aborted` or `suspended`. One that is said to go on and had
    /// ended before the document was written is `completed`.
    pub status: String,
    /// The day they began to take it, or the first day of the month or the year when no more was said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<Day>,
    /// The day they stop or stopped, in the same way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<Day>,
}

/// A problem in a document.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct ArrivedProblem {
    /// Which one.
    pub problem: ArrivedValue,
    /// Whether it goes on: `active`, `completed`, `aborted` or `suspended`.
    pub status: String,
    /// The day it began, or the first day of the month or the year when no more was said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub onset: Option<Day>,
    /// The day it was over, in the same way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved: Option<Day>,
}

/// An entry that does not say what it is about.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Unidentified {
    /// In which section.
    pub section: String,
    /// What it is called for want of anything better.
    pub display: String,
    /// Where in the document it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_offset: Option<usize>,
}

impl From<ccda::CodedValue> for ArrivedValue {
    fn from(value: ccda::CodedValue) -> Self {
        let (code, code_system) = value.code.map(|code| (code.code, code.system)).unzip();
        Self {
            code,
            code_system,
            display: value.display,
        }
    }
}

impl From<ccda::SectionAccount> for SectionPreview {
    fn from(section: ccda::SectionAccount) -> Self {
        Self {
            name: section.name,
            title: section.title,
            code: section.code,
            status: match section.status {
                ccda::SectionStatus::Absent => SectionStatus::Absent,
                ccda::SectionStatus::Empty => SectionStatus::Empty,
                ccda::SectionStatus::Mapped => SectionStatus::Mapped,
                ccda::SectionStatus::Partial => SectionStatus::Partial,
                ccda::SectionStatus::Rejected => SectionStatus::Rejected,
                ccda::SectionStatus::Unsupported => SectionStatus::Unsupported,
                ccda::SectionStatus::Duplicate => SectionStatus::Duplicate,
            },
            source_offset: section.source_offset,
            source_entries: section.source_entries,
            mapped_entries: section.mapped_entries,
            rejected_entries: section.rejected_entries,
            text: section.text,
        }
    }
}

impl From<ccda::Rejection> for Rejection {
    fn from(rejection: ccda::Rejection) -> Self {
        Self {
            kind: match rejection.kind {
                ccda::RejectionKind::Section => RejectionKind::Section,
                ccda::RejectionKind::Entry => RejectionKind::Entry,
            },
            section: rejection.section,
            reason: match rejection.reason {
                ccda::RejectionReason::UnsupportedSection => RejectionReason::UnsupportedSection,
                ccda::RejectionReason::DuplicateSection => RejectionReason::DuplicateSection,
                ccda::RejectionReason::TextOnlySection => RejectionReason::TextOnlySection,
                ccda::RejectionReason::OtherPerson => RejectionReason::OtherPerson,
                ccda::RejectionReason::WithdrawnEntry => RejectionReason::WithdrawnEntry,
                ccda::RejectionReason::UnmappedEntry => RejectionReason::UnmappedEntry,
            },
            source_offset: Some(rejection.source_offset),
        }
    }
}

impl From<ccda::Totals> for Totals {
    fn from(totals: ccda::Totals) -> Self {
        Self {
            source_sections: totals.source_sections,
            supported_sections: totals.supported_sections,
            absent_sections: totals.absent_sections,
            unsupported_sections: totals.unsupported_sections,
            duplicate_sections: totals.duplicate_sections,
            source_entries: totals.source_entries,
            mapped_entries: totals.mapped_entries,
            rejected_entries: totals.rejected_entries,
            unidentified_entries: totals.unidentified_entries,
        }
    }
}

pub(crate) fn routes() -> Vec<Route> {
    let read = Route::new(
        Method::POST,
        path::READ_SUMMARY,
        needs(Permission::DocumentWrite, read),
        About {
            operation: "importCcd",
            tag: "patients",
            summary: "Read a C-CDA another organisation sent, and report what is in it.",
            description: "Parses a Continuity of Care Document and returns a deterministic, ephemeral \
                migration preview. Every supported, absent, duplicate and unsupported section is accounted \
                for; rejected and unidentified entries include source offsets, provenance stays attached, \
                and an MRN match is reported only as a non-selecting identity status. What was struck out, \
                or is about somebody else than the patient, is named among the rejections and not listed; a \
                section written only in words is returned as text; and a document about more than one person \
                is refused. Writes nothing: \
                merging an arriving document is a clinical decision - which of these problems are already \
                on our list, which of these medications did we stop, is this the same allergy under another \
                name - and a machine that took that decision would produce a duplicate problem list on its \
                best day.",
            answers: &[(
                200,
                "A reproducible read-only preview for a person to reconcile.",
            )],
        },
    );
    vec![
        read.says(
            400,
            "The document could not be read; the reason names where it failed.",
        )
        .says(403, "The role lacks document.write.")
        .says(422, "The body parsed as JSON and carried no document."),
    ]
}

async fn read(
    caller: &mut Caller,
    Body(arrived): Body<ArrivedDocument>,
) -> Result<Json<DocumentPreview>, Problem> {
    // The words of the reader are passed on: they say where in the document it stopped, and whoever asks has
    // the document open next to this.
    let import = ccda::read(&arrived.document)
        .map_err(|error| Problem::malformed(format!("This document could not be read. {error}")))?;
    let (identity, compared) = compare(caller, &import).await?;
    let mut preview = preview(&arrived.document, import, identity);
    if let Some(number) = compared {
        preview.patient.mrn = number;
    }

    caller.note(Event {
        action: "ccd.parsed",
        target: Document::NAME,
        // It is no document of ours, so it has no other name.
        id: preview.source.sha256.clone(),
        chart: None,
        facility: None,
        metadata: json!({
            "custodian": readable(&preview.custodian),
            "mrn": readable(&preview.patient.mrn),
            "counts": &preview.counts,
            "totals": &preview.totals,
            "identity": preview.identity.status,
        }),
    });
    Ok(Json(preview))
}

fn preview(source: &str, import: ccda::Import, identity: Identity) -> DocumentPreview {
    let totals = import.totals().into();
    let document = import.document;
    let count = |section: ccda::SectionName, entries: usize| (section.to_string(), entries);
    let counts = [
        count(ccda::SectionName::Allergies, document.allergies.len()),
        count(ccda::SectionName::Medications, document.medications.len()),
        count(ccda::SectionName::Problems, document.problems.len()),
        count(ccda::SectionName::Results, document.results.len()),
        count(ccda::SectionName::Vitals, document.vitals.len()),
        count(
            ccda::SectionName::Immunisations,
            document.immunisations.len(),
        ),
        count(ccda::SectionName::Encounters, document.encounters.len()),
        count(ccda::SectionName::Plan, document.plan.len()),
        count(
            ccda::SectionName::SocialHistory,
            document.social_history.len(),
        ),
    ];
    let named = |id: Option<ccda::Id>| id.map(|id| id.to_string()).unwrap_or_default();
    let effective_at = match document.effective_at {
        Some(ccda::Timestamp::Date(day)) => day.to_string(),
        Some(ccda::Timestamp::Instant(at)) => Instant::from(at).to_string(),
        None => String::new(),
    };
    let author = document.author;
    let author_name = format!("{} {}", author.given_name, author.family_name);
    let patient = document.patient;
    DocumentPreview {
        source: Source {
            sha256: sha256(source),
        },
        provenance: Provenance {
            document_id: named(document.id),
            custodian_id: named(document.custodian.id),
            custodian_name: document.custodian.name.clone(),
            author_id: named(author.id),
            author_name: author_name.trim().to_owned(),
            effective_at: effective_at.clone(),
        },
        patient: DescribedPatient {
            mrn: number(patient.mrn.as_ref()).to_owned(),
            given_name: patient.given_name,
            family_name: patient.family_name,
            birth_date: patient
                .birth_date
                .map(|day| day.to_string())
                .unwrap_or_default(),
            has_whole_birth_date: import.has_whole_birth_date,
        },
        custodian: document.custodian.name,
        effective_at,
        sensitivity_class: document.confidentiality.map(|known| match known {
            ccda::Confidentiality::Normal => SensitivityClass::Normal,
            ccda::Confidentiality::Restricted => SensitivityClass::Restricted,
            ccda::Confidentiality::VeryRestricted => SensitivityClass::VeryRestricted,
        }),
        counts: counts.into(),
        totals,
        sections: import.sections.into_iter().map(Into::into).collect(),
        rejections: import.rejections.into_iter().map(Into::into).collect(),
        identity,
        allergies: document
            .allergies
            .into_iter()
            .map(|allergy| ArrivedAllergy {
                substance: allergy.substance.into(),
                reaction: allergy.reaction,
                criticality: allergy.criticality.map(|how_bad| match how_bad {
                    ccda::Criticality::Low => AllergyCriticality::Low,
                    ccda::Criticality::High => AllergyCriticality::High,
                    ccda::Criticality::UnableToAssess => AllergyCriticality::UnableToAssess,
                }),
                status: word(allergy.status),
                onset: allergy.onset.map(Day::from),
            })
            .collect(),
        medications: document
            .medications
            .into_iter()
            .map(|medicine| ArrivedMedicine {
                medication: medicine.medication.into(),
                sig: medicine.sig,
                status: word(medicine.status),
                start: medicine.start.map(Day::from),
                end: medicine.end.map(Day::from),
            })
            .collect(),
        problems: document
            .problems
            .into_iter()
            .map(|problem| ArrivedProblem {
                problem: problem.problem.into(),
                status: word(problem.status),
                onset: problem.onset.map(Day::from),
                resolved: problem.resolved.map(Day::from),
            })
            .collect(),
        unidentified: import
            .unidentified
            .into_iter()
            .map(|entry| Unidentified {
                section: entry.section.to_string(),
                display: entry.display,
                source_offset: Some(entry.source_offset),
            })
            .collect(),
    }
}

/// The number of a chart, without whoever gave it out.
fn number(mrn: Option<&ccda::Id>) -> &str {
    mrn.map(|mrn| mrn.extension.as_deref().unwrap_or(&mrn.root))
        .unwrap_or_default()
}

fn word(status: ccda::Status) -> String {
    match status {
        ccda::Status::Active => "active",
        ccda::Status::Completed => "completed",
        ccda::Status::Aborted => "aborted",
        ccda::Status::Suspended => "suspended",
    }
    .to_owned()
}

fn sha256(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Whether somebody here has the number that is in the document, and is the same person.
///
/// Only a number of this practice is looked for, because every practice has a number 1001. It can stand beside
/// those of others, and in any place. And it is only looked for when somebody asks who may see every patient:
/// for anybody else "nobody has it" could mean that somebody does whom they may not see.
///
/// The number that this is about comes with it, when there is one.
async fn compare(
    caller: &mut Caller,
    import: &ccda::Import,
) -> Result<(Identity, Option<String>), Problem> {
    let nothing = |status| {
        let identity = Identity {
            status,
            compared_by: ComparedBy::None,
            differences: Vec::new(),
        };
        (identity, None)
    };
    let described = &import.document.patient;
    let numbers = import.record_numbers.iter().filter_map(|id| {
        let number = id.extension.as_deref()?.trim();
        let issuer = Uuid::try_parse(&id.root).ok()?;
        (!number.is_empty()).then_some((issuer, number))
    });
    let numbers: Vec<_> = numbers.collect();
    if numbers.is_empty() || !import.has_whole_birth_date {
        return Ok(nothing(IdentityStatus::Insufficient));
    }
    if !caller.may(Permission::PatientRead) || !caller.may(Permission::FacilityAll) {
        return Ok(nothing(IdentityStatus::NotChecked));
    }
    let issuers = numbers.iter().map(|(issuer, _)| issuer);
    let sites = Filter::default().is_one_of("id", issuers);
    let sites = caller.all::<Facility>(&sites, &[]).await?;
    let mut issuers: Vec<_> = sites.iter().map(|site| site.id).collect();
    issuers.push(caller.principal().practice);
    let ours = numbers
        .iter()
        .filter(|(issuer, _)| issuers.contains(issuer))
        .map(|(_, number)| number);
    let ours: Vec<&str> = ours.copied().collect();
    let Some(&first) = ours.first() else {
        return Ok(nothing(IdentityStatus::Insufficient));
    };

    let filter = Filter::default().is_one_of("mrn", ours);
    let two = Paging {
        page_size: 2,
        ..Paging::default()
    };
    let mut index = caller.every_chart(Purpose::PatientIndex)?;
    let found = index
        .list::<Patient>(&filter, &[Order::Rising("familyName")], two)
        .await?;
    let compared = |number: &str, status, differences| {
        let identity = Identity {
            status,
            compared_by: ComparedBy::Mrn,
            differences,
        };
        (identity, Some(number.to_owned()))
    };
    Ok(match found.data.as_slice() {
        [] => compared(first, IdentityStatus::NoMatch, Vec::new()),
        [patient] => {
            let same = |ours: &str, theirs: &str| {
                ours.trim().to_lowercase() == theirs.trim().to_lowercase()
            };
            let mut differences = Vec::new();
            if !same(&patient.given_name, &described.given_name) {
                differences.push(IdentityDifference::GivenName);
            }
            if !same(&patient.family_name, &described.family_name) {
                differences.push(IdentityDifference::FamilyName);
            }
            if Some(patient.birth_date) != described.birth_date.map(Day::from) {
                differences.push(IdentityDifference::BirthDate);
            }
            let status = if differences.is_empty() {
                IdentityStatus::Match
            } else {
                IdentityStatus::Conflict
            };
            compared(&patient.mrn, status, differences)
        }
        _ => compared(first, IdentityStatus::Ambiguous, Vec::new()),
    })
}
