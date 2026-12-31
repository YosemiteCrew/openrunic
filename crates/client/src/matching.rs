//! Which child of an element is which when its page changes.
//!
//! A child that is recognised keeps its place on the screen, and with it focus, caret and what is
//! typed into it. Mistaking one for another would be worse than recognising none: a press meant
//! for one record must never reach the next one because it moved up. So a link is only the same
//! link while it leads to the same address, and a button only while it does the same thing,
//! unless the page says otherwise by giving both the same `id`.

use std::cmp::Reverse;
use std::collections::HashMap;

/// One child, as far as recognising it again is concerned.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Child {
    /// The name of the element, or `#text` for a stretch of text.
    pub kind: String,
    /// Its `id`, empty when it has none.
    pub id: String,
    /// What it is there for: the address of a link, the name of a field, the class of a box, and
    /// for a form where it is sent and what goes with it that nobody sees.
    pub purpose: String,
    /// The ids of everything inside it.
    pub inside: Vec<String>,
    /// A number that stands for everything it contains.
    pub content: u64,
}

impl Child {
    /// What an element with an `id` is recognised by. A form for another record is another form
    /// under the same `id`: with the same fields, what somebody typed about one patient could come
    /// back under the next one, if only by taking back the last change.
    fn name(&self) -> [&str; 3] {
        let purpose = if self.kind == "form" {
            &self.purpose
        } else {
            ""
        };
        [&self.kind, &self.id, purpose]
    }
}

/// The kind of a stretch of text.
pub const TEXT: &str = "#text";

/// What an element that is no form is there for, see [`Child::purpose`]. `says` gives the value of
/// an attribute and `text` the words inside.
#[must_use]
pub fn purpose(kind: &str, says: impl Fn(&str) -> String, text: impl Fn() -> String) -> String {
    let all = |names: &[&str]| names.iter().map(|name| says(name)).collect();
    let parts: Vec<String> = match kind {
        "a" => all(&["href"]),
        "button" => {
            let mut parts: Vec<String> = all(&[
                "name",
                "value",
                "formaction",
                "commandfor",
                "popovertarget",
                "aria-label",
            ]);
            parts.push(text());
            parts
        }
        // Several boxes share a name and differ in what they stand for.
        "input" if matches!(&*says("type"), "checkbox" | "radio") => {
            all(&["type", "name", "value"])
        }
        "input" => all(&["type", "name"]),
        "select" | "textarea" => all(&["name"]),
        "label" => all(&["for"]),
        // The first class says what it is, and those behind it what state it is in.
        _ => {
            let class = says("class");
            let first = class.split_whitespace().next().unwrap_or_default();
            vec![first.to_owned(), says("role")]
        }
    };
    parts.join("\n")
}

/// Elements somebody can press or write into. They are only recognised by what is inside them if
/// they are there for the same purpose, too.
const CONTROLS: [&str; 6] = ["a", "button", "form", "input", "select", "textarea"];

/// Where a child of the new page comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The old child at this place, which does not have to be touched to stand in the right order.
    Stays(usize),
    /// The old child at this place, put somewhere else.
    Moves(usize),
    /// Nothing on the old page is this child.
    New,
}

/// Says for every new child, in order, where it comes from. An old child that is not named in the
/// answer has gone. The old child at `holding`, the one with the focus in it, is never moved,
/// because a browser takes the focus away from whatever is moved.
#[must_use]
pub fn origins(old: &[Child], new: &[Child], holding: Option<usize>) -> Vec<Origin> {
    let mut pairs = Pairs {
        old,
        new,
        found: vec![None; new.len()],
        taken: vec![false; old.len()],
    };
    pairs.by_id();
    pairs.by_ids_inside();
    pairs.by_likeness(|old, new| old.content == new.content);
    pairs.by_likeness(|_, _| true);
    pairs.texts();

    let places: Vec<usize> = pairs.found.iter().flatten().copied().collect();
    let staying = already_in_order(&places, holding);
    let origin = |found: &Option<usize>| match found {
        Some(place) if staying.binary_search(place).is_ok() => Origin::Stays(*place),
        Some(place) => Origin::Moves(*place),
        None => Origin::New,
    };
    pairs.found.iter().map(origin).collect()
}

struct Pairs<'a> {
    old: &'a [Child],
    new: &'a [Child],
    /// For every new child the place of the old one it is.
    found: Vec<Option<usize>>,
    /// For every old child whether it was found.
    taken: Vec<bool>,
}

impl<'a> Pairs<'a> {
    fn pair(&mut self, at: usize, place: usize) {
        if let (Some(found), Some(taken)) = (self.found.get_mut(at), self.taken.get_mut(place)) {
            *found = Some(place);
            *taken = true;
        }
    }

    /// The new children nothing was found for so far.
    fn open(&self) -> Vec<(usize, &'a Child)> {
        let new = self.new.iter().enumerate();
        let open = new.zip(&self.found).filter(|(_, found)| found.is_none());
        open.map(|(child, _)| child).collect()
    }

