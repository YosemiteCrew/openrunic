//! The few HL7 data types a document is made of, each written and read in one place.

use std::{cmp::Ordering, iter};

use jiff::civil::Date;
use openrunic_hl7v2::Timestamp;

use crate::Error;
use crate::domain::{Address, Code, CodedValue, Id, Status};
use crate::oids::{self, CodeSystem, Template};
use crate::xml::Element;

/// Where an address or a telephone number belongs.
pub(crate) const HOME: &str = "HP";
pub(crate) const MOBILE: &str = "MC";
pub(crate) const WORK: &str = "WP";

/// Something the standard asks for and the practice did not record.
pub(crate) fn unknown(name: &str) -> Element<'_> {
    Element::new(name).attr("nullFlavor", "UNK")
}

/// Something the standard asks for and these documents do not carry. It leaves open whether the practice
/// knows.
pub(crate) fn not_stated(name: &str) -> Element<'_> {
    Element::new(name).attr("nullFlavor", "NI")
}

pub(crate) fn text<'a>(name: &'a str, text: &'a str) -> Element<'a> {
    if text.is_empty() {
        unknown(name)
    } else {
        Element::new(name).with_text(text)
    }
}

/// The text of a child, when there is any.
pub(crate) fn read_text(node: Option<&Element<'_>>, name: &str) -> Option<String> {
    node?
        .child(name)
        .map(Element::text)
        .filter(|text| !text.is_empty())
}

/// A template with and without its version. Systems built for the release before this one look for the
/// bare form.
pub(crate) fn template_ids<'a>(template: Template) -> impl Iterator<Item = Element<'a>> {
    let bare = Element::new("templateId").attr("root", template.root);
    let versioned = template
        .version
        .map(|version| bare.clone().attr("extension", version));
    iter::once(bare).chain(versioned)
}

pub(crate) fn has_template(node: &Element<'_>, template: Template) -> bool {
    node.children("templateId")
        .any(|id| id.get("root") == Some(template.root))
}

pub(crate) fn id(id: Option<&Id>) -> Element<'_> {
    match id {
        Some(id) => Element::new("id")
            .attr("root", id.root.as_str())
            .attr_if("extension", id.extension.as_deref()),
        None => unknown("id"),
    }
}

/// The identifier of a part of something, which has none of its own on the chart.
pub(crate) fn id_within<'a>(whole: Option<&'a Id>, part: &'a str) -> Element<'a> {
    let Some(whole) = whole else {
        return unknown("id");
    };
    let id = Element::new("id").attr("root", whole.root.as_str());
    match &whole.extension {
        Some(extension) => id.attr("extension", format!("{extension}-{part}")),
        None => id.attr("extension", part),
    }
}

pub(crate) fn read_id(node: &Element<'_>) -> Option<Id> {
    let (root, extension) = (node.get("root"), node.get("extension"));
    (root.is_some() || extension.is_some()).then(|| Id {
        root: root.unwrap_or_default().to_owned(),
        extension: extension.map(str::to_owned),
    })
}

/// A code the standard fixes.
pub(crate) fn code<'a>(
    name: &'a str,
    code: &'a str,
    system: CodeSystem,
    display: &'a str,
) -> Element<'a> {
    Element::new(name)
        .attr("code", code)
        .attr("codeSystem", system.oid)
        .attr("codeSystemName", system.name)
        .attr("displayName", display)
}

/// Something known only by what somebody wrote. Putting that where a code goes would claim a code that
/// does not exist, and the receiver would look it up.
pub(crate) fn uncoded<'a>(name: &'a str, text: &'a str) -> Element<'a> {
    Element::new(name)
        .attr("nullFlavor", "OTH")
        .with([Element::new("originalText").with_text(text)])
}

