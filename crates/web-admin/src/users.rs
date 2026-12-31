//! Who works here: a list with four filters. What opens over it is in [`account`](crate::account),
//! [`invitation`](crate::invitation) and [`roles`](crate::roles).

use maud::{Html, html};
use openrunic_api_core::Permission;
use openrunic_api_platform::path;
use openrunic_api_platform::users::{UserAnswer, UserQuery};
use openrunic_app_core::{
    Answer, Asked, Change, Command, Form, Page, PostForm, Reply, Visit, address, field, format,
};
use openrunic_database::tables::practice::UserStatus;
use openrunic_i18n::{Language, Message, counted, message, say};
use openrunic_ui::{
    Align, Badge, BadgeTone, Button, ButtonVariant, Column, EmptyState, Icon, Input, InputKind,
    Press, Size, Table, Tag,
};
use openrunic_web_reports::shared::{breadcrumb, filter_bar};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::account::account;
use crate::directory::Directory;
use crate::invitation::NEW;
use crate::roles::ROLES;

/// The address of the list.
pub(crate) const USERS: &str = "/admin/users";

/// The id of the form with the search, and the beginning of the ids in it.
const SEARCH: &str = "search";

/// The same for the three lists beside it.
const LISTS: &str = "lists";

/// Whom the list shows.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Shown {
    /// What somebody looks for. It is sent like a form and never written into an address, because it is most often a
    /// name, and an address stays behind in the history of a computer that others use too.
    #[serde(skip_serializing)]
    q: String,
    role: Option<Uuid>,
    status: Option<UserStatus>,
    facility: Option<Uuid>,
}

impl Shown {
    /// The list as it is, for the way back from what is open over it.
    pub(crate) fn list(&self) -> String {
        address(USERS, self)
    }

    /// What the lists say, for a form beside them that must not lose it.
    pub(crate) fn hidden(&self) -> Html {
        let form = Form::new(self);
        html! {
            @if self.role.is_some() { (field!(form.role).hidden()) }
            @if self.status.is_some() { (field!(form.status).hidden()) }
            @if self.facility.is_some() { (field!(form.facility).hidden()) }
        }
    }

    fn query(&self) -> UserQuery {
        let words = self.q.trim();
        UserQuery {
            q: (!words.is_empty()).then(|| words.to_owned()),
            status: self.status,
            ..UserQuery::default()
        }
    }

    /// Whether somebody has the role and works at the facility that are asked for. The API knows neither when it looks
    /// for users.
    fn matches(&self, user: &UserAnswer, directory: &Directory) -> bool {
        // Whoever may not know the roles has no list of them either, and nothing would say why somebody is missing.
        let has = |role| {
            let roles = directory.roles_of(user.id);
            roles.is_none_or(|roles| roles.iter().any(|theirs| theirs.id == role))
        };
        let works_there = |facility| directory.works_at(user.id, facility);
        self.role.is_none_or(has) && self.facility.is_none_or(works_there)
    }
}

pub(crate) async fn show(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
    let directory = Directory::of(&visit).await;
    page(&visit, &shown, directory, None).await
}

pub(crate) async fn search(change: Change<Shown>) -> Answer<Reply> {
    let directory = Directory::of(&change).await;
    change.ask(page(&change, &change.values, directory, None).await?)
}

/// The accounts that are listed, and what is known about everybody.
struct Staff {
    users: Vec<UserAnswer>,
    directory: Directory,
}

impl Staff {
    async fn find(visit: &Visit, shown: &Shown, directory: Answer<Directory>) -> Answer<Self> {
        let directory = directory?;
        let mut users: Vec<UserAnswer> = visit.all(path::USERS, &shown.query()).await?;
        users.retain(|user| shown.matches(user, &directory));
        Ok(Self { users, directory })
    }
}

