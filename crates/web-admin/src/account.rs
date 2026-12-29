//! One account: what is known about somebody, and marking it as deactivated.

use maud::{Html, html};
use openrunic_api_core::Permission;
use openrunic_api_platform::path;
use openrunic_api_platform::users::{UserAnswer, UserChange, UserDetails};
use openrunic_app_core::{
    Answer, Asked, Change, Form, Id, Message, Mistakes, PostForm, Reply, Undo, Visit, address,
    field, format, name,
};
use openrunic_database::tables::practice::UserStatus;
use openrunic_i18n::{Language, say};
use openrunic_ui::{
    Button, ButtonVariant, Card, CardTone, Control, Drawer, HeadingLevel, Input, Modal, ModalWidth,
    Press,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::directory::Directory;
use crate::roles::sentence;
use crate::users::{self, Shown, USERS};
use crate::{Line, details};

/// The id of the form in the question.
const CLOSE: &str = "deactivate";

/// The address of an account.
pub(crate) fn account(user: Uuid) -> String {
    format!("{USERS}/{user}")
}

/// Whether the question stands on the page, for an address that leads to it.
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Question {
    deactivate: bool,
}

/// What is sent to change the account.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Closing {
    /// The name of whose account it is, typed by hand, so that nobody closes the wrong one in passing.
    typed: String,
    /// What the account was before, to take it back.
    was: Option<UserStatus>,
}

impl Closing {
    /// What the account becomes again when somebody takes it back.
    fn back(&self) -> Option<UserStatus> {
        self.was.filter(|was| *was != UserStatus::Deactivated)
    }
}

/// The account over the list, or the question in its place. One is not over the other: a panel is above every question.
pub(crate) async fn show(
    visit: Visit,
    Id(id): Id,
    Asked(shown): Asked<Shown>,
    Asked(asked): Asked<Question>,
) -> Answer {
    let directory = Directory::of(&visit).await?;
    let user = one(&visit, id).await?;
    let over = if asked.deactivate && may_close(&directory, &user) {
        let nothing = Closing::default();
        question(visit.t, &shown, &user, &Form::new(&nothing).named(CLOSE))
    } else {
        drawer(visit.t, &shown, &user, &directory)
    };
    users::page(&visit, &shown, Ok(directory), Some(over)).await
}

/// Whether there is something to deactivate, and whoever looks may do it.
fn may_close(directory: &Directory, user: &UserAnswer) -> bool {
    directory.may(Permission::UserWrite) && user.status != UserStatus::Deactivated
}

pub(crate) async fn change(
    Id(id): Id,
    Asked(shown): Asked<Shown>,
    change: Change<Closing>,
) -> Answer<Reply> {
    let t = change.t;
    let user = one(&change, id).await?;
    let name = users::name(&user);
    let there = address(&account(id), &shown);
    let becomes = |status| UserChange {
        details: UserDetails {
            status: Some(status),
            ..UserDetails::default()
        },
        ..UserChange::default()
    };
    if let Some(before) = change.values.back() {
        let mut now = user.status;
        // Whoever has changed it again since then has the last word.
        if now == UserStatus::Deactivated {
            now = match change
                .patch::<UserAnswer>(&path::user(id), &becomes(before))
                .await
            {
                Ok(open) => open.status,
                Err(mistakes) => return again(&change, &shown, &user, &mistakes).await,
            };
        }
        let title = say!(t, "admin.users.restored.title", name = name);
        let state = t.text(users::status_word(now));
        let text = say!(t, "admin.users.restored.message", status = state);
        return change.done(shown.list(), Message::done(title, text));
    }
    if change.values.typed.trim() != name {
        let mut mistakes = Mistakes::default();
        let ask = say!(t, "admin.confirm.typeToConfirm", phrase = name);
        mistakes.at(name!(change.values.typed), ask);
        return again(&change, &shown, &user, &mistakes).await;
    }
    let closed = becomes(UserStatus::Deactivated);
    match change.patch::<UserAnswer>(&path::user(id), &closed).await {
        Ok(_) => change.done(shown.list(), deactivated(t, &name, there, user.status)),
        Err(mistakes) => again(&change, &shown, &user, &mistakes).await,
    }
}

/// The question once more, with what became of the answer. That is said even when the list behind it does not come.
async fn again(
    change: &Change<Closing>,
    shown: &Shown,
    user: &UserAnswer,
    mistakes: &Mistakes,
) -> Answer<Reply> {
    let form = change.form(mistakes).named(CLOSE);
    let over = question(change.t, shown, user, &form);
    let directory = Directory::of(change).await;
    let page = users::page(change, shown, directory, Some(over)).await?;
    change.again(mistakes, page)
}

async fn one(visit: &Visit, id: Uuid) -> Answer<UserAnswer> {
    let user = visit.get(&path::user(id)).await;
    user.map_err(|failure| failure.about(say!(visit.t, "admin.users.one")))
}

/// It says what was done and what was not: the account is marked, and whoever has it can still sign in.
fn deactivated(t: Language, name: &str, there: String, before: UserStatus) -> Message {
    let was = serde_json::to_value(before).unwrap_or_default();
    let undo = Undo {
        label: say!(t, "admin.users.deactivate.undo").to_owned(),
        address: there,
        fields: vec![(
            "was".to_owned(),
            was.as_str().unwrap_or_default().to_owned(),
        )],
    };
    Message {
        // When somebody else was faster, there is nothing of ours to take back.
        undo: (before != UserStatus::Deactivated).then_some(undo),
        ..Message::done(
            say!(t, "admin.users.deactivate.done.title", name = name),
            say!(t, "admin.users.deactivate.done.message"),
        )
    }
}

