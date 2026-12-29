//! What the nine sections have in common, which is nearly everything.
//!
//! A section gives what only it knows as a [`Section`]: how it is recognised, what a row of its table
//! shows, and what one entry holds in either direction. The rest is written once, here and in
//! [`crate::import`], so writing and reading cannot disagree about where something goes.

use std::fmt;

use serde::Serialize;

use crate::Error;
use crate::datatypes::{code, end, id, read_id, read_status, status, template_ids, text};
use crate::domain::{CodedValue, Id, Status};
use crate::import::RejectionReason;
use crate::narrative::{Narrative, reference, table};
use crate::oids::{ACT_CLASS, ACT_CODE, LOINC, Template};
use crate::xml::Element;

/// A section of a chart summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SectionName {
    /// Allergies and intolerances.
    Allergies,
    /// Medicines.
    Medications,
    /// The problem list.
    Problems,
    /// Laboratory and diagnostic results.
    Results,
    /// Vital signs.
    Vitals,
    /// Vaccines.
    Immunisations,
    /// Visits and stays.
    Encounters,
    /// What is planned.
    Plan,
    /// Smoking, alcohol and the like.
    SocialHistory,
}

impl fmt::Display for SectionName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.serialize(f)
    }
}

/// How much of a section a document leaves out on purpose.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Gap {
    /// All of it, also what the document would have had for it.
    Everything,
    /// Something that is not in the document either.
    Something,
}

/// How a section is recognised and introduced.
pub(crate) struct About {
    pub name: SectionName,
    pub template: Template,
    /// Its LOINC code, which finds it when the template is missing or misspelt.
    pub code: &'static str,
    /// The name of that code.
    pub display: &'static str,
    pub title: &'static str,
    /// The headings of its table.
    pub columns: &'static [&'static str],
    /// What its rows are called: `allergy-1`, `allergy-2` and so on.
    pub row: &'static str,
    /// What its table is replaced with when nothing is recorded.
    pub nothing: &'static str,
    /// The element its entries hold.
    pub statement: &'static str,
}

/// One section and the entries it carries.
pub(crate) struct Section<T: 'static> {
    pub about: About,
    /// The rows an entry takes in the table, cell by cell.
    pub rows: fn(&T) -> Vec<Vec<String>>,
    /// Writes an entry, given the names of its rows, or nothing when only the rows can say it.
    pub write: for<'a> fn(&'a T, &[String]) -> Option<Element<'a>>,
    /// Reads what an entry holds, which may be more than one thing, or nothing this chart has a place for.
    /// It goes by the tables of the section and by the day of the document, in the digits it was written with.
    pub read: fn(&Element<'_>, &Narrative<'_>, &str) -> Result<Vec<T>, Error>,
    /// The values of an entry somebody has to look at when they could not be read.
    pub coded: fn(&T) -> Vec<&CodedValue>,
}

/// Writes a section as a component of the document.
///
/// One with nothing in it is still there and says so, because "nothing is recorded" and "this document
/// does not say" send a clinician in different directions. That is also why a section that was left out
/// does not claim that nothing is recorded, and one with a part of it not that this is all.
pub(crate) fn write<'a, T>(
    section: &Section<T>,
    entries: &'a [T],
    gaps: &[(SectionName, Gap)],
) -> Element<'a> {
    let about = &section.about;
    let gap = gaps.iter().find(|(name, _)| *name == about.name);
    let gap = gap.map(|(_, gap)| *gap);
    let entries = match gap {
        Some(Gap::Everything) => &[],
        Some(Gap::Something) | None => entries,
    };

    let mut rows: Vec<(String, Vec<String>)> = Vec::new();
    let mut statements = Vec::new();
    for entry in entries {
        let names: Vec<_> = (section.rows)(entry)
            .into_iter()
            .map(|cells| {
                let name = format!("{}-{}", about.row, rows.len() + 1);
                rows.push((name.clone(), cells));
                name
            })
            .collect();
        let statement = (section.write)(entry, &names);
        statements.extend(statement.map(|statement| Element::new("entry").with([statement])));
    }

    let paragraph = |said| Element::new("paragraph").with_text(said);
    let narrative = match (entries, gap) {
        ([], None) => Element::new("text").with([paragraph(about.nothing)]),
        ([], Some(_)) => Element::new("text").with([paragraph("Not included in this summary.")]),
        (_, None) => table(about.columns, rows),
        (_, Some(_)) => table(about.columns, rows)
            .with([paragraph("More is recorded than this summary includes.")]),
    };
    let section = Element::new("section")
        .attr_if("nullFlavor", statements.is_empty().then_some("NI"))
        .with(template_ids(about.template))
        .with([
            code("code", about.code, LOINC, about.display),
            text("title", about.title),
            narrative,
        ])
        .with(statements);
    Element::new("component").with([section])
}

/// A statement of a kind the standard has a template for. What happened is in the mood `EVN`, and what
/// is only intended in the mood `INT`.
pub(crate) fn statement<'a>(
    name: &'a str,
    class: &'a str,
    mood: &'a str,
    template: Template,
) -> Element<'a> {
    Element::new(name)
        .attr("classCode", class)
        .attr("moodCode", mood)
        .with(template_ids(template))
}

pub(crate) fn observation<'a>(template: Template) -> Element<'a> {
    statement("observation", "OBS", "EVN", template)
}

