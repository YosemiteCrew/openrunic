//! Vaccines, visits, plans and social history: four sections of single statements.

use super::cell;
use super::results::day;
use crate::Error;
use crate::datatypes::{
    coded, end, given, id, read_coded, read_id, read_status, read_text, read_time, span, start,
    status, time, unknown,
};
use crate::domain::{
    CodedValue, Encounter, Immunisation, PlannedActivity, SocialObservation, Status,
};
use crate::narrative::{Narrative, reference};
use crate::oids::{self, LOINC};
use crate::section::{About, MATERIAL, Section, SectionName, consumable, observation, statement};
use crate::xml::Element;

pub(crate) static IMMUNISATIONS: Section<Immunisation> = Section {
    about: About {
        name: SectionName::Immunisations,
        template: oids::IMMUNISATIONS,
        code: "11369-6",
        display: "History of immunization",
        title: "Immunizations",
        columns: &["Vaccine", "Date", "Status", "Lot"],
        row: "immunisation",
        nothing: "No immunizations recorded.",
        statement: "substanceAdministration",
    },
    rows: |dose| {
        vec![vec![
            dose.vaccine.display.clone(),
            cell(dose.administered_at.map(day)),
            dose.status.word().to_owned(),
            cell(dose.lot_number.as_ref()),
        ]]
    },
    write: write_immunisation,
    read: read_immunisation,
    coded: |dose| vec![&dose.vaccine],
};

fn write_immunisation<'a>(dose: &'a Immunisation, rows: &[String]) -> Option<Element<'a>> {
    let lot =
        given(dose.lot_number.as_deref()).map(|lot| Element::new("lotNumberText").with_text(lot));
    let material = Element::new("manufacturedMaterial")
        .with([coded("code", &dose.vaccine)])
        .with(lot);
    let administration = statement(
        "substanceAdministration",
        "SBADM",
        "EVN",
        oids::IMMUNISATION_ACTIVITY,
    )
    // The standard wants it said that a dose was given, because the same element says that one was not.
    .attr("negationInd", "false")
    .with([id(dose.id.as_ref())])
    .with(reference(rows.first()))
    .with([
        status(dose.status),
        time("effectiveTime", dose.administered_at),
        consumable(oids::VACCINE_INFORMATION, material),
    ]);
    Some(administration)
}

fn read_immunisation(
    administration: &Element<'_>,
    _: &Narrative<'_>,
    _: &str,
) -> Result<Vec<Immunisation>, Error> {
    let material = administration.at(&MATERIAL);
    Ok(vec![Immunisation {
        id: administration.child("id").and_then(read_id),
        vaccine: read_coded(material.and_then(|material| material.child("code")))
            .unwrap_or_else(|| CodedValue::named("Unknown vaccine")),
        administered_at: read_time(start(administration.child("effectiveTime")))?,
        status: read_status(administration, Status::Completed),
        lot_number: read_text(material, "lotNumberText"),
    }])
}

pub(crate) static ENCOUNTERS: Section<Encounter> = Section {
    about: About {
        name: SectionName::Encounters,
        template: oids::ENCOUNTERS,
        code: "46240-8",
        display: "History of encounters",
        title: "Encounters",
        columns: &["Encounter", "Facility", "Started", "Ended"],
        row: "encounter",
        nothing: "No encounters recorded.",
        statement: "encounter",
    },
    rows: |visit| {
        vec![vec![
            visit.kind.display.clone(),
            cell(visit.facility.as_ref()),
            cell(visit.started_at.map(day)),
            cell(visit.ended_at.map(day)),
        ]]
    },
    write: write_encounter,
    read: read_encounter,
    coded: |visit| vec![&visit.kind],
};

fn write_encounter<'a>(visit: &'a Encounter, rows: &[String]) -> Option<Element<'a>> {
    let place = given(visit.facility.as_deref()).map(|name| {
        let place = Element::new("playingEntity")
            .attr("classCode", "PLC")
            .with([Element::new("name").with_text(name)]);
        Element::new("participant")
            .attr("typeCode", "LOC")
            .with([Element::new("participantRole")
                .attr("classCode", "SDLOC")
                .with([place])])
    });
    let encounter = statement("encounter", "ENC", "EVN", oids::ENCOUNTER_ACTIVITY)
        .with([id(visit.id.as_ref()), coded("code", &visit.kind)])
        .with(reference(rows.first()))
        .with([span(visit.started_at, visit.ended_at, false)])
        .with(place);
    Some(encounter)
}

