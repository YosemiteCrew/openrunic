//! What developers need of the practice: keys, apps and subscriptions.
//!
//! The API has a route for none of the three yet. The page has their place, says so, and offers nothing that would only look
//! as if it had worked: a key that somebody has to close must not be called closed by a page that has asked nobody.

use maud::{Html, html};
use openrunic_api_fhir::path::SMART_CONFIGURATION;
use openrunic_api_fhir::smart::SmartConfiguration;
use openrunic_app_core::{Answer, Asked, Command, Page, Visit, address};
use openrunic_i18n::{Language, Message, message, say};
use openrunic_ui::{
    Button, ButtonVariant, Checkbox, Choice, Control, Drawer, DrawerWidth, EmptyState, Icon, Input,
    Press, Select, Tab, Tabs,
};
use serde::{Deserialize, Serialize};

use crate::shared::{breadcrumb, not_built};

/// The address of the page.
pub(crate) const DEVELOPER: &str = "/admin/developer";

/// What the address of the page says.
#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Shown {
    tab: Registry,
    /// The drawer that is open.
    #[serde(skip_serializing_if = "Option::is_none")]
    new: Option<New>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum New {
    Key,
}

/// What there is a tab for.
#[derive(Clone, Copy, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Registry {
    #[default]
    Keys,
    Apps,
    Webhooks,
}

/// A tab, and what stands in it while there is nothing to list.
struct Empty {
    registry: Registry,
    id: &'static str,
    label: Message,
    icon: Icon,
    title: Message,
    message: Message,
    /// The button that would begin one.
    begin: Message,
    /// Why it does not.
    why: Message,
}

const TABS: [Empty; 3] = [
    Empty {
        registry: Registry::Keys,
        id: "keys",
        label: message!("admin.developer.tabs.keys"),
        icon: Icon::Key,
        title: message!("admin.developer.keys.empty.title"),
        message: message!("admin.developer.keys.empty.message"),
        begin: message!("admin.developer.keys.create"),
        why: message!("admin.developer.keys.createNotBuilt"),
    },
    Empty {
        registry: Registry::Apps,
        id: "apps",
        label: message!("admin.developer.tabs.apps"),
        icon: Icon::AppWindow,
        title: message!("admin.developer.apps.empty.title"),
        message: message!("admin.developer.apps.empty.message"),
        begin: message!("admin.developer.apps.register"),
        why: message!("admin.developer.apps.registerNotBuilt"),
    },
    Empty {
        registry: Registry::Webhooks,
        id: "webhooks",
        label: message!("admin.developer.tabs.webhooks"),
        icon: Icon::Webhook,
        title: message!("admin.developer.hooks.empty.title"),
        message: message!("admin.developer.hooks.empty.message"),
        begin: message!("admin.developer.hooks.create"),
        why: message!("admin.developer.hooks.createNotBuilt"),
    },
];

fn at(tab: Registry) -> String {
    address(DEVELOPER, &Shown { tab, new: None })
}

