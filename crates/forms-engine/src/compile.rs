//! Turning a definition into a form that can be run.
//!
//! It happens when a form is published. What a form does to an answer is then settled for as long as
//! there are answers to it.

use crate::{CompileError, Definition, Field, Kind, Mistake, promotion::indexed_as};
use std::collections::{HashMap, HashSet};

/// A form that compiled, and so can be drawn, checked and indexed. It cannot be changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    definition: Definition,
    /// Where each field is: its place on the page, and in its group if it is in one.
    places: HashMap<String, (usize, Option<usize>)>,
    /// The keys in an order in which whatever a condition reads comes first.
    order: Vec<String>,
}

/// A field where it is in the form.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed<'a> {
    /// The field.
    pub field: &'a Field,
    /// The group it is in, if it is in one.
    pub group: Option<&'a Field>,
}

impl Form {
    /// Compiles a definition, or says everything that is wrong with it.
    ///
    /// # Errors
    ///
    /// Every mistake: first those in the fields themselves and then those in their conditions, each in the
    /// order of the page. A circle of conditions is looked for only when there is nothing else, because
    /// following conditions that are wrong finds circles that are not there.
    pub fn compile(definition: Definition) -> Result<Self, Vec<CompileError>> {
        let mut errors = Vec::new();
        let mut places = HashMap::new();
        for (at, field) in definition.fields.iter().enumerate() {
            let children = field.children().iter().enumerate();
            let children = children.map(|(child, field)| (field, Some(child)));
            for (one, child) in std::iter::once((field, None)).chain(children) {
                if places.contains_key(&one.key) {
                    errors.push(one.with(Mistake::DuplicateFieldKey));
                } else {
                    places.insert(one.key.clone(), (at, child));
                }
                let mistakes = mistakes(one, child.map(|_| field));
                errors.extend(mistakes.into_iter().map(|mistake| one.with(mistake)));
            }
        }

        let mut form = Self {
            definition,
            places,
            order: Vec::new(),
        };
        errors.extend(form.fields().flat_map(|placed| {
            let mistakes = form.mistakes_in_conditions(placed);
            mistakes
                .into_iter()
                .map(move |mistake| placed.field.with(mistake))
        }));
        if errors.is_empty() {
            form.order = form.settle().map_err(|circle| vec![circle])?;
            return Ok(form);
        }
        Err(errors)
    }

    /// The definition it was made from.
    #[must_use]
    pub fn definition(&self) -> &Definition {
        &self.definition
    }

    /// Every field in the order of the page, a group before what is in it.
    pub fn fields(&self) -> impl Iterator<Item = Placed<'_>> {
        self.definition.fields.iter().flat_map(|field| {
            let children = field.children().iter();
            let children = children.map(move |child| Placed {
                field: child,
                group: Some(field),
            });
            std::iter::once(Placed { field, group: None }).chain(children)
        })
    }

    /// The field with a key.
    #[must_use]
    pub fn field(&self, key: &str) -> Option<Placed<'_>> {
        let (at, child) = self.places.get(key)?;
        let field = self.definition.fields.get(*at)?;
        match child {
            None => Some(Placed { field, group: None }),
            Some(child) => {
                let child = field.children().get(*child)?;
                Some(Placed {
                    field: child,
                    group: Some(field),
                })
            }
        }
    }

    /// Every field, and before each one whatever its state depends on.
    pub(crate) fn in_order(&self) -> impl Iterator<Item = Placed<'_>> {
        self.order.iter().filter_map(|key| self.field(key))
    }

    /// What is wrong with the conditions of a field: mostly what is left when another one was renamed.
    fn mistakes_in_conditions(&self, placed: Placed<'_>) -> Vec<Mistake> {
        let mut mistakes = Vec::new();
        for rule in &placed.field.conditions {
            if rule.when.has_empty_group() {
                mistakes.push(Mistake::EmptyConditionGroup);
            }
            mistakes.extend(rule.when.reads().into_iter().filter_map(|read| {
                let referenced_key = read.to_owned();
                match self.field(read) {
                    None => Some(Mistake::UnknownConditionField { referenced_key }),
                    Some(other) if !other.field.kind.takes_answer() => {
                        let referenced_type = other.field.kind.name();
                        Some(Mistake::ConditionTargetHasNoAnswer {
                            referenced_key,
                            referenced_type,
                        })
                    }
                    // The lines of a list of medicines are independent of each other. If one could
                    // look at another, their order would mean something.
                    Some(other) if other.group.is_some() && !same(other.group, placed.group) => {
                        Some(Mistake::CrossRepeatReference { referenced_key })
                    }
                    Some(_) => None,
                }
            }));
        }
        mistakes
    }

    /// Puts every field after its group and after what its conditions read.
    ///
    /// "A shows when B is answered, and B shows when A is" has no right answer, so it is refused here,
    /// and working out what is on the page is a walk down a list that cannot hang while somebody waits.
    /// The path is kept in a list and not in calls that call each other: a definition can be as long as
    /// somebody makes it, and the stack cannot.
    fn settle(&self) -> Result<Vec<String>, CompileError> {
        let mut order = Vec::new();
        let mut settled = HashSet::new();
        for start in self.fields() {
            let mut path = vec![(start.field.key.as_str(), needs(start).into_iter())];
            let mut on_path = HashSet::from([start.field.key.as_str()]);
            while let Some((key, waiting)) = path.last_mut() {
                let key = *key;
                if let Some(next) = waiting.find(|next| !settled.contains(next)) {
                    if !on_path.insert(next) {
                        let from = path.iter().skip_while(|(on, _)| *on != next);
                        let cycle = from.map(|(on, _)| (*on).to_owned());
                        let cycle = cycle.chain([next.to_owned()]).collect();
                        let mistake = Mistake::ConditionCycle { cycle };
                        return Err(CompileError {
                            field_key: next.to_owned(),
                            mistake,
                        });
                    }
                    path.push((
                        next,
                        self.field(next).map_or_else(Vec::new, needs).into_iter(),
                    ));
                } else {
                    path.pop();
                    on_path.remove(key);
                    if settled.insert(key) {
                        order.push(key.to_owned());
                    }
                }
            }
        }
        Ok(order)
    }
}

