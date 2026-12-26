//! Results and vital signs, which have the same shape: a set of measurements taken together.

use openrunic_hl7v2::Timestamp;

use super::cell;
use crate::Error;
use crate::datatypes::{
    code, coded, given, id, read_coded, read_id, read_text, read_time, span, start, status, time,
    unknown,
};
use crate::domain::{CodedValue, Observation, Panel, Status};
use crate::narrative::{Narrative, reference};
use crate::oids::{self, INTERPRETATION, LOINC, SNOMED_CT, Template};
use crate::section::{About, Section, SectionName, observation, statement};
use crate::xml::Element;

const COLUMNS: &[&str] = &["Panel", "Test", "Result", "Reference range", "Date"];

pub(crate) static RESULTS: Section<Panel> = Section {
    about: About {
        name: SectionName::Results,
        template: oids::RESULTS,
        code: "30954-2",
        display: "Relevant diagnostic tests and laboratory data",
        title: "Results",
        columns: COLUMNS,
        row: "result",
        nothing: "No results recorded.",
        statement: "organizer",
    },
    rows,
    write: |panel, rows| {
        let organiser = statement("organizer", "BATTERY", "EVN", oids::RESULT_ORGANISER);
        let what = coded("code", &panel.panel);
        write(panel, rows, organiser, what, oids::RESULT_OBSERVATION)
    },
    read,
    coded: coded_values,
};

pub(crate) static VITALS: Section<Panel> = Section {
    about: About {
        name: SectionName::Vitals,
        template: oids::VITALS,
        code: "8716-3",
        display: "Vital signs",
        title: "Vital Signs",
        columns: COLUMNS,
        row: "vital",
        nothing: "No vital signs recorded.",
        statement: "organizer",
    },
    rows,
    write: |panel, rows| {
        let organiser = statement("organizer", "CLUSTER", "EVN", oids::VITALS_ORGANISER);
        // Every set of vital signs has the same code, so what a practice calls one is only in the table.
        let what = code("code", "46680005", SNOMED_CT, "Vital signs").with([code(
            "translation",
            "74728-7",
            LOINC,
            "Vital signs",
        )]);
        write(panel, rows, organiser, what, oids::VITALS_OBSERVATION)
    },
    read,
    coded: coded_values,
};

fn coded_values(panel: &Panel) -> Vec<&CodedValue> {
    std::iter::once(&panel.panel)
        .chain(
            panel
                .observations
                .iter()
                .map(|observation| &observation.code),
        )
        .collect()
}

/// A row for each measurement. A panel with none still has one, or a reader would not know it was there.
fn rows(panel: &Panel) -> Vec<Vec<String>> {
    let row = |test: String, result: String, range: String, at: Option<Timestamp>| {
        vec![
            panel.panel.display.clone(),
            test,
            result,
            range,
            cell(at.map(day)),
        ]
    };
    if panel.observations.is_empty() {
        let nothing = String::new;
        return vec![row(nothing(), nothing(), nothing(), panel.effective_at)];
    }
    panel
        .observations
        .iter()
        .map(|observation| {
            row(
                observation.code.display.clone(),
                described(observation),
                cell(observation.reference_range.as_ref()),
                observation.effective_at.or(panel.effective_at),
            )
        })
        .collect()
}

pub(super) fn day(at: Timestamp) -> chrono::NaiveDate {
    match at {
        Timestamp::Date(date) => date,
        Timestamp::Instant(instant) => instant.date_naive(),
    }
}

/// "6.2 mmol/L", "negative", or nothing.
fn described(observation: &Observation) -> String {
    let parts = [&observation.value, &observation.unit];
    let parts: Vec<_> = parts
        .into_iter()
        .filter_map(|part| given(part.as_deref()))
        .collect();
    parts.join(" ")
}

