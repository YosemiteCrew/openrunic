//! Two things a page of the staff app can only get wrong where it is really laid out.

use crate::Stage;
use crate::support::{open, tests};
use openrunic_browser_tests::{Failure, Page, Test, any, role, selector};

/// Each at every size, because both went wrong on wide screens and not on narrow ones.
pub fn tests<'a>(stage: &'a Stage<'a>) -> Vec<Test<'a>> {
    tests![
        stage;
        no_message_in_the_inbox_is_squeezed_by_what_stands_beside_it,
        a_screen_without_a_context_rail_gets_its_width,
    ]
}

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
