//! Finding things on a page, and reading them.

use crate::failure::Trouble;
use crate::find::{By, Find, Which, tidy};
use crate::page::Page;
use crate::snapshot::{Area, Snapshot};
use crate::told::{at, list, word};
use crate::{Failure, Words};
use serde_json::{Value, json};

/// The roles of everything somebody fills in, chooses or ticks. A browser has names of its own for the
/// fields that take a date, a time or a colour.
const FIELDS: &[&str] = &[
    "textbox",
    "searchbox",
    "combobox",
    "listbox",
    "spinbutton",
    "checkbox",
    "radio",
    "switch",
    "slider",
    "Date",
    "DateTime",
    "InputTime",
    "ColorWell",
];

/// Whether a page has all of its markup, which names its stylesheets, and all of these.
const IS_DRAWN: &str = "document.readyState!=='loading'&&\
     [...document.querySelectorAll('link[rel=stylesheet]')].every(link=>link.sheet)";

/// How many of the things that did not fit are named when none did.
const NAMED: usize = 40;

/// Something on the page, by the browser's own number for it, and what it is called.
struct Seen {
    node: i64,
    is_called: String,
}

/// What came of looking for something.
struct Look {
    fits: Vec<Seen>,
    /// What to say if that is not enough.
    instead: String,
}

