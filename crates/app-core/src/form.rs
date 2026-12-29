//! Forms: what somebody typed, what is wrong with it, and how both get back onto the page.

use std::borrow::Cow;
use std::fmt::Display;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use maud::{Html, Output, ToHtml, html};
use openrunic_i18n::{Language, say};
use openrunic_schema::Issue;
use openrunic_ui::{Card, Checkbox, Choice, Input, Radio, Select, Switch, Textarea};
use serde::Serialize;
use serde_json::Value;

use crate::address::text;
use crate::draw;
use crate::draw::Again;
use crate::failure::{Failure, FailureKind};
use crate::kept::{KEPT, READER, SIGNED_IN_AS, WANTED};
use crate::page::Answer;
use crate::sent::{EVERY, LEFT};
use crate::visit::Visit;

/// What is wrong with a form.
///
/// A page finds its own ([`Mistakes::at`]), in the words of the reader. What the API refuses becomes
/// one too: `Mistakes::from(failure)` keeps what it said about each field, and what it said as a whole.
#[derive(Clone, Debug, Default)]
pub struct Mistakes {
    pub(crate) found: Vec<Issue>,
    pub(crate) failure: Option<Box<Failure>>,
}

/// Of a form that nobody has sent yet.
static NONE: Mistakes = Mistakes {
    found: Vec::new(),
    failure: None,
};

impl Mistakes {
    /// Something is wrong with a field: `mistakes.at(name!(self.birth_date), say!(t, "..."))`.
    pub fn at(&mut self, name: impl Into<String>, message: impl Into<String>) {
        self.found.push(Issue {
            path: name.into(),
            message: message.into(),
        });
    }

    /// Takes over what is wrong with one row of a list:
    /// `mistakes.within(name!(self.lines), row, line.check(t))`.
    pub fn within(&mut self, list: impl Into<String>, row: usize, mistakes: Self) {
        let list = list.into();
        let at = |issue: Issue| Issue {
            path: format!("{list}.{row}.{}", issue.path),
            message: issue.message,
        };
        self.found.extend(mistakes.found.into_iter().map(at));
        self.failure = self.failure.take().or(mistakes.failure);
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.found.is_empty() && self.failure.is_none()
    }

    /// Whether something is wrong with a field, and not with all of it. A question that was confirmed closes
    /// then, because the field is behind it.
    #[must_use]
    pub fn are_in_fields(&self) -> bool {
        self.found.iter().any(|issue| !issue.path.is_empty())
    }

    /// What is wrong with the field of this name.
    #[must_use]
    pub fn of(&self, name: &str) -> Option<&str> {
        let issue = self.found.iter().find(|issue| issue.path == name)?;
        Some(&issue.message)
    }

    /// What the API said about all of it, when it refused or did not answer. The words of the form for it are for the
    /// staff, and a page for others can look here and say it in its own.
    #[must_use]
    pub fn failure(&self) -> Option<&Failure> {
        self.failure.as_deref()
    }
}

impl From<Failure> for Mistakes {
    fn from(mut failure: Failure) -> Self {
        Self {
            found: std::mem::take(&mut failure.issues),
            failure: Some(Box::new(failure)),
        }
    }
}

/// A form as a page draws it: what is typed into it, and what is wrong with that.
///
/// A new one is `Form::new(&draft)`. After somebody has sent it, it is
/// [`Change::form`](crate::Change::form). One function draws both, so what comes back with a mistake is
/// the same form, with everything still in it.
///
/// Its fields come from [`field!`](crate::field), which also writes down which of them were drawn. The
/// summary above the form can then lead to each of them, and nothing gets lost: a mistake that no
/// field shows stands in the summary by itself.
#[derive(Debug)]
pub struct Form<'a, V> {
    /// What is typed.
    pub values: &'a V,
    pub(crate) mistakes: &'a Mistakes,
    /// The names of the fields that somebody has left, while they are filling it in for the first time. Once they
    /// have sent it there are none, because then every field says what is wrong with it.
    left: Option<&'a [String]>,
    /// Whether somebody is typing into it. The cursor is where they are then, and stays there.
    is_typed_into: bool,
    /// What the names of its fields begin with. Rows of a list have one: `lines.0.`
    prefix: String,
    /// What their ids have there. It is the same, unless the row is [known as](Form::known_as) something else.
    known_as: String,
    /// What their ids begin with. It is also the id of the form, for a button that stands outside of it.
    pub id: &'a str,
    drawn: Shared,
}

