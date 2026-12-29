//! A search: what was asked for, and which page of what is found.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Display,
    ops::RangeInclusive,
    str::FromStr,
};

use openrunic_api_core::{Paging, Problem};
use openrunic_database::Filter;
use openrunic_schema::Issue;
use url::form_urlencoded;

use crate::parameter::Parameter;

/// How many resources a page has at most.
pub(crate) const COUNT: &str = "_count";

/// How many come before it.
pub(crate) const OFFSET: &str = "_offset";

/// A search that can be carried out.
#[derive(Debug)]
pub struct Search {
    asked: Vec<(&'static Parameter, String)>,
    count: u32,
    offset: u64,
}

impl Search {
    /// Reads what was sent after the question mark.
    ///
    /// Nothing in it is ignored. Whoever asks for the results of today and gets those of every day,
    /// because the server does not know the word, would take them for what was asked for.
    pub(crate) fn read(parameters: &'static [Parameter], query: &str) -> Result<Self, Problem> {
        let sent: Vec<(String, String)> = form_urlencoded::parse(query.as_bytes())
            .into_owned()
            .collect();
        let mut times: BTreeMap<&str, u32> = BTreeMap::new();
        for (name, _) in &sent {
            *times.entry(name).or_default() += 1;
        }
        let parameter = |name: &str| parameters.iter().find(|known| known.name == name);
        let is_unknown = |name: &str| ![COUNT, OFFSET].contains(&name) && parameter(name).is_none();

        let unknown = "not a supported search parameter";
        refuse(&sent, "not-supported", unknown, |name, _| is_unknown(name))?;
        refuse(&sent, "not-supported", "sent more than once", |name, _| {
            times.get(name).is_some_and(|times| *times > 1)
        })?;
        refuse(&sent, "invalid", "present but empty", |_, value| {
            value.is_empty()
        })?;
        let null = "Invalid string: must not contain a null character";
        refuse(&sent, "invalid", null, |_, value| value.contains('\0'))?;

        let count = whole(&sent, COUNT, 25, 1..=100)?;
        // The largest number that every program reads as the same one.
        let offset: u64 = whole(&sent, OFFSET, 0, 0..=(1 << 53) - 1)?;
        if !offset.is_multiple_of(u64::from(count)) {
            return Err(unreadable().at(OFFSET, "expected a page-aligned offset"));
        }
        let asked = sent
            .into_iter()
            .filter_map(|(name, value)| Some((parameter(&name)?, value)));
        Ok(Self {
            asked: asked.collect(),
            count,
            offset,
        })
    }

    /// Whether it is narrowed by this parameter.
    #[must_use]
    pub fn is_by(&self, parameter: &str) -> bool {
        self.asked.iter().any(|(asked, _)| asked.name == parameter)
    }

    /// Which rows it is about.
    pub(crate) fn filter(&self) -> Result<Filter, Problem> {
        let mut asked = self.asked.iter();
        asked.try_fold(Filter::default(), |filter, (parameter, sought)| {
            parameter.narrow(filter, sought)
        })
    }

    /// Which page of them.
    pub(crate) fn paging(&self) -> Paging {
        Paging {
            page: self.offset / u64::from(self.count) + 1,
            page_size: self.count,
            ..Paging::default()
        }
    }

    /// Where this page is and where the ones beside it are, for a program that turns the pages without
    /// knowing how that is written.
    pub(crate) fn links(&self, address: &str, total: u64) -> Vec<(&'static str, String)> {
        let link = |offset: u64| {
            let (count, offset) = (self.count.to_string(), offset.to_string());
            let asked = self.asked.iter();
            let asked = asked.map(|(parameter, sought)| (parameter.name, sought.as_str()));
            let mut sent: Vec<(&str, &str)> = asked.collect();
            sent.extend([(COUNT, count.as_str()), (OFFSET, offset.as_str())]);
            // In the same order whatever the order it was asked in, so that one page has one address.
            sent.sort_unstable();
            let query = form_urlencoded::Serializer::new(String::new())
                .extend_pairs(sent)
                .finish();
            format!("{address}?{query}")
        };
        let next = self.offset + u64::from(self.count);
        let links = [
            ("self", Some(self.offset)),
            ("next", Some(next).filter(|next| *next < total)),
            ("previous", self.offset.checked_sub(self.count.into())),
        ];
        let links = links.into_iter();
        links
            .filter_map(|(relation, offset)| Some((relation, link(offset?))))
            .collect()
    }
}

fn unreadable() -> Problem {
    Problem::malformed("This search cannot be read.")
}

/// Refuses a search when this is so for something that was sent, and names each of them once.
pub(crate) fn refuse(
    sent: &[(String, String)],
    code: &'static str,
    message: &str,
    is_so: impl Fn(&str, &str) -> bool,
) -> Result<(), Problem> {
    let mut named = BTreeSet::new();
    let wrong = sent.iter().filter(|(name, value)| is_so(name, value));
    let issues: Vec<_> = wrong
        .filter(|(name, _)| named.insert(name))
        .map(|(name, _)| Issue {
            path: name.clone(),
            message: message.to_owned(),
        })
        .collect();
    if issues.is_empty() {
        return Ok(());
    }
    Err(unreadable().with(issues).coded(code))
}

/// A whole number, or the usual one when none was sent.
fn whole<T: Copy + Display + FromStr + PartialOrd>(
    sent: &[(String, String)],
    name: &str,
    usual: T,
    allowed: RangeInclusive<T>,
) -> Result<T, Problem> {
    let Some((_, text)) = sent.iter().find(|(other, _)| other == name) else {
        return Ok(usual);
    };
    let digits = Some(text).filter(|text| text.bytes().all(|byte| byte.is_ascii_digit()));
    let number = digits.and_then(|digits| digits.parse().ok());
    let number = number.filter(|number| allowed.contains(number));
    number.ok_or_else(|| {
        let (least, most) = (allowed.start(), allowed.end());
        unreadable().at(name, format!("expected an integer in [{least}, {most}]"))
    })
}