impl Page<'_> {
    /// Waits until exactly one thing like this can be seen.
    pub fn sees(&mut self, what: &Find) -> Result<(), Failure> {
        self.until(&format!("see {what}"), |page| page.shown(what).map(drop))
    }

    /// Waits until nothing like this can be seen, or read out to somebody who does not see.
    pub fn does_not_see(&mut self, what: &Find) -> Result<(), Failure> {
        self.until(&format!("see no {what}"), |page| {
            let snapshot = page.snapshot()?;
            let mut fits = page.look(&snapshot, what)?.fits.into_iter();
            // A field without any height is still read out by its name, and can be written into. A
            // region that is empty is not announced, and a selector picks what is hidden as well.
            let is_announced = match &what.by {
                By::Role(_, name) => name.is_some(),
                By::Field(_) => true,
                By::Text(_) | By::Selector(_) => false,
            };
            match fits.any(|seen| is_announced || snapshot.shows(seen.node)) {
                false => Ok(()),
                true => Err(Trouble::NotYet("it is still there".to_owned())),
            }
        })
    }

    /// How many things like this can be seen right now.
    pub fn count(&mut self, what: &Find) -> Result<usize, Failure> {
        self.until(&format!("count {what}"), |page| {
            let snapshot = page.snapshot()?;
            let fits = page.look(&snapshot, what)?.fits.into_iter();
            Ok(fits.filter(|seen| snapshot.shows(seen.node)).count())
        })
    }

    /// Waits until this is written in something, whatever else is.
    pub fn says(&mut self, what: &Find, words: impl Into<Words>) -> Result<(), Failure> {
        let words = words.into();
        let pattern = words.pattern()?;
        self.until(&format!("see {words} in {what}"), |page| {
            let snapshot = page.snapshot()?;
            let says = snapshot.says(page.shown_in(&snapshot, what)?);
            match pattern.is_match(&says) {
                true => Ok(()),
                false => Err(Trouble::NotYet(format!(
                    "it says: {}",
                    beginning(&says, 1500)
                ))),
            }
        })
    }

    /// Waits until something can be used.
    pub fn sees_enabled(&mut self, what: &Find) -> Result<(), Failure> {
        self.sees_that(what, "enabled", |page, node| Ok(!page.is_disabled(node)?))
    }

    /// Waits until something is there and cannot be used.
    pub fn sees_disabled(&mut self, what: &Find) -> Result<(), Failure> {
        self.sees_that(what, "disabled", Self::is_disabled)
    }

    fn sees_that(
        &mut self,
        what: &Find,
        how: &str,
        mut is_so: impl FnMut(&mut Self, i64) -> Result<bool, Trouble>,
    ) -> Result<(), Failure> {
        self.until(&format!("see {what} {how}"), |page| {
            let node = page.shown(what)?;
            match is_so(page, node)? {
                true => Ok(()),
                false => Err(Trouble::NotYet(format!("it is not {how}"))),
            }
        })
    }

    /// What something is called for a screen reader.
    pub fn name_of(&mut self, what: &Find) -> Result<String, Failure> {
        self.until(&format!("read the name of {what}"), |page| {
            let node = page.shown(what)?;
            Ok(word(&page.known(node)?, "/name/value").to_owned())
        })
    }

    /// What is written in something, as it is shown.
    pub fn text_of(&mut self, what: &Find) -> Result<String, Failure> {
        let text = self.property_of(what, "innerText")?;
        Ok(tidy(word(&text, "")))
    }

    /// Something a browser knows about an element, such as its `value` or its `scrollWidth`.
    pub fn property_of(&mut self, what: &Find, name: &str) -> Result<Value, Failure> {
        self.until(&format!("read {name} of {what}"), |page| {
            let node = page.shown(what)?;
            page.on(node, "function(name){return this[name]}", &[name.into()])
        })
    }

    /// An attribute, if it has one of this name.
    pub fn attribute_of(&mut self, what: &Find, name: &str) -> Result<Option<String>, Failure> {
        self.until(&format!("read {name} of {what}"), |page| {
            let node = page.shown(what)?;
            let read = "function(name){return this.getAttribute(name)}";
            let value = page.on(node, read, &[name.into()])?;
            Ok(value.as_str().map(str::to_owned))
        })
    }

    /// What the stylesheets make of a property of an element, such as its `padding-left`.
    pub fn style_of(&mut self, what: &Find, property: &str) -> Result<String, Failure> {
        self.until(&format!("read the {property} of {what}"), |page| {
            let node = page.shown(what)?;
            let read = "function(name){return getComputedStyle(this).getPropertyValue(name)}";
            Ok(word(&page.on(node, read, &[property.into()])?, "").to_owned())
        })
    }

    /// Where something is in the window.
    pub fn area_of(&mut self, what: &Find) -> Result<Area, Failure> {
        let boxes = self.boxes_of(what)?;
        // It can be seen, so it has at least one.
        Ok(boxes.into_iter().reduce(Area::with).unwrap_or(NOWHERE))
    }

    /// The boxes something is drawn in: one for each line of a text that is written within others, and
    /// otherwise a single one.
    pub fn boxes_of(&mut self, what: &Find) -> Result<Vec<Area>, Failure> {
        self.until(&format!("measure {what}"), |page| {
            let node = page.shown(what)?;
            page.boxes(node)
        })
    }

    /// Everything that is written on the page, as it is shown.
    pub fn words(&mut self) -> Result<String, Failure> {
        self.until("read the page", |page| Ok(page.snapshot()?.words()))
    }

    /// The one thing that is meant, if it can be seen.
    pub(crate) fn shown(&mut self, what: &Find) -> Result<i64, Trouble> {
        let snapshot = self.snapshot()?;
        self.shown_in(&snapshot, what)
    }

    fn shown_in(&mut self, snapshot: &Snapshot, what: &Find) -> Result<i64, Trouble> {
        let look = self.look(snapshot, what)?;
        let node = look.the(what.which).map_err(Trouble::NotYet)?;
        match snapshot.shows(node) {
            true => Ok(node),
            false => Err(Trouble::NotYet("it is there and cannot be seen".to_owned())),
        }
    }

    /// Everything like this, in the order it is read.
    fn look(&mut self, snapshot: &Snapshot, what: &Find) -> Result<Look, Trouble> {
        let scope = match &what.inside {
            None => None,
            Some(outer) => {
                let look = self.look(snapshot, outer)?;
                match look.the(outer.which) {
                    Ok(node) => Some(node),
                    Err(instead) => {
                        let fits = Vec::new();
                        let instead = format!("Nothing can be inside {outer}, because {instead}");
                        return Ok(Look { fits, instead });
                    }
                }
            }
        };
        let look = match &what.by {
            By::Role(role, name) => {
                let all = self.with_roles(snapshot, scope, &[role])?;
                sorted(all, name.as_ref(), role)?
            }
            By::Field(label) => {
                let all = self.with_roles(snapshot, scope, FIELDS)?;
                sorted(all, Some(label), "field")?
            }
            By::Text(words) => {
                let pattern = words.pattern()?;
                let said = snapshot.saying(&pattern, scope).into_iter();
                Look {
                    fits: said
                        .map(|(node, is_called)| Seen { node, is_called })
                        .collect(),
                    instead: format!("The page says: {}", beginning(&snapshot.words(), 1500)),
                }
            }
            By::Selector(selector) => Look {
                fits: self.picked(scope, selector)?,
                instead: "Nothing on the page is like that".to_owned(),
            },
        };
        let Some(words) = &what.says else {
            return Ok(look);
        };
        let say = look.fits.into_iter().map(|seen| Seen {
            is_called: snapshot.says(seen.node),
            ..seen
        });
        let all: Vec<Seen> = say.collect();
        let instead = match all.is_empty() {
            true => look.instead,
            false => format!("What they say: {}", named(&all)),
        };
        let pattern = words.pattern()?;
        let fits = all.into_iter();
        let fits = fits.filter(|seen| pattern.is_match(&seen.is_called));
        Ok(Look {
            fits: fits.collect(),
            instead,
        })
    }

    /// Everything with one of these roles, as a screen reader meets it.
    fn with_roles(
        &mut self,
        snapshot: &Snapshot,
        scope: Option<i64>,
        roles: &[&str],
    ) -> Result<Vec<Seen>, Trouble> {
        // The browser can look for a role by itself. When that is asked while a page is only just coming, it
        // may never answer such a question about this page again, so it tells all there is.
        let told = self.ask("Accessibility.getFullAXTree", json!({}))?;
        let mut found: Vec<(usize, Seen)> = list(&told, "/nodes")
            .iter()
            .filter(|node| *at(node, "/ignored") != true)
            .filter(|node| roles.contains(&word(node, "/role/value")))
            .filter_map(|known| {
                let node = at(known, "/backendDOMNodeId").as_i64()?;
                let is_called = tidy(word(known, "/name/value"));
                Some((snapshot.place(node, scope)?, Seen { node, is_called }))
            })
            .collect();
        found.sort_by_key(|(place, _)| *place);
        Ok(found.into_iter().map(|(_, seen)| seen).collect())
    }

    /// Everything a selector picks.
    fn picked(&mut self, scope: Option<i64>, selector: &str) -> Result<Vec<Seen>, Trouble> {
        // The numbers for this are given out anew whenever the root is asked for.
        let root = self.root()?;
        let start = match scope {
            None => at(&root, "/nodeId").clone(),
            Some(node) => {
                let scope = json!({ "backendNodeIds": [node] });
                let pushed = self.ask("DOM.pushNodesByBackendIdsToFrontend", scope)?;
                at(&pushed, "/nodeIds/0").clone()
            }
        };
        let question = json!({ "nodeId": start, "selector": selector });
        let picked = self.ask("DOM.querySelectorAll", question)?;
        let mut all = Vec::new();
        for node in list(&picked, "/nodeIds") {
            let element = self.ask("DOM.describeNode", json!({ "nodeId": node }))?;
            let node = at(&element, "/node/backendNodeId").as_i64();
            all.extend(node.map(|node| Seen {
                node,
                is_called: word(&element, "/node/localName").to_owned(),
            }));
        }
        Ok(all)
    }

    fn root(&mut self) -> Result<Value, Trouble> {
        let document = self.ask("DOM.getDocument", json!({ "depth": 0 }))?;
        Ok(at(&document, "/root").clone())
    }

    /// What is on the page now. A browser draws nothing of a page before its stylesheets have come, but it
    /// tells where everything would be without them, which is not where anybody will see it.
    pub(crate) fn snapshot(&mut self) -> Result<Snapshot, Trouble> {
        let is_drawn = self.ask("Runtime.evaluate", json!({ "expression": IS_DRAWN }))?;
        let document = self.hearing.document.clone();
        let styles = json!({ "computedStyles": Snapshot::STYLES });
        let told = self.ask("DOMSnapshot.captureSnapshot", styles)?;
        // What was asked first may have been about the page before this one.
        match *at(&is_drawn, "/result/value") == true && self.hearing.document == document {
            true => Ok(Snapshot::read(&told)),
            false => Err(Trouble::NotYet("the page is not drawn yet".to_owned())),
        }
    }

    /// What a screen reader knows about an element.
    fn known(&mut self, node: i64) -> Result<Value, Trouble> {
        let question = json!({ "backendNodeId": node, "fetchRelatives": false });
        let known = self.ask("Accessibility.getPartialAXTree", question)?;
        Ok(at(&known, "/nodes/0").clone())
    }

    pub(crate) fn is_disabled(&mut self, node: i64) -> Result<bool, Trouble> {
        let known = self.known(node)?;
        let mut properties = list(&known, "/properties").iter();
        Ok(properties.any(|property| {
            word(property, "/name") == "disabled" && *at(property, "/value/value") == true
        }))
    }

    pub(crate) fn boxes(&mut self, node: i64) -> Result<Vec<Area>, Trouble> {
        let told = self.ask("DOM.getContentQuads", json!({ "backendNodeId": node }))?;
        let boxes = list(&told, "/quads").iter().map(area);
        Ok(boxes.filter(Area::has_size).collect())
    }
}