fn write<'a>(
    panel: &'a Panel,
    rows: &[String],
    organiser: Element<'a>,
    what: Element<'a>,
    observed: Template,
) -> Option<Element<'a>> {
    // The standard has no panel in which nothing was measured, and one of those would have the whole
    // document turned away.
    if panel.observations.is_empty() {
        return None;
    }
    let observations = panel.observations.iter().zip(rows).map(|(one, row)| {
        let range = given(one.reference_range.as_deref()).map(|range| {
            // Said twice because the standard wants it as a value, and a laboratory sends words.
            Element::new("referenceRange").with([Element::new("observationRange").with([
                Element::new("text").with_text(range),
                Element::new("value")
                    .attr("xsi:type", "ST")
                    .with_text(range),
            ])])
        });
        let interpretation = given(one.interpretation.as_deref()).map(|flag| {
            Element::new("interpretationCode")
                .attr("code", flag)
                .attr("codeSystem", INTERPRETATION.oid)
                .attr("codeSystemName", INTERPRETATION.name)
        });
        let measurement = observation(observed)
            .with([id(one.id.as_ref()), coded("code", &one.code)])
            .with(reference(Some(row)))
            .with([
                status(Status::Completed),
                time("effectiveTime", one.effective_at),
                value(one),
            ])
            .with(interpretation)
            .with(range);
        Element::new("component").with([measurement])
    });
    let organiser = organiser
        .with([
            id(panel.id.as_ref()),
            what,
            status(Status::Completed),
            span(panel.effective_at, panel.effective_at, true),
        ])
        .with(observations);
    Some(organiser)
}

/// A number with a unit is a quantity, which a receiver can put on a graph. Everything else is text:
/// "negative" has no place on one, and neither does "<0.5".
fn value(observation: &Observation) -> Element<'_> {
    let is_quantity = |value: &str, unit: &str| {
        value.parse::<f64>().is_ok_and(f64::is_finite)
            && !unit.is_empty()
            && !unit.contains(char::is_whitespace)
    };
    let value = observation.value.as_deref().map(str::trim);
    let unit = observation.unit.as_deref().map(str::trim);
    match (value, unit) {
        (Some(value), Some(unit)) if is_quantity(value, unit) => Element::new("value")
            .attr("xsi:type", "PQ")
            .attr("value", value)
            .attr("unit", unit),
        (Some(_), _) => Element::new("value")
            .attr("xsi:type", "ST")
            .with_text(described(observation)),
        (None, _) => unknown("value").attr("xsi:type", "ST"),
    }
}

fn read(organiser: &Element<'_>, _: &Narrative<'_>) -> Result<Vec<Panel>, Error> {
    let observations = organiser
        .children("component")
        .filter_map(|component| component.child("observation"))
        .map(read_observation)
        .collect::<Result<_, _>>()?;
    Ok(vec![Panel {
        id: organiser.child("id").and_then(read_id),
        panel: read_coded(organiser.child("code"))
            .unwrap_or_else(|| CodedValue::named("Unknown panel")),
        effective_at: read_time(start(organiser.child("effectiveTime")))?,
        observations,
    }])
}

fn read_observation(node: &Element<'_>) -> Result<Observation, Error> {
    let value = node.child("value");
    let part = |name| value.and_then(|value| value.get(name)).map(str::to_owned);
    let range = node.at(&["referenceRange", "observationRange"]);
    Ok(Observation {
        id: node.child("id").and_then(read_id),
        code: read_coded(node.child("code"))
            .unwrap_or_else(|| CodedValue::named("Unknown observation")),
        // A quantity has its number in an attribute, a coded result its name, and text is itself.
        value: part("value")
            .or_else(|| part("displayName"))
            .or_else(|| read_text(Some(node), "value")),
        unit: part("unit"),
        effective_at: read_time(start(node.child("effectiveTime")))?,
        interpretation: node
            .child("interpretationCode")
            .and_then(|interpretation| interpretation.get("code"))
            .map(str::to_owned),
        reference_range: read_text(range, "text").or_else(|| read_text(range, "value")),
    })
}