fn drawer(t: Language, shown: &Shown, user: &UserAnswer, directory: &Directory) -> Html {
    let list = shown.list();
    let ask = address(
        &address(&account(user.id), shown),
        &Question { deactivate: true },
    );
    let unknown = || say!(t, "common.notRecorded");
    let provider = if user.is_provider {
        say!(t, "admin.users.yes")
    } else {
        say!(t, "admin.users.no")
    };
    let roles = match directory.roles_of(user.id) {
        // It would be wrong to say that there are none, when it is only that this person may not know.
        None => say!(t, "admin.unavailable").to_owned(),
        Some(roles) if roles.is_empty() => say!(t, "admin.users.noRole").to_owned(),
        Some(roles) => {
            let names: Vec<_> = roles.iter().map(|role| role.name.as_str()).collect();
            names.join(", ")
        }
    };
    // Nothing notes it down yet, so it says nothing about the person when there is none.
    let last = user
        .last_login_at
        .map_or_else(|| unknown().to_owned(), |at| format::moment(t, *at));
    let facts = [
        Line::new(say!(t, "admin.users.detail.roles"), html! { (roles) }),
        Line::new(
            say!(t, "admin.users.detail.facilities"),
            html! { (directory.workplaces(t, user.id)) },
        ),
        Line::new(say!(t, "admin.users.detail.provider"), html! { (provider) }),
        Line::code(
            say!(t, "admin.users.detail.npi"),
            user.npi.as_deref().unwrap_or_else(unknown),
        ),
        Line::new(
            say!(t, "admin.users.detail.taxonomy"),
            html! { (user.taxonomy_code.as_deref().unwrap_or_else(unknown)) },
        ),
        Line::new(say!(t, "admin.users.detail.lastActive"), html! { (last) }),
    ];
    html! {
        (Drawer {
            title: &users::name(user),
            description: Some(html! { (user.email) }),
            meta: Some(users::status(t, user.status)),
            close: Some(Control { label: say!(t, "common.close"), press: Press::Open(&list) }),
            footer: Some(html! {
                (Button {
                    label: say!(t, "admin.action.close"),
                    variant: ButtonVariant::Ghost,
                    press: Press::Open(&list),
                    closes: true,
                    ..Button::default()
                })
                @if may_close(directory, user) {
                    (Button {
                        label: say!(t, "admin.users.deactivate"),
                        variant: ButtonVariant::Danger,
                        press: Press::Open(&ask),
                        ..Button::default()
                    })
                }
            }),
            body: html! {
                div class="or-stack" {
                    (details(1, &facts))
                    @if let (Some(all), Some(roles)) = (&directory.roles, directory.roles_of(user.id)) {
                        (Card {
                            tone: CardTone::Bone,
                            level: HeadingLevel::H3,
                            title: say!(t, "admin.users.capabilities.title"),
                            body: html! {
                                p class="or-body" {
                                    (sentence(t, &all.all, &roles).unwrap_or_else(|| {
                                        say!(t, "admin.permissions.nobodyKnows").to_owned()
                                    }))
                                }
                                p class="or-caption" { (say!(t, "admin.permissions.recorded")) }
                            },
                            ..Card::default()
                        })
                    }
                }
            },
            ..Drawer::default()
        })
    }
}

/// Really? What was typed has to be the name of whose account it is.
///
/// When taking it back did not work, this offers it again: the message with "Undo" is gone by then.
fn question(t: Language, shown: &Shown, user: &UserAnswer, form: &Form<'_, Closing>) -> Html {
    let there = address(&account(user.id), shown);
    let name = users::name(user);
    let takes_back = form.values.back().is_some();
    let (title, text, action, variant) = if takes_back {
        (
            say!(t, "admin.users.deactivate.done.title", name = name),
            say!(t, "admin.users.deactivate.done.message"),
            say!(t, "admin.users.deactivate.undo"),
            ButtonVariant::Primary,
        )
    } else {
        (
            say!(t, "admin.users.deactivate.question", name = name),
            say!(t, "admin.users.deactivate.consequence"),
            say!(t, "admin.users.deactivate"),
            ButtonVariant::Danger,
        )
    };
    let ask = say!(t, "admin.confirm.typeToConfirm", phrase = name);
    let back = || Press::Open(&there);
    let dialog = html! {
        (Modal {
            alert: true,
            width: ModalWidth::Decision,
            title: &title,
            description: text,
            body: Some(html! {
                div class="or-stack" {
                    (form.summary(t))
                    @if takes_back {
                        (field!(form.was).hidden())
                    } @else {
                        (Input {
                            hint: say!(t, "admin.confirm.frictionHint"),
                            autocomplete: "off",
                            autofocus: true,
                            ..field!(form.typed).input(&ask)
                        })
                    }
                }
            }),
            close: Some(Control { label: say!(t, "common.close"), press: back() }),
            footer: Some(html! {
                (Button {
                    label: say!(t, "admin.action.cancel"),
                    variant: ButtonVariant::Ghost,
                    press: back(),
                    closes: true,
                    ..Button::default()
                })
                (Button { label: action, variant, ..Button::default() })
            }),
            ..Modal::default()
        })
    };
    html! { (PostForm::new(t, form, &there, dialog)) }
}
