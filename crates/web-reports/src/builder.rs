//! The builder: the kinds of field that can be added, the form as it is arranged, and the properties of one field.
//!
//! While a field is open, every button of the builder belongs to the form with its properties. So whatever somebody presses
//! next, what they have typed goes with it.

use maud::{Html, html};
use openrunic_app_core::{Form, Mistakes, PostForm, address, field, name};
use openrunic_forms_engine::Choice;
use openrunic_i18n::{Language, say};
use openrunic_schema::Instant;
use openrunic_ui::{
    Button, ButtonVariant, Card, Checkbox, Icon, Input, Press, Size, Symbol, Tag, Textarea,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::condition::{self, Shows};
use crate::fields::{self, Field, KINDS, SYSTEMS, Section, slug, unused};
use crate::forms::{Beside, FORMS, Open, Shown, kept, refused};

/// The id of the list of sentences that the field "Show when" suggests.
const SENTENCES: &str = "sentences";

/// What the builder sends: what somebody has typed about the field that is open, and what they have pressed.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Draft {
    /// When the version was last changed, as the page had it.
    pub seen: Option<Instant>,
    /// The kind of field to add.
    kind: String,
    /// The field on the canvas to open next, by its key.
    next: String,
    pub step: Step,
    label: String,
    help_text: String,
    required: bool,
    graphable: bool,
    /// The choices of a list, one on each line.
    choices: String,
    /// The address of the system that a code is from.
    system: String,
    show_when: String,
}

/// What happens to the field that is open, or to the form once that field is saved.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Step {
    #[default]
    Save,
    Up,
    Down,
    Remove,
    /// To the question whether it is to be published.
    Publish,
}

/// What a change has made of a definition.
#[derive(Debug)]
pub(crate) struct Edited {
    pub definition: Map<String, Value>,
    /// The field that is open afterwards, by its key.
    pub field: String,
}

impl Draft {
    /// The properties of a field as they are.
    fn of(t: Language, field: Field<'_>, all: &[Value]) -> Self {
        let choices = field.choices().into_iter().map(|choice| choice.label);
        let choices: Vec<String> = choices.collect();
        Self {
            label: field.label().to_owned(),
            help_text: field.help().to_owned(),
            required: field.is_required(),
            graphable: field.is_graphable(),
            choices: choices.join("\n"),
            system: field.system().to_owned(),
            show_when: match Shows::of(t, field, all) {
                Shows::When(sentence) => sentence,
                Shows::Always | Shows::Otherwise => String::new(),
            },
            ..Self::default()
        }
    }

    /// Whether nothing was asked for but to go on, so that there is nothing to say when nothing was typed either.
    pub(crate) fn only_goes_on(&self) -> bool {
        !self.next.is_empty() || self.step == Step::Publish
    }

    /// The definition with what somebody wants changed, or what is wrong with that. `open` is the key of the field that is
    /// open, or nothing.
    pub(crate) fn apply(
        &self,
        t: Language,
        definition: &Map<String, Value>,
        open: &str,
    ) -> Result<Edited, Mistakes> {
        let mut all = fields::of(definition).to_vec();
        let mut field = open.to_owned();
        let kinds = KINDS.iter().filter(|kind| kind.hint.is_some());
        let mut added = kinds.filter(|kind| kind.word == self.kind);
        let added = added.next();
        if added.is_none() || !open.is_empty() {
            let place = fields::place(&all, open);
            let place = place.ok_or_else(|| refused(say!(t, "admin.forms.fieldGone")))?;
            if self.step == Step::Remove {
                all.remove(place);
                field.clear();
            } else {
                let saved = self.saved(t, &all, open)?;
                if let Some(old) = all.get_mut(place) {
                    *old = Value::Object(saved);
                }
            }
        }
        match self.step {
            Step::Up => fields::shift(&mut all, open, true),
            Step::Down => fields::shift(&mut all, open, false),
            Step::Save | Step::Remove | Step::Publish => {}
        }
        if let Some(kind) = added {
            field = fields::add(t, &mut all, kind);
        } else if !self.next.is_empty() {
            field.clone_from(&self.next);
        }
        let mut definition = definition.clone();
        definition.insert("fields".to_owned(), Value::Array(all));
        Ok(Edited { definition, field })
    }

