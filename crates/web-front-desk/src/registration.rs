//! Registering a patient: four groups of fields, a look at who is there already, and a question before it is done.

use jiff::Timestamp;
use maud::{Html, html};
use openrunic_api_patients::path;
use openrunic_api_patients::patients::{AddressDetails, NewPatient, PatientAnswer, PatientDetails};
use openrunic_app_core::{
    Answer, Change, Command, Form, Link, Message, Mistakes, Page, PostForm, Reply, Visit, field,
    format, name,
};
use openrunic_database::tables::registration::{AdministrativeGender, SensitivityClass};
use openrunic_i18n::{Language, say};
use openrunic_schema::{Day, Instant};
use openrunic_ui::{
    Button, ButtonVariant, Card, Control, Icon, Input, InputKind, Modal, ModalWidth, Press, Select,
    Switch,
};
use serde::{Deserialize, Serialize};

use crate::duplicates::{self, Compared};
use crate::finding::FIND;
use crate::roster::misses_a_site;
use crate::roster::{PATIENTS, sensitivity, sex};
use crate::step;

/// The address of the form.
pub(crate) const NEW: &str = "/patients/new";

/// Where the browser asks while somebody fills it in.
pub(crate) const CHECK: &str = "/patients/new/check";

/// The id of the form, and the beginning of the ids in it.
const FORM: &str = "register";

/// What somebody types into the form.
///
/// The names are those of the API, so what it has against one of them stands at the right field.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Draft {
    pub mrn: String,
    pub given_name: String,
    pub family_name: String,
    pub preferred_name: String,
    pub birth_date: String,
    pub sex_at_birth: Option<AdministrativeGender>,
    pub pronouns: String,
    pub phone_mobile: String,
    pub email: String,
    pub address_line1: String,
    pub city: String,
    pub state: String,
    pub postal_code: String,
    pub language_code: String,
    pub sensitivity_class: SensitivityClass,
    pub portal_enabled: bool,
    /// Whether somebody has looked at who is there already, and says that this is somebody else.
    pub is_another_person: bool,
    pub step: Step,
}

/// Which button was pressed.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Step {
    /// The one above the form: it asks whether all of it is right.
    #[default]
    Review,
    /// It is right.
    Confirm,
    /// Back to the form.
    Change,
    /// Away with all of it.
    Clear,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            mrn: String::new(),
            given_name: String::new(),
            family_name: String::new(),
            preferred_name: String::new(),
            birth_date: String::new(),
            sex_at_birth: None,
            pronouns: String::new(),
            phone_mobile: String::new(),
            email: String::new(),
            address_line1: String::new(),
            city: String::new(),
            state: String::new(),
            postal_code: String::new(),
            language_code: "en-US".to_owned(),
            sensitivity_class: SensitivityClass::Normal,
            portal_enabled: false,
            is_another_person: false,
            step: Step::default(),
        }
    }
}

impl Draft {
    /// An empty form with a number that is probably free: the minutes since 1970, of which the last six digits come
    /// round again after two years. Whether it is free is for the API to say.
    fn blank(now: Timestamp) -> Self {
        let minutes = now.as_second().div_euclid(60).rem_euclid(1_000_000);
        Self {
            mrn: format!("OR-{minutes:06}"),
            ..Self::default()
        }
    }

    /// What the API is to record, or what is wrong with it. There is no other way to get something to record.
    fn checked(&self, t: Language, now: Timestamp) -> Result<NewPatient, Mistakes> {
        let typed = |text: &str| text.trim().to_owned();
        let given = |text: &str| Some(typed(text)).filter(|text| !text.is_empty());
        let mut mistakes = Mistakes::default();
        if typed(&self.mrn).is_empty() {
            mistakes.at(name!(self.mrn), say!(t, "patients.validation.mrn"));
        }
        if typed(&self.given_name).is_empty() {
            mistakes.at(name!(self.given_name), say!(t, "patients.validation.given"));
        }
        if typed(&self.family_name).is_empty() {
            mistakes.at(
                name!(self.family_name),
                say!(t, "patients.validation.family"),
            );
        }
        let birth_date = birth_date(t, self.birth_date.trim(), now);
        if let Err(mistake) = birth_date {
            mistakes.at(name!(self.birth_date), mistake);
        }
        match self.phone_mobile.trim() {
            "" => mistakes.at(
                name!(self.phone_mobile),
                say!(t, "patients.validation.phoneMissing"),
            ),
            phone if !is_phone(phone) => {
                mistakes.at(
                    name!(self.phone_mobile),
                    say!(t, "patients.validation.phoneShape"),
                );
            }
            _ => {}
        }
        match self.email.trim() {
            "" => {}
            email if !is_email(email) => {
                mistakes.at(name!(self.email), say!(t, "patients.validation.emailShape"));
            }
            _ => {}
        }
        match birth_date {
            Ok(birth_date) if mistakes.is_empty() => Ok(NewPatient {
                mrn: typed(&self.mrn),
                given_name: typed(&self.given_name),
                family_name: typed(&self.family_name),
                birth_date,
                details: PatientDetails {
                    preferred_name: given(&self.preferred_name),
                    sex_at_birth: self.sex_at_birth,
                    pronouns: given(&self.pronouns),
                    phone_mobile: given(&self.phone_mobile),
                    email: given(&self.email),
                    address: AddressDetails {
                        address_line1: given(&self.address_line1),
                        city: given(&self.city),
                        state: given(&self.state),
                        postal_code: given(&self.postal_code),
                        ..AddressDetails::default()
                    },
                    language_code: Some(self.language_code.clone()),
                    sensitivity_class: Some(self.sensitivity_class),
                    portal_enabled: Some(self.portal_enabled),
                    ..PatientDetails::default()
                },
            }),
            _ => Err(mistakes),
        }
    }
}

