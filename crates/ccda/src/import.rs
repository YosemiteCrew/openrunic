//! Reading a summary another practice sent, and accounting for everything in it.
//!
//! Every document comes from a different system, so this takes a section it does not know, an entry it
//! cannot read and a table that is not there in its stride, and says so. What it does not do is guess: a
//! substance it cannot read comes back as "Unknown substance", for somebody to look at.

use serde::Serialize;

use crate::Error;
use crate::datatypes::has_template;
use crate::datatypes::{read_id, read_text, read_time};
use crate::domain::Document;
use crate::header::{has_whole_birth_date, read_author, read_custodian, read_patient, read_period};
use crate::narrative::Narrative;
use crate::section::{About, Section, SectionName, is_denied};
use crate::sections::{
    self, ALLERGIES, ENCOUNTERS, IMMUNISATIONS, MEDICATIONS, PLAN, PROBLEMS, RESULTS,
    SOCIAL_HISTORY, VITALS,
};
use crate::xml::{self, Element};

/// A document that was read, and what became of everything in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    /// What it says.
    pub document: Document,
    /// Whether the date of birth was given to the day. If not, the day in
    /// [`Patient::birth_date`](crate::Patient::birth_date) is the first of the month or the year, and
    /// not something to recognise a person by.
    pub has_whole_birth_date: bool,
    /// The nine sections, and after them those that were not read.
    pub sections: Vec<SectionAccount>,
    /// The sections and entries that were not read.
    pub rejections: Vec<Rejection>,
    /// The entries that were read and do not say what they are about.
    pub unidentified: Vec<Unidentified>,
}

/// What became of one section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionAccount {
    /// Which of the nine it is, or its own code when it is none of them.
    pub name: String,
    /// Its title.
    pub title: String,
    /// Its LOINC code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// How reading it went.
    pub status: SectionStatus,
    /// Where it starts in the document, in UTF-16 units.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_offset: Option<usize>,
    /// How many entries it has.
    pub source_entries: usize,
    /// How many of them were read.
    pub mapped_entries: usize,
    /// How many were not.
    pub rejected_entries: usize,
}

/// How reading a section went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SectionStatus {
    /// The document does not have it.
    Absent,
    /// It has no entries.
    Empty,
    /// Every entry was read.
    Mapped,
    /// Some entries were.
    Partial,
    /// None were.
    Rejected,
    /// It is not one of the nine.
    Unsupported,
    /// The document has another one of the same kind, which was read instead.
    Duplicate,
}

/// Something that was not read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rejection {
    /// Whether it is a section or one entry.
    pub kind: RejectionKind,
    /// The section, as [`SectionAccount::name`] has it.
    pub section: String,
    /// Why.
    pub reason: RejectionReason,
    /// Where it starts in the document, in UTF-16 units.
    pub source_offset: usize,
}

/// What was not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RejectionKind {
    /// A whole section.
    Section,
    /// One entry.
    Entry,
}

/// Why something was not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RejectionReason {
    /// The section is not one of the nine.
    UnsupportedSection,
    /// The section is there twice.
    DuplicateSection,
    /// The entry holds something else than its section should, a date that is not one, or something
    /// that did not happen.
    UnmappedEntry,
}

/// An entry that does not say what it is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Unidentified {
    /// The section it is in.
    pub section: SectionName,
    /// What is shown for it.
    pub display: String,
    /// Where it starts in the document, in UTF-16 units.
    pub source_offset: usize,
}

/// The accounts of all the sections added up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    /// Sections in the document.
    pub source_sections: usize,
    /// Those that were read.
    pub supported_sections: usize,
    /// Those of the nine it does not have.
    pub absent_sections: usize,
    /// Those that are none of the nine.
    pub unsupported_sections: usize,
    /// Those that were there twice.
    pub duplicate_sections: usize,
    /// Entries in the document.
    pub source_entries: usize,
    /// Those that were read.
    pub mapped_entries: usize,
    /// Those that were not.
    pub rejected_entries: usize,
    /// How many times something was read that does not say what it is.
    pub unidentified_entries: usize,
}

