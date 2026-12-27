//! What each role allows: a sentence about one of them, and a table of all.
//!
//! It is what the practice has on record. What somebody can open is decided by the roles that their sign-in has, and no
//! route of the API looks at these. The drawer says so, and nothing in it can be changed.

use maud::{Html, html};
use openrunic_api_platform::roles::{RoleAnswer, RolePermissionAnswer};
use openrunic_app_core::{Answer, Asked, Failure, FailureKind, Form, Visit, field};
use openrunic_i18n::{Language, Message, message, say};
use openrunic_ui::{
    Button, ButtonVariant, Card, CardTone, Checkbox, Control, Drawer, DrawerWidth, EmptyState,
    Icon, Press, Select,
};
use openrunic_web_reports::shared::not_built;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::directory::Directory;
use crate::users::{self, Shown};

/// The address of the drawer.
pub(crate) const ROLES: &str = "/admin/users/roles";

/// The id of the form that chooses a role.
const SUMMARY: &str = "summary";

/// Which role the sentence is about.
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Summarised {
    summary: Option<Uuid>,
}

pub(crate) async fn show(
    visit: Visit,
    Asked(shown): Asked<Shown>,
    Asked(summarised): Asked<Summarised>,
) -> Answer {
    let subject = say!(visit.t, "admin.users.roles.subject");
    let directory = Directory::of(&visit).await?;
    let Some(roles) = &directory.roles else {
        return Err(Failure::new(FailureKind::Forbidden).about(subject));
    };
    let over = drawer(visit.t, &shown, &roles.all, &summarised);
    users::page(&visit, &shown, Ok(directory), Some(over)).await
}

fn drawer(t: Language, shown: &Shown, roles: &[RoleAnswer], summarised: &Summarised) -> Html {
    let list = shown.list();
    let known = known(roles);
    let chosen = roles
        .iter()
        .find(|role| summarised.summary == Some(role.id));
    let chosen = chosen.or(roles.first());
    let body = if known.is_empty() {
        html! {
            (EmptyState {
                title: say!(t, "admin.users.roles.empty.title"),
                message: say!(t, "admin.users.roles.empty.message"),
                icon: Some(Icon::Shield),
                ..EmptyState::default()
            })
        }
    } else {
        html! {
            (not_built(t, say!(t, "admin.users.rolePermissionsNotBuilt")))
            p class="or-small" { (say!(t, "admin.permissions.recorded")) }
            @if let Some(chosen) = chosen {
                (choice(t, shown, roles, chosen))
                (Card {
                    tone: CardTone::Bone,
                    label: &chosen.name,
                    body: html! {
                        p class="or-body" {
                            (sentence(t, roles, &[chosen]).unwrap_or_else(|| say!(t, "admin.permissions.none").to_owned()))
                        }
                    },
                    ..Card::default()
                })
            }
            (matrix(t, roles, &known))
        }
    };
    html! {
        (Drawer {
            title: say!(t, "admin.users.roles.title"),
            description: Some(html! { (say!(t, "admin.users.roles.description")) }),
            width: DrawerWidth::Record,
            close: Some(Control { label: say!(t, "common.close"), press: Press::Open(&list) }),
            footer: Some(html! {
                (Button {
                    label: say!(t, "admin.action.cancel"),
                    variant: ButtonVariant::Ghost,
                    press: Press::Open(&list),
                    closes: true,
                    ..Button::default()
                })
                (Button { label: say!(t, "admin.users.roles.save"), disabled: true, ..Button::default() })
            }),
            body: html! { div class="or-stack" { (body) } },
            ..Drawer::default()
        })
    }
}

/// Chooses which role the sentence is about. The address says it, together with what the list shows.
fn choice(t: Language, shown: &Shown, roles: &[RoleAnswer], chosen: &RoleAnswer) -> Html {
    let chosen = Summarised {
        summary: Some(chosen.id),
    };
    let form = Form::new(&chosen).named(SUMMARY);
    let summary = field!(form.summary);
    let names = roles.iter().map(|role| (Some(role.id), role.name.as_str()));
    html! {
        form id=(SUMMARY) method="get" action=(ROLES) data-live {
            (shown.hidden())
            (Select {
                hint: say!(t, "admin.users.roles.summariseHint"),
                ..summary.select(say!(t, "admin.users.roles.summarise"), names)
            })
            (Button {
                label: say!(t, "admin.users.roles.summarise"),
                variant: ButtonVariant::Secondary,
                alone: true,
                ..Button::default()
            })
        }
    }
}