const NOWHERE: Area = Area {
    left: 0.0,
    top: 0.0,
    width: 0.0,
    height: 0.0,
};

impl Look {
    /// The one that is meant, or what to say when that cannot be told.
    fn the(&self, which: Which) -> Result<i64, String> {
        match (which, self.fits.as_slice()) {
            (_, []) => Err(format!("there is none. {}", self.instead)),
            (Which::At(before), all) => match all.get(before) {
                Some(this) => Ok(this.node),
                None => Err(format!("there are only {}: {}", all.len(), named(all))),
            },
            (Which::Last, [.., last]) => Ok(last.node),
            (Which::Only, [only]) => Ok(only.node),
            (Which::Only, several) => Err(format!(
                "there are {} and it is not said which one is meant: {}",
                several.len(),
                named(several)
            )),
        }
    }
}

/// Takes what has this name, and says what everything is called in case that is not enough.
fn sorted(all: Vec<Seen>, name: Option<&Words>, kind: &str) -> Result<Look, Trouble> {
    let instead = match all.is_empty() {
        true => format!("There is no {kind} at all"),
        false => format!("What there is as {kind}: {}", named(&all)),
    };
    let pattern = name.map(Words::pattern).transpose()?;
    let is_meant = |seen: &Seen| {
        let mut pattern = pattern.iter();
        pattern.all(|pattern| pattern.is_match(&seen.is_called))
    };
    Ok(Look {
        fits: all.into_iter().filter(is_meant).collect(),
        instead,
    })
}

fn named(all: &[Seen]) -> String {
    let mut names: Vec<String> = all
        .iter()
        .take(NAMED)
        .map(|seen| format!("\"{}\"", beginning(&seen.is_called, 80)))
        .collect();
    if all.len() > NAMED {
        names.push(format!("and {} more", all.len() - NAMED));
    }
    names.join(", ")
}

/// A text, cut short where it goes on for long.
pub(crate) fn beginning(text: &str, letters: usize) -> String {
    let mut all = text.chars();
    let start: String = all.by_ref().take(letters).collect();
    match all.next() {
        None => start,
        Some(_) => start + "...",
    }
}

/// The upright rectangle around four corners, which the browser gives as eight numbers.
fn area(corners: &Value) -> Area {
    let numbers: Vec<f64> = list(corners, "").iter().filter_map(Value::as_f64).collect();
    let along = |first| {
        let all = numbers.iter().skip(first).step_by(2).copied();
        let least = all.clone().fold(f64::INFINITY, f64::min);
        (least, all.fold(least, f64::max) - least)
    };
    let ((left, width), (top, height)) = (along(0), along(1));
    Area {
        left,
        top,
        width,
        height,
    }
}
