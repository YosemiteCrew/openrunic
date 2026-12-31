//! Adding somebody who begins to work here: their account, and then their role.

use maud::{Html, html};
use openrunic_api_platform::path;
use openrunic_api_platform::roles::{NewRoleAssignment, RoleAssignmentAnswer, RoleAssignmentQuery};
use openrunic_api_platform::users::{NewUser, UserAnswer, UserDetails};
use openrunic_app_core::{
    Answer, Change, Failure, FailureKind, Form, Message, Mistakes, PostForm, Reply, Visit, field,
    name,
};
use openrunic_database::tables::practice::UserStatus;
use openrunic_i18n::{Language, say};
use openrunic_ui::{
    Alert, AlertTone, Button, ButtonVariant, Checkbox, Control, Drawer, Input, InputKind, Press,
    Select,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::directory::Directory;
use crate::roles::sentence;
use crate::users::{self, Shown, USERS};

/// The address of the form.
pub(crate) const NEW: &str = "/admin/users/new";

/// The id of the form, and the beginning of the ids in it.
const FORM: &str = "colleague";

/// What has been typed so far.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Draft {
    given_name: String,
    family_name: String,
    email: String,
    role: Option<Uuid>,
    is_provider: bool,
    /// Where the role holds. None of them is the whole practice.
    facilities: Vec<String>,
    /// The account, when it was added and only its role is missing. Sending the form again goes on from there.
    added: Option<Uuid>,
}

impl Draft {
    /// The account as the API takes it, or what is missing.
    fn user(&self, t: Language) -> Result<NewUser, Mistakes> {
        let mut mistakes = Mistakes::default();
        let given_name = say!(t, "admin.users.invite.givenName");
        let family_name = say!(t, "admin.users.invite.familyName");
        let email = say!(t, "admin.users.invite.email");
        for (name, field, value) in [
            (name!(self.given_name), given_name, &self.given_name),
            (name!(self.family_name), family_name, &self.family_name),
            (name!(self.email), email, &self.email),
        ] {
            if value.trim().is_empty() {
                mistakes.at(name, say!(t, "admin.missing", field = field));
            }
        }
        if self.role.is_none() {
            mistakes.at(name!(self.role), say!(t, "admin.users.invite.chooseRole"));
        }
        if !mistakes.is_empty() {
            return Err(mistakes);
        }
        Ok(NewUser {
            email: self.email.trim().to_owned(),
            given_name: self.given_name.trim().to_owned(),
            family_name: self.family_name.trim().to_owned(),
            details: UserDetails {
                is_provider: Some(self.is_provider),
                // Nobody is written to, so there is no invitation to accept, and a clinician is booked only when active.
                status: Some(UserStatus::Active),
                ..UserDetails::default()
            },
        })
    }

    /// The role once for each facility, or once for the whole practice.
    ///
    /// What is not an identifier becomes one that nothing has, and the API refuses it. If it were left out, the role could
    /// become wider than what somebody has ticked.
    fn grants(&self) -> Vec<NewRoleAssignment> {
        let at = |facility_id| NewRoleAssignment {
            role_id: self.role.unwrap_or_default(),
            facility_id,
        };
        if self.facilities.is_empty() {
            return vec![at(None)];
        }
        let facilities = self.facilities.iter();
        facilities
            .map(|id| at(Some(id.parse().unwrap_or_default())))
            .collect()
    }
}

pub(crate) async fn blank(visit: Visit) -> Answer {
    let directory = Directory::of(&visit).await?;
    // Most people work at one place. A role that holds there can be made wider, and one that holds everywhere without a
    // reason is seen by nobody.
    let main = directory.main().map(|main| main.id.to_string());
    let draft = Draft {
        facilities: main.into_iter().collect(),
        ..Draft::default()
    };
    page(&visit, Ok(directory), &Form::new(&draft).named(FORM)).await
}

pub(crate) async fn add(mut change: Change<Draft>) -> Answer<Reply> {
    let t = change.t;
    let user = match account(&change).await {
        Ok(user) => user,
        Err(mistakes) => return again(&change, &mistakes).await,
    };
    // The account is there from now on. If its role cannot be recorded, the next attempt goes on from here, instead of
    // saying that the address is taken and leaving an account that has no role.
    change.values.added = Some(user.id);
    if let Err(mistakes) = give(&change, user.id).await {
        return again(&change, &mistakes).await;
    }
    change.done(
        USERS,
        Message::done(
            say!(
                t,
                "admin.users.invite.done.title",
                name = users::name(&user)
            ),
            say!(t, "admin.users.invite.done.message"),
        ),
    )
}

/// The account that this form has added before, or else a new one.
async fn account(change: &Change<Draft>) -> Result<UserAnswer, Mistakes> {
    let new = change.values.user(change.t)?;
    if let Some(added) = change.values.added {
        let added: UserAnswer = change.get(&path::user(added)).await?;
        // What is sent can name anybody, and the role is for nobody but whoever stands in the form.
        if added.email.eq_ignore_ascii_case(&new.email) {
            return Ok(added);
        }
    }
    change.post(path::USERS, &new).await
}

