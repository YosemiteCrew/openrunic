//! The tables as the migrations leave them, and what a change to them breaks.
//!
//! A statement cannot be judged on its own. `NOT NULL` is harmless on a table that was created a
//! line earlier, because it has no rows, and reporting it would teach people to skip the report. A
//! type change only says what a column becomes, so whether it loses anything depends on what the
//! column was. Following the history from its start answers both.

use std::collections::HashMap;

use super::{
    Rule,
    changes::{Change, Column, Step},
};

/// The tables that the migrations so far have left behind.
#[derive(Debug, Default)]
pub(super) struct Schema(HashMap<String, Table>);

#[derive(Debug)]
struct Table {
    /// The migration that created it, by its place in the history.
    created_in: usize,
    columns: HashMap<String, Column>,
}

/// The rule a change breaks, what the change does, and how to get the same result safely.
pub(super) type Problem = (Rule, String, &'static str);

impl Schema {
    /// What is wrong with a change to the tables as they are now.
    pub fn problem(&self, step: &Step, migration: usize) -> Option<Problem> {
        let table = &step.to;
        let known = self.0.get(table);
        // A table this migration created itself was a step on the way, and holds nobody's data.
        let is_new = known.is_some_and(|known| known.created_in == migration);
        let column = |name: &str| known.and_then(|known| known.columns.get(name));
        match &step.change {
            Change::DropTable if !is_new => Some((
                Rule::DropTable,
                format!("Drops table \"{table}\", destroying every row in it."),
                "Ship the release that stops reading this table first. Drop it in a later, separate \
                 migration, once no running version references it.",
            )),
            Change::DropColumn(name) if !is_new => Some((
                Rule::DropColumn,
                format!("Drops column \"{table}\".\"{name}\", destroying its data."),
                "Contract step. Ship the release that stops writing this column, let it run, then \
                 drop the column in the next release.",
            )),
            Change::AddColumn {
                name,
                column,
                not_null: true,
                ..
            } if !is_new && !column.has_default => Some((
                Rule::NotNullWithoutDefault,
                format!(
                    "Adds NOT NULL column \"{table}\".\"{name}\" with no default. On a table that \
                     already has rows this fails outright, and the deploy stops halfway."
                ),
                "Add the column nullable, backfill it, and add the NOT NULL constraint in a later \
                 release - or give this column a DEFAULT so existing rows have a value.",
            )),
            Change::SetNotNull(name)
                if !is_new && !column(name).is_some_and(|column| column.has_default) =>
            {
                Some((
                    Rule::NotNullWithoutDefault,
                    format!(
                        "Makes existing column \"{table}\".\"{name}\" NOT NULL, and it has no \
                         default. Any row holding NULL fails the constraint and the deploy stops \
                         halfway."
                    ),
                    "Backfill the column and set a DEFAULT in one release; add NOT NULL in the \
                     next, once no row can be NULL.",
                ))
            }
            Change::SetType { name, to, converts } => {
                let from = column(name).map(|column| &column.holds);
                let what = if from.is_none_or(|from| !from.fits_in(to)) {
                    // Not knowing what the column was is no proof that its values fit.
                    let from = from.map_or("its previous type".to_owned(), ToString::to_string);
                    format!(
                        "from {from} to {to}, which is not a widening. Values that do not fit are \
                         lost or abort the migration"
                    )
                } else if *converts {
                    format!(
                        "to {to} with a USING expression, which decides what every value becomes"
                    )
                } else {
                    return None;
                };
                Some((
                    Rule::TypeNarrowing,
                    format!(
                        "Changes \"{table}\".\"{name}\" {what}, and the whole table is rewritten \
                         under a lock."
                    ),
                    "Add a new column of the new type, backfill it, switch the code over, then drop \
                     the old column in a later release.",
                ))
            }
            Change::RenameTable(_) | Change::RenameColumn { .. } | Change::RenameOther => Some((
                Rule::Rename,
                format!(
                    "Renames part of \"{table}\". The old name disappears the instant this runs, so \
                     any version still running breaks immediately."
                ),
                "Add the new name, write to both, migrate readers, then remove the old one in a \
                 later release.",
            )),
            _ => None,
        }
    }

    /// Leaves the tables as the change does.
    pub fn apply(&mut self, step: Step, migration: usize) {
        let Step { to: name, change } = step;
        match change {
            Change::CreateTable {
                columns,
                unless_there,
            } => {
                let table = Table {
                    created_in: migration,
                    columns: columns.into_iter().collect(),
                };
                add(&mut self.0, name, table, unless_there);
            }
            Change::DropTable => {
                self.0.remove(&name);
            }
            Change::RenameTable(to) => rename(&mut self.0, &name, to),
            change => {
                if let Some(table) = self.0.get_mut(&name) {
                    table.apply(change);
                }
            }
        }
    }
}

impl Table {
    fn apply(&mut self, change: Change) {
        let columns = &mut self.columns;
        match change {
            Change::AddColumn {
                name,
                column,
                unless_there,
                ..
            } => add(columns, name, column, unless_there),
            Change::DropColumn(name) => {
                columns.remove(&name);
            }
            Change::RenameColumn { from, to } => rename(columns, &from, to),
            Change::SetDefault(name, has_default) => {
                if let Some(column) = columns.get_mut(&name) {
                    column.has_default = has_default;
                }
            }
            Change::SetType { name, to, .. } => {
                if let Some(column) = columns.get_mut(&name) {
                    column.holds = to;
                }
            }
            _ => {}
        }
    }
}

/// Adds a table or a column. With `IF NOT EXISTS` one that is there already stays as it is, and so
/// does what is known about it.
fn add<T>(all: &mut HashMap<String, T>, name: String, new: T, unless_there: bool) {
    if !unless_there || !all.contains_key(&name) {
        all.insert(name, new);
    }
}

fn rename<T>(all: &mut HashMap<String, T>, from: &str, to: String) {
    if let Some(renamed) = all.remove(from) {
        all.insert(to, renamed);
    }
}
