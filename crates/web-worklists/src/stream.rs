//! The streams of the inbox: what kind of work an item is, and by when it was promised.

use maud::{Html, html};
use openrunic_api_core::Permission;
use openrunic_api_inbox::tasks::TaskAnswer;
use openrunic_app_core::format;
use openrunic_database::tables::inbox::TaskType;
use openrunic_i18n::{Language, Message, message, say};
use openrunic_schema::Instant;
use openrunic_ui::{Badge, BadgeTone, Icon};
use serde::{Deserialize, Serialize};

/// How many minutes before its time an item is said to be due soon.
const SOON: i64 = 4 * 60;

/// A kind of work.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Stream {
    /// A result that somebody has to look at.
    Results,
    /// A message that somebody has to answer.
    Messages,
    /// Somebody asks for more of a medicine.
    Refills,
    /// The note of a colleague that needs a second signature.
    Cosign,
    /// Everything else: what a person has written down for another, and a form that a patient has sent in.
    Tasks,
}

/// What a stream is called.
pub(crate) struct Words {
    /// Its name in addresses.
    pub(crate) id: &'static str,
    pub(crate) icon: Icon,
    pub(crate) label: Message,
    /// Its name within a sentence.
    pub(crate) inline: Message,
    /// What somebody does with an item of it.
    pub(crate) action: Message,
}

impl Stream {
    /// All of them, in the order in which they stand above the list.
    pub(crate) const ALL: [Self; 5] = [
        Self::Results,
        Self::Messages,
        Self::Refills,
        Self::Cosign,
        Self::Tasks,
    ];

    /// The stream of a task. Faxes, documents, authorisations and claims have none: they are the work of the office,
    /// which has lists of its own for them, and an item that nobody here can finish would hide those they can.
    pub(crate) fn of(kind: TaskType) -> Option<Self> {
        match kind {
            TaskType::Result => Some(Self::Results),
            TaskType::Message => Some(Self::Messages),
            TaskType::Refill => Some(Self::Refills),
            TaskType::Cosign => Some(Self::Cosign),
            TaskType::General => Some(Self::Tasks),
            TaskType::Document | TaskType::Fax | TaskType::PriorAuth | TaskType::ClaimException => {
                None
            }
        }
    }

    /// What somebody has to be allowed to do to finish an item of it.
    pub(crate) fn needs(self) -> Permission {
        match self {
            Self::Results => Permission::ResultWrite,
            Self::Messages => Permission::MessageWrite,
            // Only whoever may write in the chart can prescribe, or put their name below a note.
            Self::Refills | Self::Cosign => Permission::EncounterWrite,
            Self::Tasks => Permission::TaskWrite,
        }
    }

    pub(crate) fn words(self) -> Words {
        match self {
            Self::Results => Words {
                id: "results",
                icon: Icon::FlaskConical,
                label: message!("inbox.stream.results"),
                inline: message!("inbox.stream.inline.results"),
                action: message!("inbox.stream.action.results"),
            },
            Self::Messages => Words {
                id: "messages",
                icon: Icon::MessageSquare,
                label: message!("inbox.stream.messages"),
                inline: message!("inbox.stream.inline.messages"),
                action: message!("inbox.stream.action.messages"),
            },
            Self::Refills => Words {
                id: "refills",
                icon: Icon::Pill,
                label: message!("inbox.stream.refills"),
                inline: message!("inbox.stream.inline.refills"),
                action: message!("inbox.stream.action.refills"),
            },
            Self::Cosign => Words {
                id: "cosign",
                icon: Icon::PenLine,
                label: message!("inbox.stream.cosign"),
                inline: message!("inbox.stream.inline.cosign"),
                action: message!("inbox.stream.action.cosign"),
            },
            Self::Tasks => Words {
                id: "tasks",
                icon: Icon::SquareCheck,
                label: message!("inbox.stream.tasks"),
                inline: message!("inbox.stream.inline.tasks"),
                action: message!("inbox.stream.action.tasks"),
            },
        }
    }
}

/// Where an item stands with the time by which it was promised.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Due {
    /// That time is over.
    Overdue(Instant),
    /// It is within four hours.
    Soon(Instant),
    /// It is later than that.
    OnTime(Instant),
}

impl Due {
    /// Of an item without such a time nothing is said. It was not promised, so it is not on time either.
    pub(crate) fn of(task: &TaskAnswer, now: Instant) -> Option<Self> {
        let at = task.due_at?;
        let minutes = at.duration_since(*now).as_secs().div_euclid(60);
        Some(if at < now {
            Self::Overdue(at)
        } else if minutes <= SOON {
            Self::Soon(at)
        } else {
            Self::OnTime(at)
        })
    }

    /// The badge beside an item. It says it in words, because a colour alone is lost on some.
    pub(crate) fn badge(self, t: Language, now: Instant) -> Html {
        let (tone, icon, label) = match self {
            Self::Overdue(at) => (
                BadgeTone::Danger,
                Icon::TriangleAlert,
                say!(
                    t,
                    "inbox.sla.overdue",
                    elapsed = format::elapsed(t, *at, *now)
                ),
            ),
            Self::Soon(at) => {
                // In the last minute the words for a time that has passed, "just now", say the opposite.
                let elapsed = match at.duration_since(*now).as_mins() {
                    0 => say!(t, "common.elapsed.minutes", count = t.number(0)),
                    _ => format::elapsed(t, *now, *at),
                };
                let label = say!(t, "inbox.sla.dueSoon", elapsed = elapsed);
                (BadgeTone::Neutral, Icon::ClockAlert, label)
            }
            Self::OnTime(at) => (
                BadgeTone::Success,
                Icon::Clock,
                say!(
                    t,
                    "inbox.sla.onTime",
                    when = format::recent_moment(t, *at, *now)
                ),
            ),
        };
        html! { (Badge { label: &label, tone, icon: Some(icon), ..Badge::default() }) }
    }
}
