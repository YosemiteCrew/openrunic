//! What a page of the staff app can only get wrong where it is really laid out.

use crate::Stage;
use crate::practice::IN_A_LIST;
use crate::support::{open, tests};
use openrunic_browser_tests::{Failure, Page, Test, any, role, selector};
use serde_json::json;

/// Each at every size, because the first two went wrong on wide screens and not on narrow ones.
pub fn tests<'a>(stage: &'a Stage<'a>) -> Vec<Test<'a>> {
    tests![
        stage;
        no_message_in_the_inbox_is_squeezed_by_what_stands_beside_it,
        a_screen_without_a_context_rail_gets_its_width,
        the_longer_of_two_bars_is_the_larger_number,
        a_field_keeps_together_beside_a_higher_one,
        a_long_name_leaves_room_for_the_rest_of_its_row,
    ]
}

/// The cells in the first column of a narrow table that take more than half of it, or that something runs out of.
const CROWDING: &str = "[...document.querySelectorAll('.or-table__scroll')]\
     .filter(table=>table.clientWidth<480)\
     .flatMap(table=>[...table.querySelectorAll('tr>:first-child')]\
       .filter(cell=>cell.offsetWidth>table.clientWidth/2+1\
         ||[...cell.querySelectorAll('.or-table__name')].some(name=>name.scrollWidth>name.clientWidth+1))\
       .map(cell=>`${cell.textContent.trim()}: ${cell.offsetWidth} of ${table.clientWidth}`))";

/// What a sentence needs, in pixels. It is the least the layout of a row asks for, and is written here
/// again so that this fails when the layout no longer keeps to it.
const A_SENTENCE: f64 = 272.0;

/// A row has a label, the message, its state, and what can be done with it. The message gets what the
/// others leave, so it is what suffers when a row is laid out for a width it does not have: patients'
/// names broke in the middle of a word on a screen of 1440 pixels. It is wide enough for a sentence, or
/// it has the row to itself.
fn no_message_in_the_inbox_is_squeezed_by_what_stands_beside_it(
    page: &mut Page<'_>,
    stage: &Stage<'_>,
) -> Result<(), Failure> {
    stage.practice(page, "clinician")?;
    open(page, "/inbox")?;
    let rows = any("listitem").inside(&role("list", "Inbox items"));
    page.sees(&rows.clone().first())?;
    for number in 0..page.count(&rows)? {
        let row = rows.clone().at(number);
        let message = page.area_of(&selector(".or-inbox__body").inside(&row))?;
        let width = page.area_of(&row)?.width;
        if message.width.round() < A_SENTENCE.min(width.floor()) {
            let columns = page.style_of(&row, "grid-template-columns")?;
            return Err(Failure::Found(format!(
                "message {number} has {} of the {width} pixels of its row. Its columns: {columns}",
                message.width
            )));
        }
    }
    Ok(())
}

/// The rail at the right is only there on screens that have something to put into it. Its place was kept
/// free on all others as well, and the form builder was left with 203 pixels to build in.
fn a_screen_without_a_context_rail_gets_its_width(
    page: &mut Page<'_>,
    stage: &Stage<'_>,
) -> Result<(), Failure> {
    stage.practice(page, "admin")?;
    open(page, "/admin/forms")?;
    let main = selector("main");
    let content = page.area_of(&selector("main > .or-app__page"))?;
    if page.evaluate("document.querySelector('main > .or-app__rail') !== null")? == true {
        let why = "the form builder has a context rail now, so this says nothing any more";
        return Err(Failure::Found(why.into()));
    }
    let mut room = page.area_of(&main)?.width;
    for side in ["padding-left", "padding-right"] {
        let length = page.style_of(&main, side)?;
        room -= length
            .trim_end_matches("px")
            .parse::<f64>()
            .unwrap_or_default();
    }
    // Lengths are rounded, and a rail is 320 pixels wide.
    match content.width.round() >= (room - 2.0).round() {
        true => Ok(()),
        false => {
            let columns = page.style_of(&main, "grid-template-columns")?;
            Err(Failure::Found(format!(
                "the page has {} of {room} pixels, and nothing stands beside it. The columns: \
                 {columns}",
                content.width
            )))
        }
    }
}

