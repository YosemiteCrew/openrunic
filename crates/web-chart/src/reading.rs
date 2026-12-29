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
    /// What is normal in the words of the lab, where there are no two limits.
    normal: Option<&'a str>,
    flag: AbnormalFlag,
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
            flag: analyte.judged().unwrap_or(AbnormalFlag::Normal),
            marked: message!("results.reading.flagged"),
        }
    }
}

impl<'a> From<&'a ObservationAnswer> for Measured<'a> {
    fn from(observation: &'a ObservationAnswer) -> Self {
        // Nobody at the practice marks what they measure. A program that sends it can.
        let flag = judged(
            AbnormalFlag::Normal,
            observation.interpretation_code.as_deref(),
            observation.value_number,
            (observation.reference_low, observation.reference_high),
        );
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
            flag: flag.unwrap_or(AbnormalFlag::Normal),
            marked: message!("chart.reading.flagged"),
        }
    }
}

impl Measured<'_> {
    fn reading(&self) -> Reading<'_> {
        Reading {
            label: self.label,
            value: self.number,
            text: self.text,
            unit: self.unit.as_deref().unwrap_or_default(),
            low: self.low,
            high: self.high,
        }
    }

    /// The value without its unit.
    pub fn value(&self, t: Language) -> String {
        let is_said = self.number.is_some_and(f64::is_finite) || self.text.is_some();
        match self.answer.filter(|_| !is_said) {
            Some(true) => say!(t, "chart.reading.yes").to_owned(),
            Some(false) => say!(t, "chart.reading.no").to_owned(),
            None => self.reading().value(t),
        }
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
        let limits = Reading {
            value: Some(0.0),
            ..self.reading()
        }
        .normal(t);
        let limits = limits.map(|limits| limits.trim_end().to_owned());
        limits
            .or_else(|| self.normal.map(str::to_owned))
            .unwrap_or_else(|| say!(t, "common.notRecorded").to_owned())
    }

    /// Whether it is normal, in a word or two. What the lab has marked is said even when the limits do not show it, or
    /// when there are none: it knows more about its method than two numbers do.
    pub fn states(&self, t: Language) -> Vec<(BadgeTone, &'static str)> {
        let reading = self.reading();
        let range = reading.range();
        let marked = match (self.flag, range) {
            (AbnormalFlag::Critical, _) => Some(say!(t, "results.flag.critical")),
            (AbnormalFlag::Abnormal, Range::In | Range::Unknown | Range::Absent) => {
                Some(t.text(self.marked))
            }
            (AbnormalFlag::Abnormal, Range::Above | Range::Below) | (AbnormalFlag::Normal, _) => {
                None
            }
        };
        let marked = marked.map(|words| (BadgeTone::Danger, words));
        let compared = match range {
            Range::Unknown | Range::Absent if marked.is_some() => None,
            Range::Absent if self.text.is_some() || self.answer.is_some() => {
                Some((BadgeTone::Neutral, say!(t, "clinical.range.none")))
            }
            range => Some((range.tone(), reading.word(t))),
        };
        compared.into_iter().chain(marked).collect()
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