    /// The field that is open with what was typed about it. What the page did not ask about stays as it was.
    fn saved(
        &self,
        t: Language,
        all: &[Value],
        open: &str,
    ) -> Result<Map<String, Value>, Mistakes> {
        let Some(field) = fields::find(all, open) else {
            return Err(refused(say!(t, "admin.forms.fieldGone")));
        };
        let mut mistakes = Mistakes::default();
        let mut new = field.0.as_object().cloned().unwrap_or_default();
        let label = self.label.trim();
        if label.is_empty() {
            mistakes.at(name!(self.label), say!(t, "admin.forms.validation.label"));
        }
        set(&mut new, "label", Some(label.into()));
        let help = self.help_text.trim();
        set(
            &mut new,
            "helpText",
            (!help.is_empty()).then(|| help.into()),
        );
        if field.takes_answer() {
            set(
                &mut new,
                "required",
                self.required.then_some(Value::Bool(true)),
            );
        }
        if field.can_be_graphed() {
            let promote = new.get("promote").and_then(Value::as_object);
            let mut promote = promote.cloned().unwrap_or_default();
            set(
                &mut promote,
                "graphable",
                self.graphable.then_some(Value::Bool(true)),
            );
            let is_indexed = !promote.is_empty();
            set(
                &mut new,
                "promote",
                is_indexed.then_some(Value::Object(promote)),
            );
        }
        if field.is_list() {
            match self.listed(t, field) {
                Ok(choices) => set(&mut new, "options", Some(json!(choices))),
                Err(mistake) => mistakes.at(name!(self.choices), mistake),
            }
        }
        if field.is_coded() && !self.system.is_empty() {
            set(&mut new, "system", Some(self.system.as_str().into()));
        }
        let typed = self.show_when.trim();
        match Shows::of(t, field, all) {
            // The page has said that it cannot show the rule, and there was no field for it.
            Shows::Otherwise => {}
            // A name that two questions have is taken for the first of them. So a sentence nobody touched is not read again.
            Shows::When(sentence) if sentence == typed => {}
            _ if typed.is_empty() => set(&mut new, "conditions", None),
            _ => match condition::rule(t, typed, open, all) {
                Some(rule) => set(&mut new, "conditions", Some(json!([rule]))),
                None => mistakes.at(
                    name!(self.show_when),
                    say!(t, "admin.forms.validation.showWhen"),
                ),
            },
        }
        if mistakes.is_empty() {
            Ok(new)
        } else {
            Err(mistakes)
        }
    }

    /// The choices of a list. One that was there keeps the value that answers have, and one with new words is a new one,
    /// because an answer that was given to the old words must not say something else from now on.
    fn listed(&self, t: Language, field: Field<'_>) -> Result<Vec<Choice>, &'static str> {
        let old = field.choices();
        let mut choices: Vec<Choice> = Vec::new();
        let lines = self.choices.lines().map(str::trim);
        for label in lines.filter(|line| !line.is_empty()) {
            if choices.iter().any(|choice| choice.label == label) {
                return Err(say!(t, "admin.forms.validation.sameChoice"));
            }
            let known = old.iter().find(|choice| choice.label == label);
            let value = known.map_or_else(
                || {
                    let base = Some(slug(label)).filter(|slug| !slug.is_empty());
                    let base = base.unwrap_or_else(|| "option".to_owned());
                    unused(&base, |value| {
                        let mut all = old.iter().chain(&choices);
                        all.any(|choice| choice.value == value)
                    })
                },
                |choice| choice.value.clone(),
            );
            choices.push(Choice {
                value,
                label: label.to_owned(),
            });
        }
        if choices.is_empty() {
            return Err(say!(t, "admin.forms.validation.choices"));
        }
        Ok(choices)
    }
}

/// Writes a member of a field, or takes it away when there is nothing to say.
fn set(field: &mut Map<String, Value>, member: &str, value: Option<Value>) {
    match value {
        Some(value) => {
            field.insert(member.to_owned(), value);
        }
        None => {
            field.remove(member);
        }
    }
}

/// The names of the two forms that change something, and the beginnings of the ids in them.
const CATALOGUE: &str = "add";
const PROPERTIES: &str = "field";

/// The name of the form that something came from, by the field that was open there.
pub(crate) fn form_name(field: &str) -> &'static str {
    if field.is_empty() {
        CATALOGUE
    } else {
        PROPERTIES
    }
}