/// Two bars can be compared when what they lie in is equally long. An amount in two currencies is as long as two, and must
/// not take that room from the bar beside it. Nor may it run out of its row on a phone.
fn the_longer_of_two_bars_is_the_larger_number(
    page: &mut Page<'_>,
    stage: &Stage<'_>,
) -> Result<(), Failure> {
    stage.practice(page, "biller")?;
    open(page, "/reports")?;
    let rows = any("listitem").inside(&role("list", "Accounts receivable by age"));
    let part = |class: &str, number| selector(class).inside(&rows.clone().at(number));
    let long = "€1,012,500.00 + $2,057,000.00";
    let long = format!(r#"<span class="or-meter__value or-mono">{long}</span>"#);
    page.replace(&part(".or-meter__value", 0), &long)?;
    let mut tracks = Vec::new();
    for number in 0..page.count(&rows)? {
        let row = page.area_of(&rows.clone().at(number))?;
        let value = page.area_of(&part(".or-meter__value", number))?;
        let over = value.left + value.width - row.left - row.width;
        if over.round() > 0.0 {
            return Err(Failure::Found(format!(
                "what stands beside bar {number} runs {over} pixels out of its row"
            )));
        }
        tracks.push(
            page.area_of(&part(".or-meter__track", number))?
                .width
                .round(),
        );
    }
    // One of them is not there when somebody has renamed what this looks for.
    let first = tracks.first().copied().unwrap_or_default();
    if first < 24.0 || tracks.iter().any(|track| *track != first) {
        let why = format!("the bars lie in tracks of {tracks:?} pixels");
        return Err(Failure::Found(why));
    }
    Ok(())
}

/// A field with a hint is higher than the one beside it. What that one consists of was spread over the same height, so its
/// box began lower than the others in the row or was larger, and the arrow of a list was not in the middle.
fn a_field_keeps_together_beside_a_higher_one(
    page: &mut Page<'_>,
    stage: &Stage<'_>,
) -> Result<(), Failure> {
    stage.practice(page, "front-desk")?;
    open(page, "/patients/new")?;
    for (kind, hint) in [("input", "message"), ("select", "hint")] {
        let [fields, boxes, hints] = ["", "__shell", &format!("__{hint}")]
            .map(|part| selector(&format!("main .or-{kind}{part}")));
        let mut places = Vec::new();
        for number in 0..page.count(&fields)? {
            let field = page.area_of(&fields.clone().at(number))?;
            let its_box = page.area_of(&boxes.clone().at(number))?;
            places.push(((its_box.top - field.top).round(), its_box.height.round()));
        }
        if places.iter().any(|place| Some(place) != places.first()) {
            let why = format!(
                "the boxes of the {kind} fields begin so far below their tops and are so high: {places:?}"
            );
            return Err(Failure::Found(why));
        }
        if page.count(&hints)? == 0 {
            let why = format!("no {kind} here has a hint now, so this says nothing any more");
            return Err(Failure::Found(why));
        }
    }
    Ok(())
}

/// The first column of a table stays in view while somebody moves the others. On a phone it was as wide as the longest name
/// in it, an order took the whole table, and nothing beside it could be read.
fn a_long_name_leaves_room_for_the_rest_of_its_row(
    page: &mut Page<'_>,
    stage: &Stage<'_>,
) -> Result<(), Failure> {
    stage.practice(page, "clinician")?;
    open(page, "/patients")?;
    let patient = role("link", IN_A_LIST).first();
    let chart = page.attribute_of(&patient, "href")?.unwrap_or_default();
    for path in [
        "/patients".to_owned(),
        "/orders".to_owned(),
        format!("{chart}?tab=results"),
        format!("{chart}?tab=medications"),
    ] {
        open(page, &path)?;
        page.sees(&selector(".or-table__name").first())?;
        let crowding = page.evaluate(CROWDING)?;
        if crowding != json!([]) {
            let why = format!("on {path} these take too much of their table: {crowding}");
            return Err(Failure::Found(why));
        }
    }
    Ok(())
}
