//! What somebody types or chooses from a list: [`Input`], [`Textarea`] and [`Select`].

use crate::icon::Icon;
use crate::markup::{given, words};
use maud::{Output, ToHtml, html, html_lazy};
use std::borrow::Cow;

words! {
    /// What an [`Input`] asks for. The browser brings the right keyboard and picker for it.
    InputKind {
        /// Anything on one line.
        #[default]
        Text "text",
        /// A day, written and sent as `2026-08-12`.
        Date "date",
        /// An email address.
        Email "email",
        /// A number, with decimals if somebody types them.
        Number "number",
        /// A secret. What was typed is never written back into a page.
        Password "password",
        /// Something to look for. The browser shows a control that empties it.
        Search "search",
        /// A time of day, written and sent as `14:30`.
        Time "time",
    }
}

/// One line that somebody types.
///
/// Every field has a label. The hint, or what is wrong, is tied to the field as its description, so a
/// screen reader says it after the name when the field gets the focus. What is wrong says the fact
/// first and then what to do; it takes the place of the hint, with an icon, so that it is not said by
/// red alone.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Icon, Input, InputKind};
/// html! {
///     (Input {
///         label: "Systolic",
///         name: "systolic",
///         kind: InputKind::Number,
///         suffix: "mmHg",
///         value: "245",
///         error: "Enter a value between 70 and 220.",
///         autofocus: true,
///         ..Input::default()
///     })
///     (Input {
///         label: "Search claims",
///         label_hidden: true,
///         name: "search",
///         icon: Some(Icon::Search),
///         placeholder: "Claim number or patient",
///         ..Input::default()
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct Input<'a> {
    /// What it is called, such as `Given name`.
    pub label: &'a str,
    /// Whether only a screen reader says the label, where the icon and the placeholder show everybody
    /// else what the field is for.
    pub label_hidden: bool,
    /// What it is sent as. Its id is made of this too, unless it has one of its own.
    pub name: &'a str,
    /// Its own id.
    pub id: &'a str,
    /// What kind of thing somebody types.
    pub kind: InputKind,
    /// What is in it.
    pub value: &'a str,
    /// What the format looks like, such as `OR-100482`. It is gone as soon as somebody types, so it
    /// never says what the label has to say.
    pub placeholder: &'a str,
    /// A quiet sentence below it.
    pub hint: &'a str,
    /// What is wrong with it. It takes the place of the hint.
    pub error: &'a str,
    /// An icon inside it, before the text.
    pub icon: Option<Icon>,
    /// What stands after it, such as `mmHg`.
    pub suffix: &'a str,
    /// Whether it holds a code, in which every character counts.
    pub mono: bool,
    /// What the browser may fill in, such as `email`, or `off` where nobody types about themselves. With
    /// `options` it is `off` by itself, or the list of the browser would cover the one of the page.
    pub autocomplete: &'a str,
    /// The id of the list of options below it, from which somebody chooses with the arrow keys. The
    /// field is a combobox then, and the browser program moves through the options.
    pub options: &'a str,
    /// Whether the browser program shows only the options with a word that begins with what is typed.
    /// Leave it out where the server does that.
    pub filters: bool,
    /// Whether the letters may also stand apart in an option that leads to a page, so that `fesh` finds
    /// `Fee sheet`. Leave it out where Enter chooses something and does not only open a page.
    pub letters_apart: bool,
    /// The id of a `<datalist>` with what is often typed here. The browser offers it by itself, and anything else can
    /// be typed as well.
    pub list: &'a str,
    /// The id of the form it belongs to, when it does not stand inside that form, such as a day in the top bar.
    pub form: &'a str,
    /// Whether the form cannot be sent without it.
    pub required: bool,
    /// Whether it can only be read.
    pub read_only: bool,
    /// Whether it cannot be used. Say next to it why.
    pub disabled: bool,
    /// Whether the page starts with it: the first field with a mistake, or the first of a dialog.
    pub autofocus: bool,
    /// A class of the page, for its place.
    pub class: &'a str,
}