pub(crate) fn coded<'a>(name: &'a str, value: &'a CodedValue) -> Element<'a> {
    match &value.code {
        Some(Code { code, system }) if !code.is_empty() && !system.is_empty() => Element::new(name)
            .attr("code", code.as_str())
            .attr("codeSystem", system.as_str())
            .attr_if("codeSystemName", oids::system_name(system))
            .attr("displayName", value.display.as_str()),
        _ => uncoded(name, &value.display),
    }
}

/// Reads a coded value, by its text when it has no code and by its code when it has no text.
pub(crate) fn read_coded(node: Option<&Element<'_>>) -> Option<CodedValue> {
    let node = node?;
    let code = node
        .get("code")
        .zip(node.get("codeSystem"))
        .map(|(code, system)| Code {
            code: code.to_owned(),
            system: system.to_owned(),
        });
    let display = node
        .get("displayName")
        .map(str::to_owned)
        .or_else(|| read_text(Some(node), "originalText"))
        .or_else(|| code.as_ref().map(|code| code.code.clone()))?;
    Some(CodedValue { code, display })
}

/// A moment or a day.
pub(crate) fn time(name: &str, at: Option<impl Into<Timestamp>>) -> Element<'_> {
    match at {
        Some(at) => Element::new(name).attr("value", at.into().write()),
        None => unknown(name),
    }
}

/// When something was so.
///
/// To a receiver an end means that it is over, even an end marked unknown. So when something is over and
/// nobody recorded since when, the end is marked, and when it still goes on there is none.
pub(crate) fn span<'a, T: Into<Timestamp>>(
    start: Option<T>,
    end: Option<T>,
    is_over: bool,
) -> Element<'a> {
    let end = (is_over || end.is_some()).then(|| time("high", end));
    Element::new("effectiveTime")
        .with([time("low", start)])
        .with(end)
}

pub(crate) fn read_time(node: Option<&Element<'_>>) -> Result<Option<Timestamp>, Error> {
    read_value(node, Timestamp::read)
}

/// The day a time falls on where it was written down.
pub(crate) fn read_day(node: Option<&Element<'_>>) -> Result<Option<Date>, Error> {
    read_value(node, Timestamp::read_day)
}

fn read_value<T>(
    node: Option<&Element<'_>>,
    read: fn(&str) -> Result<Option<T>, openrunic_hl7v2::Error>,
) -> Result<Option<T>, Error> {
    let Some((node, value)) = node.and_then(|node| Some((node, node.get("value")?))) else {
        return Ok(None);
    };
    // Not a form HL7 has, and one that systems write all the same.
    let value = value.trim();
    let without_zone = value.strip_suffix('Z').filter(|rest| !rest.is_empty());
    let value = without_zone.unwrap_or(value);
    read(value).map_err(|error| Error::new(error.to_string(), node.offset))
}

/// The digits that somebody wrote a day with, which are fewer than eight when only the year or the month was
/// known. What follows them is not the day.
pub(crate) fn digits_of_day<'s>(time: Option<&'s Element<'_>>) -> &'s str {
    let value = time.and_then(|time| time.get("value")).unwrap_or_default();
    let value = value.trim_start();
    let digits = value.bytes().take("YYYYMMDD".len());
    let digits = digits.take_while(u8::is_ascii_digit).count();
    value.get(..digits).unwrap_or_default()
}

/// Which of two days is the earlier, as far as both are known: 2026 is neither before nor after the
/// fourteenth of August 2026.
pub(crate) fn compare_days(one: &str, other: &str) -> Ordering {
    let digits = one.bytes().zip(other.bytes());
    let mut compared = digits.map(|(one, other)| one.cmp(&other));
    let different = compared.find(|order| order.is_ne());
    different.unwrap_or(Ordering::Equal)
}

/// Where a time begins: at its start when it was written as a span, and at itself when it was not.
pub(crate) fn start<'s, 'a>(time: Option<&'s Element<'a>>) -> Option<&'s Element<'a>> {
    let time = time?;
    let low = time.child("low").filter(|low| low.get("value").is_some());
    Some(low.unwrap_or(time))
}

