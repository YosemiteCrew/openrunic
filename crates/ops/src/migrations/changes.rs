//! What a statement does to the tables, as far as the rules need to know.

use super::column_type::ColumnType;

/// One thing a statement does to one table or type.
#[derive(Debug)]
pub(super) struct Step {
    /// The table or type, without the schema it is in.
    pub to: String,
    pub change: Change,
}

#[derive(Debug)]
pub(super) enum Change {
    CreateTable {
        columns: Vec<(String, Column)>,
        /// Whether a table that is there already stays as it is.
        unless_there: bool,
    },
    DropTable,
    AddColumn {
        name: String,
        column: Column,
        not_null: bool,
        unless_there: bool,
    },
    DropColumn(String),
    /// Gives a column a default, or takes it away.
    SetDefault(String, bool),
    SetNotNull(String),
    SetType {
        name: String,
        to: ColumnType,
        /// Whether an expression says what becomes of the values.
        converts: bool,
    },
    RenameTable(String),
    RenameColumn {
        from: String,
        to: String,
    },
    /// Renames a constraint, a type, or one of a type's values.
    RenameOther,
}

/// What has to be known about a column to judge what happens to it later.
#[derive(Debug)]
pub(super) struct Column {
    pub holds: ColumnType,
    pub has_default: bool,
}

/// The words that start a constraint where a column could be.
const CONSTRAINTS: [&str; 6] = [
    "CONSTRAINT",
    "PRIMARY",
    "UNIQUE",
    "FOREIGN",
    "CHECK",
    "EXCLUDE",
];

/// The words that come after the type of a column. A type can be several words itself, such as
/// `DOUBLE PRECISION`.
const AFTER_TYPE: [&str; 10] = [
    "NOT",
    "NULL",
    "DEFAULT",
    "PRIMARY",
    "UNIQUE",
    "REFERENCES",
    "CHECK",
    "GENERATED",
    "COLLATE",
    "CONSTRAINT",
];

/// What a statement does, in order. One `ALTER TABLE` can do several things, and one `DROP TABLE`
/// can drop several tables. A statement that is not known here has no steps, because this must
/// never be the reason a migration cannot be reviewed.
pub(super) fn steps(words: &[&str]) -> Vec<Step> {
    let mut rest = Reader(words);
    if rest.take("CREATE TABLE") {
        rest.created_table().into_iter().collect()
    } else if rest.take("DROP TABLE") {
        rest.take("IF EXISTS");
        let step = |mut table: Reader| {
            Some(Step {
                to: table.name()?,
                change: Change::DropTable,
            })
        };
        rest.parts().filter_map(step).collect()
    } else if rest.take("ALTER TABLE") {
        rest.take("IF EXISTS");
        rest.take("ONLY");
        let Some(table) = rest.name() else {
            return Vec::new();
        };
        rest.take("*");
        let step = |mut action: Reader| {
            Some(Step {
                to: table.clone(),
                change: action.change()?,
            })
        };
        rest.parts().filter_map(step).collect()
    } else if rest.take("ALTER TYPE") {
        let name = rest.name().filter(|_| rest.take("RENAME"));
        let step = |to| Step {
            to,
            change: Change::RenameOther,
        };
        name.map(step).into_iter().collect()
    } else {
        Vec::new()
    }
}

/// Reads the words of a statement from left to right.
struct Reader<'a, 'b>(&'b [&'a str]);

impl<'a, 'b> Reader<'a, 'b> {
    /// Takes these words when they come next, and says whether they did.
    fn take(&mut self, expected: &str) -> bool {
        let mut rest = self.0;
        for expected in expected.split(' ') {
            match rest {
                [word, after @ ..] if word.eq_ignore_ascii_case(expected) => rest = after,
                _ => return false,
            }
        }
        self.0 = rest;
        true
    }

    /// Takes a name, and leaves out the schema in front of it. Postgres reads a name without
    /// quotes in small letters.
    fn name(&mut self) -> Option<String> {
        let (mut name, mut rest) = self.0.split_first()?;
        while let [".", next, after @ ..] = rest {
            (name, rest) = (next, after);
        }
        self.0 = rest;
        Some(match name.strip_prefix('"') {
            Some(quoted) => quoted.strip_suffix('"').unwrap_or(quoted).to_owned(),
            None => name.to_ascii_lowercase(),
        })
    }

    /// Takes a type, which goes on until one of these words.
    fn column_type(&mut self, until: &[&str]) -> Option<ColumnType> {
        let ends = |word: &&str| is_one_of(word, until);
        let end = self.0.iter().position(ends).unwrap_or(self.0.len());
        let (written, rest) = self.0.split_at(end);
        self.0 = rest;
        ColumnType::read(written)
    }

