//! What a slash in a note offers: the sentences that people write every day.
//!
//! They are words for a record and not words of the screen, so they are not in the catalogue of texts: whoever signs a
//! note has to find in it what they have read. They only write text. A sentence about an order is not an order, and
//! the list says so beside each of them.

use openrunic_ui::Icon;

/// A sentence that can be put into a block.
pub(crate) struct Command {
    /// What somebody types behind the slash.
    pub id: &'static str,
    /// What it is called.
    pub label: &'static str,
    /// What it belongs to.
    pub group: &'static str,
    /// What stands before it.
    pub icon: Icon,
    /// What it writes.
    pub text: &'static str,
}

pub(crate) const COMMANDS: [Command; 7] = [
    Command {
        id: "hpi",
        label: "History of present illness",
        group: "Documentation",
        icon: Icon::FileText,
        text: "History of present illness: symptom onset, duration, severity, aggravating and relieving factors.",
    },
    Command {
        id: "ros",
        label: "Review of systems",
        group: "Documentation",
        icon: Icon::ListChecks,
        text: "Review of systems: constitutional, cardiovascular, respiratory and gastrointestinal reviewed and \
               otherwise negative.",
    },
    Command {
        id: "diagnose",
        label: "Diagnose",
        group: "Orders",
        icon: Icon::Stethoscope,
        text: "Assessment: essential hypertension, controlled on current therapy.",
    },
    Command {
        id: "order",
        label: "Order lab",
        group: "Orders",
        icon: Icon::FlaskConical,
        text: "Full blood count and ferritin ordered today, routine priority.",
    },
    Command {
        id: "prescribe",
        label: "Prescribe",
        group: "Orders",
        icon: Icon::Pill,
        text: "Lisinopril 10 mg, take 1 tablet by mouth each morning, 90 days, 2 refills.",
    },
    Command {
        id: "followup",
        label: "Follow-up",
        group: "Plan",
        icon: Icon::CalendarPlus,
        text: "Return in six weeks, sooner if symptoms change.",
    },
    Command {
        id: "refer",
        label: "Refer",
        group: "Plan",
        icon: Icon::Share2,
        text: "Referral to cardiology for further assessment, routine priority.",
    },
];

/// A text with a sentence behind it. A space separates the two where there is nothing between them yet.
pub(crate) fn append(text: &mut String, sentence: &str) {
    if !text.is_empty() && !text.ends_with([' ', '\n']) {
        text.push(' ');
    }
    text.push_str(sentence);
}