    /// The old children that were not found so far.
    fn free(&self) -> impl Iterator<Item = (usize, &'a Child)> {
        let old = self.old.iter().enumerate();
        let free = old.zip(&self.taken).filter(|(_, taken)| !**taken);
        free.map(|(child, _)| child)
    }

    fn by_id(&mut self) {
        let old = self.old.iter().enumerate();
        let places: HashMap<[&str; 3], usize> = old
            .filter(|(_, child)| !child.id.is_empty())
            .map(|(place, child)| (child.name(), place))
            .collect();
        for (at, child) in self.open() {
            let known = places.get(&child.name());
            // An id that is there twice by mistake must not put one child in two places.
            if let Some(place) = known.filter(|place| self.taken.get(**place) == Some(&false)) {
                self.pair(at, *place);
            }
        }
    }

    /// Something without an `id` is recognised by what is in it: the one that shares most ids.
    fn by_ids_inside(&mut self) {
        for (at, child) in self.open() {
            let closest = self
                .free()
                .filter(|(_, old)| {
                    old.id.is_empty()
                        && child.id.is_empty()
                        && old.kind == child.kind
                        && (old.purpose == child.purpose || !CONTROLS.contains(&&*child.kind))
                })
                .map(|(place, old)| {
                    let shared = child.inside.iter().filter(|id| old.inside.contains(id));
                    (shared.count(), Reverse(place))
                })
                .filter(|(shared, _)| *shared > 0)
                .max();
            if let Some((_, Reverse(place))) = closest {
                self.pair(at, place);
            }
        }
    }

    /// Takes the first one of the same kind with the same purpose, as long as `is_it` agrees. What
    /// has not changed at all comes first, wherever it stands now: this is what keeps the entries
    /// of a list apart when one in the middle has gone. What is left is taken in its order.
    fn by_likeness(&mut self, is_it: impl Fn(&Child, &Child) -> bool) {
        for (at, child) in self.open() {
            let first = self.free().find(|(_, old)| {
                is_it(old, child)
                    && child.kind != TEXT
                    && old.id.is_empty()
                    && child.id.is_empty()
                    && old.kind == child.kind
                    && old.purpose == child.purpose
            });
            if let Some((place, _)) = first {
                self.pair(at, place);
            }
        }
    }

    /// Text has nothing to lose, so it only follows its neighbour: it is the text that stood
    /// behind the same element, or at the beginning.
    fn texts(&mut self) {
        for (at, child) in self.open() {
            let before = at.checked_sub(1).and_then(|at| self.found.get(at));
            let place = match before {
                None => 0,
                Some(Some(place)) => place + 1,
                Some(None) => continue,
            };
            let is_text = self.old.get(place).is_some_and(|old| old.kind == TEXT);
            if child.kind == TEXT && is_text && self.taken.get(place) == Some(&false) {
                self.pair(at, place);
            }
        }
    }
}

/// The longest selection of `places` that rises from the front to the back, always with `fixed` in
/// it. Those can stay where they are while the others are put around them.
fn already_in_order(places: &[usize], fixed: Option<usize>) -> Vec<usize> {
    let position = fixed.and_then(|fixed| places.iter().position(|place| *place == fixed));
    // The lowest end of every rising row so far, by length, and what stands before each place in
    // its row.
    let mut ends: Vec<usize> = Vec::new();
    let mut before: HashMap<usize, usize> = HashMap::new();
    for (at, place) in places.iter().enumerate() {
        let fits = match (position, fixed) {
            (Some(position), Some(fixed)) => at.cmp(&position) == place.cmp(&fixed),
            _ => true,
        };
        if !fits {
            continue;
        }
        let length = ends.partition_point(|end| end < place);
        if let Some(end) = length.checked_sub(1).and_then(|last| ends.get(last)) {
            before.insert(*place, *end);
        }
        match ends.get_mut(length) {
            Some(end) => *end = *place,
            None => ends.push(*place),
        }
    }
    let row = std::iter::successors(ends.last().copied(), |place| before.get(place).copied());
    let mut row: Vec<usize> = row.collect();
    row.reverse();
    row
}

/// What stands next to something that has gone, for the focus to go to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Neighbour {
    /// Whether it is still on the page.
    pub stays: bool,
    /// Whether it can be pressed or written into.
    pub is_control: bool,
}

/// Where the focus goes when what had it is gone, among its neighbours as they stood: to what took
/// its place, or else to what stands before it. `None` means the element around them.
///
/// It never goes to another control. Whoever removed one entry and presses Enter once more must
/// not remove the next one.
#[must_use]
pub fn next_home(neighbours: &[Neighbour], gone: usize) -> Option<usize> {
    let after = gone + 1..neighbours.len();
    let place = after
        .chain((0..gone).rev())
        .find(|place| neighbours.get(*place).is_some_and(|child| child.stays))?;
    let is_control = neighbours.get(place).is_none_or(|child| child.is_control);
    (!is_control).then_some(place)
}
