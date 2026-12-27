//! Every component of the design system in every state it has, as its gallery shows them.
//!
//! The gallery is a page with a link for each example, called by the component and the example, such as
//! `Button: Primary`. Behind each link is a page with that example and nothing else, on the ground it is
//! made for. What is tested is what the page lists, so a new example is tested as soon as it can be
//! looked at.

use openrunic_browser_tests::{Browser, Failure, Page, Rules, Situation, Test, Wanted, selector};
use serde_json::Value;

/// One component in one state.
pub struct Example {
    name: String,
    address: String,
}

/// Reads what the gallery lists.
pub fn examples(browser: &mut Browser, gallery: &str) -> Result<Vec<Example>, Failure> {
    let mut page = browser.open(&Situation::default())?;
    // A gallery that is not there says nothing about any component.
    let opened = page.open(gallery);
    opened.map_err(|why| Failure::CouldNotRun(why.to_string()))?;
    let links =
        page.evaluate("[...document.querySelectorAll('a')].map(a=>[a.innerText,a.href])")?;
    let links = links.as_array().map(Vec::as_slice).unwrap_or_default();
    let part = |link: &Value, place: &str| {
        let part = link.pointer(place).and_then(Value::as_str);
        part.unwrap_or_default().trim().to_owned()
    };
    let links = links.iter().map(|link| Example {
        name: part(link, "/0"),
        address: part(link, "/1"),
    });
    let examples: Vec<_> = links.filter(|link| link.name.contains(": ")).collect();
    match examples.is_empty() {
        false => Ok(examples),
        true => Err(Failure::Found(format!("{gallery} lists no component"))),
    }
}

/// A test for each example.
pub fn tests<'a>(rules: &'a Rules, examples: &'a [Example]) -> Vec<Test<'a>> {
    let tests = examples.iter().map(|example| {
        Test::new(format!("{}: everybody can use it", example.name), |page| {
            everybody_can_use_a_component(page, rules, example)
        })
    });
    tests.collect()
}

/// The components that can be switched off, and what they are called then.
///
/// What cannot be used may be paler than text has to be (WCAG 1.4.3 says so of inactive components), so
/// on their examples the rule about contrast leaves that part out, and only that part.
const CAN_BE_SWITCHED_OFF: [(&str, &str); 6] = [
    ("Checkbox", ".or-checkbox--disabled"),
    ("Input", ".or-input--disabled"),
    ("Radio", ".or-radio--disabled"),
    ("Select", ".or-select--disabled"),
    ("Switch", ".or-switch--disabled"),
    ("Textarea", ".or-textarea--disabled"),
];

fn everybody_can_use_a_component(
    page: &mut Page<'_>,
    rules: &Rules,
    example: &Example,
) -> Result<(), Failure> {
    page.open(&example.address)?;
    // Nobody can find fault with a component that is not there. The page itself does not count, and has
    // no height at all where a dialog is the only thing on it.
    page.wait_until("see the example", |page| {
        Ok(page.count(&selector("body *"))? > 0)
    })?;
    let component = example.name.split(": ").next().unwrap_or_default();
    let switched_off = CAN_BE_SWITCHED_OFF.iter();
    let narrowed = switched_off
        .filter(|(name, _)| *name == component)
        .map(|(_, class)| ("color-contrast".to_owned(), format!(":not({class} *)")));
    // Every rule there is, but for those about what makes a page out of its parts.
    let a_part = "a component on its own is a part of a page";
    let tolerated = ["region", "landmark-one-main", "page-has-heading-one"];
    let wanted = Wanted {
        sets: Vec::new(),
        narrowed: narrowed.collect(),
        tolerated: tolerated
            .map(|rule| (rule.to_owned(), a_part.to_owned()))
            .into(),
    };
    page.check_accessibility(&example.name, rules, &wanted)?;
    nothing_runs_out_of_it(page, example)
}

/// Fails if the page can be moved sideways, or if a text runs out of its box: a title or a value, which
/// may be of any length, or whatever an example puts into a narrow place to see just that.
fn nothing_runs_out_of_it(page: &mut Page<'_>, example: &Example) -> Result<(), Failure> {
    // An example of just that has to have both, or there is nothing that could run out.
    if example.name.contains("No overflow") {
        let of_any_length = selector(".or-card__title,.or-description-list__value");
        let narrow = selector("[data-testid=overflow-wrapper]");
        page.sees(&of_any_length.first().inside(&narrow))?;
    }
    let wider = page.evaluate(
        "[document.documentElement,...document.querySelectorAll(\
          '.or-card__title,.or-description-list__value,[data-testid=overflow-wrapper]')]\
         .filter(at=>at.scrollWidth>at.clientWidth&&at.clientWidth>0)\
         .map(at=>`${at.localName}.${at.className} is ${at.scrollWidth} wide in ${at.clientWidth}`)",
    )?;
    match wider.as_array().map(Vec::as_slice) {
        Some([]) => Ok(()),
        _ => Err(Failure::Found(format!(
            "something runs out of its box: {wider}"
        ))),
    }
}