impl ToHtml for Input<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let id = &*id_of(self.id, self.name, "", self.label);
        let message = Message::new("or-input__message", id, self.hint, self.error);
        let combobox = given(self.options);
        // A browser would refuse 12.50 otherwise, because it counts in whole numbers by itself.
        let step = (self.kind == InputKind::Number).then_some("any");
        output.push(html_lazy! {
            div class={
                "or-input"
                @if !self.error.is_empty() { " or-input--error" }
                @if self.disabled { " or-input--disabled" }
                @if !self.class.is_empty() { " " (self.class) }
            } {
                (Label { class: "or-input__label", field: id, text: self.label, hidden: self.label_hidden })
                span class="or-input__shell" {
                    @if let Some(icon) = self.icon { (icon.drawn(17, "or-input__icon")) }
                    input class={ "or-input__control" @if self.mono { " or-input__control--mono" } }
                        id=(id) name=[given(self.name)] form=[given(self.form)]
                        type=(self.kind.word()) step=[step]
                        value=[given(self.value).filter(|_| self.kind != InputKind::Password)]
                        placeholder=[given(self.placeholder)]
                        autocomplete=[given(self.autocomplete).or(combobox.map(|_| "off"))]
                        role=[combobox.map(|_| "combobox")] aria-controls=[combobox]
                        aria-expanded=[combobox.map(|_| "true")]
                        aria-autocomplete=[combobox.map(|_| "list")]
                        data-filter=[self.filters.then_some(if self.letters_apart { "apart" } else { "" })]
                        list=[given(self.list)]
                        aria-label=[given(self.label).filter(|_| self.label_hidden)]
                        aria-invalid=[given(self.error).map(|_| "true")]
                        aria-describedby=[message.id()]
                        required[self.required] readonly[self.read_only] disabled[self.disabled]
                        autofocus[self.autofocus];
                    @if let Some(suffix) = given(self.suffix) {
                        span class="or-input__suffix" { (suffix) }
                    }
                }
                (message)
            }
        });
    }
}

/// Several lines that somebody types.
///
/// With `max_length` it counts below how much of it is used. The number is part of the description, so
/// it is said when the field gets the focus and not again with every letter. The browser program keeps
/// it up to date while somebody types.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::Textarea;
/// html! {
///     (Textarea {
///         label: "Reason for visit",
///         name: "reason",
///         hint: "One or two sentences.",
///         max_length: Some(140),
///         ..Textarea::default()
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Textarea<'a> {
    /// What it is called.
    pub label: &'a str,
    /// What it is sent as, and its id as with [`Input::name`].
    pub name: &'a str,
    /// Its own id.
    pub id: &'a str,
    /// What is in it.
    pub value: &'a str,
    /// What somebody might write. It is gone as soon as somebody types.
    pub placeholder: &'a str,
    /// A quiet sentence below it.
    pub hint: &'a str,
    /// What is wrong with it. It takes the place of the hint.
    pub error: &'a str,
    /// How many lines high it is, and at least stays when it grows: one to six then.
    pub rows: u32,
    /// How many characters fit in, counted as browsers do: most of them as one, an emoji as two or more.
    pub max_length: Option<usize>,
    /// Whether nothing is counted below it, for a `max_length` that hardly anybody comes near.
    pub uncounted: bool,
    /// Whether it grows with what is typed instead of scrolling. Browsers that cannot do that by
    /// themselves need the browser program for it.
    pub grows: bool,
    /// Whether it holds something in which every character counts.
    pub mono: bool,
    /// Whether Enter sends the form, and Shift and Enter starts a new line, as in a chat. The browser
    /// program does that; without it there is the button.
    pub enter_sends: bool,
    /// Whether the form cannot be sent without it.
    pub required: bool,
    /// Whether it can only be read.
    pub read_only: bool,
    /// Whether it cannot be used. Say next to it why.
    pub disabled: bool,
    /// Whether the page starts with it.
    pub autofocus: bool,
}

impl Default for Textarea<'_> {
    fn default() -> Self {
        Self {
            label: "",
            name: "",
            id: "",
            value: "",
            placeholder: "",
            hint: "",
            error: "",
            rows: 3,
            max_length: None,
            uncounted: false,
            grows: false,
            mono: false,
            enter_sends: false,
            required: false,
            read_only: false,
            disabled: false,
            autofocus: false,
        }
    }
}

