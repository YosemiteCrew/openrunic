//! Whose rows a tool may give back, and how many.
//!
//! Who sees which tool is decided before a turn starts. This is the control: every result is looked
//! at once more before the model sees it. One that names another practice, or another chart than the
//! tool may show, ends the turn. The row is never left out, because that would hide the defect that
//! produced it.
//!
//! The count is checked for the same reason. Most attacks on a clinical assistant are polite,
//! ordinary requests, so what is checked is the shape of the answer and not the wording of the
//! question.

use serde_json::Value;

use crate::{Definition, Error, Principal, Surface, Tier};

/// The field that says which chart a row belongs to.
pub(crate) const CHART: &str = "patientId";

/// The fields that say which organisation a row belongs to.
pub(crate) const ORGANISATION: [&str; 2] = ["tenantId", "organisationId"];

/// Whether a tool may only show the open chart to this person.
fn open_chart_only(tool: &Definition, principal: &Principal) -> bool {
    tool.open_chart_only || principal.surface == Surface::Patient
}

/// Refuses a read that nothing could check, before anything is read.
///
/// A row is checked by comparing its chart with the one that is open. With none open there is
/// nothing to compare with, and an answer nobody checked is not a smaller answer.
pub(crate) fn enter(tool: &Definition, principal: &Principal) -> Result<(), Error> {
    let unchecked = open_chart_only(tool, principal) && principal.chart.is_none();
    if unchecked && tool.tier == Tier::Read {
        return Err(Error::NoChartBound(tool.id));
    }
    Ok(())
}

/// Checks a result against what the tool may give back and whose rows the person may see.
pub(crate) fn check(result: &Value, tool: &Definition, principal: &Principal) -> Result<(), Error> {
    let rows = rows(result);
    if rows > tool.most_rows {
        return Err(Error::TooManyRows {
            tool: tool.id,
            rows,
            most: tool.most_rows,
        });
    }
    let practice = principal.practice.to_string();
    let chart = principal.chart.map(|chart| chart.to_string());
    let open_chart_only = open_chart_only(tool, principal);
    each_text(result, &mut |name, text| {
        if ORGANISATION.contains(&name) && text != practice {
            return Err(Error::OtherOrganisation(tool.id));
        }
        if open_chart_only && name == CHART && Some(text) != chart.as_deref() {
            return Err(Error::OtherChart(tool.id));
        }
        Ok(())
    })
}

/// How many records a result carries: the length of a list, of the `rows` of an answer or of the
/// `data` of a page the API gave, and one for anything else.
fn rows(result: &Value) -> usize {
    [result, &result["rows"], &result["data"]]
        .into_iter()
        .find_map(Value::as_array)
        .map_or(1, Vec::len)
}

/// Shows `see` every text in a value, however deep, with the name of the field it is in.
fn each_text(
    value: &Value,
    see: &mut impl FnMut(&str, &str) -> Result<(), Error>,
) -> Result<(), Error> {
    match value {
        Value::Array(items) => items.iter().try_for_each(|item| each_text(item, see)),
        Value::Object(fields) => fields.iter().try_for_each(|(name, field)| match field {
            Value::String(text) => see(name, text),
            _ => each_text(field, see),
        }),
        _ => Ok(()),
    }
}
