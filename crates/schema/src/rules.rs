//! Rules between the fields of a value, which its description cannot hold.

use crate::{
    Issue,
    settle::{ENOUGH, join},
};

/// What has to hold between the fields of a value beyond the kind and the size of each.
///
/// A type without such a rule says so with an empty implementation, `impl Rules for NewNote {}`.
///
/// ```
/// use openrunic_schema::{Broken, Rules, read_with_rules};
/// use schemars::JsonSchema;
/// use serde::Deserialize;
///
/// #[derive(Debug, Deserialize, JsonSchema)]
/// struct Hours {
///     from: u32,
///     to: u32,
/// }
///
/// impl Rules for Hours {
///     fn check(&self, broken: &mut Broken<'_>) {
///         broken.unless(self.to > self.from, "to", "to must be after from");
///     }
/// }
///
/// let issues = read_with_rules::<Hours>(serde_json::json!({ "from": 9, "to": 8 })).unwrap_err();
/// assert_eq!(issues[0].to_string(), "to: to must be after from");
/// ```
pub trait Rules {
    /// Reports every rule this value breaks.
    ///
    /// A field may break a limit of its own at the same time, so none of them can be relied on here.
    fn check(&self, broken: &mut Broken<'_>) {
        let _ = broken;
    }
}

/// Takes down which rules a value breaks, and where.
pub struct Broken<'a> {
    at: String,
    issues: &'a mut Vec<Issue>,
}

impl<'a> Broken<'a> {
    pub(crate) fn new(issues: &'a mut Vec<Issue>) -> Self {
        Self {
            at: String::new(),
            issues,
        }
    }

    /// Reports a problem at `path` unless the rule holds. An empty path is the value as a whole.
    pub fn unless(&mut self, holds: bool, path: &str, message: &str) {
        if !holds && self.issues.len() < ENOUGH {
            self.issues.push(Issue {
                path: self.path(path),
                message: message.to_owned(),
            });
        }
    }

    /// The same for a field with a limit that is narrower than the one in its description, such as what a column has
    /// room for. What the description has refused already is not reported once more: whoever sends a 0 hears that it is
    /// too small, and not twice in other words.
    pub fn unless_refused(&mut self, holds: bool, path: &str, message: &str) {
        let at = self.path(path);
        if self.issues.iter().all(|issue| issue.path != at) {
            self.unless(holds, path, message);
        }
    }

    /// Checks the rules of a part of this value, and reports what it breaks under `path`.
    pub fn within(&mut self, path: &str, part: &impl Rules) {
        part.check(&mut Broken {
            at: self.path(path),
            issues: self.issues,
        });
    }

    fn path(&self, path: &str) -> String {
        if path.is_empty() {
            self.at.clone()
        } else {
            join(&self.at, path)
        }
    }
}
