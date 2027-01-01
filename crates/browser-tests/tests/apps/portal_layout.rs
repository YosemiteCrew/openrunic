//! No screen of the portal is wider than the window, whatever is in the record.
//!
//! An appointment with one long word as its reason once made a page of 5844 pixels in a window of 1425.
//! It was mended twice, in two places, because it was mended where it had been seen. So here the longest
//! word the API accepts is put into every text of the record at once, and a third place fails here
//! before a patient sees it. A number is the exception: it is never broken, because half of one on the
//! next line is another number.

use crate::patient_record::{self, record};
use crate::portal::capabilities_with_dictation;
use crate::support::{open, tests};
use openrunic_browser_tests::{Answer, Failure, Page, StandIn, Test, matching, selector, text};
use serde_json::{Value, json};

/// The letters a reason for an appointment may have, without a place where a line could end.
const LONGEST: usize = 256;
/// So many of them that it is no word of the page's own.
const RECOGNISED_BY: usize = 32;

/// What keeps its words: what is on a button, which is one of a few texts of the portal itself, and the address of
/// the service for dictation, of which the page shows a part.
const NO_TEXT_OF_A_RECORD: [&str; 3] = [
    "/home/actionItems/0/actionLabel",
    "/home/actionItems/1/actionLabel",
    "/assistant/dictation/endpoint",
];

/// The fields that say in which of a few states something is.
const STATES: [&str; 7] = [
    "author",
    "kind",
    "mode",
    "range",
    "severity",
    "status",
    "turnDetection",
];

/// The screens that show a record, and where they are.
const SCREENS: [(&str, &str); 7] = [
    ("home", "/"),
    ("appointments", "/appointments"),
    ("messages", "/messages"),
    ("bills", "/bills"),
    ("forms", "/forms"),
    ("health record", "/health-record"),
    ("assistant", "/assistant"),
];

/// The names in the navigation that go on in the next line where no word of them may be broken: after a letter, and
/// without a hyphen.
const BROKEN_NAMES: &str = "[...document.querySelectorAll('.portal__nav-label')].filter(label=>{\
     const text=label.firstChild, range=document.createRange(); let above=null, last='';\
     return [...text.data].some((letter,at)=>{\
       range.setStart(text,at); range.setEnd(text,at+1);\
       const box=[...range.getClientRects()].filter(box=>box.width>0).pop();\
       const may=' \\u00ad'.includes(last); last=letter;\
       if(!box||letter==='\\u00ad') return false;\
       const is_below=above!==null&&box.top-above>2; above=box.top;\
       return is_below&&!may;\
     });\
   }).map(label=>label.textContent)";

/// Every screen at the size of the page they are given, and the bar that leads to them.
pub fn screens(api: &StandIn) -> Vec<Test<'_>> {
    let screens = SCREENS.iter().map(|&(name, path)| {
        Test::new(
            format!("the {name} screen stays within the window whatever the record holds"),
            move |page| a_screen_stays_within_the_window_whatever_the_record_holds(page, api, path),
        )
    });
    let bar = Test::new(
        "the bar breaks a name only where the language does",
        |page| the_bar_breaks_a_name_only_where_the_language_does(page, api),
    );
    screens.chain([bar]).collect()
}

/// What is the same at every size.
pub fn tests(api: &StandIn) -> Vec<Test<'_>> {
    tests![
        api;
        a_figure_stays_on_one_line,
        an_amount_of_money_stays_on_one_line,
        a_reading_stays_on_one_line_and_its_unit_does_not,
        a_text_is_broken_where_it_does_not_fit,
        a_browser_refuses_a_currency_that_is_none,
    ]
}

/// Everything a screen of the portal can show: the record, and what the assistant says of itself.
pub fn everything() -> Value {
    let mut everything = record();
    if let Some(all) = everything.as_object_mut() {
        all.insert("assistant".to_owned(), capabilities_with_dictation());
    }
    everything
}

pub fn long_word() -> String {
    "M".repeat(LONGEST)
}

/// The record with a long word in place of every text, and where the texts are that were left alone.
///
/// Every text, and not a list of fields, so that a new field is in it without anybody thinking of it. Only
/// where the API can say no such word, nothing is replaced: the portal cannot read a record with one in
/// place of a time, and shows an error in place of the screen this is about.
pub fn filled(record: &Value) -> (Value, Vec<String>) {
    let (mut filled, mut left_alone) = (record.clone(), Vec::new());
    fill(&mut filled, String::new(), &mut left_alone);
    (filled, left_alone)
}