/// It is a lock and not a cell because a page may ask the API for something while it holds a form.
type Shared = Arc<Mutex<Drawn>>;

/// What is on the page already.
#[derive(Debug, Default)]
struct Drawn {
    /// The fields in the order of the page: what each is sent as, its id, and its label.
    fields: Vec<(String, String, String)>,
    /// Whether the mistakes are summed up somewhere.
    is_summed_up: bool,
}

fn lock(drawn: &Shared) -> MutexGuard<'_, Drawn> {
    drawn.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<'a, V> Form<'a, V> {
    /// A form that nobody has sent yet.
    #[must_use]
    pub fn new(values: &'a V) -> Self {
        Self {
            left: Some(&[]),
            ..Self::sent(values, &NONE)
        }
    }

    /// A form that somebody has sent, with what a page has made of it.
    ///
    /// [`Change::form`](crate::Change::form) is the same for what came as it came. This is for a page that
    /// changes some of it before it draws it again, such as one with a button that ticks every row.
    #[must_use]
    pub fn sent(values: &'a V, mistakes: &'a Mistakes) -> Self {
        Self {
            values,
            mistakes,
            left: None,
            is_typed_into: false,
            prefix: String::new(),
            known_as: String::new(),
            id: "form",
            drawn: Shared::default(),
        }
    }

    /// The same form while somebody is still filling it in.
    pub(crate) fn so_far(self, left: &'a [String]) -> Self {
        let was_sent = left.iter().any(|name| name == EVERY);
        Self {
            left: (!was_sent).then_some(left),
            is_typed_into: true,
            ..self
        }
    }

    /// The same form with an id of its own. Its fields begin with it: `register-name-given`. A page with
    /// one form needs none, one with two needs one for the second, and a list with a form in every row
    /// one for each: `letter-7`.
    #[must_use]
    pub fn named(self, id: &'a str) -> Self {
        Self { id, ..self }
    }

    /// The same row of a list with ids that say what it is about, and not at which place it stands:
    /// `composer-7-priority` instead of `composer-lines-0-priority`. Its fields are sent by their place all the same.
    ///
    /// The program in the browser finds a field again by its id. With this, what somebody chooses while an answer is on
    /// its way stays with the order or the visit it was chosen for, also when a row above it is gone by then. A list that
    /// can lose a row needs it, and an id for the element around each row.
    #[must_use]
    pub fn known_as(self, what: impl Display) -> Self {
        Self {
            known_as: format!("{what}."),
            ..self
        }
    }

    /// One of its fields by its name. [`field!`](crate::field) is the way to one that is a field of a
    /// struct. This is for a name that is only known when the program runs, such as a question of a form
    /// that the practice has made.
    pub fn field<T>(&self, name: &str, value: &'a T) -> Field<'a, T> {
        let id = format!("{}{name}", self.known_as).replace('.', "-");
        let name = format!("{}{name}", self.prefix);
        let counts = self.left.is_none_or(|left| left.contains(&name));
        Field {
            id: format!("{}-{id}", self.id),
            mistake: self.mistakes.of(&name).filter(|_| counts),
            name,
            value,
            chosen: OnceLock::new(),
            drawn: Arc::clone(&self.drawn),
        }
    }

    /// The rows of a list, each a form of its own. [`rows!`](crate::rows) writes this call.
    #[doc(hidden)]
    pub fn rows<Row>(&self, name: &str, rows: &'a [Row]) -> impl Iterator<Item = Form<'a, Row>> {
        let list = format!("{}{name}", self.prefix);
        let known_as = format!("{}{name}", self.known_as);
        rows.iter().enumerate().map(move |(row, values)| Form {
            values,
            mistakes: self.mistakes,
            left: self.left,
            is_typed_into: self.is_typed_into,
            prefix: format!("{list}.{row}."),
            known_as: format!("{known_as}.{row}."),
            id: self.id,
            drawn: Arc::clone(&self.drawn),
        })
    }

    /// Draws what was looked for with this form, whether it came or not.
    ///
    /// It is [`Visit::part`] for a search. "Try again" sends this form once more, because what somebody typed is
    /// nowhere else: the address of the page does not have it.
    ///
    /// # Errors
    ///
    /// As [`Visit::part`].
    pub fn part<T>(
        &self,
        visit: &Visit,
        subject: &str,
        answer: Answer<T>,
        draw: impl FnOnce(T) -> Html,
    ) -> Answer<Html> {
        draw::part(visit.t, subject, answer, draw, Some(&Again::Send(self.id)))
    }

    /// What is wrong with it: a heading, and a link to each field with a mistake.
    ///
    /// [`PostForm`] puts it above the form. Only where a dialog covers that, the page puts it into the
    /// dialog, after everything else in the form. There is none before somebody has sent it, and none for a form with
    /// a single field, where the cursor is next to what is wrong already.
    #[must_use]
    pub fn summary(&self, t: Language) -> Html {
        lock(&self.drawn).is_summed_up = true;
        self.sum_up(t, say!(t, "common.form.mistakes"))
    }

    /// The only field there is, when it says everything that is wrong.
    fn only_mistake(&self) -> Option<String> {
        let drawn = lock(&self.drawn);
        let [(name, id, _)] = drawn.fields.as_slice() else {
            return None;
        };
        let mut found = self.mistakes.found.iter();
        (self.mistakes.are_in_fields() && found.all(|issue| issue.path == *name))
            .then(|| id.clone())
    }

    fn sum_up(&self, t: Language, heading: &str) -> Html {
        if self.mistakes.is_empty() || self.left.is_some() || self.only_mistake().is_some() {
            return Html::default();
        }
        let drawn = lock(&self.drawn);
        let links = drawn.fields.iter().filter_map(|(name, id, label)| {
            let mistake = self.mistakes.of(name)?;
            Some((format!("#{id}"), label, mistake))
        });
        // Nobody knows the name of a field that is not there, so only what is wrong with it is said.
        let is_shown = |issue: &&Issue| drawn.fields.iter().any(|(name, ..)| *name == issue.path);
        let others = self.mistakes.found.iter().filter(|issue| !is_shown(issue));
        // Whatever the API said about a field stands there, and then nothing is wrong with the whole.
        let refused = self
            .mistakes
            .failure
            .as_ref()
            .filter(|_| self.mistakes.found.is_empty());
        let (title, text) = match refused {
            Some(failure) => refusal(t, failure),
            None => (heading, String::new()),
        };
        html! {
            (Card {
                class: "or-mistakes",
                body: html! {
                    // The page starts with it, so that all of it is seen and read out.
                    div class="or-mistakes__body" role="alert" id={ (self.id) "-mistakes" } tabindex="-1"
                        autofocus[!self.is_typed_into] {
                        h2 class="or-h3 or-mistakes__title" { (title) }
                        @if !text.is_empty() { p class="or-body" { (text) } }
                        @if let Some(failure) = refused { (draw::request(t, failure)) }
                        @if !self.mistakes.found.is_empty() {
                            ul class="or-mistakes__list" {
                                @for (address, label, mistake) in links {
                                    li { a href=(address) { (label) } ": " (mistake) }
                                }
                                @for issue in others { li { (issue.message) } }
                            }
                        }
                    }
                },
                ..Card::default()
            })
        }
    }
}

/// Why a change was refused as a whole, or that nobody can tell what became of it.
fn refusal(t: Language, failure: &Failure) -> (&'static str, String) {
    match failure.kind {
        // The API has the change or it does not have it. Nothing may be claimed here.
        FailureKind::Unreachable | FailureKind::Broken | FailureKind::Unreadable => (
            say!(t, "common.unanswered.title"),
            say!(t, "common.unanswered.message").to_owned(),
        ),
        // It is not the screen that is gone, and only the API knows what it is: "No such patient."
        FailureKind::NotFound if !failure.detail.is_empty() => (
            say!(t, "common.error.notFound.title"),
            failure.detail.clone(),
        ),
        _ => failure.explained(t, say!(t, "downtime.failed.thisScreen")),
    }
}

/// One field of a form: what it is sent as, what is in it, and what is wrong with it.
///
/// `input`, `select` and the others give the component of the design system with all of that filled in, and
/// the rest is added with `..`:
///
/// ```
/// # use maud::html;
/// use openrunic_app_core::{Form, field};
/// use openrunic_ui::{Input, InputKind};
///
/// #[derive(Default)]
/// struct Draft { birth_date: String }
///
/// let draft = Draft::default();
/// let form = Form::new(&draft);
/// let drawn = html! {
///     (Input { kind: InputKind::Date, required: true, ..field!(form.birth_date).input("Date of birth") })
/// };
/// assert!(drawn.into_string().contains(r#"name="birthDate""#));
/// ```
#[derive(Debug)]
pub struct Field<'a, T> {
    /// What it is sent as: `name.given`.
    pub name: String,
    /// What a label, a hint or a link leads to.
    pub id: String,
    /// What is in it.
    pub value: &'a T,
    /// What is wrong with it.
    pub mistake: Option<&'a str>,
    /// What is in it as a text, for the list that it is chosen from.
    chosen: OnceLock<String>,
    drawn: Shared,
}

/// What the browser sends for a value: the word that the API has for it.
fn word(value: &impl Serialize) -> String {
    let value = serde_json::to_value(value).unwrap_or_default();
    text(&value).unwrap_or_default()
}

impl<T: Serialize> Field<'_, T> {
    /// A list to choose one from: the values, each with the words for it.
    ///
    /// ```
    /// use openrunic_app_core::{Form, field};
    /// use serde::Serialize;
    ///
    /// #[derive(Serialize)]
    /// #[serde(rename_all = "UPPERCASE")]
    /// enum Priority { Routine, Urgent }
    ///
    /// struct Draft { priority: Option<Priority> }
    ///
    /// let draft = Draft { priority: Some(Priority::Urgent) };
    /// let form = Form::new(&draft);
    /// let words = [
    ///     (None, "Not decided"),
    ///     (Some(Priority::Routine), "Routine"),
    ///     (Some(Priority::Urgent), "Urgent"),
    /// ];
    /// let priority = field!(form.priority);
    /// let drawn = maud::html! { (priority.select("Priority", words)) }.into_string();
    /// assert!(drawn.contains(r#"<option value="URGENT" selected>Urgent</option>"#));
    /// ```
    pub fn select<'a, Words: Into<Cow<'a, str>>>(
        &'a self,
        label: &'a str,
        options: impl IntoIterator<Item = (T, Words)>,
    ) -> Select<'a> {
        self.draw(label);
        let options = options.into_iter();
        Select {
            label,
            name: &self.name,
            id: &self.id,
            value: self.chosen.get_or_init(|| word(self.value)),
            options: options
                .map(|(value, words)| Choice::new(word(&value), words))
                .collect(),
            error: self.mistake.unwrap_or_default(),
            ..Select::default()
        }
    }

    /// Something that is sent along and that nobody sees: which record this is, or what was searched for. Of a list it is
    /// every entry.
    #[must_use]
    pub fn hidden(&self) -> Html {
        let value = serde_json::to_value(self.value).unwrap_or_default();
        let words = match &value {
            Value::Array(entries) => entries.iter().filter_map(text).collect(),
            one => vec![text(one).unwrap_or_default()],
        };
        html! { @for word in words { input type="hidden" name=(self.name) value=(word); } }
    }

    /// As [`hidden`](Self::hidden), for the state in which the page has seen a record: when it was changed last, or what
    /// a field said before. When the form was saved and the same page comes back, what somebody has typed since it was
    /// sent stays in it although the state is another one. Which record it is belongs into `hidden`.
    #[must_use]
    pub fn version(&self) -> Html {
        let value = serde_json::to_value(self.value).unwrap_or_default();
        let word = text(&value).unwrap_or_default();
        html! { input type="hidden" name=(self.name) value=(word) data-version; }
    }
}

