//! The states of a claim: what each is called, how long a claim may be in one, and what stands against it.

use jiff::Timestamp;
use openrunic_api_claims::claims::ClaimAnswer;
use openrunic_database::tables::financial::ClaimStatus;
use openrunic_i18n::{Message, message};
use openrunic_ui::{BadgeTone, StatusTone};

/// How a state is shown.
#[derive(Clone, Copy)]
pub(crate) struct Stage {
    /// What a form and an address say for it.
    pub(crate) word: &'static str,
    /// What it is called.
    pub(crate) label: Message,
    /// What the step into it is called in the history of a claim.
    pub(crate) event: Message,
    /// Only what somebody has to work on is a danger. Whatever is under way is neither good nor bad.
    pub(crate) tone: BadgeTone,
}

/// Every state, in the order in which a claim gets to them.
pub(crate) const STATES: [ClaimStatus; 10] = [
    ClaimStatus::Draft,
    ClaimStatus::Scrubbed,
    ClaimStatus::Submitted,
    ClaimStatus::Acknowledged,
    ClaimStatus::Rejected,
    ClaimStatus::Paid,
    ClaimStatus::Partial,
    ClaimStatus::Denied,
    ClaimStatus::Rebilled,
    ClaimStatus::Void,
];

/// Whether nobody waits for anything any more: it was paid, or another claim or none stands in its place.
pub(crate) const fn is_over(status: ClaimStatus) -> bool {
    matches!(
        status,
        ClaimStatus::Paid | ClaimStatus::Rebilled | ClaimStatus::Void
    )
}

pub(crate) const fn stage(status: ClaimStatus) -> Stage {
    use BadgeTone::{Danger, Neutral, Success};

    let (word, label, event, tone) = match status {
        ClaimStatus::Draft => (
            "DRAFT",
            message!("billing.claimStatus.captured"),
            message!("billing.claimEvent.captured"),
            Neutral,
        ),
        ClaimStatus::Scrubbed => (
            "SCRUBBED",
            message!("billing.claimStatus.scrubbed"),
            message!("billing.claimEvent.scrubbed"),
            Neutral,
        ),
        ClaimStatus::Submitted => (
            "SUBMITTED",
            message!("billing.claimStatus.submitted"),
            message!("billing.claimEvent.submitted"),
            Neutral,
        ),
        ClaimStatus::Acknowledged => (
            "ACKNOWLEDGED",
            message!("billing.claimStatus.acknowledged"),
            message!("billing.claimEvent.acknowledged"),
            Neutral,
        ),
        ClaimStatus::Rejected => (
            "REJECTED",
            message!("billing.claimStatus.rejected"),
            message!("billing.claimEvent.rejected"),
            Danger,
        ),
        ClaimStatus::Paid => (
            "PAID",
            message!("billing.claimStatus.paid"),
            message!("billing.claimEvent.paid"),
            Success,
        ),
        ClaimStatus::Partial => (
            "PARTIAL",
            message!("billing.claimStatus.partial"),
            message!("billing.claimEvent.partial"),
            Neutral,
        ),
        ClaimStatus::Denied => (
            "DENIED",
            message!("billing.claimStatus.denied"),
            message!("billing.claimEvent.denied"),
            Danger,
        ),
        ClaimStatus::Rebilled => (
            "REBILLED",
            message!("billing.claimStatus.rebilled"),
            message!("billing.claimEvent.rebilled"),
            Neutral,
        ),
        ClaimStatus::Void => (
            "VOID",
            message!("billing.claimStatus.void"),
            message!("billing.claimEvent.void"),
            Neutral,
        ),
    };
    Stage {
        word,
        label,
        event,
        tone,
    }
}

/// The states on the way of this claim, each with whether it has got there.
///
/// A payer can deny a claim without ever having said that it arrived, and a rejected one was never decided on. So what
/// the claim did not go through is left out, and is not shown as done.
pub(crate) fn way(claim: &ClaimAnswer) -> Vec<(ClaimStatus, bool)> {
    use ClaimStatus::{
        Acknowledged, Denied, Draft, Paid, Partial, Rebilled, Rejected, Scrubbed, Submitted, Void,
    };
    let was_decided = claim.adjudicated_at.is_some();
    let decision = if was_decided { Denied } else { Rejected };
    let ends: &[ClaimStatus] = match claim.status {
        Draft | Scrubbed | Submitted | Acknowledged | Paid => &[Acknowledged, Paid],
        Partial => &[Acknowledged, Partial, Paid],
        Rejected => &[Rejected],
        Denied => &[Acknowledged, Denied],
        Rebilled => &[Acknowledged, decision, Rebilled],
        Void => &[Acknowledged, Void],
    };
    let turned_down = matches!(claim.status, Denied | Rebilled | Void);
    let was_sent = claim.status != Void || claim.submitted_at.is_some();
    let steps: Vec<_> = [Draft, Scrubbed, Submitted]
        .iter()
        .filter(|step| was_sent || **step == Draft)
        .chain(ends)
        .copied()
        .filter(|step| *step != Acknowledged || !turned_down || claim.acknowledged_at.is_some())
        .collect();
    let reached = steps.iter().position(|step| *step == claim.status);
    let is_done = |place: usize| reached.is_some_and(|reached| place <= reached);
    let marked = steps.iter().enumerate();
    marked
        .map(|(place, step)| (*step, is_done(place)))
        .collect()
}

/// What to make of the days a claim has been in its state.
///
/// Two weeks is what payers take. After a month one is late, and after two its money is at risk.
pub(crate) struct Age {
    /// The first day it holds for.
    from: i64,
    /// How the readout calls these days.
    pub(crate) days: Message,
    /// How a row calls them.
    pub(crate) verdict: Message,
    /// What to do about it.
    pub(crate) advice: Message,
    pub(crate) tone: StatusTone,
}

