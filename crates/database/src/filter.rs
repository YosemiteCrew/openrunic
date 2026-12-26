//! Which rows are meant, and how that is said in SQL.

use std::ops::Range;

use serde::Serialize;
use serde_json::Value;

/// Conditions on the rows of one table. All of them have to hold, and none at all means every row
/// of the practice.
///
/// A column is always named by the program itself, which the `'static` says, and never by whoever is
/// asking. What they send is only ever a value to compare with, and travels apart from the SQL.
///
/// A moment to compare with has to be an [`Instant`](openrunic_schema::Instant). The columns have no
/// zone, and Postgres drops the one that comes with a text instead of converting it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter(Vec<Condition>);

#[derive(Clone, Debug, PartialEq)]
enum Condition {
    Compare(&'static str, &'static str, Option<String>),
    OneOf(&'static str, Vec<Option<String>>),
    NoneOf(&'static str, Vec<Option<String>>),
    Set(&'static str, bool),
    Either(Vec<Filter>),
}

impl Filter {
    fn and(mut self, condition: Condition) -> Self {
        self.0.push(condition);
        self
    }

    /// The column holds exactly this. Nothing is equal to nothing, so an absent value matches no
    /// row; for a column that is empty there is [`is_set`](Self::is_set).
    #[must_use]
    pub fn is(self, column: &'static str, value: impl Serialize) -> Self {
        self.and(Condition::Compare(column, "=", text(value)))
    }

    /// The column holds exactly this, if anybody asked. What a caller leaves out asks for nothing.
    #[must_use]
    pub fn maybe_is(self, column: &'static str, asked: Option<impl Serialize>) -> Self {
        self.given(asked, |filter, value| filter.is(column, value))
    }

    /// Adds a condition when there is something to compare with, and otherwise leaves it out.
    #[must_use]
    pub fn given<T>(self, asked: Option<T>, add: impl FnOnce(Self, T) -> Self) -> Self {
        match asked {
            Some(value) => add(self, value),
            None => self,
        }
    }

    /// The column holds one of these. None of them is no row at all.
    #[must_use]
    pub fn is_one_of(
        self,
        column: &'static str,
        values: impl IntoIterator<Item = impl Serialize>,
    ) -> Self {
        self.and(Condition::OneOf(
            column,
            values.into_iter().map(text).collect(),
        ))
    }

    /// The column holds something, and none of these.
    #[must_use]
    pub fn is_none_of(
        self,
        column: &'static str,
        values: impl IntoIterator<Item = impl Serialize>,
    ) -> Self {
        self.and(Condition::NoneOf(
            column,
            values.into_iter().map(text).collect(),
        ))
    }

    /// The column holds something, or with `false` nothing.
    #[must_use]
    pub fn is_set(self, column: &'static str, set: bool) -> Self {
        self.and(Condition::Set(column, set))
    }

    /// The column is later than this, or larger.
    #[must_use]
    pub fn after(self, column: &'static str, value: impl Serialize) -> Self {
        self.and(Condition::Compare(column, ">", text(value)))
    }

    /// The column is in the window that starts with `from` and ends before `to`. Either end may be
    /// open. An empty column is in no window.
    #[must_use]
    pub fn within(
        self,
        column: &'static str,
        from: Option<impl Serialize>,
        to: Option<impl Serialize>,
    ) -> Self {
        self.given(from, |filter, from| {
            filter.and(Condition::Compare(column, ">=", text(from)))
        })
        .given(to, |filter, to| {
            filter.and(Condition::Compare(column, "<", text(to)))
        })
    }

    /// The column has this in it somewhere, in capitals or not.
    #[must_use]
    pub fn contains(self, column: &'static str, sought: &str) -> Self {
        let pattern = format!("%{}%", literally(sought));
        self.and(Condition::Compare(column, "ILIKE", Some(pattern)))
    }

    /// The column starts with this, in capitals or not.
    #[must_use]
    pub fn starts_with(self, column: &'static str, sought: &str) -> Self {
        let pattern = format!("{}%", literally(sought));
        self.and(Condition::Compare(column, "ILIKE", Some(pattern)))
    }

    /// At least one of these holds.
    #[must_use]
    pub fn either(self, filters: impl IntoIterator<Item = Self>) -> Self {
        self.and(Condition::Either(filters.into_iter().collect()))
    }
}

/// A value the way Postgres reads it, or nothing for one that is absent.
///
/// Postgres turns the text into whatever the column is: an identifier, a moment, one of the values
/// of an enum. Text that is not one is refused there.
fn text(value: impl Serialize) -> Option<String> {
    match serde_json::to_value(value).ok()? {
        Value::Null => None,
        Value::String(text) => Some(text),
        other => Some(other.to_string()),
    }
}

/// Text with what means something to `ILIKE` made to mean itself.
///
/// Somebody who looks for `100%` or for a stock code with an underscore in it is not asking for
/// every row that has anything at all in that place.
fn literally(sought: &str) -> String {
    let mut pattern = String::with_capacity(sought.len());
    for character in sought.chars() {
        if matches!(character, '\\' | '%' | '_') {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    pattern
}

/// Which way a list goes. A column with nothing in it comes last going up, and first going down.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Order {
    /// From small to large, and from early to late.
    Rising(&'static str),
    /// From large to small, and from late to early.
    Falling(&'static str),
}

/// A statement being put together, and the values that go with it.
#[derive(Debug, Default)]
pub(crate) struct Statement {
    pub sql: String,
    pub values: Vec<Option<String>>,
}

impl Statement {
    pub fn new(sql: String) -> Self {
        Self {
            sql,
            values: Vec::new(),
        }
    }

    pub fn push(&mut self, sql: &str) -> &mut Self {
        self.sql.push_str(sql);
        self
    }

    /// Adds a name. A quote inside it is doubled, so it stays one name whatever it is.
    pub fn name(&mut self, name: &str) -> &mut Self {
        self.push("\"").push(&name.replace('"', "\"\"")).push("\"")
    }

    /// Adds the names of columns, with something before each.
    pub fn names<'a>(&mut self, names: impl IntoIterator<Item = &'a String>) -> &mut Self {
        for (index, name) in names.into_iter().enumerate() {
            self.push(if index == 0 { "" } else { ", " }).name(name);
        }
        self
    }

    /// Adds a value, which stays outside the SQL.
    pub fn value(&mut self, value: Option<String>) -> &mut Self {
        self.values.push(value);
        let position = self.values.len();
        self.push(&format!("${position}"))
    }

    fn values(&mut self, values: &[Option<String>]) -> &mut Self {
        for (index, value) in values.iter().enumerate() {
            self.push(if index == 0 { "" } else { ", " })
                .value(value.clone());
        }
        self
    }

    /// Adds every condition of a filter, each after an `AND`.
    pub fn filter(&mut self, filter: &Filter) -> &mut Self {
        for condition in &filter.0 {
            self.push(" AND ").condition(condition);
        }
        self
    }

    fn condition(&mut self, condition: &Condition) -> &mut Self {
        match condition {
            Condition::Compare(column, operator, value) => self
                .name(column)
                .push(" ")
                .push(operator)
                .push(" ")
                .value(value.clone()),
            Condition::OneOf(_, values) if values.is_empty() => self.push("FALSE"),
            Condition::OneOf(column, values) => {
                self.name(column).push(" IN (").values(values).push(")")
            }
            Condition::NoneOf(column, values) if values.is_empty() => {
                self.condition(&Condition::Set(column, true))
            }
            Condition::NoneOf(column, values) => {
                self.name(column).push(" NOT IN (").values(values).push(")")
            }
            Condition::Set(column, set) => {
                let test = if *set { " IS NOT NULL" } else { " IS NULL" };
                self.name(column).push(test)
            }
            Condition::Either(filters) => {
                self.push("(FALSE");
                for filter in filters {
                    self.push(" OR (TRUE").filter(filter).push(")");
                }
                self.push(")")
            }
        }
    }

    /// Adds the order, and which part of the list is wanted. Rows that are otherwise equal are kept
    /// in the order of their ids, so two pages of one list never share a row or lose one.
    pub fn part(&mut self, order: &[Order], range: Range<u32>) -> &mut Self {
        self.push(" ORDER BY ");
        for order in order {
            match order {
                Order::Rising(column) => self.name(column).push(", "),
                Order::Falling(column) => self.name(column).push(" DESC, "),
            };
        }
        let (skip, take) = (range.start, range.end.saturating_sub(range.start));
        self.push(&format!("\"id\" LIMIT {take} OFFSET {skip}"))
    }
}
