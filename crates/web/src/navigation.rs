//! Where one can go in the app, for the rail, the top bar and the command palette.

use openrunic_i18n::{Message, message};
use openrunic_ui::Icon;
use uuid::Uuid;

/// Where somebody starts who has just signed in.
pub(crate) const HOME: &str = "/schedule";

/// Somewhere to go.
pub(crate) struct Place {
    /// The id of its line in the palette.
    pub id: &'static str,
    pub icon: Icon,
    pub address: &'static str,
    pub label: Message,
    /// What somebody might type who does not know what it is called here.
    pub words: Message,
}

/// The areas, in the order of the rail.
pub(crate) const AREAS: [Place; 8] = [
    Place {
        id: "go-to-schedule",
        icon: Icon::CalendarDays,
        address: HOME,
        label: message!("nav.schedule"),
        words: message!("nav.schedule.keywords"),
    },
    Place {
        id: "go-to-flow-board",
        icon: Icon::Columns3,
        address: "/schedule/flow-board",
        label: message!("nav.flowBoard"),
        words: message!("nav.flowBoard.keywords"),
    },
    Place {
        id: "go-to-patients",
        icon: Icon::Users,
        address: "/patients",
        label: message!("nav.patients"),
        words: message!("nav.patients.keywords"),
    },
    Place {
        id: "go-to-inbox",
        icon: Icon::Inbox,
        address: "/inbox",
        label: message!("nav.inbox"),
        words: message!("nav.inbox.keywords"),
    },
    Place {
        id: "go-to-orders",
        icon: Icon::ClipboardList,
        address: "/orders",
        label: message!("nav.orders"),
        words: message!("nav.orders.keywords"),
    },
    Place {
        id: "go-to-billing",
        icon: Icon::Receipt,
        address: "/billing",
        label: message!("nav.billing"),
        words: message!("nav.billing.keywords"),
    },
    Place {
        id: "go-to-reports",
        icon: Icon::ChartColumn,
        address: "/reports",
        label: message!("nav.reports"),
        words: message!("nav.reports.keywords"),
    },
    Place {
        id: "go-to-admin",
        icon: Icon::Settings,
        address: "/admin",
        label: message!("nav.admin"),
        words: message!("nav.admin.keywords"),
    },
];

/// Screens within the areas. There are too many for the rail, so only the palette leads to them directly.
const SCREENS: [Place; 14] = [
    Place {
        id: "go-to-results",
        icon: Icon::FlaskConical,
        address: "/results",
        label: message!("nav.results"),
        words: message!("nav.results.keywords"),
    },
    Place {
        id: "go-to-new-patient",
        icon: Icon::UserPlus,
        address: "/patients/new",
        label: message!("nav.newPatient"),
        words: message!("nav.newPatient.keywords"),
    },
    Place {
        id: "go-to-new-order",
        icon: Icon::CirclePlus,
        address: "/orders/new",
        label: message!("nav.newOrder"),
        words: message!("nav.newOrder.keywords"),
    },
    Place {
        id: "go-to-fee-sheet",
        icon: Icon::ReceiptText,
        address: "/billing/charges",
        label: message!("nav.feeSheet"),
        words: message!("nav.feeSheet.keywords"),
    },
    Place {
        id: "go-to-claim-workbench",
        icon: Icon::FileCheck,
        address: "/billing/claims",
        label: message!("nav.claimWorkbench"),
        words: message!("nav.claimWorkbench.keywords"),
    },
    Place {
        id: "go-to-remittance",
        icon: Icon::FileInput,
        address: "/billing/remittance",
        label: message!("nav.remittance"),
        words: message!("nav.remittance.keywords"),
    },
    Place {
        id: "go-to-statements",
        icon: Icon::Mail,
        address: "/billing/statements",
        label: message!("nav.statements"),
        words: message!("nav.statements.keywords"),
    },
    Place {
        id: "go-to-payments",
        icon: Icon::CreditCard,
        address: "/billing/payments",
        label: message!("nav.payments"),
        words: message!("nav.payments.keywords"),
    },
    Place {
        id: "go-to-users",
        icon: Icon::Users,
        address: "/admin/users",
        label: message!("nav.usersAndRoles"),
        words: message!("nav.usersAndRoles.keywords"),
    },
    Place {
        id: "go-to-facilities",
        icon: Icon::Building2,
        address: "/admin/facilities",
        label: message!("nav.facilities"),
        words: message!("nav.facilities.keywords"),
    },
    Place {
        id: "go-to-form-builder",
        icon: Icon::LayoutTemplate,
        address: "/admin/forms",
        label: message!("nav.formBuilder"),
        words: message!("nav.formBuilder.keywords"),
    },
    Place {
        id: "go-to-audit-trail",
        icon: Icon::ScrollText,
        address: "/admin/audit",
        label: message!("nav.auditTrail"),
        words: message!("nav.auditTrail.keywords"),
    },
    Place {
        id: "go-to-integrations",
        icon: Icon::Plug,
        address: "/admin/integrations",
        label: message!("nav.integrations"),
        words: message!("nav.integrations.keywords"),
    },
    Place {
        id: "go-to-developer-platform",
        icon: Icon::Code,
        address: "/admin/developer",
        label: message!("nav.developerPlatform"),
        words: message!("nav.developerPlatform.keywords"),
    },
];

/// Everywhere the palette leads to.
pub(crate) fn places() -> Vec<&'static Place> {
    AREAS.iter().chain(&SCREENS).collect()
}

/// The area that an address belongs to. `/schedule/flow-board` is an area of its own although it begins like
/// another one, so the longest address counts.
pub(crate) fn area(path: &str) -> Option<&'static Place> {
    longest(AREAS.iter(), path)
}

/// What somebody has open, as a name for it: the place in the navigation, and the record that the address is about.
///
/// The rest of an address is still the same screen: a tab of a chart, a form over it, or one that came back with
/// something to correct. The assistant goes by this, because a conversation ends with the screen that it is about.
pub(crate) fn screen(path: &str) -> String {
    let place = longest(places().into_iter(), path).map_or("", |place| place.address);
    let record = path.split('/').find(|part| Uuid::try_parse(part).is_ok());
    format!("{place}/{}", record.unwrap_or_default())
}

/// The one of these places that says most about where an address is.
fn longest(places: impl Iterator<Item = &'static Place>, path: &str) -> Option<&'static Place> {
    let is_in = |place: &&Place| {
        let rest = path.strip_prefix(place.address);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    places.filter(is_in).max_by_key(|place| place.address.len())
}
