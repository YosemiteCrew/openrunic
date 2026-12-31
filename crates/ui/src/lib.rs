//! The design system: colours, type, marks, icons and every component the screens are made of.

mod actions;
mod brand;
mod choices;
mod data;
mod feedback;
mod fields;
mod files;
mod icon;
mod markup;
mod navigation;
mod surfaces;

pub use actions::{Button, ButtonVariant, Control, IconButton, IconButtonVariant, Press, Size};
pub use brand::{Glyph, Logo, LogoTheme, LogoVariant};
pub use choices::{Checkbox, Radio, Switch};
pub use data::{
    Align, Badge, BadgeTone, Column, Description, DescriptionList, StatusTone, Table, Tag,
    VitalStat,
};
pub use feedback::{
    Alert, AlertTone, EmptyState, Progress, ProgressTone, Side, Toast, ToastTone, Tooltip,
};
pub use fields::{Choice, Input, InputKind, Select, Textarea};
pub use files::{FOLDER, File, files, stylesheet};
pub use icon::{Icon, Symbol};
pub use navigation::{
    BandTone, Footer, FooterColumn, Link, NavBar, SideNav, SideNavItem, Tab, Tabs,
};
pub use surfaces::{Card, CardTone, Drawer, DrawerWidth, HeadingLevel, Modal, ModalWidth};

/// The examples of the README, so that they are compiled with those of the documentation.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
