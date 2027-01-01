//! One value that was measured, with everything that has to be said with it: its unit, what is normal, and what the lab
//! thinks of it.

use maud::{Html, html};
use openrunic_api_clinical::observations::ObservationAnswer;
use openrunic_api_orders::results::{AnalyteAnswer, judged};
use openrunic_app_core::format::{self, Range, Reading};
use openrunic_database::tables::orders::AbnormalFlag;
use openrunic_i18n::{Language, Message, message, say};
use openrunic_ui::{BadgeTone, StatusTone, VitalStat};

/// A value from the lab or from the scales.
pub(crate) struct Measured<'a> {
    label: &'a str,
    number: Option<f64>,
    /// What stands there when it is no number, such as "Positive" or "<0.01".
    text: Option<&'a str>,
    /// What stands there when it is a yes or a no.
    answer: Option<bool>,
    unit: Option<String>,
    low: Option<f64>,
    high: Option<f64>,
    /// What is normal in the words of the lab.
    normal: Option<&'a str>,
    /// How far from normal it is by the flag or the code of the lab, whatever its limits tell. `None` when neither says it.
    judged: Option<AbnormalFlag>,
    /// How the lab reads it, as a code. It can say something about the number as well.
    code: Option<&'a str>,
    /// What is said of one that is marked and not out of its limits. It can be within them, because they do not know what
    /// the value was yesterday. Or there are none.
    marked: Message,
}

impl<'a> From<&'a AnalyteAnswer> for Measured<'a> {
    fn from(analyte: &'a AnalyteAnswer) -> Self {
        Self {
            label: &analyte.display,
            number: analyte.value_number,
            text: analyte
                .value_text
                .as_deref()
                .or(analyte.value_code.as_deref()),
            answer: None,
            unit: analyte.unit.as_deref().map(format::unit),
            low: analyte.reference_low,
            high: analyte.reference_high,
            normal: analyte.reference_range_text.as_deref(),
            judged: judged(
                analyte.abnormal_flag,
                analyte.interpretation_code.as_deref(),
                None,
            ),
            code: analyte.interpretation_code.as_deref(),
            marked: message!("results.reading.flagged"),
        }
    }
}

impl<'a> From<&'a ObservationAnswer> for Measured<'a> {
    fn from(observation: &'a ObservationAnswer) -> Self {
        Self {
            label: &observation.display,
            number: observation.value_number,
            text: observation
                .value_text
                .as_deref()
                .or(observation.value_code.as_deref()),
            answer: observation.value_boolean,
            unit: observation.unit.as_deref().map(format::unit),
            low: observation.reference_low,
            high: observation.reference_high,
            normal: None,
            // Nobody at the practice marks what they measure. A program that sends it can.
            judged: judged(
                AbnormalFlag::Normal,
                observation.interpretation_code.as_deref(),
                None,
            ),
            code: observation.interpretation_code.as_deref(),
            marked: message!("chart.reading.flagged"),
        }
    }
}

impl Measured<'_> {
    fn reading(&self, t: Language) -> Reading<'_> {
        let is_number = self.number.is_some_and(f64::is_finite);
        let answer = match self.answer.filter(|_| !is_number) {
            Some(true) => Some(say!(t, "chart.reading.yes")),
            Some(false) => Some(say!(t, "chart.reading.no")),
            None => None,
        };
        Reading {
            label: self.label,
            value: self.number,
            text: self.text.or(answer),
            code: self.code,
            unit: self.unit.as_deref().unwrap_or_default(),
            low: self.low,
            high: self.high,
            said: self.normal,
        }
    }

    /// The value without its unit.
    pub fn value(&self, t: Language) -> String {
        self.reading(t).value(t)
    }

    /// The unit, or that nobody has written it down: a number without one could be anything. What is said in words needs
    /// none.
    pub fn unit(&self, t: Language) -> &str {
        match (&self.unit, self.number) {
            (Some(unit), _) => unit,
            (None, Some(_)) => say!(t, "chart.reading.noUnit"),
            (None, None) => "",
        }
    }

    /// Both together: "11.2 g/dL".
    pub fn text(&self, t: Language) -> String {
        format!("{} {}", self.value(t), self.unit(t))
            .trim_end()
            .to_owned()
    }

    /// What is normal: "12 to 15.5 g/dL", or the words of the lab.
    pub fn normal(&self, t: Language) -> String {
        let nobody_knows = || say!(t, "common.notRecorded").to_owned();
        self.reading(t).normal(t).unwrap_or_else(nobody_knows)
    }

    /// Whether it is normal, in a word or two. What the lab has marked is said even when the limits do not show it, or
    /// when there are none: it knows more about its method than two numbers do. So does the lab that calls a value normal
    /// which nobody else can compare with anything.
    pub fn states(&self, t: Language) -> Vec<(BadgeTone, &'static str)> {
        let reading = self.reading(t);
        let range = reading.range();
        let is_out = matches!(range, Range::Above | Range::Below);
        let is_open = matches!(range, Range::Unknown | Range::Unjudged);
        let judged = match self.judged {
            Some(AbnormalFlag::Critical) => {
                Some((BadgeTone::Danger, say!(t, "results.flag.critical")))
            }
            Some(AbnormalFlag::Abnormal) if !is_out => {
                Some((BadgeTone::Danger, t.text(self.marked)))
            }
            Some(AbnormalFlag::Normal) if is_open => {
                Some((BadgeTone::Success, say!(t, "results.flag.normal")))
            }
            _ => None,
        };
        let compared = match range {
            Range::Unknown | Range::Unjudged | Range::Absent if judged.is_some() => None,
            range => Some((range.tone(), reading.word(t))),
        };
        compared.into_iter().chain(judged).collect()
    }

    /// The value as a readout, with the day on which it was taken.
    pub fn readout(&self, t: Language, taken: &str) -> Html {
        let states = self.states(t);
        let is = |tone| states.iter().any(|(one, _)| *one == tone);
        let words: Vec<_> = states.iter().map(|(_, words)| *words).collect();
        html! {
            (VitalStat {
                label: self.label,
                value: html! { (self.value(t)) },
                unit: self.unit(t),
                state: if is(BadgeTone::Danger) {
                    StatusTone::Danger
                } else if is(BadgeTone::Success) {
                    StatusTone::Success
                } else {
                    StatusTone::Neutral
                },
                state_label: &words.join(", "),
                captured_at: taken,
                ..VitalStat::default()
            })
        }
    }
}