pub(crate) async fn show(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
    let t = visit.t;
    let title = say!(t, "admin.areas.developer.label");
    let new_key = address(
        DEVELOPER,
        &Shown {
            tab: Registry::Keys,
            new: Some(New::Key),
        },
    );
    let create = say!(t, "admin.developer.keys.create");
    let addresses = TABS.map(|tab| at(tab.registry));
    let tabs = TABS.iter().zip(&addresses).map(|(tab, address)| Tab {
        id: tab.id,
        label: t.text(tab.label),
        href: address,
        ..Tab::default()
    });
    let tabs: Vec<_> = tabs.collect();
    let open = TABS.iter().find(|tab| tab.registry == shown.tab);
    let body = html! {
        (Tabs {
            label: say!(t, "admin.developer.tabs.label"),
            tabs: &tabs,
            selected: open.map_or("", |tab| tab.id),
            panel: open.map(|tab| panel(t, tab, &new_key)).unwrap_or_default(),
            ..Tabs::default()
        })
        @if shown.new.is_some() { (drawer(&visit).await?) }
    };
    let (apps, webhooks) = (at(Registry::Apps), at(Registry::Webhooks));
    Ok(Page {
        tab: say!(t, "admin.developer.page.title").to_owned(),
        description: say!(t, "admin.developer.description").to_owned(),
        breadcrumb: breadcrumb(t, (title, DEVELOPER), None),
        actions: Some(html! {
            (Button {
                label: create,
                icon: Some(Icon::Key),
                press: Press::Open(&new_key),
                ..Button::default()
            })
        }),
        commands: Some(html! {
            (Command {
                words: say!(t, "admin.developer.command.key.keywords"),
                ..Command::new("key", Icon::Key, create, Press::Open(&new_key))
            })
            (Command {
                words: say!(t, "admin.developer.command.apps.keywords"),
                ..Command::new(
                    "apps",
                    Icon::AppWindow,
                    say!(t, "admin.developer.command.apps"),
                    Press::Open(&apps),
                )
            })
            (Command {
                words: say!(t, "admin.developer.command.webhooks.keywords"),
                ..Command::new(
                    "webhooks",
                    Icon::Webhook,
                    say!(t, "admin.developer.command.webhooks"),
                    Press::Open(&webhooks),
                )
            })
        }),
        ..Page::new(title, body)
    })
}

fn panel(t: Language, tab: &Empty, new_key: &str) -> Html {
    html! {
        div class="or-stack" {
            (not_built(t, t.text(tab.why)))
            (EmptyState {
                title: t.text(tab.title),
                message: t.text(tab.message),
                icon: Some(tab.icon),
                action: Some(html! {
                    @if tab.registry == Registry::Keys {
                        // It opens the drawer, which has the button that cannot be pressed.
                        (Button { label: t.text(tab.begin), press: Press::Open(new_key), ..Button::default() })
                    } @else {
                        (Button { label: t.text(tab.begin), disabled: true, ..Button::default() })
                    }
                }),
            })
        }
    }
}

/// What a key would be made of. Its scopes are those the server says it knows.
async fn drawer(visit: &Visit) -> Answer<Html> {
    let t = visit.t;
    let back = at(Registry::Keys);
    let back = Press::Open(&back);
    let document = visit.get::<SmartConfiguration>(SMART_CONFIGURATION).await;
    let scopes = visit.part(say!(t, "admin.developer.scopes.subject"), document, |document| {
        html! {
            fieldset class="or-fieldset" {
                legend class="or-overline" { (say!(t, "admin.developer.scopes.legend")) }
                @for scope in &document.scopes_supported {
                    (Checkbox { label: scope, name: "scopes", value: scope, ..Checkbox::default() })
                }
            }
        }
    })?;
    let types = [
        Choice::new("backend", say!(t, "admin.developer.newKey.typeBackend")),
        Choice::new("portal", say!(t, "admin.developer.newKey.typePortal")),
    ];
    Ok(html! {
        (Drawer {
            title: say!(t, "admin.developer.keys.create"),
            description: Some(html! { (say!(t, "admin.developer.newKey.description")) }),
            width: DrawerWidth::Wide,
            body: html! {
                div class="or-stack" {
                    (not_built(t, say!(t, "admin.developer.keys.createNotBuilt")))
                    (Input {
                        label: say!(t, "admin.developer.newKey.purpose"),
                        hint: say!(t, "admin.developer.newKey.purposeHint"),
                        name: "purpose",
                        required: true,
                        ..Input::default()
                    })
                    (Select {
                        label: say!(t, "admin.developer.newKey.type"),
                        name: "type",
                        value: "backend",
                        options: types.to_vec(),
                        ..Select::default()
                    })
                    (scopes)
                }
            },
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
                    label: say!(t, "admin.developer.newKey.create"),
                    disabled: true,
                    ..Button::default()
                })
            }),
            ..Drawer::default()
        })
    })
}