impl<T> Field<'_, T> {
    /// Writes down that it stands on the page under this label, so that the list of what is wrong leads to it.
    ///
    /// The functions that give a component do this. It is for a control that the design system does not have, which has
    /// the `id` and the `name` of the field.
    pub fn draw(&self, label: &str) {
        let field = (self.name.clone(), self.id.clone(), label.to_owned());
        lock(&self.drawn).fields.push(field);
    }
}

impl Field<'_, String> {
    /// A line to type into.
    pub fn input<'a>(&'a self, label: &'a str) -> Input<'a> {
        self.draw(label);
        Input {
            label,
            name: &self.name,
            id: &self.id,
            value: self.value,
            error: self.mistake.unwrap_or_default(),
            ..Input::default()
        }
    }

    /// Several lines to type into.
    pub fn textarea<'a>(&'a self, label: &'a str) -> Textarea<'a> {
        self.draw(label);
        Textarea {
            label,
            name: &self.name,
            id: &self.id,
            value: self.value,
            error: self.mistake.unwrap_or_default(),
            ..Textarea::default()
        }
    }

    /// One of several that exclude each other. They stand in a [`Field::group`].
    pub fn radio<'a>(&'a self, label: &'a str, value: &'a str) -> Radio<'a> {
        Radio {
            label,
            name: &self.name,
            value,
            checked: self.value == value,
            ..Radio::default()
        }
    }
}