impl ToHtml for Textarea<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let id = &*id_of(self.id, self.name, "", self.label);
        let message = Message::new("or-textarea__message", id, self.hint, self.error);
        let counted = self.max_length.filter(|_| !self.uncounted);
        let counter = counted.map(|_| format!("{id}-counter"));
        let described_by = match (message.id(), &counter) {
            (Some(message), Some(counter)) => Some(format!("{message} {counter}")),
            (message, counter) => message.or_else(|| counter.clone()),
        };
        output.push(html_lazy! {
            div class={
                "or-textarea"
                @if !self.error.is_empty() { " or-textarea--error" }
                @if self.disabled { " or-textarea--disabled" }
                @if self.grows { " or-textarea--grow" }
            } {
                (Label { class: "or-textarea__label", field: id, text: self.label, hidden: false })
                span class="or-textarea__shell" {
                    textarea
                        class={ "or-textarea__control" @if self.mono { " or-textarea__control--mono" } }
                        id=(id) name=[given(self.name)] rows=(self.rows)
                        maxlength=[self.max_length] placeholder=[given(self.placeholder)]
                        aria-invalid=[given(self.error).map(|_| "true")]
                        aria-describedby=[&described_by]
                        data-grow[self.grows] data-enter[self.enter_sends]
                        required[self.required] readonly[self.read_only] disabled[self.disabled]
                        autofocus[self.autofocus] {
                        // A browser throws away a line break that comes first, so this one goes and
                        // whatever somebody typed stays.
                        "\n" (self.value)
                    }
                }
                @if described_by.is_some() {
                    div class="or-textarea__footer" {
                        (message)
                        @if let Some(most) = counted {
                            // A line break is one character, whichever two it was stored as.
                            @let used = self.value.replace("\r\n", "\n").encode_utf16().count();
                            p class="or-textarea__counter" id=[&counter] data-counter={ "#" (id) }
                                data-full[used >= most] {
                                (used) " / " (most)
                            }
                        }
                    }
                }
            }
        });
    }
}

/// One of the things that a [`Select`] offers.
#[derive(Clone, Debug, Default)]
pub struct Choice<'a> {
    /// What is sent when it is chosen.
    pub value: Cow<'a, str>,
    /// What somebody reads.
    pub label: Cow<'a, str>,
}

impl<'a> Choice<'a> {
    /// Offers `label` and sends `value` for it.
    pub fn new(value: impl Into<Cow<'a, str>>, label: impl Into<Cow<'a, str>>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
        }
    }
}

/// One of a list that is known. The menu is the one of the browser, because every phone, keyboard and
/// screen reader can handle it.
///
/// A value that is not among the options shows as the first of them, and the first is what the form
/// then sends. So when something was stored that is not on offer any more, put it among the options.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Choice, Select};
/// # struct Provider { id: String, name: &'static str }
/// # let providers = [Provider { id: "p1".into(), name: "Okafor" }];
/// html! {
///     (Select {
///         label: "Provider",
///         name: "provider",
///         value: "p1",
///         options: std::iter::once(Choice::new("", "Everybody"))
///             .chain(providers.iter().map(|one| Choice::new(&one.id, format!("Dr. {}", one.name))))
///             .collect(),
///         ..Select::default()
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Debug, Default)]
pub struct Select<'a> {
    /// What it is called.
    pub label: &'a str,
    /// Whether only a screen reader says the label, for a filter among others.
    pub label_hidden: bool,
    /// What it is sent as, and its id as with [`Input::name`].
    pub name: &'a str,
    /// Its own id.
    pub id: &'a str,
    /// What there is to choose from.
    pub options: Vec<Choice<'a>>,
    /// More to choose from, below `options`: each part of it with its heading. A part with nothing in it is left out.
    pub groups: Vec<(&'a str, Vec<Choice<'a>>)>,
    /// The value of what is chosen.
    pub value: &'a str,
    /// A quiet sentence below it.
    pub hint: &'a str,
    /// What is wrong with it. It takes the place of the hint.
    pub error: &'a str,
    /// The id of the form it belongs to, when it does not stand inside that form, such as a filter in the top bar.
    pub form: &'a str,
    /// Whether something has to be chosen. A first option without a value counts as nothing.
    pub required: bool,
    /// Whether it cannot be used. Say next to it why.
    pub disabled: bool,
    /// Whether the page starts with it.
    pub autofocus: bool,
    /// A class of the page, for its place.
    pub class: &'a str,
}

