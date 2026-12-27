//! What the forms of a chart have in common: the page around one, the row that it changes, and how what was typed becomes
//! a value.

use maud::{Html, html};
use openrunic_app_core::{
    Answer, Change, Failure, FailureKind, Form, Link, Message, Mistakes, Page, PostForm, Reply,
    Visit,
};
use openrunic_i18n::{self as i18n, Language, say};
use openrunic_schema::{Day, Instant};
use openrunic_ui::{Button, ButtonVariant, Press};
use serde::Serialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use crate::chart::tab_name;
use crate::rail;
use crate::record::{Record, today};

/// The page with a form. The rail stands beside it, because what is on it may change what somebody is about to write.
pub(crate) fn page(visit: &Visit, record: &Record, back: &str, title: &str, body: Html) -> Page {
    Page {
        tab: format!("{} - {title}", tab_name(record)),
        breadcrumb: vec![
            Link::new(record.patient.name.full(), back),
            Link::new(title, ""),
        ],
        rail: Some(rail::beside(visit, record)),
        ..Page::new(title, body)
    }
}

/// The form itself. What was typed into it outlives the session: whoever was called away in the middle of it finds all
/// of it again, and nobody has to ask the patient twice.
pub(crate) fn form<V>(t: Language, form: &Form<'_, V>, action: &str, body: Html) -> Html {
    let form = PostForm {
        kept: true,
        ..PostForm::new(t, form, action, body)
    };
    html! { (form) }
}

/// The way back, and the button that records it.
pub(crate) fn buttons(t: Language, back: &str, label: &str, press: Press<'_>) -> Html {
    html! {
        div class="or-chart-actions" {
            (Button {
                label: say!(t, "chart.form.back"),
                variant: ButtonVariant::Ghost,
                press: Press::Open(back),
                ..Button::default()
            })
            (Button { label, press, ..Button::default() })
        }
    }
}

/// Which moment of the row is on the page, for [`Reader::seen`]. It is that of the row and never what was sent: whoever
/// was told that it has changed has it in front of them now.
pub(crate) fn seen(updated_at: Instant) -> Html {
    html! { input type="hidden" name="seen" value=(updated_at); }
}

/// What there is to choose from. `nothing` stands first as long as nothing is recorded: an empty entry in a list of what
/// is known would take away what is known.
pub(crate) fn choices<T: Copy>(
    t: Language,
    nothing: Option<&str>,
    all: impl IntoIterator<Item = T>,
    words: fn(T) -> i18n::Message,
) -> impl Iterator<Item = (Option<T>, &str)> {
    let all = all
        .into_iter()
        .map(move |one| (Some(one), t.text(words(one))));
    nothing.map(|words| (None, words)).into_iter().chain(all)
}

/// A row of this chart. One of another patient is not found here, whatever the address says.
pub(crate) async fn row<T: DeserializeOwned>(
    visit: &Visit,
    path: &str,
    record: &Record,
    patient: fn(&T) -> Uuid,
) -> Answer<T> {
    let subject = say!(visit.t, "chart.subject.entry");
    let row = visit.get::<T>(path).await;
    let row = row.map_err(|failure| failure.about(subject))?;
    match patient(&row) == record.patient.id {
        true => Ok(row),
        false => Err(Failure::new(FailureKind::NotFound).about(subject)),
    }
}