fn birth_date(t: Language, typed: &str, now: Timestamp) -> Result<Day, &'static str> {
    let has_shape = typed.len() == 10
        && typed.bytes().enumerate().all(|(at, byte)| match at {
            4 | 7 => byte == b'-',
            _ => byte.is_ascii_digit(),
        });
    if typed.is_empty() {
        return Err(say!(t, "patients.validation.birthDateMissing"));
    }
    if !has_shape {
        return Err(say!(t, "patients.validation.birthDateFormat"));
    }
    match typed.parse::<Day>() {
        Err(_) => Err(say!(t, "patients.validation.birthDateUnreal")),
        Ok(date) if date > Instant::from(now).day() => {
            Err(say!(t, "patients.validation.birthDateFuture"))
        }
        Ok(date) => Ok(date),
    }
}

/// Whether it looks like a telephone number. Numbers of every country are written here, so it only refuses what
/// nobody can dial.
fn is_phone(text: &str) -> bool {
    let mut signs = text.chars();
    let begins = signs
        .next()
        .is_some_and(|sign| sign == '+' || sign.is_ascii_digit());
    let rest: Vec<char> = signs.collect();
    let goes_on =
        |sign: &char| sign.is_ascii_digit() || sign.is_whitespace() || "()-".contains(*sign);
    begins && rest.len() >= 6 && rest.iter().all(goes_on)
}

/// Whether it looks like an address for email: something, an `@`, and a domain with a dot in it. A valid address that
/// is refused at the desk is worse than an odd one that is kept.
fn is_email(text: &str) -> bool {
    let is_plain = |part: &str| {
        !part.is_empty() && !part.contains(|sign: char| sign == '@' || sign.is_whitespace())
    };
    let Some((name, domain)) = text.split_once('@') else {
        return false;
    };
    is_plain(name) && domain.contains('.') && domain.split('.').all(is_plain)
}

pub(crate) async fn blank(visit: Visit) -> Answer {
    empty(&visit).await
}

async fn empty(visit: &Visit) -> Answer {
    let draft = Draft::blank(visit.now);
    let form = Form::new(&draft).named(FORM);
    page(visit, &form, Ok(Compared::default()), false).await
}

/// Looks over what is there while somebody types. Nothing is recorded.
pub(crate) async fn check(change: Change<Draft>) -> Answer<Reply> {
    let draft = &change.values;
    let known = duplicates::find(&change, draft).await;
    let mistakes = draft
        .checked(change.t, change.now)
        .err()
        .unwrap_or_default();
    let form = change.form_so_far(&mistakes).named(FORM);
    change.ask(page(&change, &form, known, false).await?)
}

pub(crate) async fn register(change: Change<Draft>) -> Answer<Reply> {
    let draft = &change.values;
    if draft.step == Step::Clear {
        return change.ask(empty(&change).await?);
    }
    let known = duplicates::find(&change, draft).await;
    let is_held = known.as_ref().is_ok_and(Compared::is_certain) && !draft.is_another_person;
    let none = Mistakes::default();
    let new = match draft.checked(change.t, change.now) {
        Ok(new) => new,
        Err(mistakes) => {
            let form = change.form(&mistakes).named(FORM);
            return change.again(&mistakes, page(&change, &form, known, false).await?);
        }
    };
    let form = change.form(&none).named(FORM);
    if is_held {
        return change.again(&none, page(&change, &form, known, false).await?);
    }
    if draft.step != Step::Confirm {
        let asks = draft.step == Step::Review;
        return change.ask(page(&change, &form, known, asks).await?);
    }
    match change.post::<PatientAnswer>(path::PATIENTS, &new).await {
        Ok(patient) => change.done(NEW, registered(change.t, &patient)),
        Err(mistakes) => {
            // What is wrong with a field has to be put right in the form, and the question covers that.
            let asks = !mistakes.are_in_fields();
            let form = change.form(&mistakes).named(FORM);
            change.again(&mistakes, page(&change, &form, known, asks).await?)
        }
    }
}

