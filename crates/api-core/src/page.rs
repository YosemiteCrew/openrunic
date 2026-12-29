//! Lists: which part was asked for, and the answer that carries it.

use std::ops::Range;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Which page of a list, and how long a page is. Every query of a list has these two, written as
/// `#[serde(flatten)] pub paging: Paging`.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Paging {
    /// The number of the page. The first is 1.
    #[serde(default = "first")]
    #[schemars(range(min = 1))]
    pub page: u64,
    /// How many rows one page has at most.
    #[serde(default = "usual")]
    #[schemars(range(min = 1, max = 100))]
    pub page_size: u32,
    /// Whether rows in closed charts or accounts are left out and counted in `leftOut`. Without it one of them keeps the
    /// whole page back, with a 404. A question that names a patient, or something in one chart such as a visit, is kept back all the
    /// same. A list that nobody has to look after anybody for, such as the appointments, takes no notice of this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leave_out_closed: Option<Flag>,
}

const fn first() -> u64 {
    1
}

const fn usual() -> u32 {
    25
}

impl Default for Paging {
    fn default() -> Self {
        Self {
            page: first(),
            page_size: usual(),
            leave_out_closed: None,
        }
    }
}

impl Paging {
    /// Which rows of the whole list are on the page. Beyond the last that can be counted there are
    /// none.
    pub(crate) fn rows(self) -> Range<u32> {
        let before = self
            .page
            .saturating_sub(1)
            .saturating_mul(self.page_size.into());
        let from = u32::try_from(before).unwrap_or(u32::MAX);
        from..from.saturating_add(self.page_size)
    }
}

/// Up or down.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// The smallest, the earliest, or A first.
    #[default]
    Asc,
    /// The other way round.
    Desc,
}

impl Direction {
    /// A column in this direction.
    #[must_use]
    pub const fn of(self, column: &'static str) -> openrunic_database::Order {
        match self {
            Self::Asc => openrunic_database::Order::Rising(column),
            Self::Desc => openrunic_database::Order::Falling(column),
        }
    }
}

/// Yes or no in a query string.
///
/// It is two words and not a JSON `true`, because everything in an address is text.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Flag {
    /// Yes.
    True,
    /// No.
    False,
}

impl From<Flag> for bool {
    fn from(flag: Flag) -> Self {
        flag == Flag::True
    }
}

impl From<bool> for Flag {
    fn from(yes: bool) -> Self {
        if yes { Self::True } else { Self::False }
    }
}

/// One page of a list.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    /// The rows on it.
    pub data: Vec<T>,
    /// Which page it is, and of how many.
    pub page: Pages,
    /// How many more rows there are in charts that are closed to whoever asks. It is there when they were to be left out,
    /// and only for a list where one of them would have kept the others back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_out: Option<u64>,
}

/// Which page this is, and of how many.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pages {
    /// The number of this page. The first is 1.
    #[schemars(range(min = 1))]
    pub page: u64,
    /// How many rows a page has at most.
    #[schemars(range(min = 1))]
    pub page_size: u32,
    /// How many rows there are on all pages together.
    pub total: u64,
    /// How many pages there are. An empty list has one.
    #[schemars(range(min = 1))]
    pub total_pages: u64,
}

impl<T> Page<T> {
    /// One page of a list that has this many rows altogether.
    pub(crate) fn new(data: Vec<T>, paging: Paging, total: u64) -> Self {
        let Paging {
            page, page_size, ..
        } = paging;
        let total_pages = total.div_ceil(page_size.max(1).into()).max(1);
        Self {
            data,
            page: Pages {
                page,
                page_size,
                total,
                total_pages,
            },
            left_out: None,
        }
    }

    /// Everything there is, on one page, for a list that is short by nature and has no pages to turn: the
    /// lines of a claim. The page has room for this many, and for all of them when there are more, so
    /// nothing is ever left out.
    #[must_use]
    pub fn whole(data: Vec<T>, room: u32) -> Self {
        let rows = u32::try_from(data.len()).unwrap_or(u32::MAX);
        let paging = Paging {
            page_size: rows.max(room),
            ..Paging::default()
        };
        Self::new(data, paging, rows.into())
    }

    /// The same page with something else in it, such as the answer that is made of a row.
    pub fn map<U>(self, turn: impl FnMut(T) -> U) -> Page<U> {
        Page {
            data: self.data.into_iter().map(turn).collect(),
            page: self.page,
            left_out: self.left_out,
        }
    }
}

impl<T> std::ops::Deref for Page<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.data
    }
}