impl ToHtml for Select<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let id = &*id_of(self.id, self.name, "", self.label);
        let message = Message::new("or-select__hint", id, self.hint, self.error);
        let offered = |options: &[Choice<'_>]| {
            html! {
                @for option in options {
                    option value=(option.value) selected[option.value == self.value] { (option.label) }
                }
            }
        };
        output.push(html_lazy! {
            div class={
                "or-select"
                @if !self.error.is_empty() { " or-select--error" }
                @if self.disabled { " or-select--disabled" }
                @if !self.class.is_empty() { " " (self.class) }
            } {
                (Label { class: "or-select__label", field: id, text: self.label, hidden: self.label_hidden })
                span class="or-select__shell" {
                    select class="or-select__control" id=(id) name=[given(self.name)] form=[given(self.form)]
                        aria-label=[given(self.label).filter(|_| self.label_hidden)]
                        aria-invalid=[given(self.error).map(|_| "true")]
                        aria-describedby=[message.id()]
                        required[self.required] disabled[self.disabled]
                        autofocus[self.autofocus] {
                        (offered(&self.options))
                        @for (heading, options) in &self.groups {
                            @if !options.is_empty() {
                                optgroup label=(heading) { (offered(options)) }
                            }
                        }
                    }
                    (Icon::ChevronDown.drawn(17, "or-select__chevron"))
                }
                (message)
            }
        });
    }
}

/// The id of a control: its own, or one made of what it sends, or else of what it is called. So nobody
/// has to think of one, and no label can stand next to its field without being tied to it.
///
/// What is not a letter, a digit or a hyphen becomes its number. A space would make two ids out of one,
/// a dot would mean something else in a selector, and `<5` and `>5` have to stay apart.
pub(crate) fn id_of<'a>(id: &'a str, name: &str, value: &str, label: &str) -> Cow<'a, str> {
    if !id.is_empty() {
        return Cow::Borrowed(id);
    }
    let sent = [given(name), given(name).and(given(value))];
    let parts = sent
        .into_iter()
        .flatten()
        .chain(given(label).filter(|_| name.is_empty()));
    let mut made = String::new();
    for part in parts {
        if !made.is_empty() {
            made.push('-');
        }
        for character in part.chars() {
            if character.is_ascii_alphanumeric() || character == '-' {
                made.push(character);
            } else {
                made += &format!("_{:x}_", u32::from(character));
            }
        }
    }
    Cow::Owned(made)
}

/// The label of the field with this id, unless it is hidden. The control then has it as its
/// `aria-label`.
pub(crate) struct Label<'a> {
    pub class: &'a str,
    pub field: &'a str,
    pub text: &'a str,
    pub hidden: bool,
}

impl ToHtml for Label<'_> {
    fn append_html_to(&self, output: &mut Output) {
        if self.hidden || self.text.is_empty() {
            return;
        }
        output.push(html_lazy! {
            label class=(self.class) for=(self.field) { (self.text) }
        });
    }
}

/// What stands below a control: what is wrong with it, or its hint as long as nothing is.
pub(crate) struct Message<'a> {
    class: &'a str,
    field: &'a str,
    text: Option<&'a str>,
    wrong: bool,
}

impl<'a> Message<'a> {
    pub(crate) fn new(class: &'a str, field: &'a str, hint: &'a str, error: &'a str) -> Self {
        Self {
            class,
            field,
            text: given(error).or(given(hint)),
            wrong: !error.is_empty(),
        }
    }

    /// Its id, for the `aria-describedby` of the control.
    pub(crate) fn id(&self) -> Option<String> {
        self.text.map(|_| format!("{}-message", self.field))
    }
}

impl ToHtml for Message<'_> {
    fn append_html_to(&self, output: &mut Output) {
        output.push(html_lazy! {
            @if let Some(text) = self.text {
                p class=(self.class) id=[self.id()] {
                    @if self.wrong { (Icon::CircleAlert.drawn(13, &format!("{}-icon", self.class))) }
                    (text)
                }
            }
        });
    }
}