/// What the next page says. It is what the API has recorded, and not what was typed.
fn registered(t: Language, patient: &PatientAnswer) -> Message {
    let (name, mrn) = (patient.name.full(), format::mrn(&patient.mrn));
    let text = say!(t, "patients.register.toastMessage", name = name, mrn = mrn);
    Message {
        link: Some(Link::new(say!(t, "patients.register.findTime"), FIND)),
        ..Message::done(say!(t, "patients.register.toastTitle"), text)
    }
}

/// The page with the form. `known` are the people that might be the same person, and `asks` whether it asks if all of
/// it is right.
async fn page(
    visit: &Visit,
    form: &Form<'_, Draft>,
    known: Answer<Compared>,
    asks: bool,
) -> Answer {
    let t = visit.t;
    let misses_some = misses_a_site(visit).await;
    let is_held = known.as_ref().is_ok_and(Compared::is_certain) && !form.values.is_another_person;
    // When nobody could be compared, the page says so. No duplicates would look the same as no answer.
    let known = visit.part(say!(t, "patients.roster.subject"), known, |known| {
        if known.is_empty() {
            Html::default()
        } else {
            duplicates::panel(visit, form, &known)
        }
    })?;
    let required = say!(t, "patients.section.required");
    let optional = say!(t, "patients.section.optional");
    let group = |overline, title, fields| {
        html! {
            (Card { overline, title, body: html! { div class="or-fd-form-grid" { (fields) } }, ..Card::default() })
        }
    };
    let fields = html! {
        @if misses_some { p class="or-caption" { (say!(t, "patients.register.ownSites")) } }
        (known)
        (group(required, say!(t, "patients.section.identity"), identity(t, form)))
        (group(required, say!(t, "patients.section.contact"), contact(t, form)))
        (group(optional, say!(t, "patients.section.address"), address(t, form)))
        (group(optional, say!(t, "patients.section.access"), access(t, form)))
        // It is on the page before there is something to say, or a screen reader would not say it.
        output class={ "or-body" @if is_held { " or-register__blocked" } } id="register-held" {
            @if is_held { (say!(t, "patients.register.blocked")) }
        }
        @if asks { (question(t, form)) }
    };
    let body = html! {
        (PostForm {
            live: CHECK,
            kept: true,
            class: "or-register",
            heading: say!(t, "patients.register.errorSummaryTitle"),
            ..PostForm::new(t, form, NEW, fields)
        })
    };
    Ok(Page {
        description: say!(t, "patients.register.description").to_owned(),
        actions: Some(html! {
            (Button {
                label: say!(t, "patients.register.back"),
                icon: Some(Icon::ArrowLeft),
                variant: ButtonVariant::Ghost,
                press: Press::Open(PATIENTS),
                ..Button::default()
            })
            (Button {
                label: say!(t, "patients.register.submit"),
                icon: Some(Icon::UserPlus),
                press: REVIEW,
                form: FORM,
                ..Button::default()
            })
        }),
        commands: Some(html! {
            (Command {
                words: say!(t, "patients.command.register.keywords"),
                form: FORM,
                ..Command::new("register", Icon::UserPlus, say!(t, "patients.command.register"), REVIEW)
            })
            (Command {
                words: say!(t, "patients.command.clearForm.keywords"),
                form: FORM,
                ..Command::new("clear", Icon::Eraser, say!(t, "patients.command.clearForm"), CLEAR)
            })
        }),
        ..Page::new(say!(t, "patients.register.title"), body)
    })
}

const REVIEW: Press = step("review");
const CONFIRM: Press = step("confirm");
const CHANGE: Press = step("change");
const CLEAR: Press = step("clear");