fn read_encounter(
    encounter: &Element<'_>,
    _: &Narrative<'_>,
    _: &str,
) -> Result<Vec<Encounter>, Error> {
    let time = encounter.child("effectiveTime");
    let place = encounter
        .children("participant")
        .filter(|participant| participant.get("typeCode") == Some("LOC"))
        .find_map(|participant| participant.at(&["participantRole", "playingEntity"]));
    Ok(vec![Encounter {
        id: encounter.child("id").and_then(read_id),
        kind: read_coded(encounter.child("code")).unwrap_or_else(|| CodedValue::named("Encounter")),
        started_at: read_time(start(time))?,
        ended_at: read_time(end(time))?,
        facility: read_text(place, "name"),
    }])
}

pub(crate) static PLAN: Section<PlannedActivity> = Section {
    about: About {
        name: SectionName::Plan,
        template: oids::PLAN,
        code: "18776-5",
        display: "Plan of treatment",
        title: "Plan of Treatment",
        columns: &["Planned activity", "Scheduled", "Status"],
        row: "plan",
        nothing: "No planned activities recorded.",
        statement: "act",
    },
    rows: |planned| {
        vec![vec![
            planned.activity.display.clone(),
            cell(planned.scheduled_for.map(day)),
            planned.status.word().to_owned(),
        ]]
    },
    // An intent. In the other mood the next clinician would read that it has been done.
    write: |planned, rows| {
        let act = statement("act", "ACT", "INT", oids::PLANNED_ACT)
            .with([id(planned.id.as_ref()), coded("code", &planned.activity)])
            .with(reference(rows.first()))
            .with([
                status(planned.status),
                time("effectiveTime", planned.scheduled_for),
            ]);
        Some(act)
    },
    read: |act, _, _| {
        Ok(vec![PlannedActivity {
            id: act.child("id").and_then(read_id),
            activity: read_coded(act.child("code"))
                .unwrap_or_else(|| CodedValue::named("Planned activity")),
            scheduled_for: read_time(start(act.child("effectiveTime")))?,
            status: read_status(act, Status::Active),
        }])
    },
    coded: |planned| vec![&planned.activity],
};

pub(crate) static SOCIAL_HISTORY: Section<SocialObservation> = Section {
    about: About {
        name: SectionName::SocialHistory,
        template: oids::SOCIAL_HISTORY,
        code: "29762-2",
        display: "Social history",
        title: "Social History",
        columns: &["Observation", "Value", "Date"],
        row: "social",
        nothing: "No social history recorded.",
        statement: "observation",
    },
    rows: |asked| {
        vec![vec![
            asked.observation.display.clone(),
            asked.value.display.clone(),
            cell(asked.effective_at.map(day)),
        ]]
    },
    write: |asked, rows| {
        // The standard asks for the code that LOINC has for the question, and takes it when nobody knows it.
        let code = asked.observation.code.as_ref();
        let is_known = code.is_some_and(|code| code.system == LOINC.oid && !code.code.is_empty());
        let what =
            coded("code", &asked.observation).with((!is_known).then(|| unknown("translation")));
        let answer = observation(oids::SOCIAL_OBSERVATION)
            .with([id(asked.id.as_ref()), what])
            .with(reference(rows.first()))
            .with([
                status(Status::Completed),
                time("effectiveTime", asked.effective_at),
                coded("value", &asked.value).attr("xsi:type", "CD"),
            ]);
        Some(answer)
    },
    read: |node, _, _| {
        Ok(vec![SocialObservation {
            id: node.child("id").and_then(read_id),
            observation: read_coded(node.child("code"))
                .unwrap_or_else(|| CodedValue::named("Observation")),
            value: read_coded(node.child("value")).unwrap_or_else(|| CodedValue::named("Unknown")),
            effective_at: read_time(start(node.child("effectiveTime")))?,
        }])
    },
    coded: |asked| vec![&asked.observation, &asked.value],
};