/// The list, and over it whatever somebody has opened.
pub(crate) async fn page(
    visit: &Visit,
    shown: &Shown,
    directory: Answer<Directory>,
    over: Option<Html>,
) -> Answer {
    let t = visit.t;
    let staff = Staff::find(visit, shown, directory).await;
    let known = staff.as_ref().ok();
    let adds = known.is_some_and(|staff| staff.directory.may_add());
    let sees_roles = known.is_some_and(|staff| staff.directory.may(Permission::RoleRead));
    let filters = filters(t, shown, known);
    let search = Form::new(shown).named(SEARCH);
    let list = search.part(visit, say!(t, "admin.users.subject"), staff, |staff| {
        if staff.users.is_empty() {
            nobody(t, adds)
        } else {
            table(visit, shown, &staff)
        }
    })?;
    let label = say!(t, "admin.areas.users.label");
    Ok(Page {
        breadcrumb: breadcrumb(t, (label, USERS), None),
        description: say!(t, "admin.users.description").to_owned(),
        actions: Some(html! {
            @if sees_roles {
                (Button {
                    label: say!(t, "admin.users.roles.edit"),
                    variant: ButtonVariant::Secondary,
                    icon: Some(Icon::ShieldCheck),
                    press: Press::Open(&address(ROLES, shown)),
                    ..Button::default()
                })
            }
            @if adds { (invite(t)) }
        }),
        commands: Some(commands(t, adds, sees_roles)),
        ..Page::new(
            label,
            html! {
                (filters)
                (list)
                @if let Some(over) = over { (over) }
            },
        )
    })
}

fn invite(t: Language) -> Html {
    html! {
        (Button {
            label: say!(t, "admin.users.invite.title"),
            icon: Some(Icon::UserPlus),
            press: Press::Open(NEW),
            ..Button::default()
        })
    }
}

/// The search and the three lists. They are two forms, because an address says what is chosen in the lists, and must not
/// say whom somebody looks for.
fn filters(t: Language, shown: &Shown, staff: Option<&Staff>) -> Html {
    let search = Form::new(shown).named(SEARCH);
    let lists = Form::new(shown).named(LISTS);
    let roles = staff.and_then(|staff| staff.directory.roles.as_ref());
    let facilities = staff.map_or(&[][..], |staff| &staff.directory.facilities);
    let role = field!(lists.role);
    let status = field!(lists.status);
    let facility = field!(lists.facility);
    let everywhere = (None, say!(t, "admin.users.filter.allFacilities"));
    let facilities = facilities
        .iter()
        .map(|one| (Some(one.id), one.name.as_str()));
    let states = STATES.map(|state| (Some(state), t.text(status_word(state))));
    let choices = html! {
        @if let Some(roles) = roles {
            @let any = (None, say!(t, "admin.users.filter.allRoles"));
            @let all = roles.all.iter().map(|one| (Some(one.id), one.name.as_str()));
            (role.select(say!(t, "admin.users.filter.role"), [any].into_iter().chain(all)))
        }
        @let any = (None, say!(t, "admin.users.filter.allStatuses"));
        (status.select(say!(t, "admin.users.filter.status"), [any].into_iter().chain(states)))
        (facility.select(say!(t, "admin.users.filter.facility"), [everywhere].into_iter().chain(facilities)))
        (Button {
            label: say!(t, "admin.action.apply"),
            variant: ButtonVariant::Secondary,
            alone: true,
            ..Button::default()
        })
    };
    let fields = html! {
        (PostForm {
            live: USERS,
            class: "or-filterbar__form",
            ..PostForm::new(t, &search, USERS, html! {
                (field!(search.role).hidden())
                (field!(search.status).hidden())
                (field!(search.facility).hidden())
                (Input {
                    kind: InputKind::Search,
                    placeholder: say!(t, "admin.users.filter.searchPlaceholder"),
                    icon: Some(Icon::Search),
                    ..field!(search.q).input(say!(t, "admin.users.filter.search"))
                })
            })
        })
        @if shown.q.trim().is_empty() {
            form id=(LISTS) class="or-filterbar__form" method="get" action=(USERS) data-live { (choices) }
        } @else {
            (PostForm {
                live: USERS,
                class: "or-filterbar__form",
                ..PostForm::new(t, &lists, USERS, html! { (field!(lists.q).hidden()) (choices) })
            })
        }
    };
    let summary = staff.map_or_else(String::new, |staff| {
        counted!(
            t,
            "admin.users.accountCount.one",
            "admin.users.accountCount.other",
            staff.users.len()
        )
    });
    filter_bar(say!(t, "admin.users.filter.label"), &fields, &summary, None)
}

