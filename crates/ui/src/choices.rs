//! What somebody ticks: [`Checkbox`], [`Radio`] and [`Switch`].

use crate::fields::{Label, Message, id_of};
use crate::icon::Icon;
use crate::markup::given;
use maud::{Output, ToHtml, html_lazy};

/// Something that is so or is not, independent of everything around it: a consent, a row of a table, one
/// of several that all may be ticked.
///
/// A box that is not ticked sends nothing. Put boxes that belong together into a `fieldset` whose
/// `legend` says what they are about, and give them the same name.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::Checkbox;
/// html! {
///     (Checkbox {
///         label: "Cardiology",
///         hint: "Referred 12 Aug 2026.",
///         name: "teams",
///         value: "cardiology",
///         checked: true,
///         ..Checkbox::default()
///     })
///     (Checkbox {
///         label: "Select claim CLM-2041",
///         label_hidden: true,
///         name: "claim",
///         value: "2041",
///         ..Checkbox::default()
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct Checkbox<'a> {
    /// What is so when it is ticked.
    pub label: &'a str,
    /// Whether only a screen reader says the label, in a table whose row and column say it to everybody
    /// else. Say all of it: "Select claim CLM-2041", because "Select" ninety times helps nobody.
    pub label_hidden: bool,
    /// A quiet sentence below the label.
    pub hint: &'a str,
    /// What is wrong with it. It takes the place of the hint.
    pub error: &'a str,
    /// What it is sent as.
    pub name: &'a str,
    /// What is sent when it is ticked. Without one the browser sends `on`.
    pub value: &'a str,
    /// Its own id. Without one it is made of name and value.
    pub id: &'a str,
    /// Whether it is ticked.
    pub checked: bool,
    /// Whether the form cannot be sent without it.
    pub required: bool,
    /// Whether it cannot be used. Say next to it why.
    pub disabled: bool,
    /// Whether the page starts with it.
    pub autofocus: bool,
}

impl ToHtml for Checkbox<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let id = &*id_of(self.id, self.name, self.value, self.label);
        let message = Message::new("or-checkbox__hint", id, self.hint, self.error);
        output.push(html_lazy! {
            div class={
                "or-checkbox"
                @if !self.error.is_empty() { " or-checkbox--error" }
                @if self.disabled { " or-checkbox--disabled" }
            } {
                input class="or-checkbox__input" type="checkbox"
                    id=(id) name=[given(self.name)] value=[given(self.value)]
                    aria-label=[given(self.label).filter(|_| self.label_hidden)]
                    aria-invalid=[given(self.error).map(|_| "true")]
                    aria-describedby=[message.id()]
                    checked[self.checked] required[self.required] disabled[self.disabled]
                    autofocus[self.autofocus];
                span class="or-checkbox__box" aria-hidden="true" {
                    (Icon::Check.drawn(13, "or-checkbox__check"))
                }
                (Label { class: "or-checkbox__label", field: id, text: self.label, hidden: self.label_hidden })
                (message)
            }
        });
    }
}

/// One of two to five things that exclude each other. For more of them use a
/// [`Select`](crate::Select).
///
/// Give those that belong together the same name and put them into a `fieldset` whose `legend` asks the
/// question. The arrow keys then move between them, which the browser does by itself.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::Radio;
/// html! {
///     fieldset {
///         legend { "Units" }
///         (Radio { label: "Metric (mmol/L)", name: "units", value: "metric", checked: true, ..Radio::default() })
///         (Radio { label: "US (mg/dL)", name: "units", value: "us", ..Radio::default() })
///     }
/// }
/// # ;
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct Radio<'a> {
    /// What is chosen with it.
    pub label: &'a str,
    /// A quiet sentence below the label.
    pub hint: &'a str,
    /// What the group is sent as.
    pub name: &'a str,
    /// What is sent when this one is chosen.
    pub value: &'a str,
    /// Its own id. Without one it is made of name and value.
    pub id: &'a str,
    /// Whether it is chosen.
    pub checked: bool,
    /// Whether one of the group has to be chosen. One of them saying so is enough.
    pub required: bool,
    /// Whether it cannot be chosen. Say next to it why.
    pub disabled: bool,
    /// Whether the page starts with it.
    pub autofocus: bool,
}

impl ToHtml for Radio<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let id = &*id_of(self.id, self.name, self.value, self.label);
        let message = Message::new("or-radio__hint", id, self.hint, "");
        output.push(html_lazy! {
            div .or-radio .or-radio--disabled[self.disabled] {
                input class="or-radio__input" type="radio"
                    id=(id) name=[given(self.name)] value=[given(self.value)]
                    aria-describedby=[message.id()]
                    checked[self.checked] required[self.required] disabled[self.disabled]
                    autofocus[self.autofocus];
                span class="or-radio__box" aria-hidden="true" { span class="or-radio__dot" {} }
                (Label { class: "or-radio__label", field: id, text: self.label, hidden: false })
                (message)
            }
        });
    }
}

/// Something that is on or off, with its state to the right of its label.
///
/// It is a check box to the form it stands in, and a switch to a screen reader. In a form with
/// `data-live` it counts as soon as somebody flips it; in any other when the form is sent, so that form
/// needs a button.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::Switch;
/// html! {
///     (Switch { label: "Delayed only", name: "delayed", value: "yes", checked: true, ..Switch::default() })
/// }
/// # ;
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct Switch<'a> {
    /// What is on or off.
    pub label: &'a str,
    /// A quiet sentence below the label.
    pub hint: &'a str,
    /// What it is sent as.
    pub name: &'a str,
    /// What is sent when it is on. Without one the browser sends `on`.
    pub value: &'a str,
    /// Its own id. Without one it is made of name and value.
    pub id: &'a str,
    /// The part it plays in something that the browser program runs: `switch` for reading aloud. It
    /// has no name then, because no form sends it.
    pub part: &'a str,
    /// Whether it is on.
    pub checked: bool,
    /// Whether it cannot be used. Say next to it why.
    pub disabled: bool,
}

impl ToHtml for Switch<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let id = &*id_of(self.id, self.name, self.value, self.label);
        let message = Message::new("or-switch__hint", id, self.hint, "");
        output.push(html_lazy! {
            div .or-switch .or-switch--disabled[self.disabled] {
                div class="or-switch__text" {
                    (Label { class: "or-switch__label", field: id, text: self.label, hidden: false })
                    (message)
                }
                input class="or-switch__control" type="checkbox" role="switch"
                    id=(id) name=[given(self.name)] value=[given(self.value)]
                    data-part=[given(self.part)] aria-describedby=[message.id()]
                    checked[self.checked] disabled[self.disabled];
            }
        });
    }
}
