//! The problem list.

use jiff::civil::Date;

use super::cell;
use crate::Error;
use crate::datatypes::{code, coded, end, id_within, read_coded, read_day, span, start, status};
use crate::domain::{CodedValue, Problem, Status};
use crate::narrative::Narrative;
use crate::oids::{self, LOINC, SNOMED_CT};
use crate::section::{About, Section, SectionName, concern, observation, subjects};
use crate::xml::Element;

pub(crate) static PROBLEMS: Section<Problem> = Section {
    about: About {
        name: SectionName::Problems,
        template: oids::PROBLEMS,
        code: "11450-4",
        display: "Problem list",
        title: "Problems",
        columns: &["Problem", "Status", "Onset", "Resolved"],
        row: "problem",
        nothing: "No problems recorded.",
        statement: "act",
    },
    rows: |problem| {
        vec![vec![
            problem.problem.display.clone(),
            problem.status.word().to_owned(),
            cell(problem.onset),
            cell(problem.resolved),
        ]]
    },
    write,
    read,
    coded: |problem| vec![&problem.problem],
};

fn write<'a>(problem: &'a Problem, rows: &[String]) -> Option<Element<'a>> {
    let id = problem.id.as_ref();
    let is_over = problem.status.is_over();
    let observed = observation(oids::PROBLEM_OBSERVATION).with([
        id_within(id, "observation"),
        code("code", "55607006", SNOMED_CT, "Problem").with([code(
            "translation",
            "75326-9",
            LOINC,
            "Problem",
        )]),
        status(Status::Completed),
        span(problem.onset, problem.resolved, is_over),
        coded("value", &problem.problem).attr("xsi:type", "CD"),
    ]);
    Some(concern(
        oids::PROBLEM_CONCERN,
        id,
        rows,
        problem.status,
        span(None::<Date>, None, is_over),
        observed,
    ))
}

fn read(act: &Element<'_>, _: &Narrative<'_>, _: &str) -> Result<Vec<Problem>, Error> {
    subjects(act)
        .into_iter()
        .map(|subject| {
            let time = subject.child("effectiveTime");
            Ok(Problem {
                problem: read_coded(subject.child("value"))
                    .unwrap_or_else(|| CodedValue::named("Unknown problem")),
                status: subject.status,
                onset: read_day(start(time))?,
                resolved: read_day(end(time))?,
                id: subject.id,
            })
        })
        .collect()
}
