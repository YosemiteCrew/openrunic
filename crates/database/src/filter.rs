//! Which rows are meant, and how that is said in SQL.

use std::ops::Range;

use serde::Serialize;
use serde_json::Value;

use crate::tables::Table;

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
    /// Two columns of the same row, with the operator between them.
    Beside(&'static str, &'static str, &'static str),
    OneOf(&'static str, Vec<String>),
    /// The same, whatever blanks there are around what the column holds.
    Trimmed(&'static str, Vec<String>),
    NoneOf(&'static str, Vec<String>),
    Set(&'static str, bool),
    Either(Vec<Filter>),
    Except(Filter),
    /// The column, the table it points at and that table's column for the practice.
    Whose(&'static str, [&'static str; 2], Filter),
    /// Whether there is such a row at all, a column of another table, that table and its column for the practice.
    Named(bool, &'static str, [&'static str; 2], Filter),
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
            values.into_iter().filter_map(text).collect(),
        ))
    }

    /// The column holds one of these, with or without blanks around it.
    #[must_use]
    pub fn is_one_of_trimmed(
        self,
        column: &'static str,
        values: impl IntoIterator<Item = &'static str>,
    ) -> Self {
        let values = values.into_iter().map(str::to_owned).collect();
        self.and(Condition::Trimmed(column, values))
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
            values.into_iter().filter_map(text).collect(),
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

    /// The column compares like this with another one of the same row: `"<"` for a number that is below its limit. A column
    /// with nothing in it compares with none.
    #[must_use]
    pub fn beside(self, column: &'static str, operator: &'static str, other: &'static str) -> Self {
        self.and(Condition::Beside(column, operator, other))
    }

    /// The column has this in it somewhere, in capitals or not.
    #[must_use]
    pub fn contains(self, column: &'static str, sought: &str) -> Self {
        let pattern = format!("%{}%", literally(sought));
        self.and(Condition::Compare(column, "ILIKE", Some(pattern)))
    }

    /// Each word of this is in one of these columns somewhere. A list writes a name as "Lee, Anna", and no column holds both
    /// words of it.
    #[must_use]
    pub fn has_words(mut self, columns: &[&'static str], sought: &str) -> Self {
        let words = sought.split(|sign: char| sign == ',' || sign.is_whitespace());
        for word in words.filter(|word| !word.is_empty()) {
            let within = |column: &&'static str| Self::default().contains(column, word);
            self = self.either(columns.iter().map(within));
        }
        self
    }

    /// The column starts with this, in capitals or not.
    #[must_use]
    pub fn starts_with(self, column: &'static str, sought: &str) -> Self {
        let pattern = format!("{}%", literally(sought));
        self.and(Condition::Compare(column, "ILIKE", Some(pattern)))
    }

    /// The values this names for a column, with [`is`](Self::is) or [`is_one_of`](Self::is_one_of).
    ///
    /// For whoever has to know what is being asked for before it is asked, such as whether
    /// somebody may see a site they name. What is inside [`either`](Self::either), [`except`](Self::except) or a condition
    /// on another table is not among them.
    pub fn names(&self, column: &str) -> impl Iterator<Item = &str> {
        let conditions = self.0.iter().flat_map(move |condition| match condition {
            Condition::Compare(of, "=", value) if *of == column => value.as_slice(),
            Condition::OneOf(of, values) if *of == column => values,
            _ => &[],
        });
        conditions.map(String::as_str)
    }

    /// The column names a row of another table for which this holds: the visits whose appointment is
    /// tomorrow.
    #[must_use]
    pub fn whose<T: Table>(self, column: &'static str, filter: Self) -> Self {
        self.and(Condition::Whose(column, [T::NAME, T::PRACTICE], filter))
    }

    /// A row of another table for which this holds names this one in that column: the reports that a critical value
    /// belongs to.
    #[must_use]
    pub fn named_by<T: Table>(self, column: &'static str, filter: Self) -> Self {
        let other = [T::NAME, T::PRACTICE];
        self.and(Condition::Named(true, column, other, filter))
    }

    /// No row of another table for which this holds names this one in that column: the charges that no
    /// line of a claim is about.
    #[must_use]
    pub fn unnamed_by<T: Table>(self, column: &'static str, filter: Self) -> Self {
        let other = [T::NAME, T::PRACTICE];
        self.and(Condition::Named(false, column, other, filter))
    }

    /// At least one of these holds.
    #[must_use]
    pub fn either(self, filters: impl IntoIterator<Item = Self>) -> Self {
        self.and(Condition::Either(filters.into_iter().collect()))
    }

    /// This does not hold. It does not either when it compares a column that has nothing in it, so such a row stays.
    #[must_use]
    pub fn except(self, filter: Self) -> Self {
        self.and(Condition::Except(filter))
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

/// Several values as one, the way Postgres writes a list. A statement has room for 65,535 values,
/// and a practice can have more patients than that.
fn list(values: &[String]) -> String {
    let quoted = values.iter().map(|value| {
        let value = value.replace('\\', r"\\").replace('"', r#"\""#);
        format!("\"{value}\"")
    });
    let quoted: Vec<_> = quoted.collect();
    format!("{{{}}}", quoted.join(","))
}

/// Every blank that [`str::trim`] takes away. Postgres takes away the one between words, unless it is told.
fn blanks() -> String {
    // The last one there is has this number.
    ('\0'..='\u{3000}')
        .filter(|sign| sign.is_whitespace())
        .collect()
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
    /// First what has nothing in the column, and then like `Rising`.
    EmptyThenRising(&'static str),
    /// Like `Falling`, and last what has nothing in the column.
    FallingThenEmpty(&'static str),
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

    /// Adds every condition of a filter on the rows that this statement calls `t`, each after an
    /// `AND`.
    pub fn filter(&mut self, filter: &Filter) -> &mut Self {
        self.conditions("t", filter)
    }

    fn conditions(&mut self, table: &str, filter: &Filter) -> &mut Self {
        for condition in &filter.0 {
            self.push(" AND ").condition(table, condition);
        }
        self
    }

    /// Adds a column, and which table it is in. Postgres would look for one that the table of an
    /// inner question does not have in the outer one, and compare with that instead.
    fn column(&mut self, table: &str, column: &str) -> &mut Self {
        self.name(table).push(".").name(column)
    }

    fn condition(&mut self, table: &str, condition: &Condition) -> &mut Self {
        match condition {
            Condition::Compare(column, operator, value) => self
                .column(table, column)
                .push(" ")
                .push(operator)
                .push(" ")
                .value(value.clone()),
            Condition::Beside(column, operator, other) => self
                .column(table, column)
                .push(" ")
                .push(operator)
                .push(" ")
                .column(table, other),
            Condition::OneOf(column, values) => self
                .column(table, column)
                .push(" = ANY (")
                .value(Some(list(values)))
                .push(")"),
            Condition::Trimmed(column, values) => self
                .push("btrim(")
                .column(table, column)
                .push(", ")
                .value(Some(blanks()))
                .push(") = ANY (")
                .value(Some(list(values)))
                .push(")"),
            Condition::NoneOf(column, values) => {
                // By itself, the second half holds for an empty column when the list is empty.
                self.condition(table, &Condition::Set(column, true))
                    .push(" AND ");
                self.column(table, column)
                    .push(" <> ALL (")
                    .value(Some(list(values)))
                    .push(")")
            }
            Condition::Set(column, set) => {
                let test = if *set { " IS NOT NULL" } else { " IS NULL" };
                self.column(table, column).push(test)
            }
            Condition::Either(filters) => {
                self.push("(FALSE");
                for filter in filters {
                    self.push(" OR (TRUE").conditions(table, filter).push(")");
                }
                self.push(")")
            }
            Condition::Whose(column, other, filter) => {
                self.column(table, column).push(" IN (SELECT \"id\"");
                let inner = self.from(other, table);
                self.conditions(&inner, filter).push(")")
            }
            Condition::Except(filter) => {
                self.push("(TRUE").conditions(table, filter);
                self.push(") IS NOT TRUE")
            }
            Condition::Named(is_there, column, other, filter) => {
                let test = if *is_there { "EXISTS" } else { "NOT EXISTS" };
                self.push(test).push(" (SELECT");
                let inner = self.from(other, table);
                self.push(" AND ")
                    .column(&inner, column)
                    .push(" = ")
                    .column(table, "id")
                    .conditions(&inner, filter)
                    .push(")")
            }
        }
    }

    /// Adds which rows a question inside another one is about: those of a table that belong to the same practice as the
    /// row around it. Answers with the name that they have in there, which is one letter longer than the one outside. So
    /// a table that is asked about inside a question about itself is not taken for that one.
    ///
    /// It compares with the row right around it and not with the outermost one. Only then does Postgres answer the inner
    /// question once for all rows. Otherwise it asks it again for every row, which takes minutes where there are years of
    /// claims.
    fn from(&mut self, [other, practice]: &[&str; 2], table: &str) -> String {
        let inner = format!("{table}t");
        self.push(" FROM ").name(other).push(" AS ").name(&inner);
        self.push(" WHERE ").column(&inner, practice);
        self.push(" = ").column(table, "tenantId");
        inner
    }

    /// Adds the order, and which part of the list is wanted. Rows that are otherwise equal are kept
    /// in the order of their ids, so two pages of one list never share a row or lose one.
    pub fn part(&mut self, order: &[Order], range: Range<u32>) -> &mut Self {
        self.push(" ORDER BY ");
        for order in order {
            let (column, direction) = match order {
                Order::Rising(column) => (column, ", "),
                Order::Falling(column) => (column, " DESC, "),
                Order::EmptyThenRising(column) => (column, " NULLS FIRST, "),
                Order::FallingThenEmpty(column) => (column, " DESC NULLS LAST, "),
            };
            self.name(column).push(direction);
        }
        let (skip, take) = (range.start, range.end.saturating_sub(range.start));
        self.push(&format!("\"id\" LIMIT {take} OFFSET {skip}"))
    }
}

#[cfg(test)]
mod tests;
