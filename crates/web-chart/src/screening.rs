//! The check of a medicine against what the chart knows about the patient, before it is recorded.
//!
//! The API does the check. What stands here is what becomes of its answer: something that speaks against the medicine is
//! a question that somebody has to answer, and so is a check that could not be made.

use maud::{Html, html};
use openrunic_api_medications::path;
use openrunic_api_medications::screening::{Finding, MedicationToScreen, ScreeningAnswer};
use openrunic_app_core::{Answer, Change, Failure, Form};
use openrunic_database::tables::clinical::{AllergyCriticality, MedicationStatementStatus};
use openrunic_i18n::{Language, say};
use openrunic_ui::{Badge, BadgeTone, Button, ButtonVariant, Control, Modal, ModalWidth, Press};

use crate::codes::Step;
use crate::record::or_missing;

/// What stands in the form for a check that could not be made. No finding reads like this.
const NOT_CHECKED: &str = "not-checked";

/// What came of the check.
pub(crate) enum Check {
    /// They do not take it, so there is nothing to hold against it.
    None,
    Done(ScreeningAnswer),
    Failed(Failure),
}

/// Whether somebody takes a medicine, or is about to.
pub(crate) const fn is_taken(status: MedicationStatementStatus) -> bool {
    matches!(
        status,
        MedicationStatementStatus::Active | MedicationStatementStatus::Intended
    )
}

impl Check {
    pub async fn of<F>(change: &Change<F>, medicine: &MedicationToScreen) -> Answer<Self> {
        let answer = change.check(path::SCREEN, medicine).await;
        Ok(match or_missing(answer)? {
            Ok(answer) => Self::Done(answer),
            Err(failure) => Self::Failed(failure),
        })
    }

    /// Everything that somebody has to have read before it is recorded.
    fn objections(&self) -> Vec<&str> {
        match self {
            Self::None => Vec::new(),
            Self::Done(answer) => answer
                .findings
                .iter()
                .map(|one| one.message.as_str())
                .collect(),
            Self::Failed(_) => vec![NOT_CHECKED],
        }
    }

    /// Whether it may be recorded: nothing speaks against it, or somebody has said "all the same" with every single
    /// objection in front of them. One that has come up since is asked about again.
    pub fn is_settled(&self, step: Step, read: &[String]) -> bool {
        let objections = self.objections();
        let was_read = |one: &&str| read.iter().any(|read| read == one);
        objections.is_empty() || (step == Step::Anyway && objections.iter().all(was_read))
    }

    /// What the next page says about it. That nothing was found is only worth something with what was looked for.
    pub fn words(&self, t: Language) -> String {
        match self {
            Self::None => String::new(),
            Self::Failed(_) => say!(t, "chart.check.notMade").to_owned(),
            Self::Done(answer) if answer.findings.is_empty() => {
                format!(
                    "{} {}",
                    say!(t, "chart.check.nothingFound"),
                    scope(t, answer)
                )
            }
            Self::Done(_) => say!(t, "chart.check.overruled").to_owned(),
        }
    }

    /// The question whether to record it all the same.
    pub fn question<V>(&self, t: Language, form: &Form<'_, V>) -> Html {
        let (title, description, what) = match self {
            Self::None => return Html::default(),
            Self::Done(answer) => (
                say!(t, "chart.check.found.title"),
                say!(t, "chart.check.found.message").to_owned(),
                html! {
                    ul class="or-chart-list" { @for one in &answer.findings { (finding(t, one)) } }
                    p class="or-caption" { (scope(t, answer)) }
                },
            ),
            Self::Failed(failure) => (
                say!(t, "chart.check.failed.title"),
                failure.explained(t, say!(t, "chart.subject.check")).1,
                html! { p class="or-body" { (say!(t, "chart.check.failed.message")) } },
            ),
        };
        let back = Press::SubmitAs {
            name: "step",
            value: "change",
        };
        html! {
            (Modal {
                title,
                description: &description,
                alert: true,
                width: ModalWidth::Decision,
                close: Some(Control { label: say!(t, "common.close"), press: back }),
                body: Some(html! {
                    @for one in self.objections() { input type="hidden" name="read" value=(one); }
                    (what)
                    (form.summary(t))
                }),
                footer: Some(html! {
                    (Button {
                        label: say!(t, "chart.check.back"),
                        variant: ButtonVariant::Ghost,
                        press: back,
                        closes: true,
                        ..Button::default()
                    })
                    (Button {
                        label: say!(t, "chart.check.anyway"),
                        variant: ButtonVariant::Danger,
                        press: Press::SubmitAs { name: "step", value: "anyway" },
                        ..Button::default()
                    })
                }),
                ..Modal::default()
            })
        }
    }
}

fn finding(t: Language, finding: &Finding) -> Html {
    let label = match finding.criticality {
        AllergyCriticality::High => say!(t, "chart.criticality.high"),
        AllergyCriticality::Low => say!(t, "chart.criticality.low"),
        AllergyCriticality::UnableToAssess => say!(t, "chart.criticality.unableToAssess"),
    };
    let is_high = finding.criticality == AllergyCriticality::High;
    let tone = if is_high {
        BadgeTone::Danger
    } else {
        BadgeTone::Neutral
    };
    html! {
        li class="or-chart-item" {
            p class="or-chart-item__title" { (finding.message) }
            p class="or-chart-item__meta" { (Badge { label, tone, ..Badge::default() }) }
        }
    }
}

/// What was looked at, and what was not.
fn scope(t: Language, answer: &ScreeningAnswer) -> String {
    let names = |names: &[String]| {
        let names: Vec<_> = names.iter().map(|name| check_name(t, name)).collect();
        t.list(&names)
    };
    let checked = say!(t, "chart.check.checked", what = names(&answer.checked));
    if answer.not_checked.is_empty() {
        return checked;
    }
    let not_checked = say!(
        t,
        "chart.check.notChecked",
        what = names(&answer.not_checked)
    );
    format!("{checked} {not_checked}")
}

/// What people call a check. One that is new to this page has the name that the API gives it.
fn check_name(t: Language, name: &str) -> &str {
    match name {
        "allergy" => say!(t, "chart.check.allergy"),
        "drug-drug" => say!(t, "chart.check.interactions"),
        "duplicate-therapy" => say!(t, "chart.check.duplicate"),
        "dose-range" => say!(t, "chart.check.dose"),
        "pregnancy" => say!(t, "chart.check.pregnancy"),
        other => other,
    }
}