fn identity(t: Language, form: &Form<'_, Draft>) -> Html {
    let sexes = [
        AdministrativeGender::Female,
        AdministrativeGender::Male,
        AdministrativeGender::Other,
        AdministrativeGender::Unknown,
    ];
    let sexes = sexes.map(|known| (Some(known), t.text(sex(known))));
    let not_recorded = (None, say!(t, "patients.field.sexNotRecorded"));
    html! {
        (Input {
            mono: true,
            hint: say!(t, "patients.field.mrnHint"),
            ..field!(form.mrn).input(say!(t, "patients.field.mrn"))
        })
        (Input {
            required: true,
            autocomplete: "off",
            ..field!(form.given_name).input(say!(t, "patients.field.given"))
        })
        (Input {
            required: true,
            autocomplete: "off",
            ..field!(form.family_name).input(say!(t, "patients.field.family"))
        })
        (Input {
            hint: say!(t, "patients.field.preferredHint"),
            ..field!(form.preferred_name).input(say!(t, "patients.field.preferred"))
        })
        (Input {
            required: true,
            mono: true,
            placeholder: say!(t, "patients.field.birthDatePlaceholder"),
            ..field!(form.birth_date).input(say!(t, "patients.field.birthDate"))
        })
        (Select {
            hint: say!(t, "patients.field.sexAtBirthHint"),
            ..field!(form.sex_at_birth)
                .select(say!(t, "patients.field.sexAtBirth"), [not_recorded].into_iter().chain(sexes))
        })
        (Input {
            placeholder: say!(t, "patients.field.pronounsPlaceholder"),
            ..field!(form.pronouns).input(say!(t, "patients.field.pronouns"))
        })
    }
}

fn contact(t: Language, form: &Form<'_, Draft>) -> Html {
    html! {
        (Input {
            required: true,
            mono: true,
            placeholder: say!(t, "patients.field.phonePlaceholder"),
            ..field!(form.phone_mobile).input(say!(t, "patients.field.phoneMobile"))
        })
        (Input {
            kind: InputKind::Email,
            hint: say!(t, "patients.field.emailHint"),
            ..field!(form.email).input(say!(t, "patients.field.email"))
        })
    }
}

fn address(t: Language, form: &Form<'_, Draft>) -> Html {
    html! {
        (field!(form.address_line1).input(say!(t, "patients.field.line1")))
        (field!(form.city).input(say!(t, "patients.field.city")))
        (field!(form.state).input(say!(t, "patients.field.state")))
        (Input {
            mono: true,
            ..field!(form.postal_code).input(say!(t, "patients.field.postalCode"))
        })
    }
}

fn access(t: Language, form: &Form<'_, Draft>) -> Html {
    let languages = [
        ("en-US", say!(t, "patients.language.enUS")),
        ("es-US", say!(t, "patients.language.esUS")),
        ("de-DE", say!(t, "patients.language.deDE")),
        ("sv-SE", say!(t, "patients.language.svSE")),
    ];
    let languages = languages.map(|(tag, words)| (tag.to_owned(), words));
    let classes = [
        SensitivityClass::Normal,
        SensitivityClass::Restricted,
        SensitivityClass::VeryRestricted,
    ];
    let classes = classes.map(|class| (class, t.text(sensitivity(class))));
    html! {
        (field!(form.language_code).select(say!(t, "patients.field.language"), languages))
        (Select {
            hint: say!(t, "patients.field.sensitivityHint"),
            ..field!(form.sensitivity_class).select(say!(t, "patients.field.sensitivity"), classes)
        })
        (Switch {
            hint: say!(t, "patients.field.portalHint"),
            ..field!(form.portal_enabled).switch(say!(t, "patients.field.portal"))
        })
    }
}

/// The question before somebody is registered. It repeats what decides whether it is the right person.
fn question(t: Language, form: &Form<'_, Draft>) -> Html {
    let draft = form.values;
    let called = match draft.preferred_name.trim() {
        "" => draft.given_name.trim(),
        preferred => preferred,
    };
    let text = say!(
        t,
        "patients.register.confirmBody",
        name = format!("{called} {}", draft.family_name.trim()),
        birthDate = draft.birth_date.trim(),
        mrn = format::mrn(&draft.mrn),
    );
    html! {
        (Modal {
            alert: true,
            width: ModalWidth::Decision,
            title: say!(t, "patients.register.confirmTitle"),
            description: &text,
            // What the API has against it. The form is behind the question, so it cannot stand there.
            body: Some(form.summary(t)),
            close: Some(Control { label: say!(t, "common.close"), press: CHANGE }),
            footer: Some(html! {
                (Button {
                    label: say!(t, "patients.register.cancel"),
                    variant: ButtonVariant::Secondary,
                    press: CHANGE,
                    closes: true,
                    ..Button::default()
                })
                (Button {
                    label: say!(t, "patients.register.submit"),
                    busy: say!(t, "patients.register.registering"),
                    press: CONFIRM,
                    ..Button::default()
                })
            }),
            ..Modal::default()
        })
    }
}
