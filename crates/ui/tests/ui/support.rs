//! A component as a browser reads it, and as a screen reader says it.

use maud::{ToHtml, html};
use scraper::{ElementRef, Html, Selector};

/// What stands on a page.
pub struct Shown(Html);

/// Draws a component, and reads what it has written.
pub fn shown(component: impl ToHtml) -> Shown {
    Shown(Html::parse_fragment(&html! { (component) }.into_string()))
}

impl Shown {
    /// Reads a whole page.
    pub fn page(page: &str) -> Self {
        Self(Html::parse_document(page))
    }

    /// Every element that the selector picks, in the order of the page.
    pub fn all(&self, selector: &str) -> Vec<ElementRef<'_>> {
        let selector = Selector::parse(selector).expect(selector);
        self.0.select(&selector).collect()
    }

    /// The one element that the selector picks. If there is none or more than one, the test fails.
    pub fn one(&self, selector: &str) -> ElementRef<'_> {
        match self.all(selector)[..] {
            [one] => one,
            ref found => panic!("{selector} picks {} in {}", found.len(), self.0.html()),
        }
    }

    /// Whether the selector picks anything.
    pub fn has(&self, selector: &str) -> bool {
        !self.all(selector).is_empty()
    }

    /// An attribute of the one element that the selector picks.
    pub fn attribute(&self, selector: &str, name: &str) -> Option<&str> {
        self.one(selector).attr(name)
    }

    /// The text in the one element that the selector picks.
    pub fn text(&self, selector: &str) -> String {
        self.one(selector).text().collect()
    }

    /// The text in each element that the selector picks.
    pub fn texts(&self, selector: &str) -> Vec<String> {
        let found = self.all(selector);
        found.iter().map(|one| one.text().collect()).collect()
    }

    /// What the one element is called: its own name, or that of whatever it says names it, or its label,
    /// or what stands in it.
    pub fn name(&self, selector: &str) -> String {
        let element = self.one(selector);
        if let Some(name) = element.attr("aria-label") {
            return name.to_owned();
        }
        if let Some(id) = element.attr("aria-labelledby") {
            return self.text(&by_id(id));
        }
        let label = format!("label[for='{}']", element.attr("id").unwrap_or_default());
        match self.has(&label) {
            true => self.text(&label),
            false => element.text().collect(),
        }
    }

    /// What a screen reader says about the one element after its name: the texts that it points to. If
    /// one of them is not on the page, the test fails.
    pub fn description(&self, selector: &str) -> String {
        let ids = self.attribute(selector, "aria-describedby");
        let ids = ids.unwrap_or_default().split_whitespace();
        ids.map(|id| self.text(&by_id(id)))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// The element with this id, whatever characters are in it.
pub fn by_id(id: &str) -> String {
    format!("[id='{id}']")
}

/// The classes of an element, as the page has them.
pub fn classes<'a>(element: &ElementRef<'a>) -> Vec<&'a str> {
    element
        .attr("class")
        .unwrap_or_default()
        .split_whitespace()
        .collect()
}

/// The names of the attributes of an element, in the order of the alphabet.
pub fn attributes<'a>(element: &ElementRef<'a>) -> Vec<&'a str> {
    let mut names: Vec<_> = element.value().attrs().map(|(name, _)| name).collect();
    names.sort_unstable();
    names
}