impl Field<'_, bool> {
    /// Something that is so or is not.
    pub fn checkbox<'a>(&'a self, label: &'a str) -> Checkbox<'a> {
        self.draw(label);
        Checkbox {
            label,
            name: &self.name,
            id: &self.id,
            value: "true",
            checked: *self.value,
            error: self.mistake.unwrap_or_default(),
            ..Checkbox::default()
        }
    }

    /// The same as a switch, for something that is on or off.
    pub fn switch<'a>(&'a self, label: &'a str) -> Switch<'a> {
        self.draw(label);
        Switch {
            label,
            name: &self.name,
            id: &self.id,
            value: "true",
            checked: *self.value,
            ..Switch::default()
        }
    }
}

impl<T: Serialize> Field<'_, Vec<T>> {
    /// One of several that may all be ticked. They stand in a [`Field::group`].
    pub fn option<'a>(&'a self, label: &'a str, value: &'a str) -> Checkbox<'a> {
        Checkbox {
            label,
            name: &self.name,
            value,
            checked: self.value.iter().any(|chosen| word(chosen) == value),
            ..Checkbox::default()
        }
    }
}

impl<T> Field<'_, T> {
    /// The controls that answer one question together, with the question above them and what is wrong with the
    /// answer below.
    #[must_use]
    pub fn group(&self, question: &str, controls: Html) -> Html {
        self.draw(question);
        let mistake = self.mistake.map(|_| format!("{}-message", self.id));
        html! {
            fieldset class="or-group" id=(self.id) aria-describedby=[&mistake]
                aria-invalid=[self.mistake.map(|_| "true")] tabindex=[self.mistake.map(|_| "-1")] {
                legend class="or-group__question" { (question) }
                (controls)
                @if let Some(mistake) = self.mistake {
                    p class="or-group__mistake" id={ (self.id) "-message" } { (mistake) }
                }
            }
        }
    }
}

