//! A row of the chart that somebody can change: a problem, an allergy, a medicine, a vaccine or a measurement. How one is
//! found, shown and saved is the same for all of them.

use maud::{Html, html};
use openrunic_app_core::{
    Answer, Change, Failure, FailureKind, Form, Id, Message, Mistakes, Page, Reply, Visit,
};
use openrunic_i18n::{Language, say};
use openrunic_ui::{Card, Press};
use serde::Serialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use crate::chart::{Tab, at};
use crate::record::Record;
use crate::sheet::{self, buttons, ended};

/// A row of the chart, as the API answers it.
pub(crate) trait Entry: DeserializeOwned {
    /// What is typed into its form.
    type Draft: Serialize + DeserializeOwned;
    /// The id of the form.
    const FORM: &str;
    /// Where on the chart it is.
    const TAB: Tab;

    /// Where the API has it.
    fn path(id: Uuid) -> String;

    /// Whose chart it is on.
    fn patient(&self) -> Uuid;

    /// The form before somebody types into it.
    fn draft(&self) -> Self::Draft;

    /// The page with the form.
    fn page(&self, visit: &Visit, record: &Record, form: &Form<'_, Self::Draft>) -> Answer;
}

/// One that is saved as soon as what was typed can be read. A medicine is not one of these: it is held against the
/// allergies and the other medicines before that.
pub(crate) trait SavedAtOnce: Entry {
    /// What the API is told.
    type Change: Serialize + Sync;

    /// What somebody has changed about it, or what is wrong with that.
    fn change(
        &self,
        draft: &Self::Draft,
        visit: &Visit,
        record: &Record,
    ) -> Result<Self::Change, Mistakes>;

    /// What it is called and how it stands, for the words that it was changed.
    fn said(self, t: Language) -> String;
}

/// A row of this chart. One of another patient is not found here, whatever the address says.
pub(crate) async fn known<E: Entry>(visit: &Visit, record: &Record, id: Uuid) -> Answer<E> {
    let subject = say!(visit.t, "chart.subject.entry");
    let row = visit.get::<E>(&E::path(id)).await;
    let row = row.map_err(|failure| failure.about(subject))?;
    match row.patient() == record.patient.id {
        true => Ok(row),
        false => Err(Failure::new(FailureKind::NotFound).about(subject)),
    }
}

/// The row that somebody changes, as it is at this moment. What they have typed is laid over it, because somebody else may
/// have changed the row since the form was opened.
pub(crate) async fn up_to_date<E: Entry>(
    change: &mut Change<E::Draft>,
    record: &Record,
    id: Uuid,
) -> Answer<E> {
    let row: E = known(change, record, id).await?;
    if let Some(typed) = sheet::laid_over(&change.values, &row.draft()) {
        change.values = typed;
    }
    Ok(row)
}

pub(crate) async fn show<E: Entry>(visit: Visit, Id((patient, id)): Id<(Uuid, Uuid)>) -> Answer {
    let record = Record::read(&visit, patient).await?.writable(visit.t)?;
    let known: E = known(&visit, &record, id).await?;
    let draft = known.draft();
    known.page(&visit, &record, &Form::new(&draft).named(E::FORM))
}

pub(crate) async fn save<E: SavedAtOnce>(
    Id((patient, id)): Id<(Uuid, Uuid)>,
    mut change: Change<E::Draft>,
) -> Answer<Reply> {
    let t = change.t;
    let record = Record::read(&change, patient).await?.writable(t)?;
    let known: E = up_to_date(&mut change, &record, id).await?;
    let answer = match known.change(&change.values, &change, &record) {
        Ok(new) => change.patch::<E>(&E::path(id), &new).await,
        Err(mistakes) => Err(mistakes),
    };
    let said = |saved: E| Message::done(say!(t, "chart.form.changed"), saved.said(t));
    let back = at(patient, E::TAB);
    ended(&change, E::FORM, answer, &back, said, |form| {
        known.page(&change, &record, form)
    })
}

/// The page on which a row is changed: how it stands now, and the form below that.
pub(crate) struct Changing<'a, V> {
    pub form: &'a Form<'a, V>,
    /// Where the form goes.
    pub action: String,
    /// What the row is called.
    pub name: &'a str,
    /// The row that is on the page: [`sheet::seen`].
    pub seen: Html,
    /// How it stands now.
    pub now: Html,
    pub fields: Html,
    /// What the button that saves it does.
    pub press: Press<'a>,
    /// What has to be answered before that, if anything.
    pub question: Html,
}

impl<V> Changing<'_, V> {
    pub fn page(self, visit: &Visit, record: &Record, tab: Tab) -> Page {
        let t = visit.t;
        let back = at(record.patient.id, tab);
        let title = say!(t, "chart.action.changeOf", name = self.name);
        let body = html! {
            (Card {
                body: html! {
                    (self.seen)
                    div class="or-chart-form" { (self.fields) }
                    (buttons(t, &back, say!(t, "chart.form.save"), self.press))
                },
                ..Card::default()
            })
            (self.question)
        };
        let body = html! {
            (Card { body: self.now, ..Card::default() })
            (sheet::form(t, self.form, &self.action, body))
        };
        sheet::page(visit, record, &back, &title, body)
    }
}