/// Every permission that some role has, in the order of the keys.
fn known(roles: &[RoleAnswer]) -> Vec<&RolePermissionAnswer> {
    let mut known: Vec<_> = roles.iter().flat_map(|role| &role.permissions).collect();
    known.sort_by(|one, other| one.key.cmp(&other.key));
    known.dedup_by(|one, other| one.key == other.key);
    known
}

fn allows(role: &RoleAnswer, permission: &RolePermissionAnswer) -> bool {
    role.permissions.iter().any(|its| its.key == permission.key)
}

/// All roles beside each other. Each cell says in words what it stands for, so nobody has to count rows and columns to
/// know what is ticked.
fn matrix(t: Language, roles: &[RoleAnswer], known: &[&RolePermissionAnswer]) -> Html {
    html! {
        div class="or-matrix" tabindex="0" role="region" aria-labelledby="permissions" {
            table class="or-matrix__grid" {
                caption id="permissions" class="or-visually-hidden" { (say!(t, "admin.permissions.caption")) }
                thead {
                    tr {
                        th scope="col" class="or-matrix__capability" { (say!(t, "admin.permissions.capabilityColumn")) }
                        @for role in roles { th scope="col" class="or-matrix__role" { (role.name) } }
                    }
                }
                tbody {
                    @for permission in known {
                        @let capability = capability(t, permission);
                        tr {
                            th scope="row" class="or-matrix__capability" {
                                span class="or-body" { (capability) }
                                @if capability != permission.key {
                                    span class="or-caption or-mono or-matrix__description" { (permission.key) }
                                }
                            }
                            @for role in roles {
                                td class="or-matrix__cell" {
                                    (Checkbox {
                                        label: &say!(
                                            t,
                                            "admin.permissions.cellLabel",
                                            capability = capability,
                                            role = role.name,
                                        ),
                                        label_hidden: true,
                                        id: &format!("{}-{}", role.key, permission.key),
                                        checked: allows(role, permission),
                                        disabled: true,
                                        ..Checkbox::default()
                                    })
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// What somebody with these roles may do and what not, or nothing when no role allows anything.
pub(crate) fn sentence(t: Language, all: &[RoleAnswer], theirs: &[&RoleAnswer]) -> Option<String> {
    let known = known(all);
    let is_theirs =
        |permission: &&&RolePermissionAnswer| theirs.iter().any(|role| allows(role, permission));
    let (can, cannot): (Vec<_>, Vec<_>) = known.iter().partition(is_theirs);
    let words = |these: &[&&RolePermissionAnswer]| {
        let words = these.iter().map(|one| in_a_sentence(&capability(t, one)));
        words.collect::<Vec<_>>().join(", ")
    };
    if can.is_empty() {
        return None;
    }
    let can = say!(t, "admin.permissions.can", capabilities = words(&can));
    if cannot.is_empty() {
        return Some(can);
    }
    let cannot = say!(t, "admin.permissions.cannot", capabilities = words(&cannot));
    Some(format!("{can} {cannot}"))
}

/// A capability without its full stop, and without its capital letter unless that begins an abbreviation.
fn in_a_sentence(capability: &str) -> String {
    let capability = capability.trim_end_matches('.');
    let mut letters = capability.chars();
    match (letters.next(), letters.clone().next()) {
        (Some(first), second) if !second.is_some_and(char::is_uppercase) => {
            first.to_lowercase().chain(letters).collect()
        }
        _ => capability.to_owned(),
    }
}

/// What a permission is called. A practice may have some of its own, and those are called what it has written about them.
fn capability(t: Language, permission: &RolePermissionAnswer) -> String {
    match word(&permission.key) {
        Some(word) => t.text(word).to_owned(),
        None => permission
            .description
            .as_ref()
            .unwrap_or(&permission.key)
            .clone(),
    }
}

fn word(key: &str) -> Option<Message> {
    Some(match key {
        "patient.read" => message!("admin.capability.patientRead"),
        "patient.write" => message!("admin.capability.patientWrite"),
        "encounter.write" => message!("admin.capability.encounterWrite"),
        "note.sign" => message!("admin.capability.noteSign"),
        "order.place" => message!("admin.capability.orderPlace"),
        "result.review" => message!("admin.capability.resultReview"),
        "appointment.write" => message!("admin.capability.appointmentWrite"),
        "claim.submit" => message!("admin.capability.claimSubmit"),
        "payment.post" => message!("admin.capability.paymentPost"),
        "admin.manage" => message!("admin.capability.adminManage"),
        "audit.read" => message!("admin.capability.auditRead"),
        _ => return None,
    })
}