/// A form that changes something. There is no other way to write one: a test reads the sources of every
/// page and refuses a `form` with `method="post"` that somebody wrote by hand.
///
/// ```
/// # use maud::html;
/// use openrunic_app_core::{Form, PostForm, field};
/// use openrunic_i18n::Language;
/// use openrunic_ui::Button;
///
/// #[derive(Default)]
/// struct Draft { reason: String }
///
/// fn cancel(t: Language, form: &Form<Draft>) -> maud::Html {
///     html! {
///         (PostForm::new(t, form, "/schedule/cancel", html! {
///             (field!(form.reason).input("Reason"))
///             (Button { label: "Cancel the visit", ..Button::default() })
///         }))
///     }
/// }
/// # let drawn = cancel(Language::En, &Form::new(&Draft::default())).into_string();
/// # assert!(drawn.contains(r#"action="/schedule/cancel""#));
/// ```
///
/// The mistakes stand above it, and the page starts with them. A form with a single field has no such list, and the
/// cursor is in the field.
pub struct PostForm<'a, V> {
    /// The language of the summary.
    pub t: Language,
    /// The form.
    pub form: &'a Form<'a, V>,
    /// Where it goes. Take the address of the page it is on: when somebody loads the answer again, the page
    /// is there.
    pub action: &'a str,
    /// Its fields and its buttons.
    pub body: Html,
    /// Its name for a screen reader, where a page has several.
    pub label: &'a str,
    /// What stands above the mistakes, or `""` for what it is everywhere.
    pub heading: &'a str,
    /// Where the program in the browser asks while somebody types, or `""` to not ask. The answer to
    /// that is [`Change::ask`](crate::Change::ask) with
    /// [`Change::form_so_far`](crate::Change::form_so_far), and nothing is recorded there. It does not ask while a
    /// dialog in the form has the [summary](Form::summary), nor after the API has refused what was sent.
    pub live: &'a str,
    /// Whether the program in the browser sends it to its own address while somebody types, and once more whenever
    /// that has not worked, until the server has it. Nobody gets away from the page before.
    ///
    /// It is for a text that somebody works on for long, and what arrives has to be a draft that they can still change.
    /// The answer is the same page: [`Change::ask`](crate::Change::ask) when it is kept, and
    /// [`Change::again`](crate::Change::again) when it is not. An element in the form with `data-unsaved` and `hidden`
    /// is shown as long as the server cannot be reached.
    pub saves: bool,
    /// Whether what somebody has typed outlives their session. When it has ended, the answer is a page that has all of
    /// it, and that can send it again once they have signed in. Without this it is the page for signing in, and what
    /// was typed is gone. A form that [saves](Self::saves) itself does this in any case.
    ///
    /// It keeps what is sent. After fifteen minutes without a sign of anybody, which is [`IDLE`](crate::IDLE), the program in
    /// the browser empties the page, and what was only typed until then is not kept.
    pub kept: bool,
    /// The one element that the program in the browser takes from the answer, as `"#its-id"`, or `""` for all of the
    /// page.
    pub into: &'a str,
    /// Whether the answer can come bit by bit, as with [`Change::pieces`](crate::Change::pieces). The program in the
    /// browser asks for it like that then, empties the fields when it begins, and lets nobody send an empty question.
    pub stream: bool,
    /// Whether the browser itself has to send it, because the answer is a file, or leads to a page without
    /// the app around it.
    pub plain: bool,
    /// A class of the page, for its place.
    pub class: &'a str,
}