fn fill(value: &mut Value, place: String, left_alone: &mut Vec<String>) {
    match value {
        Value::String(words) if is_of_the_api(&place, words) => left_alone.push(place),
        Value::String(words) => *words = long_word(),
        Value::Array(all) => {
            for (at, one) in all.iter_mut().enumerate() {
                fill(one, format!("{place}/{at}"), left_alone);
            }
        }
        Value::Object(all) => {
            for (name, one) in all {
                fill(one, format!("{place}/{name}"), left_alone);
            }
        }
        _ => {}
    }
}

/// Whether this is an id or a time, a currency, or the word for a state.
fn is_of_the_api(place: &str, words: &str) -> bool {
    let is_id_or_time = words.starts_with(|c: char| c.is_ascii_digit()) && !words.contains(' ');
    let is_currency = words.len() == 3 && words.chars().all(|c| c.is_ascii_uppercase());
    let field = place.rsplit('/').next().unwrap_or_default();
    is_id_or_time || is_currency || STATES.contains(&field)
}

fn a_screen_stays_within_the_window_whatever_the_record_holds(
    page: &mut Page<'_>,
    api: &StandIn,
    path: &str,
) -> Result<(), Failure> {
    let record = everything();
    let (mut filled, _) = filled(&record);
    for kept in NO_TEXT_OF_A_RECORD {
        let (Some(place), Some(words)) = (filled.pointer_mut(kept), record.pointer(kept)) else {
            return Err(Failure::Found(format!("the record has no {kept}")));
        };
        *place = words.clone();
    }
    api.answers(move |request| match request.address.as_str() {
        "/bff/v0/agent/tools" => Answer::json(200, filled.get("assistant").unwrap_or(&Value::Null)),
        _ => patient_record::answer(&filled, request),
    });
    // The addresses in the record are long words as well, and lead nowhere.
    let word = "M".repeat(RECOGNISED_BY);
    page.tolerates(matching(format!("{word} answered 404$")))?;
    open(page, path)?;
    // A screen that shows an error or nothing at all is narrow for the wrong reason.
    page.sees(&text(word).first())?;
    let width = length(page, "html", "scrollWidth")?;
    let window = length(page, "html", "clientWidth")?;
    expect(
        width <= window,
        &format!("{path} is {width} pixels wide in a window of {window}"),
    )
}

/// On a phone the bar at the bottom is too narrow for some of the names. They go on in the next line after a syllable, with a
/// hyphen, and every entry is large enough for a thumb.
fn the_bar_breaks_a_name_only_where_the_language_does(
    page: &mut Page<'_>,
    api: &StandIn,
) -> Result<(), Failure> {
    let record = everything();
    api.answers(move |request| match request.address.as_str() {
        "/bff/v0/agent/tools" => Answer::json(200, record.get("assistant").unwrap_or(&Value::Null)),
        _ => patient_record::answer(&record, request),
    });
    open(page, "/")?;
    let entries = selector(".portal__nav-link");
    let sections = page.count(&entries)?;
    expect(
        sections == SCREENS.len(),
        &format!("the bar has {sections} entries, and it is narrowest with all of them"),
    )?;
    for number in 0..sections {
        let entry = page.area_of(&entries.clone().at(number))?;
        expect(
            entry.width.min(entry.height) >= 44.0,
            &format!(
                "entry {number} is {} by {} pixels large",
                entry.width, entry.height
            ),
        )?;
    }
    let broken = page.evaluate(BROKEN_NAMES)?;
    expect(
        broken == json!([]),
        &format!("these are broken in the middle of a syllable: {broken}"),
    )
}

/// A length of an element in pixels. What is not laid out has none, or one of 0, and two of those are
/// equal whatever the stylesheet says.
fn length(page: &mut Page<'_>, what: &str, name: &str) -> Result<u64, Failure> {
    let length = page.property_of(&selector(what), name)?;
    let is_laid_out = length.as_u64().filter(|&length| length > 0);
    is_laid_out.ok_or_else(|| Failure::Found(format!("the {name} of {what} is {length}")))
}

/// Puts this into the portal's page, where it is too narrow for ninety letters, so that the portal's own
/// stylesheet decides what becomes of it.
fn put(page: &mut Page<'_>, markup: &str) -> Result<(), Failure> {
    let main = selector("main");
    let markup = format!("<main class=\"portal__main\" id=\"portal-main\">{markup}</main>");
    page.replace(&main, &markup)?;
    page.set_width(&main, 220)
}

/// How high this is, with this in the portal's page.
fn height(page: &mut Page<'_>, markup: &str, what: &str) -> Result<u64, Failure> {
    put(page, markup)?;
    length(page, what, "clientHeight")
}

/// On how many lines this is, with this in the portal's page. What stands inside a line has no height
/// of its own, but it has a box for each line.
fn lines(page: &mut Page<'_>, markup: &str, what: &str) -> Result<usize, Failure> {
    put(page, markup)?;
    Ok(page.boxes_of(&selector(what))?.len())
}

