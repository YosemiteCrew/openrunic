//! What a selector asks for: whether there is such a thing, how the selector would be written in
//! its plainest form, and how much it weighs against another.

use super::language::Language;
use super::values::{is_block_element_modifier, is_kebab, not_kebab};
use super::words::{Kind, Word, written};
use raffia::Spanned;
use raffia::ast::{
    AttributeSelectorValue, CombinatorKind, ComplexSelector, ComplexSelectorChild,
    CompoundSelector, InterpolableIdent, Nth, NthIndex, PseudoClassSelector,
    PseudoClassSelectorArgKind, PseudoElementSelector, PseudoElementSelectorArgKind, SelectorList,
    SimpleSelector, TypeSelector,
};
use raffia::pos::Span;

/// How much a selector weighs: its ids, then its classes, attributes and states, then its elements.
pub type Weight = [usize; 3];

/// One selector of a rule, together with the rules around it.
#[derive(Clone, Default)]
pub struct Selector {
    pub start: usize,
    /// In a form that is the same for two selectors that ask for the same.
    pub text: String,
    pub weight: Weight,
    /// What it asks of the element itself, without the states the element may be in.
    pub element: String,
    /// Whether it says with `&` where the rule around it comes in.
    has_parent: bool,
}

impl Selector {
    /// What `&` stands for in a rule with these selectors.
    pub fn of_the_rule(selectors: Vec<Self>) -> Self {
        let mut selectors = selectors;
        if selectors.len() == 1 {
            return selectors.swap_remove(0);
        }
        Self {
            text: format!(":is({})", sorted(&selectors)),
            weight: heaviest(&selectors),
            ..Self::default()
        }
    }

    /// What `&` stands for in `@scope`: the element that this at-rule is about. It weighs nothing.
    pub fn of_the_scope() -> Self {
        Self {
            text: ":scope".to_owned(),
            ..Self::default()
        }
    }
}

/// The selectors of a list, each of them once, in an order that says nothing.
pub fn sorted(selectors: &[Selector]) -> String {
    let mut texts: Vec<_> = selectors
        .iter()
        .map(|selector| selector.text.as_str())
        .collect();
    texts.sort_unstable();
    texts.dedup();
    texts.join(",")
}

fn heaviest(selectors: &[Selector]) -> Weight {
    selectors
        .iter()
        .map(|selector| selector.weight)
        .max()
        .unwrap_or_default()
}

fn plus(one: Weight, other: Weight) -> Weight {
    let ([ids, states, elements], [more_ids, more_states, more_elements]) = (one, other);
    [
        ids + more_ids,
        states + more_states,
        elements + more_elements,
    ]
}

fn literal<'a>(name: &'a InterpolableIdent<'_>) -> &'a str {
    match name {
        InterpolableIdent::Literal(name) => name.raw,
        _ => "",
    }
}

/// Reads the selectors of one rule.
pub struct Reader<'r> {
    pub language: &'r Language,
    pub words: &'r [Word<'r>],
    /// The rule around it.
    pub parent: Option<&'r Selector>,
    /// What is wrong, by the name of the rule, and where.
    pub found: Vec<(usize, &'static str, String)>,
}

/// One part of a selector: an element, a class, a state. The number says where it goes among the
/// others when they are sorted.
struct Part {
    order: usize,
    text: String,
    weight: Weight,
}

