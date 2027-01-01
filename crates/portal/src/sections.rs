//! The sections of the portal: where they are, what they are called, and what is the same on all pages of one.

use openrunic_i18n::{Language, Message, message};
use openrunic_ui::Icon;

/// Where somebody starts who has just signed in.
pub(crate) const HOME: &str = "/";
pub(crate) const MESSAGES: &str = "/messages";
pub(crate) const APPOINTMENTS: &str = "/appointments";
pub(crate) const FORMS: &str = "/forms";
pub(crate) const BILLS: &str = "/bills";
const ASSISTANT: &str = "/assistant";

/// Where a word can be broken. It is seen only there, and some screen readers say a word with one in pieces.
const SOFT_HYPHEN: char = '\u{ad}';

/// A section.
pub(crate) struct Section {
    pub address: &'static str,
    pub shown: Shown,
    pub icon: Icon,
    /// Its name in the navigation. It says where a narrow bar can break it, and [`Section::name`] is without that.
    pub label: Message,
    /// The words above the heading of its pages.
    pub overline: Message,
    /// The sentence below the heading of a page of it that did not load.
    pub lede: Message,
    /// What stands on that page in the place of its content.
    pub failed: Message,
    /// What the assistant can be asked about here.
    pub help: Option<Help>,
}

impl Section {
    /// Its name in one piece, as somebody hears it, and the heading of a page of it that did not load.
    pub fn name(&self, t: Language) -> String {
        t.text(self.label).replace(SOFT_HYPHEN, "")
    }
}

/// Whether a section stands in the navigation.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Shown {
    Always,
    /// Only where the practice has an assistant. A way to one that is not there would end at an error.
    WithAssistant,
    /// It is not for patients, and nothing of the portal stands around it either.
    Apart,
}

/// The way from a page to the assistant, with a question about what is on it.
pub(crate) struct Help {
    /// The tool that finds the answer. Without it the assistant could only say that it cannot look.
    pub tool: &'static str,
    /// Where it leads.
    pub address: &'static str,
    pub lead: Message,
    pub link: Message,
}

/// All of them, in the order of the navigation.
static SECTIONS: [Section; 8] = [
    Section {
        address: HOME,
        shown: Shown::Always,
        icon: Icon::House,
        label: message!("portal.nav.home"),
        overline: message!("portal.home.overline"),
        lede: message!("portal.home.lede"),
        failed: message!("portal.home.async.error"),
        help: None,
    },
    Section {
        address: "/health-record",
        shown: Shown::Always,
        icon: Icon::HeartPulse,
        label: message!("portal.nav.healthRecord"),
        overline: message!("portal.healthRecord.overline"),
        lede: message!("portal.healthRecord.lede"),
        failed: message!("portal.healthRecord.async.error"),
        help: None,
    },
    Section {
        address: MESSAGES,
        shown: Shown::Always,
        icon: Icon::MessageSquare,
        label: message!("portal.nav.messages"),
        overline: message!("portal.messages.overline"),
        lede: message!("portal.messages.lede"),
        failed: message!("portal.messages.async.error"),
        help: None,
    },
    Section {
        address: APPOINTMENTS,
        shown: Shown::Always,
        icon: Icon::Calendar,
        label: message!("portal.nav.appointments"),
        overline: message!("portal.appointments.overline"),
        lede: message!("portal.appointments.lede"),
        failed: message!("portal.appointments.async.error"),
        help: Some(Help {
            tool: "visits.list",
            address: "/assistant?about=visits",
            lead: message!("portal.assistant.help.visits.lead"),
            link: message!("portal.assistant.help.visits.link"),
        }),
    },
    Section {
        address: FORMS,
        shown: Shown::Always,
        icon: Icon::ClipboardList,
        label: message!("portal.nav.forms"),
        overline: message!("portal.forms.overline"),
        lede: message!("portal.forms.lede"),
        failed: message!("portal.forms.async.error"),
        help: None,
    },
    Section {
        address: BILLS,
        shown: Shown::Always,
        icon: Icon::Receipt,
        label: message!("portal.nav.bills"),
        overline: message!("portal.bills.overline"),
        lede: message!("portal.bills.lede"),
        failed: message!("portal.bills.async.error"),
        help: Some(Help {
            tool: "bills.list",
            address: "/assistant?about=bills",
            lead: message!("portal.assistant.help.bills.lead"),
            link: message!("portal.assistant.help.bills.link"),
        }),
    },
    Section {
        address: ASSISTANT,
        shown: Shown::WithAssistant,
        icon: Icon::MessageCircle,
        label: message!("portal.nav.assistant"),
        overline: message!("portal.assistant.overline"),
        lede: message!("portal.assistant.lede"),
        failed: message!("portal.assistant.async.error"),
        help: None,
    },
    Section {
        address: "/expert",
        shown: Shown::Apart,
        icon: Icon::House,
        label: message!("portal.expert.title"),
        overline: message!("portal.expert.overline"),
        lede: message!("portal.expert.lede"),
        failed: message!("portal.async.error.title"),
        help: None,
    },
];

/// The sections in the navigation.
pub(crate) fn listed(has_assistant: bool) -> impl Iterator<Item = &'static Section> {
    SECTIONS.iter().filter(move |section| match section.shown {
        Shown::Always => true,
        Shown::WithAssistant => has_assistant,
        Shown::Apart => false,
    })
}

/// The section that a page belongs to. The addresses below the one of a section belong to it as well, and only the
/// first page has none below it.
pub(crate) fn at(path: &str) -> Option<&'static Section> {
    SECTIONS.iter().find(|section| {
        path.strip_prefix(section.address)
            .is_some_and(|rest| rest.is_empty() || section.address != HOME && rest.starts_with('/'))
    })
}