/// Gives somebody the role that was chosen, wherever they do not have it yet.
async fn give(change: &Change<Draft>, user: Uuid) -> Result<(), Mistakes> {
    let theirs = path::user_roles(user);
    let held: Vec<RoleAssignmentAnswer> =
        change.all(&theirs, &RoleAssignmentQuery::default()).await?;
    for grant in change.values.grants() {
        let is_this = |one: &RoleAssignmentAnswer| {
            one.role_id == grant.role_id && one.facility_id == grant.facility_id
        };
        if !held.iter().any(is_this) {
            change.post::<RoleAssignmentAnswer>(&theirs, &grant).await?;
        }
    }
    Ok(())
}

async fn again(change: &Change<Draft>, mistakes: &Mistakes) -> Answer<Reply> {
    let form = change.form(mistakes).named(FORM);
    let directory = Directory::of(change).await;
    change.again(mistakes, page(change, directory, &form).await?)
}

/// The form over the list. When the directory did not come, everything that was typed is there all the same.
async fn page(visit: &Visit, directory: Answer<Directory>, form: &Form<'_, Draft>) -> Answer {
    let known = directory.as_ref().ok();
    if known.is_some_and(|directory| !directory.may_add()) {
        let subject = say!(visit.t, "admin.users.invite.subject");
        return Err(Failure::new(FailureKind::Forbidden).about(subject));
    }
    let over = drawer(visit.t, form, known);
    users::page(visit, &Shown::default(), directory, Some(over)).await
}

fn drawer(t: Language, form: &Form<'_, Draft>, directory: Option<&Directory>) -> Html {
    let draft = form.values;
    let back = || Press::Open(USERS);
    let drawer = Drawer {
        title: say!(t, "admin.users.invite.title"),
        description: Some(html! { (say!(t, "admin.users.invite.description")) }),
        close: Some(Control {
            label: say!(t, "common.close"),
            press: back(),
        }),
        footer: Some(html! {
            (Button {
                label: say!(t, "admin.action.cancel"),
                variant: ButtonVariant::Ghost,
                press: back(),
                closes: true,
                ..Button::default()
            })
            (Button {
                label: say!(t, "admin.users.invite.add"),
                busy: say!(t, "admin.users.invite.adding"),
                ..Button::default()
            })
        }),
        body: html! {
            div class="or-stack" {
                (form.summary(t))
                @if draft.added.is_some() {
                    (field!(form.added).hidden())
                    p class="or-body" { (say!(t, "admin.users.invite.unfinished")) }
                }
                (Alert {
                    title: say!(t, "admin.users.invite.notice.title"),
                    message: say!(t, "admin.users.invite.notice.message"),
                    ..Alert::new(AlertTone::Caution, say!(t, "admin.notBuilt.label"))
                })
                (about(t, form))
                @if let Some(directory) = directory {
                    (role(t, form, directory))
                } @else {
                    // There is nothing to choose from. What was chosen before goes along, so that it is still chosen
                    // when the lists are there again.
                    (field!(form.role).hidden())
                    @for facility in &draft.facilities {
                        input type="hidden" name=(name!(draft.facilities)) value=(facility);
                    }
                }
            }
        },
        ..Drawer::default()
    };
    html! {
        (PostForm {
            kept: true,
            ..PostForm::new(t, form, NEW, html! { (drawer) })
        })
    }
}

/// Who it is. Once the account is there this form does not change it any more, so nobody can type into it.
fn about(t: Language, form: &Form<'_, Draft>) -> Html {
    let read_only = form.values.added.is_some();
    let given_name = field!(form.given_name);
    let family_name = field!(form.family_name);
    let email = field!(form.email);
    let provider = field!(form.is_provider);
    // Nobody types about themselves here, so the browser must not offer what it knows about whoever sits there.
    let text = |input: Input<'_>| {
        html! {
            (Input { required: true, read_only, autocomplete: "off", ..input })
        }
    };
    html! {
        (text(given_name.input(say!(t, "admin.users.invite.givenName"))))
        (text(family_name.input(say!(t, "admin.users.invite.familyName"))))
        (text(Input { kind: InputKind::Email, ..email.input(say!(t, "admin.users.invite.email")) }))
        @if !read_only {
            (Checkbox {
                hint: say!(t, "admin.users.invite.providerHint"),
                ..provider.checkbox(say!(t, "admin.users.invite.provider"))
            })
        }
    }
}

/// What they may do, and where.
fn role(t: Language, form: &Form<'_, Draft>, directory: &Directory) -> Html {
    let roles = directory.roles.as_ref().map_or(&[][..], |roles| &roles.all);
    let role = field!(form.role);
    let places = field!(form.facilities);
    let nothing = (None, say!(t, "admin.users.invite.chooseRole"));
    let names = roles.iter().map(|role| (Some(role.id), role.name.as_str()));
    let chosen = roles
        .iter()
        .filter(|role| form.values.role == Some(role.id));
    let chosen: Vec<_> = chosen.collect();
    html! {
        (Select {
            required: true,
            ..role.select(say!(t, "admin.users.invite.role"), [nothing].into_iter().chain(names))
        })
        (places.group(say!(t, "admin.users.invite.facilities"), html! {
            @for facility in directory.facilities.iter().filter(|facility| facility.active) {
                (places.option(&facility.name, &facility.id.to_string()))
            }
            p class="or-caption" { (say!(t, "admin.users.invite.facilitiesHint")) }
        }))
        @if !chosen.is_empty() {
            p class="or-small" {
                (sentence(t, roles, &chosen).unwrap_or_else(|| say!(t, "admin.permissions.none").to_owned()))
            }
        }
    }
}