    /// What the commas separate, except the ones in brackets: `NUMERIC(10,2)` is one part.
    fn parts(self) -> impl Iterator<Item = Reader<'a, 'b>> {
        let mut depth = 0;
        let separates = move |word: &&str| {
            depth += nesting(word);
            depth == 0 && *word == ","
        };
        self.0.split(separates).map(Reader)
    }

    /// What comes before the bracket that closes the one before it.
    fn until_closed(self) -> Self {
        let mut depth = 1;
        let mut closes = |word: &&str| {
            depth += nesting(word);
            depth == 0
        };
        let end = self.0.iter().position(&mut closes);
        Self(self.0.split_at(end.unwrap_or(self.0.len())).0)
    }

    fn is_constraint(&self) -> bool {
        let first = self.0.first();
        first.is_some_and(|word| is_one_of(word, &CONSTRAINTS))
    }

    /// Reads the rest of a `CREATE TABLE`. One without a list of columns is filled from a query, so
    /// it is not the empty table the rules make an exception for.
    fn created_table(mut self) -> Option<Step> {
        let unless_there = self.take("IF NOT EXISTS");
        let to = self.name()?;
        if !self.take("(") {
            return None;
        }
        let columns = self.until_closed().parts();
        let columns = columns.filter(|part| !part.is_constraint());
        let columns = columns.filter_map(|mut part| part.column());
        let change = Change::CreateTable {
            columns: columns.map(|(name, column, _)| (name, column)).collect(),
            unless_there,
        };
        Some(Step { to, change })
    }

    /// Reads a column to the end: its name, what is kept about it, and whether it refuses null.
    fn column(&mut self) -> Option<(String, Column, bool)> {
        let name = self.name()?;
        let holds = self.column_type(&AFTER_TYPE)?;
        let (mut has_default, mut not_null) = (false, false);
        while let Some((_, rest)) = self.0.split_first() {
            if self.take("SET DEFAULT") || self.take("DEFAULT NULL") {
                // The first belongs to a foreign key, and the second gives a row no value.
                continue;
            }
            if self.take("DEFAULT") || self.take("GENERATED") {
                has_default = true;
            } else if self.take("NOT NULL") || self.take("PRIMARY KEY") {
                not_null = true;
            } else {
                self.0 = rest;
            }
        }
        Some((name, Column { holds, has_default }, not_null))
    }

    /// Reads one action of an `ALTER TABLE`. The word `COLUMN` can be left out.
    fn change(&mut self) -> Option<Change> {
        if self.take("RENAME") {
            return self.rename();
        }
        let verb = ["ADD", "DROP", "ALTER"];
        let verb = verb.into_iter().find(|verb| self.take(verb))?;
        if !self.take("COLUMN") && self.is_constraint() {
            return None;
        }
        match verb {
            "ADD" => {
                let unless_there = self.take("IF NOT EXISTS");
                let (name, column, not_null) = self.column()?;
                Some(Change::AddColumn {
                    name,
                    column,
                    not_null,
                    unless_there,
                })
            }
            "DROP" => {
                self.take("IF EXISTS");
                self.name().map(Change::DropColumn)
            }
            _ => self.alter_column(),
        }
    }

    fn rename(&mut self) -> Option<Change> {
        if self.take("CONSTRAINT") {
            return Some(Change::RenameOther);
        }
        if self.take("TO") {
            return self.name().map(Change::RenameTable);
        }
        self.take("COLUMN");
        let from = self.name()?;
        self.take("TO");
        let to = self.name()?;
        Some(Change::RenameColumn { from, to })
    }

    fn alter_column(&mut self) -> Option<Change> {
        let name = self.name()?;
        if self.take("SET NOT NULL") {
            Some(Change::SetNotNull(name))
        } else if self.take("SET DEFAULT") {
            Some(Change::SetDefault(name, !self.take("NULL")))
        } else if self.take("DROP DEFAULT") {
            Some(Change::SetDefault(name, false))
        } else if self.take("SET DATA TYPE") || self.take("TYPE") {
            let to = self.column_type(&["USING"])?;
            let converts = self.take("USING");
            Some(Change::SetType { name, to, converts })
        } else {
            None
        }
    }
}

fn is_one_of(word: &str, keywords: &[&str]) -> bool {
    let is = |keyword: &&str| word.eq_ignore_ascii_case(keyword);
    keywords.iter().any(is)
}

/// How many brackets deeper the words after this one are.
fn nesting(word: &str) -> i32 {
    match word {
        "(" | "[" => 1,
        ")" | "]" => -1,
        _ => 0,
    }
}