/// The form that a button outside of the properties belongs to, so that what was typed there goes with it: the properties,
/// while there are some that can be saved.
///
/// Not when somebody else has changed the form in between. Then only "Save field" writes over that, and whoever opens
/// another field leaves it as it is.
pub(crate) fn carried(
    open: &Open,
    shown: &Shown,
    beside: &Beside<'_, '_>,
    may_write: bool,
) -> Option<&'static str> {
    let all = fields::of(&open.version.definition);
    let is_there = fields::find(all, &shown.field).is_some();
    let can_be_saved = may_write && open.takes_changes() && shown.preview.is_none();
    (is_there && can_be_saved && !beside.is_overtaken).then_some(PROPERTIES)
}

/// The three panes.
pub(crate) fn panes(
    t: Language,
    open: &Open,
    shown: &Shown,
    beside: &Beside<'_, '_>,
    may_write: bool,
) -> Html {
    let is_locked = !(may_write && open.takes_changes());
    let carried = carried(open, shown, beside, may_write);
    let all = fields::of(&open.version.definition);
    let sent_by = |name: &str| beside.sent.filter(|sent| sent.id == name);
    let blank = Draft::default();
    let blank = Form::new(&blank).named(CATALOGUE);
    let field = fields::find(all, &shown.field);
    let there = field.map(|field| Draft::of(t, field, all));
    let saved = there.as_ref().filter(|_| beside.is_overtaken);
    let there = there
        .as_ref()
        .map(|there| Form::new(there).named(PROPERTIES));
    html! {
        div class="or-builder" {
            (catalogue(t, open, sent_by(CATALOGUE).unwrap_or(&blank), is_locked, carried))
            (canvas(t, open, shown, all, carried))
            (Card {
                class: "or-builder__pane",
                title: say!(t, "admin.forms.properties.title"),
                body: match field.zip(sent_by(PROPERTIES).or(there.as_ref())) {
                    Some((field, form)) => properties(t, open, field, form, saved, is_locked),
                    None => html! {
                        // What came back is about a field that is gone. There is nothing to type it into any more, and
                        // what is wrong with it still has to be said.
                        @if let Some(sent) = sent_by(PROPERTIES) { (sent.summary(t)) }
                        p class="or-body" { (say!(t, "admin.forms.properties.empty")) }
                    },
                },
                ..Card::default()
            })
        }
    }
}

/// Where the builder sends what it changes: the page it is on.
fn here(open: &Open, field: &str) -> String {
    let here = Shown {
        field: field.to_owned(),
        ..open.address()
    };
    address(FORMS, &here)
}

/// Says which version of the version somebody has read. It is the one this page shows, also when it shows something that
/// came back: whoever sends that once more has seen that somebody else was here.
fn seen(open: &Open, form: &Form<'_, Draft>) -> Html {
    let name = field!(form.seen).name;
    html! { input type="hidden" name=(name) value=(open.version.updated_at) data-version; }
}

fn catalogue(
    t: Language,
    open: &Open,
    form: &Form<'_, Draft>,
    is_locked: bool,
    carried: Option<&str>,
) -> Html {
    let kinds = KINDS.iter();
    let kinds = kinds.filter_map(|kind| Some((kind, kind.hint?)));
    let items = html! {
        (seen(open, form))
        ul class="or-catalog" {
            @for (kind, hint) in kinds {
                li {
                    button type="submit" class="or-catalog__item" id={ "add-" (kind.word) } name="kind"
                        value=(kind.word) form=[carried] disabled[is_locked] {
                        span class="or-catalog__icon" aria-hidden="true" {
                            (Symbol { size: 16, ..Symbol::new(kind.icon) })
                        }
                        span class="or-catalog__text" {
                            span class="or-body" {
                                (say!(t, "admin.forms.addField", label = t.text(kind.name)))
                            }
                            // Without the space a screen reader makes one word of both.
                            " "
                            span class="or-caption" { (t.text(hint)) }
                        }
                    }
                }
            }
        }
    };
    html! {
        (Card {
            class: "or-builder__pane",
            title: say!(t, "admin.forms.fieldTypes.title"),
            body: html! {
                p class="or-small" { (say!(t, "admin.forms.fieldTypes.hint")) }
                (PostForm::new(t, form, &here(open, ""), items))
            },
            ..Card::default()
        })
    }
}

/// The form as it is arranged. Whatever stands in it can be chosen, and then its properties are open beside it.
fn canvas(t: Language, open: &Open, shown: &Shown, all: &[Value], carried: Option<&str>) -> Html {
    let sections = fields::sections(all);
    html! {
        (Card {
            class: "or-builder__pane or-builder__canvas",
            title: say!(t, "admin.forms.canvas.title"),
            body: html! {
                @if sections.is_empty() {
                    p class="or-body" { (say!(t, "admin.forms.canvas.empty")) }
                }
                form method="get" action=(FORMS) class="or-builder__sections" {
                    (kept(&open.address()))
                    @for section in &sections { (drawn(t, shown, section, all, carried)) }
                }
            },
            ..Card::default()
        })
    }
}