impl<'a, V> PostForm<'a, V> {
    /// A form with nothing special about it.
    pub fn new(t: Language, form: &'a Form<'a, V>, action: &'a str, body: Html) -> Self {
        Self {
            t,
            form,
            action,
            body,
            label: "",
            heading: "",
            live: "",
            saves: false,
            kept: false,
            into: "",
            stream: false,
            plain: false,
            class: "",
        }
    }
}

impl<V> ToHtml for PostForm<'_, V> {
    fn append_html_to(&self, output: &mut Output) {
        let given = |text: &'_ str| (!text.is_empty()).then(|| text.to_owned());
        let is_summed_up = lock(&self.form.drawn).is_summed_up;
        // Nobody looks a form over that is covered by a dialog, or that the API has refused. The answer would take
        // away the dialog, and what the API said, which has to stand there until the form is sent again.
        let is_live = !is_summed_up && self.form.mistakes.failure.is_none();
        let live = given(self.live).filter(|_| is_live);
        let was_sent = live.is_some() && self.form.left.is_none();
        // A refusal is when a text would get lost, so then a form that saves itself goes on with it.
        let saves = self.saves && !is_summed_up;
        let live = live.or_else(|| saves.then(String::new));
        let heading = given(self.heading);
        let heading = heading
            .as_deref()
            .unwrap_or(say!(self.t, "common.form.mistakes"));
        // Whether a field is the only one is known when all of them are drawn, so it gets the cursor here.
        let only = self.form.only_mistake();
        let only = only.filter(|_| !self.form.is_typed_into);
        let with_cursor = only.and_then(|id| with_cursor(&self.body, &id));
        let reader = READER.try_with(Clone::clone).ok().flatten();
        // The browser does not check it by itself: it would do so in its own language, one field at a time,
        // and leave out what only the practice knows.
        output.push(html! {
            form id=(self.form.id) class=[given(self.class)] method="post" action=(self.action)
                aria-label=[given(self.label)] data-live=[live] data-saves[saves]
                data-into=[given(self.into)] data-stream[self.stream] data-plain[self.plain] novalidate {
                @if let Some(reader) = reader { input type="hidden" name=(SIGNED_IN_AS) value=(reader); }
                @if self.kept || self.saves { input type="hidden" name=(KEPT) value=(WANTED); }
                @if was_sent { input type="hidden" name=(LEFT) value=(EVERY); }
                @if !is_summed_up { (self.form.sum_up(self.t, heading)) }
                (with_cursor.as_ref().unwrap_or(&self.body))
            }
        });
    }
}

