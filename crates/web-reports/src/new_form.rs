//! Beginning a form: what it is called and where it is filled in. The rest is for the builder.

use maud::html;
use openrunic_api_forms::definitions::{DefinitionAnswer, NewDefinition};
use openrunic_api_forms::path::DEFINITIONS;
use openrunic_app_core::{
    Answer, Change, Form, Message, Mistakes, PostForm, Reply, Visit, address, field, name,
};
use openrunic_database::tables::forms::{FormBinding, FormStatus};
use openrunic_i18n::{Language, say};
use openrunic_ui::{Button, ButtonVariant, Control, Drawer, Input, Press, Select};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::fields::{slug, unused};
use crate::forms::{self, Beside, FORMS, Library, Shown, purpose};

/// The address of the drawer.
pub(crate) const NEW: &str = "/admin/forms/new";

/// The id of the form, and the beginning of the ids in it.
const FORM: &str = "new-form";

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Draft {
    title: String,
    bind_to: Option<FormBinding>,
}

impl Draft {
    /// The first version of the form, or what is still missing. `forms` are those that the practice has.
    fn checked(&self, t: Language, forms: &[DefinitionAnswer]) -> Result<NewDefinition, Mistakes> {
        let title = self.title.trim();
        let mut mistakes = Mistakes::default();
        let has_it = |form: &DefinitionAnswer| form.title.to_lowercase() == title.to_lowercase();
        if title.is_empty() {
            mistakes.at(name!(self.title), say!(t, "admin.forms.validation.title"));
        } else if forms.iter().any(has_it) {
            mistakes.at(
                name!(self.title),
                say!(t, "admin.forms.validation.sameTitle"),
            );
        }
        let Some(bind_to) = self.bind_to else {
            mistakes.at(
                name!(self.bind_to),
                say!(t, "admin.forms.validation.bindTo"),
            );
            return Err(mistakes);
        };
        if !mistakes.is_empty() {
            return Err(mistakes);
        }
        let mut definition = serde_json::Map::new();
        definition.insert("fields".to_owned(), json!([]));
        Ok(NewDefinition {
            key: key(title, forms),
            version: 1,
            status: Some(FormStatus::Draft),
            title: title.to_owned(),
            description: None,
            bind_to,
            definition,
            compiled: None,
            promotion_manifest: None,
        })
    }
}

/// What the form goes by from now on: its answers, its next versions and the address of its page have this and not its name.
/// It is made of the name as far as that has letters which can stand there, and no other form has it.
fn key(title: &str, forms: &[DefinitionAnswer]) -> String {
    let slug = slug(title);
    let begins = slug.starts_with(|first: char| first.is_ascii_alphabetic());
    let key = if begins { slug } else { format!("form-{slug}") };
    // The API takes 64 letters, and there has to be room for a number.
    let key: String = key.chars().take(56).collect();
    unused(key.trim_end_matches('-'), |key| {
        forms.iter().any(|form| form.key == key)
    })
}

pub(crate) async fn blank(visit: Visit) -> Answer {
    let draft = Draft::default();
    page(&visit, &Form::new(&draft).named(FORM), false).await
}

/// Begins the form, once it is certain what the others are called.
async fn begin(change: &Change<Draft>) -> Result<DefinitionAnswer, Mistakes> {
    let library = Library::of(change, &Shown::default()).await?;
    let new = change.values.checked(change.t, &library.forms)?;
    change.post(DEFINITIONS, &new).await
}

pub(crate) async fn create(change: Change<Draft>) -> Answer<Reply> {
    let t = change.t;
    match begin(&change).await {
        Ok(created) => {
            let there = Shown {
                form: created.key,
                ..Shown::default()
            };
            let title = say!(t, "admin.forms.started.title", name = created.title);
            let message = Message::done(title, say!(t, "admin.forms.started.message"));
            change.done(address(FORMS, &there), message)
        }
        Err(mistakes) => {
            let form = change.form(&mistakes).named(FORM);
            change.again(&mistakes, page(&change, &form, true).await?)
        }
    }
}

async fn page(visit: &Visit, form: &Form<'_, Draft>, is_sent: bool) -> Answer {
    let t = visit.t;
    let places = [
        FormBinding::Portal,
        FormBinding::Encounter,
        FormBinding::Patient,
        FormBinding::Referral,
    ];
    let places = places.map(|place| (Some(place), t.text(purpose(place))));
    let nowhere = (None, say!(t, "admin.forms.new.choose"));
    let places = [nowhere].into_iter().chain(places);
    let back = Press::Open(FORMS);
    let fields = html! {
        (Input {
            required: true,
            autofocus: true,
            autocomplete: "off",
            ..field!(form.title).input(say!(t, "admin.forms.new.title"))
        })
        (Select {
            required: true,
            ..field!(form.bind_to).select(say!(t, "admin.forms.new.bindTo"), places)
        })
    };
    let drawer = html! {
        (Drawer {
            title: say!(t, "admin.forms.empty.action"),
            description: Some(html! { (say!(t, "admin.forms.new.description")) }),
            body: html! { div class="or-stack" { (form.summary(t)) (fields) } },
            close: Some(Control { label: say!(t, "common.close"), press: back }),
            footer: Some(html! {
                (Button {
                    label: say!(t, "admin.action.cancel"),
                    variant: ButtonVariant::Ghost,
                    press: back,
                    closes: true,
                    ..Button::default()
                })
                (Button {
                    label: say!(t, "admin.forms.new.create"),
                    busy: say!(t, "admin.forms.new.busy"),
                    ..Button::default()
                })
            }),
            ..Drawer::default()
        })
    };
    let shown = Shown::default();
    let library = Library::of(visit, &shown).await;
    // Whoever may only read forms is asked for nothing, and the page behind the drawer says why. What the API has said to
    // something that was sent is said in any case.
    let may_write = library.as_ref().map_or(true, |library| library.may_write);
    let beside = Beside {
        over: (is_sent || may_write).then(|| html! { (PostForm::new(t, form, NEW, drawer)) }),
        ..Beside::default()
    };
    forms::page(visit, &shown, library, beside)
}