fn expect(holds: bool, otherwise: &str) -> Result<(), Failure> {
    match holds {
        true => Ok(()),
        false => Err(Failure::Found(otherwise.to_owned())),
    }
}

fn open_with_record(page: &mut Page<'_>, api: &StandIn) -> Result<(), Failure> {
    let record = record();
    api.answers(move |request| patient_record::answer(&record, request));
    open(page, "/")
}

fn digits() -> String {
    "1234567890".repeat(9)
}

fn letters() -> String {
    "M".repeat(90)
}

/// Fails unless so many digits are broken where no rule keeps them together. If they were not, as on a
/// page without a stylesheet, nobody could tell by them what a rule does.
fn digits_are_broken_otherwise(page: &mut Page<'_>) -> Result<(), Failure> {
    let mut other = |words: &str| {
        let markup = format!("<p class=\"portal-no-such-figure\">{words}</p>");
        height(page, &markup, ".portal-no-such-figure")
    };
    let (short, long) = (other("12")?, other(&digits())?);
    expect(
        long > short,
        "digits that nothing keeps together are not broken either, so this says nothing",
    )
}

fn a_figure_stays_on_one_line(page: &mut Page<'_>, api: &StandIn) -> Result<(), Failure> {
    open_with_record(page, api)?;
    digits_are_broken_otherwise(page)?;
    let mut figure = |words: &str| {
        let markup = format!("<p class=\"portal-figure\">{words}</p>");
        height(page, &markup, ".portal-figure")
    };
    let (short, long) = (figure("12")?, figure(&digits())?);
    expect(long == short, "a long figure is broken over several lines")
}

/// Nothing of its own keeps it together but what it stands in, so it would go with that.
fn an_amount_of_money_stays_on_one_line(page: &mut Page<'_>, api: &StandIn) -> Result<(), Failure> {
    open_with_record(page, api)?;
    digits_are_broken_otherwise(page)?;
    let mut money = |amount: &str| {
        let figure = format!("<span class=\"portal-money__figure\">{amount}</span>");
        let markup = format!("<span class=\"portal-money\">{figure}</span>");
        height(page, &markup, ".portal-money__figure")
    };
    let (short, long) = (money("12")?, money(&digits())?);
    expect(long == short, "a long amount is broken over several lines")
}

fn a_reading_stays_on_one_line_and_its_unit_does_not(
    page: &mut Page<'_>,
    api: &StandIn,
) -> Result<(), Failure> {
    open_with_record(page, api)?;
    let reading = |class: &str, value: &str, unit: &str| {
        format!(
            "<p class=\"portal-record__reading\"><span class=\"portal-record__value\">\
             <span class=\"{class}\">{value}</span> {unit}</span></p>"
        )
    };
    let number = "portal-record__number";
    // One with spaces in it as well: where a line may end is not only between two digits.
    for value in [
        digits().as_str(),
        "1 234 567 890 123 456 789 012 345 678 901 234 567 890",
    ] {
        let markup = reading(number, value, "mg");
        let is_whole = lines(page, &markup, ".portal-record__number")? == 1;
        expect(
            is_whole,
            &format!("the reading {value} is broken over several lines"),
        )?;
    }
    // The same digits without the rule for numbers are broken. If they were not, this could not tell.
    let markup = reading("portal-no-such-number", &digits(), "mg");
    let is_broken = lines(page, &markup, ".portal-no-such-number")? > 1;
    expect(
        is_broken,
        "digits are not broken without a rule either, so nothing is shown",
    )?;

    let mut value = |unit: &str| {
        let markup = reading(number, "12", unit);
        height(page, &markup, ".portal-record__value")
    };
    let (short, long) = (value("mg")?, value(&letters())?);
    expect(long > short, "a long unit is not broken")
}

/// Without this, a test that cannot see a second line would pass everything above.
fn a_text_is_broken_where_it_does_not_fit(
    page: &mut Page<'_>,
    api: &StandIn,
) -> Result<(), Failure> {
    open_with_record(page, api)?;
    let mut body = |words: &str| {
        let markup = format!("<p class=\"or-body\">{words}</p>");
        height(page, &markup, ".or-body")
    };
    let (short, long) = (body("12")?, body(&letters())?);
    expect(long > short, "a long text is not broken")
}

fn a_browser_refuses_a_currency_that_is_none(
    page: &mut Page<'_>,
    _: &StandIn,
) -> Result<(), Failure> {
    let currency = long_word();
    let write = format!(
        "new Intl.NumberFormat('en-GB',{{style:'currency',currency:'{currency}'}}).format(1)"
    );
    match page.evaluate(&write) {
        Err(Failure::Found(why)) if why.contains("RangeError") => Ok(()),
        other => Err(Failure::Found(format!("it made {other:?} of it"))),
    }
}
