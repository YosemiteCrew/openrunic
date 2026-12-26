//! Medicines.
//!
//! The standard has places for a dose, a route and a frequency. A chart here holds one sentence instead,
//! as it was written for the patient, so the sentence goes in the table and the entry points at its row.

use super::cell;
use crate::Error;
use crate::datatypes::{
    coded, end, id, not_stated, read_coded, read_day, read_id, read_status, span, start, status,
};
use crate::domain::{CodedValue, Medication, Status};
use crate::narrative::{Narrative, reference};
use crate::oids;
use crate::section::{About, MATERIAL, Section, SectionName, consumable, statement};
use crate::xml::Element;

/// What the column of the instructions is called: here first, and then in documents from elsewhere.
const INSTRUCTIONS: [&str; 3] = ["Instructions", "Directions", "Sig"];

pub(crate) static MEDICATIONS: Section<Medication> = Section {
    about: About {
        name: SectionName::Medications,
        template: oids::MEDICATIONS,
        code: "10160-0",
        display: "History of medication use",
        title: "Medications",
        columns: &["Medication", "Instructions", "Status", "Started", "Stopped"],
        row: "medication",
        nothing: "No medications recorded.",
        statement: "substanceAdministration",
    },
    rows: |medication| {
        vec![vec![
            medication.medication.display.clone(),
            cell(medication.sig.as_ref()),
            medication.status.word().to_owned(),
            cell(medication.start),
            cell(medication.end),
        ]]
    },
    write,
    read,
    coded: |medication| vec![&medication.medication],
};

fn write<'a>(medication: &'a Medication, rows: &[String]) -> Option<Element<'a>> {
    let time = span(
        medication.start,
        medication.end,
        medication.status.is_over(),
    );
    let material =
        Element::new("manufacturedMaterial").with([coded("code", &medication.medication)]);
    let administration = statement(
        "substanceAdministration",
        "SBADM",
        "EVN",
        oids::MEDICATION_ACTIVITY,
    )
    .with([id(medication.id.as_ref())])
    .with(reference(rows.first()))
    .with([
        status(medication.status),
        // The element also holds how often a medicine is taken, so it has to say that this is a span.
        time.attr("xsi:type", "IVL_TS"),
        not_stated("doseQuantity"),
        consumable(oids::MEDICATION_INFORMATION, material),
    ]);
    Some(administration)
}

fn read(administration: &Element<'_>, narrative: &Narrative<'_>) -> Result<Vec<Medication>, Error> {
    let material = administration.at(&MATERIAL);
    let time = administration.child("effectiveTime");
    Ok(vec![Medication {
        id: administration.child("id").and_then(read_id),
        medication: read_coded(material.and_then(|material| material.child("code")))
            .unwrap_or_else(|| CodedValue::named("Unknown medication")),
        sig: narrative.cell(administration, &INSTRUCTIONS),
        status: read_status(administration, Status::Active),
        start: read_day(start(time))?,
        end: read_day(end(time))?,
    }])
}