pub(crate) fn end<'s, 'a>(time: Option<&'s Element<'a>>) -> Option<&'s Element<'a>> {
    time?.child("high")
}

pub(crate) fn status<'a>(status: Status) -> Element<'a> {
    Element::new("statusCode").attr("code", status.word())
}

/// Reads a status. `otherwise` is for one that is missing or that the standard does not have.
pub(crate) fn read_status(statement: &Element<'_>, otherwise: Status) -> Status {
    let code = statement
        .child("statusCode")
        .and_then(|status| status.get("code"));
    Status::ALL
        .into_iter()
        .find(|status| Some(status.word()) == code)
        // What was put aside before it had begun is on hold like what was interrupted.
        .or_else(|| (code == Some("held")).then_some(Status::Suspended))
        .unwrap_or(otherwise)
}

pub(crate) fn person_name<'a>(given: &'a str, family: &'a str) -> Element<'a> {
    Element::new("name").with([text("given", given), text("family", family)])
}

pub(crate) fn address<'a>(place: &'a str, address: Option<&'a Address>) -> Element<'a> {
    let Some(address) = address else {
        return unknown("addr");
    };
    // The standard wants a street and a city in every address, known or not. In the United States, where an
    // address is as well that names no country, it wants the state and the code too.
    let is_american = given(address.country.as_deref()).is_none_or(|country| country == "US");
    let parts = [
        ("streetAddressLine", &address.line1, true),
        ("streetAddressLine", &address.line2, false),
        ("city", &address.city, true),
        ("state", &address.state, is_american),
        ("postalCode", &address.postal_code, is_american),
        ("country", &address.country, false),
    ]
    .map(|(name, part, is_required)| (name, given(part.as_deref()), is_required));
    if parts.iter().all(|(_, part, _)| part.is_none()) {
        return unknown("addr");
    }
    let parts = parts
        .into_iter()
        .filter_map(|(name, part, is_required)| match part {
            Some(part) => Some(Element::new(name).with_text(part)),
            None => is_required.then(|| unknown(name)),
        });
    Element::new("addr").attr("use", place).with(parts)
}

pub(crate) fn read_address(node: Option<&Element<'_>>) -> Option<Address> {
    let mut lines = node?
        .children("streetAddressLine")
        .map(Element::text)
        .filter(|line| !line.is_empty());
    let address = Address {
        line1: lines.next(),
        line2: lines.next(),
        city: read_text(node, "city"),
        state: read_text(node, "state"),
        postal_code: read_text(node, "postalCode"),
        country: read_text(node, "country"),
    };
    (address != Address::default()).then_some(address)
}

pub(crate) fn telecoms<'a>(
    place: &'a str,
    phone: Option<&'a str>,
    email: Option<&'a str>,
) -> Vec<Element<'a>> {
    let phone = given(phone).map(|phone| {
        Element::new("telecom")
            .attr("use", place)
            .attr("value", format!("tel:{phone}"))
    });
    let email =
        given(email).map(|email| Element::new("telecom").attr("value", format!("mailto:{email}")));
    let known: Vec<_> = phone.into_iter().chain(email).collect();
    if known.is_empty() {
        vec![unknown("telecom")]
    } else {
        known
    }
}

/// The first `tel` or `mailto` of a person or a practice that has something in it, without the scheme.
pub(crate) fn read_telecom(holder: Option<&Element<'_>>, scheme: &str) -> Option<String> {
    holder?.children("telecom").find_map(|telecom| {
        let value = telecom.get("value")?.strip_prefix(scheme)?;
        given(Some(value.strip_prefix(':')?.trim())).map(str::to_owned)
    })
}

/// A field with something in it.
pub(crate) fn given(field: Option<&str>) -> Option<&str> {
    field.filter(|field| !field.is_empty())
}