impl Reader<'_> {
    /// Reads every selector, each together with the rule around it.
    pub fn list(&mut self, list: &SelectorList<'_>) -> Vec<Selector> {
        let mut selectors = Vec::new();
        for selector in &list.selectors {
            let mut own = self.selector(selector);
            if let Some(parent) = self.parent.filter(|_| !own.has_parent) {
                // Without an `&` it is about something inside.
                let is_joined = own.text.starts_with(['>', '+', '~', '|']);
                let space = if is_joined { "" } else { " " };
                own.text = format!("{}{space}{}", parent.text, own.text);
                own.weight = plus(own.weight, parent.weight);
            }
            selectors.push(own);
        }
        selectors
    }

    fn selector(&mut self, selector: &ComplexSelector<'_>) -> Selector {
        let mut whole = Selector {
            start: selector.span.start,
            ..Selector::default()
        };
        for child in &selector.children {
            match child {
                ComplexSelectorChild::Combinator(combinator) => {
                    whole.text.push_str(match combinator.kind {
                        CombinatorKind::Descendant => " ",
                        CombinatorKind::Child => ">",
                        CombinatorKind::NextSibling => "+",
                        CombinatorKind::LaterSibling => "~",
                        CombinatorKind::Column => "||",
                    });
                }
                ComplexSelectorChild::CompoundSelector(element) => {
                    self.element(element, &mut whole);
                }
            }
        }
        whole
    }

    /// Adds what is asked of one element.
    fn element(&mut self, element: &CompoundSelector<'_>, whole: &mut Selector) {
        const STATE: usize = 6;
        whole.element.clear();
        // The states after a pseudo-element are about that one.
        let is_pseudo =
            |part: &SimpleSelector<'_>| matches!(part, SimpleSelector::PseudoElement(_));
        for group in element.children.split_inclusive(is_pseudo) {
            let mut parts = Vec::new();
            for part in group {
                parts.push(match part {
                    SimpleSelector::Nesting(nesting) => {
                        whole.has_parent = true;
                        let mut parent = self.parent(nesting.span.start);
                        if let Some(tag) = &nesting.suffix {
                            // `&__title` is a class in other languages. Here it is an element.
                            self.tag(literal(tag), nesting.span.start);
                            parent.text.push_str(literal(tag));
                        }
                        parent
                    }
                    SimpleSelector::PseudoClass(state) => Part {
                        order: STATE,
                        ..self.state(state, element, whole)
                    },
                    other => self.part(other),
                });
            }
            parts.sort_by(|one, other| (one.order, &one.text).cmp(&(other.order, &other.text)));
            for part in parts {
                whole.weight = plus(whole.weight, part.weight);
                whole.text.push_str(&part.text);
                if part.order != STATE {
                    let parent = self
                        .parent
                        .filter(|_| part.text.contains('&') || part.order == 2);
                    whole
                        .element
                        .push_str(parent.map_or(&part.text, |parent| &parent.element));
                }
            }
        }
    }

    fn parent(&mut self, start: usize) -> Part {
        if self.parent.is_none() {
            let why = "`&` stands for the rule around it, and there is none".to_owned();
            self.found
                .push((start, "nesting-selector-no-missing-scoping-root", why));
        }
        Part {
            order: 2,
            text: self
                .parent
                .map_or("&".to_owned(), |parent| parent.text.clone()),
            weight: self.parent.map_or([0; 3], |parent| parent.weight),
        }
    }

    fn part(&mut self, part: &SimpleSelector<'_>) -> Part {
        let span = part.span();
        let (order, weight) = match part {
            SimpleSelector::Class(class) => {
                self.class(literal(&class.name), span.start);
                (4, [0, 1, 0])
            }
            SimpleSelector::Id(id) => {
                self.id(literal(&id.name), span.start);
                (3, [1, 0, 0])
            }
            SimpleSelector::Type(TypeSelector::TagName(tag)) => {
                self.tag(literal(&tag.name.name), span.start);
                (1, [0, 0, 1])
            }
            SimpleSelector::Attribute(attribute) => {
                if matches!(attribute.value, Some(AttributeSelectorValue::Ident(_))) {
                    let why = "put quotes around the value of an attribute".to_owned();
                    self.found
                        .push((span.start, "selector-attribute-quotes", why));
                }
                (5, [0, 1, 0])
            }
            SimpleSelector::PseudoElement(pseudo) => {
                self.pseudo_element(pseudo);
                (7, [0, 0, 1])
            }
            _ => (0, [0, 0, 0]),
        };
        Part {
            order,
            text: written(self.between(span)),
            weight,
        }
    }

    /// The words from here to there.
    fn between(&self, span: &Span) -> &[Word<'_>] {
        let first = self.words.partition_point(|word| word.start < span.start);
        let end = self.words.partition_point(|word| word.start < span.end);
        self.words.get(first..end).unwrap_or_default()
    }

    fn class(&mut self, name: &str, start: usize) {
        if !is_block_element_modifier(name) {
            let why = "is not written `block__element--modifier`, in small letters with hyphens";
            let why = format!("the class `.{name}` {why}");
            self.found.push((start, "selector-class-pattern", why));
        }
    }

    fn id(&mut self, name: &str, start: usize) {
        if !is_kebab(name) {
            self.found
                .push((start, "selector-id-pattern", not_kebab("id", name)));
        }
    }

    fn tag(&mut self, name: &str, start: usize) {
        let lists = ["<html-element>", "<svg-element>", "<mathml-element>"];
        // A custom element has a hyphen in its name, and no capital.
        let is_custom = name.contains('-')
            && name.starts_with(|sign: char| sign.is_ascii_lowercase())
            && name == name.to_lowercase();
        if !is_custom && !lists.iter().any(|list| self.language.lists(list, name)) {
            let why = format!("there is no element `{name}`");
            self.found.push((start, "selector-type-no-unknown", why));
        }
    }

    fn pseudo_element(&mut self, pseudo: &PseudoElementSelector<'_>) {
        let name = literal(&pseudo.name).to_lowercase();
        let start = pseudo.span.start;
        if self.language.lists("<outdated-pseudo>", &name) {
            let why = format!("`::{name}` no longer needs its prefix");
            self.found.push((start, "selector-no-vendor-prefix", why));
        } else if !name.starts_with('-') && !self.language.lists("<pseudo-element>", &name) {
            let why = format!("there is no pseudo-element `::{name}`");
            self.found
                .push((start, "selector-pseudo-element-no-unknown", why));
        }
        let inside = pseudo.arg.as_ref().map(|argument| &argument.kind);
        if let Some(PseudoElementSelectorArgKind::CompoundSelector(element)) = inside {
            self.element(element, &mut Selector::default());
        }
    }

    /// Reads a state, and whatever selectors it has in brackets.
    fn state(
        &mut self,
        state: &PseudoClassSelector<'_>,
        element: &CompoundSelector<'_>,
        whole: &mut Selector,
    ) -> Part {
        let name = literal(&state.name).to_lowercase();
        self.state_name(&name, state.span.start, element);

        let mut inner = Vec::new();
        let mut is_list = true;
        match state.arg.as_ref().map(|argument| &argument.kind) {
            Some(PseudoClassSelectorArgKind::SelectorList(list)) => {
                inner.extend(
                    list.selectors
                        .iter()
                        .map(|selector| self.selector(selector)),
                );
            }
            Some(PseudoClassSelectorArgKind::RelativeSelectorList(list)) => {
                for selector in &list.selectors {
                    let mut one = self.selector(&selector.complex_selector);
                    let combinator = selector.combinator.as_ref();
                    let sign = combinator.map(|combinator| written(self.between(&combinator.span)));
                    one.text.insert_str(0, &sign.unwrap_or_default());
                    inner.push(one);
                }
            }
            Some(PseudoClassSelectorArgKind::CompoundSelector(element)) => {
                let mut one = Selector::default();
                self.element(element, &mut one);
                inner.push(one);
            }
            Some(PseudoClassSelectorArgKind::CompoundSelectorList(list)) => {
                for element in &list.selectors {
                    let mut one = Selector::default();
                    self.element(element, &mut one);
                    inner.push(one);
                }
            }
            Some(PseudoClassSelectorArgKind::Nth(nth)) => {
                is_list = false;
                self.nth(nth, &name, state.span.start);
                let list = nth
                    .matcher
                    .as_ref()
                    .and_then(|matcher| matcher.selector.as_ref());
                let list = list
                    .map(|list| list.selectors.as_slice())
                    .unwrap_or_default();
                inner.extend(list.iter().map(|selector| self.selector(selector)));
            }
            Some(PseudoClassSelectorArgKind::TokenSeq(words)) => {
                self.names_in(&words.span);
                is_list = false;
            }
            _ => is_list = false,
        }
        whole.has_parent |= inner.iter().any(|selector| selector.has_parent);

        let own = match name.as_str() {
            "has" | "is" | "matches" | "not" | "where" => [0, 0, 0],
            // One colon was enough before there were two.
            _ if LEGACY.contains(&name.as_str()) => [0, 0, 1],
            _ => [0, 1, 0],
        };
        let weight = match name.as_str() {
            "where" => own,
            _ => plus(own, heaviest(&inner)),
        };
        let text = match is_list {
            true => format!(":{name}({})", sorted(&inner)),
            false => written(self.between(&state.span)).to_lowercase(),
        };
        Part {
            order: 0,
            text,
            weight,
        }
    }

    fn state_name(&mut self, name: &str, start: usize, element: &CompoundSelector<'_>) {
        // The parts of a scroll bar have states of their own, and those come after the part.
        let before = |part: &&SimpleSelector<'_>| part.span().start < start;
        let is_scroll_bar = element
            .children
            .iter()
            .filter(before)
            .any(|part| match part {
                SimpleSelector::PseudoElement(pseudo) => {
                    let name = literal(&pseudo.name).to_lowercase();
                    self.language.lists("<scrollbar-pseudo-element>", &name)
                }
                SimpleSelector::Nesting(_) => self
                    .parent
                    .is_some_and(|parent| parent.element.contains("::-webkit-")),
                _ => false,
            });
        let is_known = name.starts_with('-')
            || self.language.lists("<pseudo-class>", name)
            // What a stylesheet for one component uses to name a class of another.
            || ["global", "local"].contains(&name)
            || is_scroll_bar && self.language.lists("<scrollbar-pseudo-class>", name);
        let (rule, why) = if LEGACY.contains(&name) {
            (
                "selector-pseudo-element-colon-notation",
                format!("write `::{name}` for `:{name}`"),
            )
        } else if self.language.lists("<outdated-pseudo>", name) {
            (
                "selector-no-vendor-prefix",
                format!("`:{name}` no longer needs its prefix"),
            )
        } else if !is_known {
            (
                "selector-pseudo-class-no-unknown",
                format!("there is no pseudo-class `:{name}`"),
            )
        } else {
            return;
        };
        self.found.push((start, rule, why));
    }

    /// The classes and ids in a part that the library leaves unread.
    fn names_in(&mut self, span: &Span) {
        let words = self.between(span);
        let after_a_dot = words.windows(2).filter_map(|pair| match pair {
            [dot, name] if dot.text == "." && !name.is_apart => {
                Some((name.text.to_owned(), dot.start))
            }
            _ => None,
        });
        let ids = words.iter().filter(|word| word.kind == Kind::Hash);
        let ids: Vec<_> = ids
            .map(|id| (id.text.trim_start_matches('#').to_owned(), id.start))
            .collect();
        for (class, start) in after_a_dot.collect::<Vec<_>>() {
            self.class(&class, start);
        }
        for (id, start) in ids {
            self.id(&id, start);
        }
    }

    /// The first element is number one, so nothing is ever number zero.
    fn nth(&mut self, nth: &Nth<'_>, name: &str, start: usize) {
        let is_never = match &nth.index {
            NthIndex::Integer(number) => number.value == 0.0,
            NthIndex::AnPlusB(formula) => formula.a == 0 && formula.b == 0,
            _ => false,
        };
        if is_never {
            let why = format!("`:{name}` never matches here, because it counts from one");
            self.found.push((start, "selector-anb-no-unmatchable", why));
        }
    }
}

/// The pseudo-elements that could once be written with a single colon.
const LEGACY: &[&str] = &["after", "before", "first-letter", "first-line"];