fn commands(t: Language, adds: bool, sees_roles: bool) -> Html {
    let active = Shown {
        status: Some(UserStatus::Active),
        ..Shown::default()
    };
    html! {
        @if adds {
            (Command {
                words: say!(t, "admin.users.command.invite.keywords"),
                ..Command::new("invite", Icon::UserPlus, say!(t, "admin.users.invite.title"), Press::Open(NEW))
            })
        }
        @if sees_roles {
            (Command {
                words: say!(t, "admin.users.command.roles.keywords"),
                ..Command::new("roles", Icon::ShieldCheck, say!(t, "admin.users.roles.edit"), Press::Open(ROLES))
            })
        }
        (Command {
            words: say!(t, "admin.users.command.active.keywords"),
            ..Command::new(
                "active",
                Icon::Filter,
                say!(t, "admin.users.command.active"),
                Press::Open(&active.list()),
            )
        })
    }
}

fn nobody(t: Language, adds: bool) -> Html {
    html! {
        (EmptyState {
            title: say!(t, "admin.users.empty.title"),
            message: say!(t, "admin.users.empty.message"),
            icon: Some(Icon::Users),
            action: adds.then(|| invite(t)),
        })
    }
}

fn table(visit: &Visit, shown: &Shown, staff: &Staff) -> Html {
    let t = visit.t;
    let directory = &staff.directory;
    html! {
        (Table {
            caption: say!(t, "admin.users.tableCaption"),
            id: "accounts",
            rows: &staff.users,
            row_id: &|user| format!("account-{}", user.id),
            columns: &[
                Column {
                    header: say!(t, "admin.users.column.name"),
                    cell: &|user| html! {
                        span class="or-cell-stack" {
                            span class="or-body" { (name(user)) }
                            span class="or-caption" { (user.email) }
                        }
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "admin.users.column.roles"),
                    cell: &|user| html! { span class="or-cell-chips" { (roles(t, directory, user)) } },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "admin.users.column.facilities"),
                    cell: &|user| html! {
                        span class="or-small" { (directory.workplaces(t, user.id)) }
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "admin.users.column.lastActive"),
                    cell: &|user| html! {
                        span class="or-small" {
                            @match user.last_login_at {
                                Some(at) => (format::recent_moment(t, *at, visit.now)),
                                // Nothing notes it down yet, so it says nothing about the person.
                                None => (say!(t, "common.notRecorded")),
                            }
                        }
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "admin.users.column.status"),
                    cell: &|user| status(t, user.status),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "admin.users.column.actions"),
                    align: Some(Align::Right),
                    cell: &|user| html! {
                        (Button {
                            label: &say!(t, "admin.users.openAccount", name = name(user)),
                            variant: ButtonVariant::Ghost,
                            size: Size::Small,
                            press: Press::Open(&address(&account(user.id), shown)),
                            ..Button::default()
                        })
                    },
                    ..Column::default()
                },
            ],
        })
    }
}

/// What somebody is called. The letters after the name are left out, because this is about the account and not about what
/// they may sign.
pub(crate) fn name(user: &UserAnswer) -> String {
    format!("{} {}", user.given_name, user.family_name)
}

/// The roles of somebody, and whether patients can be booked with them.
fn roles(t: Language, directory: &Directory, user: &UserAnswer) -> Html {
    html! {
        @match directory.roles_of(user.id) {
            // It would be wrong to say that there are none, when it is only that this person may not know.
            None => span class="or-small" { (say!(t, "admin.unavailable")) },
            Some(roles) if roles.is_empty() => span class="or-small" { (say!(t, "admin.users.noRole")) },
            Some(roles) => @for role in roles { (Tag { label: &role.name, ..Tag::default() }) },
        }
        @if user.is_provider { (Tag { label: say!(t, "admin.users.provider"), ..Tag::default() }) }
    }
}

const STATES: [UserStatus; 4] = [
    UserStatus::Active,
    UserStatus::Invited,
    UserStatus::Suspended,
    UserStatus::Deactivated,
];

pub(crate) fn status_word(status: UserStatus) -> Message {
    match status {
        UserStatus::Active => message!("admin.users.status.active"),
        UserStatus::Invited => message!("admin.users.status.invited"),
        UserStatus::Suspended => message!("admin.users.status.suspended"),
        UserStatus::Deactivated => message!("admin.users.status.deactivated"),
    }
}

pub(crate) fn status(t: Language, status: UserStatus) -> Html {
    let tone = match status {
        UserStatus::Active => BadgeTone::Success,
        _ => BadgeTone::Neutral,
    };
    html! { (Badge { label: t.text(status_word(status)), tone, ..Badge::default() }) }
}