/// The same with the cursor in the field of this id, or nothing when it is there already.
fn with_cursor(body: &Html, id: &str) -> Option<Html> {
    let body = body.clone().into_string();
    let id = format!(r#" id="{id}""#);
    let (before, after) = body.split_once(&id)?;
    let (tag, _) = after.split_once('>')?;
    // XSS-SAFETY: this is what `html!` has drawn, with one word of ours more. Whatever somebody typed is escaped in it,
    // so it can neither look like the id nor end the tag.
    let with_cursor = format!("{before}{id} autofocus{after}");
    (!tag.contains(" autofocus")).then(|| Html::from_already_escaped(with_cursor))
}

/// One field of a form.
///
/// `field!(form.name.given)` is the field `given` in the field `name` of what the form holds. A field that
/// does not exist does not compile, and what it is called on its way through the browser is what the API
/// calls it: `name.given`.
#[macro_export]
macro_rules! field {
    ($form:ident . $($name:ident).+) => {
        $form.field(&$crate::camel_case(&[$(stringify!($name)),+]), &$form.values.$($name).+)
    };
}

/// The rows of a list in a form, each a form of its own: `@for line in rows!(form.lines) { ... }`.
#[macro_export]
macro_rules! rows {
    ($form:ident . $($name:ident).+) => {
        $form.rows(&$crate::camel_case(&[$(stringify!($name)),+]), &$form.values.$($name).+)
    };
}

/// What a field is called, for [`Mistakes::at`]: `name!(self.name.given)` is `name.given`, and so is
/// `name!(change.values.name.given)`.
#[macro_export]
macro_rules! name {
    // What was sent is what a `Change` holds, and not a field that is called so.
    ($change:ident . values . $($name:ident).+) => {{
        let $crate::Change { values, .. } = &$change;
        $crate::name!(values.$($name).+)
    }};
    ($draft:ident . $($name:ident).+) => {{
        let _ = &$draft.$($name).+;
        $crate::camel_case(&[$(stringify!($name)),+])
    }};
}

/// The names of Rust as the names of JSON, the way serde writes them with `rename_all = "camelCase"`.
#[doc(hidden)]
#[must_use]
pub fn camel_case(path: &[&str]) -> String {
    let mut name = String::new();
    for part in path {
        if !name.is_empty() {
            name.push('.');
        }
        let mut upper = false;
        for letter in part.trim_start_matches("r#").chars() {
            match letter {
                '_' => upper = true,
                letter if upper => {
                    name.push(letter.to_ascii_uppercase());
                    upper = false;
                }
                letter => name.push(letter),
            }
        }
    }
    name
}