/// The chart again with the words that it is done, or the form again with everything that was typed and what is wrong
/// with it.
pub(crate) fn ended<F, Row>(
    change: &Change<F>,
    form: &'static str,
    answer: Result<Row, Mistakes>,
    back: &str,
    said: impl FnOnce(Row) -> Message,
    page: impl FnOnce(&Form<'_, F>) -> Answer,
) -> Answer<Reply> {
    match answer {
        Ok(row) => change.done(back, said(row)),
        Err(mistakes) => {
            let page = page(&change.form(&mistakes).named(form))?;
            change.again(&mistakes, page)
        }
    }
}

/// What somebody typed without the spaces around it, or nothing.
pub(crate) fn typed(text: &str) -> Option<String> {
    Some(text.trim().to_owned()).filter(|text| !text.is_empty())
}

/// Reads what was typed into a form, and collects what is wrong with it.
pub(crate) struct Reader {
    pub t: Language,
    pub mistakes: Mistakes,
    born: Day,
    today: Day,
}

impl Reader {
    pub fn new(visit: &Visit, record: &Record) -> Self {
        Self {
            t: visit.t,
            mistakes: Mistakes::default(),
            born: record.patient.birth_date,
            today: today(visit),
        }
    }

    /// A text that has to be there.
    pub fn text(&mut self, name: String, text: &str, mistake: &str) -> String {
        typed(text).unwrap_or_else(|| {
            self.mistakes.at(name, mistake);
            String::new()
        })
    }

    /// A day in the life of the patient. Nothing has happened to them before it began, or tomorrow.
    pub fn day(&mut self, name: String, text: &str) -> Option<Day> {
        let day = self.any_day(name.clone(), text)?;
        let mistake = if day > self.today {
            say!(self.t, "chart.form.mistake.future")
        } else if day < self.born {
            say!(self.t, "chart.form.mistake.unborn")
        } else {
            return Some(day);
        };
        self.mistakes.at(name, mistake);
        None
    }

    /// A day that may be still to come, such as the last one of a lot.
    pub fn any_day(&mut self, name: String, text: &str) -> Option<Day> {
        let day = typed(text)?.parse().ok();
        if day.is_none() {
            self.mistakes
                .at(name, say!(self.t, "chart.form.mistake.day"));
        }
        day
    }

    /// Two days that have to come one after the other.
    pub fn in_order(&mut self, name: String, first: Option<Day>, last: Option<Day>) {
        if first.zip(last).is_some_and(|(first, last)| last < first) {
            self.mistakes
                .at(name, say!(self.t, "chart.form.mistake.order"));
        }
    }

    /// A number the way people write one. "1e3", "0x10" and "1,5" are none: nobody can tell for sure what was meant.
    pub fn number(&mut self, name: String, text: &str, (low, high): (f64, f64)) -> Option<f64> {
        let text = typed(text)?;
        let is_plain = text
            .bytes()
            .all(|sign| sign.is_ascii_digit() || sign == b'.');
        let number = text.parse::<f64>().ok().filter(|_| is_plain);
        let mistake = match number {
            None => say!(self.t, "chart.form.mistake.number").to_owned(),
            Some(number) if !(low..=high).contains(&number) => say!(
                self.t,
                "chart.form.mistake.range",
                low = low.to_string(),
                high = high.to_string()
            ),
            number => return number,
        };
        self.mistakes.at(name, mistake);
        None
    }

    /// What is new about a text, or nothing when it is the same. The API takes an empty one for "stays as it is", so
    /// whoever empties a field has to hear that this changes nothing.
    pub fn new_text(&mut self, name: String, text: &str, known: Option<&str>) -> Option<String> {
        let text = typed(text);
        self.new_value(name, text, known.map(|known| known.trim().to_owned()))
    }

    /// The same for everything else that can be left empty.
    pub fn new_value<T: PartialEq>(
        &mut self,
        name: String,
        value: Option<T>,
        known: Option<T>,
    ) -> Option<T> {
        // A day that nobody can read is wrong already.
        if value.is_none() && known.is_some() && self.mistakes.of(&name).is_none() {
            self.mistakes
                .at(name, say!(self.t, "chart.form.mistake.kept"));
        }
        value.filter(|value| Some(value) != known.as_ref())
    }

    /// What is on the chart already, for whoever must not write it there twice. When that did not come nobody knows, so
    /// nothing is recorded, and the form comes back to be sent again.
    pub fn known<'a, T>(&mut self, list: &'a Answer<Vec<T>>, subject: &str) -> &'a [T] {
        match list {
            Ok(list) => list,
            Err(failure) => {
                self.mistakes.at("", failure.explained(self.t, subject).1);
                &[]
            }
        }
    }

    /// Whether the row is still the one that was on the page. Somebody else may have changed it since, and nobody may
    /// write over what they have not seen.
    pub fn seen(&mut self, seen: Option<Instant>, updated_at: Instant) {
        if seen != Some(updated_at) {
            self.mistakes
                .at("", say!(self.t, "chart.form.mistake.changed"));
        }
    }

    /// What was read, or what is wrong.
    pub fn read<T>(self, value: T) -> Result<T, Mistakes> {
        match self.mistakes.is_empty() {
            true => Ok(value),
            false => Err(self.mistakes),
        }
    }

    /// The same for a change, which has to change something.
    pub fn change<T: Default + PartialEq + Serialize>(mut self, change: T) -> Result<T, Mistakes> {
        if self.mistakes.is_empty() && change == T::default() {
            self.mistakes
                .at("", say!(self.t, "chart.form.mistake.nothing"));
        }
        self.read(change)
    }
}