/// The youngest first.
pub(crate) const AGES: [Age; 4] = [
    Age {
        from: 0,
        days: message!("billing.ageingBand.fresh"),
        verdict: message!("billing.claimAge.onTrack"),
        advice: message!("billing.claims.advice.onTrack"),
        tone: StatusTone::Success,
    },
    Age {
        from: 14,
        days: message!("billing.ageingBand.ageing"),
        verdict: message!("billing.claimAge.ageing"),
        advice: message!("billing.claims.advice.ageing"),
        tone: StatusTone::Neutral,
    },
    Age {
        from: 30,
        days: message!("billing.ageingBand.late"),
        verdict: message!("billing.claimAge.over30"),
        advice: message!("billing.claims.advice.chase"),
        tone: StatusTone::Danger,
    },
    Age {
        from: 60,
        days: message!("billing.ageingBand.stale"),
        verdict: message!("billing.claimAge.over60"),
        advice: message!("billing.claims.advice.chase"),
        tone: StatusTone::Danger,
    },
];

/// The place in [`AGES`] of something that has waited for so many days.
pub(crate) fn age(days: i64) -> usize {
    let begun = AGES.iter().take_while(|age| age.from <= days).count();
    begun.saturating_sub(1)
}

/// How many whole days a claim has been in its state. A clock that is a little behind makes it no less than none.
pub(crate) fn days_in_state(claim: &ClaimAnswer, now: Timestamp) -> i64 {
    whole_days(*claim.status_since, now)
}

fn whole_days(from: Timestamp, to: Timestamp) -> i64 {
    (to.duration_since(from).as_hours() / 24).max(0)
}

/// Something that stands against a claim: a check that failed, or the reason of a payer.
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Finding {
    /// The code that the payer or the check has for it.
    pub(crate) code: Option<String>,
    /// The same in a sentence. It is shown in the words it came in, because the payer is asked about it in them.
    pub(crate) text: String,
}

/// What a reason says. It holds one or more findings as "MOD-59: Modifier 59 is required. AUTH-1: No visits remain."
pub(crate) fn findings(reason: &str) -> Vec<Finding> {
    let mut found: Vec<Finding> = Vec::new();
    for word in reason.split_whitespace() {
        let code = word.strip_suffix(':').filter(|word| is_code(word));
        match found.last_mut() {
            Some(finding) if code.is_none() => {
                if !finding.text.is_empty() {
                    finding.text.push(' ');
                }
                finding.text.push_str(word);
            }
            _ => found.push(Finding {
                code: code.map(str::to_owned),
                text: code.map_or_else(|| word.to_owned(), |_| String::new()),
            }),
        }
    }
    found
}

/// Whether a word is a code such as "CO-16", and not the beginning of a sentence such as "Note:".
fn is_code(word: &str) -> bool {
    let is_allowed =
        |letter: char| letter.is_ascii_uppercase() || letter.is_ascii_digit() || letter == '-';
    word.contains('-') && word.chars().all(is_allowed)
}

/// What keeps a draft from being submitted. In every other state the reason is why a claim got there.
pub(crate) fn scrub_errors(claim: &ClaimAnswer) -> Vec<Finding> {
    match &claim.status_reason {
        Some(reason) if claim.status == ClaimStatus::Draft => findings(reason),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(code: Option<&str>, text: &str) -> Finding {
        Finding {
            code: code.map(str::to_owned),
            text: text.to_owned(),
        }
    }

    #[test]
    fn a_state_is_asked_for_in_the_word_of_the_api() {
        for state in STATES {
            assert_eq!(serde_json::json!(state), stage(state).word);
        }
    }

    #[test]
    fn a_day_counts_when_it_is_over() {
        let at = |text: &str| text.parse::<Timestamp>().unwrap();
        let now = at("2026-08-12T10:20:00Z");
        for (since, days) in [
            ("2026-08-12T10:20:00Z", 0),
            ("2026-08-11T10:21:00Z", 0),
            ("2026-08-11T10:20:00Z", 1),
            ("2026-07-10T10:20:00Z", 33),
            // The clock of whoever moved it may be ahead of this one.
            ("2026-08-14T10:20:00Z", 0),
        ] {
            assert_eq!(whole_days(at(since), now), days, "{since}");
        }
    }

    #[test]
    fn a_reason_falls_apart_at_its_codes() {
        let one = "CO-16: The claim is missing the referring provider NPI. Add it and rebill.";
        assert_eq!(
            findings(one),
            [finding(
                Some("CO-16"),
                "The claim is missing the referring provider NPI. Add it and rebill."
            )]
        );
        let two = "MOD-59: Modifier 59 is required. AUTH-EXHAUSTED: No visits remain.";
        assert_eq!(
            findings(two),
            [
                finding(Some("MOD-59"), "Modifier 59 is required."),
                finding(Some("AUTH-EXHAUSTED"), "No visits remain."),
            ]
        );
    }

    #[test]
    fn a_reason_without_a_code_is_one_finding() {
        assert_eq!(
            findings("Note: the office faxed it. See PO-7 for more."),
            [finding(
                None,
                "Note: the office faxed it. See PO-7 for more."
            )]
        );
        assert_eq!(findings("  "), []);
    }

    #[test]
    fn a_fortnight_a_month_and_two_months_are_where_a_claim_gets_older() {
        let ages: Vec<_> = [-1, 0, 13, 14, 29, 30, 59, 60, 400].map(age).into();
        assert_eq!(ages, [0, 0, 0, 1, 1, 2, 2, 3, 3]);
    }
}
