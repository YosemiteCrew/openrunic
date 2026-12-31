//! What something on a page is, as a screen reader says it.

use std::fmt;

/// What something is. The names are those of the attribute `role`; where an element says it by itself, it is
/// what "HTML Accessibility API Mappings" says about that element.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Role {
    /// Something that interrupts: what went wrong.
    Alert,
    /// A dialog that asks for a decision.
    AlertDialog,
    /// A text of its own, such as a message.
    Article,
    /// What stands above everything: the top bar.
    Banner,
    /// Does something.
    Button,
    /// The caption of a table.
    Caption,
    /// A cell of a table.
    Cell,
    /// A box that is ticked or not.
    Checkbox,
    /// The heading of a column.
    ColumnHeader,
    /// A field with a list to choose from.
    Combobox,
    /// What stands beside the page.
    Complementary,
    /// What stands below everything.
    ContentInfo,
    /// A dialog.
    Dialog,
    /// A form with a name.
    Form,
    /// Things that belong together.
    Group,
    /// A heading.
    Heading,
    /// A picture, or a drawing that means something.
    Image,
    /// Leads to another page, or to another place on this one.
    Link,
    /// A list.
    List,
    /// The options of a combobox.
    Listbox,
    /// An entry of a list.
    ListItem,
    /// A conversation, where new entries come at the end.
    Log,
    /// The page itself.
    Main,
    /// Links that lead through the app.
    Navigation,
    /// Something that is good to know beside the rest, and that interrupts nobody.
    Note,
    /// Something to choose.
    Option,
    /// How far something is.
    ProgressBar,
    /// One of several, of which one counts.
    Radio,
    /// Several of those.
    RadioGroup,
    /// A part of the page with a name.
    Region,
    /// A row of a table.
    Row,
    /// The heading of a row.
    RowHeader,
    /// The form to search with.
    Search,
    /// A field to search with.
    SearchBox,
    /// A field for a number.
    SpinButton,
    /// Something that is said when it changes.
    Status,
    /// Something that is on or off.
    Switch,
    /// One of the views of a page.
    Tab,
    /// A table.
    Table,
    /// The strip with the tabs.
    TabList,
    /// What a tab shows.
    TabPanel,
    /// A field for text.
    TextBox,
    /// A text that says more about something.
    Tooltip,
}

const WORDS: [(&str, Role); 43] = [
    ("alert", Role::Alert),
    ("alertdialog", Role::AlertDialog),
    ("article", Role::Article),
    ("banner", Role::Banner),
    ("button", Role::Button),
    ("caption", Role::Caption),
    ("cell", Role::Cell),
    ("checkbox", Role::Checkbox),
    ("columnheader", Role::ColumnHeader),
    ("combobox", Role::Combobox),
    ("complementary", Role::Complementary),
    ("contentinfo", Role::ContentInfo),
    ("dialog", Role::Dialog),
    ("form", Role::Form),
    ("group", Role::Group),
    ("heading", Role::Heading),
    ("img", Role::Image),
    ("link", Role::Link),
    ("list", Role::List),
    ("listbox", Role::Listbox),
    ("listitem", Role::ListItem),
    ("log", Role::Log),
    ("main", Role::Main),
    ("navigation", Role::Navigation),
    ("note", Role::Note),
    ("option", Role::Option),
    ("progressbar", Role::ProgressBar),
    ("radio", Role::Radio),
    ("radiogroup", Role::RadioGroup),
    ("region", Role::Region),
    ("row", Role::Row),
    ("rowheader", Role::RowHeader),
    ("search", Role::Search),
    ("searchbox", Role::SearchBox),
    ("spinbutton", Role::SpinButton),
    ("status", Role::Status),
    ("switch", Role::Switch),
    ("tab", Role::Tab),
    ("table", Role::Table),
    ("tablist", Role::TabList),
    ("tabpanel", Role::TabPanel),
    ("textbox", Role::TextBox),
    ("tooltip", Role::Tooltip),
];

impl Role {
    /// The role that an attribute says. Of several, the first that there is counts.
    pub(super) fn said(attribute: &str) -> Option<Self> {
        attribute.split_ascii_whitespace().find_map(|word| {
            let known = WORDS.iter().find(|(known, _)| *known == word);
            known.map(|(_, role)| *role)
        })
    }

    /// Whether it is called what stands in it. Everything else needs a label, or has no name.
    pub(super) fn is_named_by_its_content(self) -> bool {
        matches!(
            self,
            Self::Button
                | Self::Cell
                | Self::Checkbox
                | Self::ColumnHeader
                | Self::Heading
                | Self::Link
                | Self::Option
                | Self::Radio
                | Self::Row
                | Self::RowHeader
                | Self::Switch
                | Self::Tab
                | Self::Tooltip
        )
    }

    /// Whether somebody types into it.
    pub(super) fn is_typed_into(self) -> bool {
        matches!(
            self,
            Self::TextBox | Self::SearchBox | Self::SpinButton | Self::Combobox
        )
    }
}

/// Something on a page, by what it is called and, where that is not enough, by what it is and where it stands.
///
/// Most of the time the name alone is enough: `visitor.press("Save")`. The whole name counts, not a part of
/// it, and it is what a screen reader says.
#[derive(Clone, Copy, Debug)]
pub struct Named<'a> {
    pub(super) role: Option<Role>,
    pub(super) name: Option<&'a str>,
    pub(super) within: Option<(Role, &'a str)>,
}

impl<'a> Named<'a> {
    /// The one that stands in something else: the button in the row of one patient.
    ///
    /// ```
    /// # use openrunic_app_core::testing::Role;
    /// let button = Role::Button.named("Remove").within(Role::Row, "Amoxicillin");
    /// # let _ = button;
    /// ```
    #[must_use]
    pub fn within(self, role: Role, name: &'a str) -> Self {
        Self {
            within: Some((role, name)),
            ..self
        }
    }
}

impl<'a> From<&'a str> for Named<'a> {
    fn from(name: &'a str) -> Self {
        Self {
            role: None,
            name: Some(name),
            within: None,
        }
    }
}

impl<'a> From<&'a String> for Named<'a> {
    fn from(name: &'a String) -> Self {
        name.as_str().into()
    }
}

impl From<Role> for Named<'_> {
    /// The only one of its kind.
    fn from(role: Role) -> Self {
        Self {
            role: Some(role),
            name: None,
            within: None,
        }
    }
}

impl Role {
    /// The one of this kind that is called so. A row is also called what one of its cells says.
    #[must_use]
    pub fn named(self, name: &str) -> Named<'_> {
        Named {
            role: Some(self),
            ..name.into()
        }
    }
}

impl fmt::Display for Named<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.role {
            Some(role) => write!(f, "{role:?}")?,
            None => f.write_str("control")?,
        }
        if let Some(name) = self.name {
            write!(f, " “{name}”")?;
        }
        if let Some((role, name)) = self.within {
            write!(f, " within {role:?} “{name}”")?;
        }
        Ok(())
    }
}