impl Import {
    /// Adds the accounts up.
    #[must_use]
    pub fn totals(&self) -> Totals {
        let mut totals = Totals {
            unidentified_entries: self.unidentified.len(),
            ..Totals::default()
        };
        for section in &self.sections {
            let kind = match section.status {
                SectionStatus::Absent => &mut totals.absent_sections,
                SectionStatus::Unsupported => &mut totals.unsupported_sections,
                SectionStatus::Duplicate => &mut totals.duplicate_sections,
                SectionStatus::Empty
                | SectionStatus::Mapped
                | SectionStatus::Partial
                | SectionStatus::Rejected => &mut totals.supported_sections,
            };
            *kind += 1;
            totals.source_sections += usize::from(section.status != SectionStatus::Absent);
            totals.source_entries += section.source_entries;
            totals.mapped_entries += section.mapped_entries;
            totals.rejected_entries += section.rejected_entries;
        }
        totals
    }
}

/// Reads a chart summary.
///
/// # Errors
///
/// When it is not XML, not a clinical document, or says who or when it is about in a date that is not
/// one. Anything else that cannot be read is in the account instead.
pub fn read(document: &str) -> Result<Import, Error> {
    let root = xml::read(document)?;
    if root.name != "ClinicalDocument" {
        return Err(Error::new(
            format!("Expected a ClinicalDocument, found <{}>", root.name),
            root.offset,
        ));
    }

    let mut reading = Reading::of(&root);
    let document = Document {
        id: root.child("id").and_then(read_id),
        title: read_text(Some(&root), "title").unwrap_or_default(),
        effective_at: read_time(root.child("effectiveTime"))?,
        patient: read_patient(&root)?,
        custodian: read_custodian(&root),
        author: read_author(&root),
        covering_period: read_period(&root)?,
        allergies: reading.section(&ALLERGIES),
        medications: reading.section(&MEDICATIONS),
        problems: reading.section(&PROBLEMS),
        results: reading.section(&RESULTS),
        vitals: reading.section(&VITALS),
        immunisations: reading.section(&IMMUNISATIONS),
        encounters: reading.section(&ENCOUNTERS),
        plan: reading.section(&PLAN),
        social_history: reading.section(&SOCIAL_HISTORY),
    };
    reading.account_for_the_rest();
    Ok(Import {
        document,
        has_whole_birth_date: has_whole_birth_date(&root),
        sections: reading.sections,
        rejections: reading.rejections,
        unidentified: reading.unidentified,
    })
}

struct Reading<'s, 'a> {
    /// Every section in the document, and which of the nine it was taken for.
    found: Vec<(&'s Element<'a>, Option<SectionName>)>,
    sections: Vec<SectionAccount>,
    rejections: Vec<Rejection>,
    unidentified: Vec<Unidentified>,
}

impl<'s, 'a> Reading<'s, 'a> {
    fn of(root: &'s Element<'a>) -> Self {
        let mut found = Vec::new();
        if let Some(body) = root.at(&["component", "structuredBody"]) {
            collect_sections(body, &mut found);
        }
        // Each of the nine gets one section at most. Every template is looked at before any code, so a
        // section whose template says one thing and whose code says another goes by its template.
        for matches in [is_by_template, is_by_code] {
            for about in sections::ALL {
                if found.iter().any(|(_, claim)| *claim == Some(about.name)) {
                    continue;
                }
                let free = found
                    .iter_mut()
                    .find(|(section, claim)| claim.is_none() && matches(section, about));
                if let Some((_, claim)) = free {
                    *claim = Some(about.name);
                }
            }
        }
        Self {
            found,
            sections: Vec::new(),
            rejections: Vec::new(),
            unidentified: Vec::new(),
        }
    }