fn drawn(
    t: Language,
    shown: &Shown,
    section: &Section<'_>,
    all: &[Value],
    carried: Option<&str>,
) -> Html {
    // Alone it only asks for the page with that field.
    let name = if carried.is_some() { "next" } else { "field" };
    let pressed = |field: Field<'_>| {
        if field.key() == shown.field {
            "true"
        } else {
            "false"
        }
    };
    html! {
        section class="or-canvas__section" {
            @if let Some(heading) = section.heading {
                h3 class="or-overline" {
                    button type="submit" class="or-canvas__heading" id={ "canvas-" (heading.key()) } name=(name)
                        value=(heading.key()) form=[carried] aria-pressed=(pressed(heading)) { (heading.label()) }
                }
            }
            ul class="or-canvas__fields" {
                @for field in &section.fields {
                    li {
                        button type="submit" class="or-canvas__field" id={ "canvas-" (field.key()) } name=(name)
                            value=(field.key()) form=[carried] aria-pressed=(pressed(*field)) {
                            span class="or-body" { (field.label()) } " "
                            span class="or-cell-chips" {
                                (Tag { label: &field.kind_in_words(t), ..Tag::default() })
                                @if field.is_required() {
                                    " " (Tag { label: say!(t, "admin.forms.chip.required"), ..Tag::default() })
                                }
                                @if field.is_graphable() {
                                    " " (Tag { label: say!(t, "admin.forms.chip.graphable"), ..Tag::default() })
                                }
                            }
                            (shown_when(t, *field, all))
                            @if !field.children().is_empty() {
                                " "
                                span class="or-caption" { (contents(t, *field)) }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// When a field is shown, below its name, unless it always is.
pub(crate) fn shown_when(t: Language, field: Field<'_>, all: &[Value]) -> Html {
    let words = match Shows::of(t, field, all) {
        Shows::Always => return Html::default(),
        Shows::When(sentence) => sentence,
        Shows::Otherwise => say!(t, "admin.forms.otherRule").to_owned(),
    };
    html! { " " span class="or-caption" { (words) } }
}

/// What is asked in each repetition of a group.
fn contents(t: Language, group: Field<'_>) -> String {
    let labels: Vec<_> = group
        .children()
        .iter()
        .map(|child| Field(child).label())
        .collect();
    say!(t, "admin.forms.groupOf", fields = labels.join(", "))
}

fn properties(
    t: Language,
    open: &Open,
    field: Field<'_>,
    form: &Form<'_, Draft>,
    saved: Option<&Draft>,
    is_locked: bool,
) -> Html {
    let all = fields::of(&open.version.definition);
    let place = fields::place(all, field.key());
    let shows = Shows::of(t, field, all);
    let sentences = condition::sentences(t, field.key(), all);
    let systems = SYSTEMS.map(|(system, name)| (system.to_owned(), t.text(name)));
    let step = |value| Press::SubmitAs {
        name: "step",
        value,
    };
    let button = |label, value, id, icon, disabled| Button {
        label,
        id,
        icon: Some(icon),
        variant: ButtonVariant::Ghost,
        size: Size::Small,
        press: step(value),
        disabled,
        ..Button::default()
    };
    let body = html! {
        (seen(open, form))
        @if let Some(saved) = saved { (differing(t, field, form.values, saved)) }
        // Whoever cannot change it sees what it is made of, and can type into none of it.
        fieldset class="or-builder__properties" disabled[is_locked] {
            (Input {
                required: true,
                ..field!(form.label).input(say!(t, "admin.forms.properties.label"))
            })
            (Input {
                hint: say!(t, "admin.forms.properties.helpTextHint"),
                ..field!(form.help_text).input(say!(t, "admin.forms.properties.helpText"))
            })
            @if field.is_list() {
                (Textarea {
                    hint: say!(t, "admin.forms.properties.choicesHint"),
                    ..field!(form.choices).textarea(say!(t, "admin.forms.properties.choices"))
                })
            }
            @if field.is_coded() {
                (field!(form.system).select(say!(t, "admin.forms.properties.system"), systems))
            }
            @if field.takes_answer() {
                (field!(form.required).checkbox(say!(t, "admin.forms.properties.required")))
            }
            @if field.can_be_graphed() {
                (Checkbox {
                    hint: say!(t, "admin.forms.properties.graphableHint"),
                    ..field!(form.graphable).checkbox(say!(t, "admin.forms.properties.graphable"))
                })
            }
            @if shows == Shows::Otherwise {
                p class="or-small" { (say!(t, "admin.forms.otherRule")) }
            } @else {
                (Input {
                    hint: say!(t, "admin.forms.properties.showWhenHint"),
                    list: SENTENCES,
                    autocomplete: "off",
                    ..field!(form.show_when).input(say!(t, "admin.forms.properties.showWhen"))
                })
                datalist id=(SENTENCES) { @for sentence in &sentences { option value=(sentence) {} } }
            }
            div class="or-cell-chips" {
                // Each has an id, or the focus would be gone after a press: the page that comes back is about a newer form.
                (Button {
                    label: say!(t, "admin.forms.properties.save"),
                    id: "field-save",
                    size: Size::Small,
                    press: step("save"),
                    ..Button::default()
                })
                (button(say!(t, "admin.forms.properties.up"), "up", "field-up", Icon::ArrowUp, place == Some(0)))
                (button(
                    say!(t, "admin.forms.properties.down"),
                    "down",
                    "field-down",
                    Icon::ArrowDown,
                    place.is_some_and(|place| place + 1 == all.len()),
                ))
                (button(say!(t, "admin.forms.properties.remove"), "remove", "field-remove", Icon::Trash2, false))
            }
        }
    };
    html! { (PostForm::new(t, form, &here(open, field.key()), body)) }
}

/// What is saved about a field by now, wherever that is not what somebody has typed. Whoever writes over what somebody else
/// has saved has read it.
fn differing(t: Language, field: Field<'_>, typed: &Draft, saved: &Draft) -> Html {
    let is = |is: bool| {
        let words = if is {
            say!(t, "admin.forms.answer.yes")
        } else {
            say!(t, "admin.forms.answer.no")
        };
        words.to_owned()
    };
    let system = |of: &Draft| {
        let known = SYSTEMS.iter().find(|(system, _)| *system == of.system);
        known.map_or_else(|| of.system.clone(), |(_, name)| t.text(*name).to_owned())
    };
    let each = |of: &Draft| {
        [
            (say!(t, "admin.forms.properties.label"), of.label.clone()),
            (
                say!(t, "admin.forms.properties.helpText"),
                of.help_text.clone(),
            ),
            (
                say!(t, "admin.forms.properties.choices"),
                of.choices.replace("\r\n", "\n"),
            ),
            (say!(t, "admin.forms.properties.system"), system(of)),
            (
                say!(t, "admin.forms.properties.required"),
                is(of.required && field.takes_answer()),
            ),
            (
                say!(t, "admin.forms.properties.graphable"),
                is(of.graphable && field.can_be_graphed()),
            ),
            (
                say!(t, "admin.forms.properties.showWhen"),
                of.show_when.clone(),
            ),
        ]
    };
    let both = each(saved).into_iter().zip(each(typed));
    let other = both.filter(|((_, saved), (_, typed))| saved.trim() != typed.trim());
    let other: Vec<_> = other.map(|(saved, _)| saved).collect();
    html! {
        @if !other.is_empty() {
            div class="or-builder__saved" {
                p class="or-small" { (say!(t, "admin.forms.savedNow")) }
                dl {
                    @for (label, words) in &other {
                        dt class="or-small" { (label) }
                        dd class="or-body" {
                            @if words.is_empty() { (say!(t, "admin.forms.nothing")) } @else { (words) }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: Language = Language::En;

    fn definition() -> Map<String, Value> {
        let definition = json!({
            "kept": "whatever else is in it",
            "fields": [
                { "key": "smoker", "type": "boolean", "label": "Do you smoke?", "required": true },
                {
                    "key": "help",
                    "type": "singleSelect",
                    "label": "What would help",
                    "options": [
                        { "value": "a", "label": "Chewing gum" },
                        { "value": "b", "label": "A walk" },
                    ],
                    "promote": { "reportable": true, "graphable": true },
                    "layout": { "columnSpan": 6 },
                },
            ],
        });
        definition.as_object().unwrap().clone()
    }

    fn typed(field: &str) -> Draft {
        let definition = definition();
        let all = fields::of(&definition);
        Draft::of(EN, fields::find(all, field).unwrap(), all)
    }

    fn help(draft: &Draft) -> Value {
        let edited = draft.apply(EN, &definition(), "help").unwrap();
        edited.definition["fields"][1].clone()
    }

    #[test]
    fn a_field_that_is_saved_as_it_was_does_not_change() {
        for field in ["smoker", "help"] {
            let edited = typed(field).apply(EN, &definition(), field).unwrap();
            assert_eq!(edited.definition, definition());
            assert_eq!(edited.field, field);
        }
    }

    #[test]
    fn what_the_page_does_not_ask_about_stays() {
        let draft = Draft {
            label: " What helps ".to_owned(),
            help_text: "More than one is fine.".to_owned(),
            required: true,
            graphable: false,
            ..typed("help")
        };
        let field = help(&draft);
        assert_eq!(field["label"], "What helps");
        assert_eq!(field["helpText"], "More than one is fine.");
        assert_eq!(field["required"], true);
        assert_eq!(field["promote"], json!({ "reportable": true }));
        assert_eq!(field["layout"], json!({ "columnSpan": 6 }));
    }

    #[test]
    fn a_choice_that_was_there_keeps_its_value_and_new_words_are_a_new_choice() {
        let draft = Draft {
            choices: "A walk\n\n  Nicotine patches\nA\n?\n!".to_owned(),
            ..typed("help")
        };
        let choices = [
            ("b", "A walk"),
            ("nicotine-patches", "Nicotine patches"),
            ("a-2", "A"),
            ("option", "?"),
            ("option-2", "!"),
        ];
        let choices = choices.map(|(value, label)| json!({ "value": value, "label": label }));
        assert_eq!(help(&draft)["options"], json!(choices));
    }

    #[test]
    fn whatever_nobody_can_answer_is_refused_at_its_field() {
        let refused = |draft: Draft, name: &str| {
            let mistakes = draft.apply(EN, &definition(), "help").unwrap_err();
            mistakes.of(name).unwrap().to_owned()
        };
        let there = || typed("help");
        for (draft, name, why) in [
            (
                Draft {
                    label: "  ".to_owned(),
                    ..there()
                },
                "label",
                "Give the field a label.",
            ),
            (
                Draft {
                    choices: " \n ".to_owned(),
                    ..there()
                },
                "choices",
                "Give at least one choice.",
            ),
            (
                Draft {
                    choices: "A walk\nA walk".to_owned(),
                    ..there()
                },
                "choices",
                "Two choices are the same. Remove one of them.",
            ),
            (
                Draft {
                    show_when: "If they smoke".to_owned(),
                    ..there()
                },
                "showWhen",
                "Write it as in the example, with a question of this form and one of its answers.",
            ),
        ] {
            assert_eq!(refused(draft, name), why);
        }
    }

    #[test]
    fn a_sentence_becomes_a_rule_and_an_empty_one_takes_it_away() {
        let draft = Draft {
            show_when: "Show when Do you smoke? is Yes".to_owned(),
            ..typed("help")
        };
        let edited = draft.apply(EN, &definition(), "help").unwrap();
        let rule = json!([{
            "effect": "show",
            "when": { "kind": "compare", "field": "smoker", "operator": "equals", "value": true },
        }]);
        assert_eq!(edited.definition["fields"][1]["conditions"], rule);
        let draft = Draft {
            show_when: String::new(),
            ..draft
        };
        let edited = draft.apply(EN, &edited.definition, "help").unwrap();
        assert_eq!(edited.definition, definition());
    }

    #[test]
    fn a_rule_without_a_sentence_outlives_a_change() {
        let mut definition = definition();
        let rule = json!([{
            "effect": "require",
            "when": { "kind": "compare", "field": "smoker", "operator": "equals", "value": true },
        }]);
        definition["fields"][1]["conditions"] = rule.clone();
        let draft = Draft {
            label: "What helps".to_owned(),
            ..typed("help")
        };
        let edited = draft.apply(EN, &definition, "help").unwrap();
        assert_eq!(edited.definition["fields"][1]["conditions"], rule);
        assert_eq!(edited.definition["fields"][1]["label"], "What helps");
    }

    #[test]
    fn nothing_is_changed_in_a_field_that_is_gone_and_no_kind_is_added_that_is_not_offered() {
        assert!(typed("help").apply(EN, &definition(), "gone").is_err());
        let draft = Draft {
            kind: "staticText".to_owned(),
            ..Draft::default()
        };
        assert!(draft.apply(EN, &definition(), "").is_err());
    }
}