/// The keys a field waits for: its group's, and those its conditions read.
fn needs(placed: Placed<'_>) -> Vec<&str> {
    let group = placed.group.map(|group| group.key.as_str());
    let reads = placed
        .field
        .conditions
        .iter()
        .flat_map(|rule| rule.when.reads());
    group.into_iter().chain(reads).collect()
}

fn same(one: Option<&Field>, other: Option<&Field>) -> bool {
    one.map(|field| &field.key) == other.map(|field| &field.key)
}

/// Whether a key can be the name of an answer, the `linkId` of a FHIR item and a value in an index
/// without any of the three having to escape it.
fn is_key(key: &str) -> bool {
    key.len() <= 64
        && key.starts_with(|first: char| first.is_ascii_alphabetic())
        && key
            .chars()
            .all(|one| one.is_ascii_alphanumeric() || one == '_')
}

/// What is wrong with a field by itself.
fn mistakes(field: &Field, group: Option<&Field>) -> Vec<Mistake> {
    let mut mistakes = Vec::new();
    if !is_key(&field.key) {
        mistakes.push(Mistake::InvalidFieldKey);
    }
    match &field.kind {
        Kind::SingleSelect { options } | Kind::MultiSelect { options, .. } => {
            if options.is_empty() {
                mistakes.push(Mistake::EmptyOptionList);
            }
            let mut seen = HashSet::new();
            let again = options.iter().filter(|option| !seen.insert(&option.value));
            mistakes.extend(again.map(|option| Mistake::DuplicateOptionValue {
                option_value: option.value.clone(),
            }));
        }
        Kind::CodedValue { system, .. } if system.trim().is_empty() => {
            mistakes.push(Mistake::MissingCodeSystem);
        }
        Kind::Scale { min, max, .. } if min >= max => mistakes.push(Mistake::InvalidScaleRange),
        Kind::RepeatingGroup { fields, .. } => {
            mistakes.extend(group.map(|group| Mistake::NestedRepeatingGroup {
                group_key: group.key.clone(),
            }));
            if fields.is_empty() {
                mistakes.push(Mistake::EmptyRepeatingGroup);
            }
        }
        _ => {}
    }
    let list_of_lists = group.is_some() && matches!(field.kind, Kind::MultiSelect { .. });
    let has_place = indexed_as(&field.kind).is_some() && !list_of_lists;
    if field.promote.is_on() && field.kind.takes_answer() && !has_place {
        mistakes.push(Mistake::UnpromotableField {
            field_type: field.kind.name(),
        });
    }
    mistakes
}

impl Field {
    fn with(&self, mistake: Mistake) -> CompileError {
        CompileError {
            field_key: self.key.clone(),
            mistake,
        }
    }
}
