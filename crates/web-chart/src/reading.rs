//! One value that was measured, with everything that has to be said with it: its unit, what is normal, and what the lab
//! thinks of it.

use maud::{Html, html};
use openrunic_api_clinical::observations::ObservationAnswer;
use openrunic_api_orders::results::AnalyteAnswer;
use openrunic_app_core::format::{self, Range, Reading};
use openrunic_database::tables::orders::AbnormalFlag;
use openrunic_i18n::{Language, say};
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
            flag: analyte.abnormal_flag,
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
            flag: AbnormalFlag::Normal,
        }
    }
}

impl Measured<'_> {
    fn reading(&self) -> Reading<'_> {
        Reading {
            label: self.label,
            value: self.number,
            unit: self.unit.as_deref().unwrap_or_default(),
            low: self.low,
            high: self.high,
        }
    }

    /// The value without its unit. A text beside a number stays, because "500" and ">500" are not the same.
    pub fn value(&self, t: Language) -> String {
        let number = self.number.filter(|number| number.is_finite());
        match (number, self.text) {
            (None, Some(text)) => text.to_owned(),
            (Some(number), Some(text)) if text != number.to_string() => {
                format!("{number} ({text})")
            }
            (None, None) if self.answer == Some(true) => say!(t, "chart.reading.yes").to_owned(),
            (None, None) if self.answer == Some(false) => say!(t, "chart.reading.no").to_owned(),
            _ => self.reading().value(t),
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
        let is_outside = matches!(range, Range::Above | Range::Below);
        let marked = match self.flag {
            AbnormalFlag::Critical => Some(say!(t, "results.flag.critical")),
            AbnormalFlag::Abnormal if !is_outside => Some(say!(t, "results.flag.abnormal")),
            AbnormalFlag::Abnormal | AbnormalFlag::Normal => None,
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