    fn section<T>(&mut self, section: &Section<T>) -> Vec<T> {
        let about = &section.about;
        let found = self
            .found
            .iter()
            .find(|(_, claim)| *claim == Some(about.name));
        let Some((source, _)) = found else {
            self.sections.push(SectionAccount {
                name: about.name.to_string(),
                title: about.title.to_owned(),
                code: Some(about.code.to_owned()),
                status: SectionStatus::Absent,
                source_offset: None,
                source_entries: 0,
                mapped_entries: 0,
                rejected_entries: 0,
            });
            return Vec::new();
        };

        let narrative = Narrative::of(source);
        let mut read = Vec::new();
        let (mut entries, mut mapped) = (0, 0);
        for entry in source.children("entry") {
            entries += 1;
            let held = entry
                .child(about.statement)
                .filter(|statement| !is_denied(statement))
                .and_then(|statement| (section.read)(statement, &narrative).ok())
                .unwrap_or_default();
            if held.is_empty() {
                self.rejections.push(Rejection {
                    kind: RejectionKind::Entry,
                    section: about.name.to_string(),
                    reason: RejectionReason::UnmappedEntry,
                    source_offset: entry.offset,
                });
                continue;
            }
            mapped += 1;
            let values = held.iter().flat_map(section.coded);
            self.unidentified.extend(
                values
                    .filter(|value| value.code.is_none() && is_placeholder(&value.display))
                    .map(|value| Unidentified {
                        section: about.name,
                        display: value.display.clone(),
                        source_offset: entry.offset,
                    }),
            );
            read.extend(held);
        }

        self.sections.push(SectionAccount {
            name: about.name.to_string(),
            title: read_text(Some(source), "title").unwrap_or_else(|| about.title.to_owned()),
            code: Some(code_of(source).unwrap_or(about.code).to_owned()),
            status: match (entries, mapped) {
                (0, _) => SectionStatus::Empty,
                (_, 0) => SectionStatus::Rejected,
                _ if entries == mapped => SectionStatus::Mapped,
                _ => SectionStatus::Partial,
            },
            source_offset: Some(source.offset),
            source_entries: entries,
            mapped_entries: mapped,
            rejected_entries: entries - mapped,
        });
        read
    }

    fn account_for_the_rest(&mut self) {
        for (section, claim) in &self.found {
            if claim.is_some() {
                continue;
            }
            let known = sections::ALL
                .into_iter()
                .find(|about| is_by_template(section, about) || is_by_code(section, about));
            let code = code_of(section);
            let name = known.map_or_else(
                || code.unwrap_or("unsupported").to_owned(),
                |about| about.name.to_string(),
            );
            let entries = section.children("entry").count();
            let (status, reason) = if known.is_some() {
                (SectionStatus::Duplicate, RejectionReason::DuplicateSection)
            } else {
                (
                    SectionStatus::Unsupported,
                    RejectionReason::UnsupportedSection,
                )
            };
            self.sections.push(SectionAccount {
                name: name.clone(),
                title: read_text(Some(section), "title").unwrap_or_else(|| {
                    known
                        .map_or("Unsupported section", |about| about.title)
                        .to_owned()
                }),
                code: code.map(str::to_owned),
                status,
                source_offset: Some(section.offset),
                source_entries: entries,
                mapped_entries: 0,
                rejected_entries: entries,
            });
            self.rejections.push(Rejection {
                kind: RejectionKind::Section,
                section: name,
                reason,
                source_offset: section.offset,
            });
        }
    }
}

/// Every section in the order it stands in the document, those inside another one included.
fn collect_sections<'s, 'a>(
    parent: &'s Element<'a>,
    found: &mut Vec<(&'s Element<'a>, Option<SectionName>)>,
) {
    let sections = parent
        .children("component")
        .filter_map(|component| component.child("section"));
    for section in sections {
        found.push((section, None));
        collect_sections(section, found);
    }
}

fn is_by_template(section: &Element<'_>, about: &About) -> bool {
    has_template(section, about.template)
}

fn is_by_code(section: &Element<'_>, about: &About) -> bool {
    code_of(section) == Some(about.code)
}

fn code_of<'s>(section: &'s Element<'_>) -> Option<&'s str> {
    section.child("code")?.get("code")
}

/// Whether a value without a code is one that stands in for something that could not be read.
fn is_placeholder(display: &str) -> bool {
    display.starts_with("Unknown")
        || ["Encounter", "Planned activity", "Observation"].contains(&display)
}