/// The code of an observation whose value says everything.
pub(crate) fn assertion<'a>() -> Element<'a> {
    code("code", "ASSERTION", ACT_CODE, "Assertion")
}

/// A practice's attention to something: the thing itself is the observation inside. The two are kept
/// apart because they end apart, for as long as somebody still watches for a problem that is over.
pub(crate) fn concern<'a>(
    template: Template,
    concern: Option<&'a Id>,
    rows: &[String],
    stands: Status,
    time: Element<'a>,
    observation: Element<'a>,
) -> Element<'a> {
    statement("act", "ACT", "EVN", template)
        .with([id(concern), code("code", "CONC", ACT_CLASS, "Concern")])
        .with(reference(rows.first()))
        .with([status(stands), time, related("SUBJ", observation)])
}

pub(crate) fn related<'a>(how: &'a str, observation: Element<'a>) -> Element<'a> {
    Element::new("entryRelationship")
        .attr("typeCode", how)
        .with([observation])
}

/// The observations a statement is related to, each with how.
pub(crate) fn read_related<'s, 'a>(
    statement: Option<&'s Element<'a>>,
) -> impl Iterator<Item = (Option<&'s str>, &'s Element<'a>)> {
    statement
        .into_iter()
        .flat_map(|statement| statement.children("entryRelationship"))
        .filter_map(|relationship| {
            Some((
                relationship.get("typeCode"),
                relationship.child("observation")?,
            ))
        })
        .filter(|(_, observation)| left_out(observation).is_none())
}

/// Why a statement is not one to read as something the patient has, takes or had done, when it is not.
///
/// It can say that something is not so: a vaccine that was refused, a test that was not done, a diagnosis
/// that was ruled out, no known allergies. Whoever wrote it can have taken it back. And it can be about
/// somebody else.
pub(crate) fn left_out(statement: &Element<'_>) -> Option<RejectionReason> {
    // XML writes a yes in two ways, and some programs in capitals. Whatever is no yes denies nothing.
    let denied = statement.get("negationInd").map(str::trim);
    if denied.is_some_and(|said| said == "1" || said.eq_ignore_ascii_case("true")) {
        return Some(RejectionReason::UnmappedEntry);
    }
    let status = statement.child("statusCode");
    let status = status.and_then(|status| status.get("code"));
    if matches!(status, Some("cancelled" | "nullified" | "obsolete")) {
        return Some(RejectionReason::WithdrawnEntry);
    }
    (about_another(statement) == Some(true)).then_some(RejectionReason::OtherPerson)
}

/// Whether a section or a statement is about somebody else than the patient, such as a newborn in the
/// summary of the mother. One that does not say is about the same person as whatever it is in.
pub(crate) fn about_another(part: &Element<'_>) -> Option<bool> {
    let subject = part.at(&["subject", "relatedSubject"])?;
    // The standard has two classes for it: the patient, and somebody related to them.
    Some(subject.get("classCode") != Some("PAT"))
}

/// One thing a concern is about.
pub(crate) struct Subject<'s, 'a> {
    pub id: Option<Id>,
    pub status: Status,
    pub observation: Option<&'s Element<'a>>,
}

impl<'s, 'a> Subject<'s, 'a> {
    pub fn child(&self, name: &str) -> Option<&'s Element<'a>> {
        self.observation?.child(name)
    }
}

/// Everything a concern is about, apart from what is [left out](left_out).
///
/// One that holds no observation is still a concern, about something this cannot tell.
pub(crate) fn subjects<'s, 'a>(concern: &'s Element<'a>) -> Vec<Subject<'s, 'a>> {
    let status = read_status(concern, Status::Active);
    let observations: Vec<_> = concern
        .children("entryRelationship")
        // How much priority the concern has is about the concern.
        .filter(|relationship| relationship.get("typeCode") != Some("REFR"))
        .filter_map(|relationship| relationship.child("observation"))
        .collect();
    let mut subjects: Vec<_> = if observations.is_empty() {
        vec![Subject {
            id: None,
            status,
            observation: None,
        }]
    } else {
        observations
            .into_iter()
            .filter(|observation| left_out(observation).is_none())
            .map(|observation| Subject {
                id: observation.child("id").and_then(read_id),
                status: match status {
                    // Somebody can go on watching for a problem that is over, and then the day it ended
                    // is all that says so.
                    Status::Active if has_ended(observation) => Status::Completed,
                    status => status,
                },
                observation: Some(observation),
            })
            .collect()
    };
    // The first goes by the identifier of the concern, which is the one its row on the chart has.
    if let Some(first) = subjects.first_mut() {
        first.id = concern.child("id").and_then(read_id);
    }
    subjects
}

fn has_ended(observation: &Element<'_>) -> bool {
    end(observation.child("effectiveTime")).is_some_and(|end| end.get("value").is_some())
}

/// A medicine or a vaccine, inside the element that says it was taken.
pub(crate) fn consumable<'a>(template: Template, material: Element<'a>) -> Element<'a> {
    Element::new("consumable").with([Element::new("manufacturedProduct")
        .attr("classCode", "MANU")
        .with(template_ids(template))
        .with([material])])
}

pub(crate) const MATERIAL: [&str; 3] =
    ["consumable", "manufacturedProduct", "manufacturedMaterial"];
