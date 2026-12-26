//! What there is to look at.

mod actions;
mod brand;
mod data;
mod feedback;
mod forms;
mod navigation;
mod surfaces;

use maud::Html;

/// A component with everything that is shown of it.
pub struct Component {
    /// The group it belongs to, which is also the module of the library.
    pub group: &'static str,
    /// What it is called.
    pub name: &'static str,
    /// What it is for, in a sentence.
    pub about: &'static str,
    /// Its states, the usual one first.
    pub stories: Vec<Story>,
}

/// One state of a component, which gets a page of its own.
pub struct Story {
    /// What it shows.
    pub name: &'static str,
    /// What there is to know about it.
    pub about: &'static str,
    /// What it stands on.
    pub ground: Ground,
    /// How much room it gets.
    pub room: Room,
    /// The component, and what it needs around it.
    pub body: Html,
}

impl Story {
    /// A state on a page of bone, with some room around it.
    pub fn new(name: &'static str, about: &'static str, body: Html) -> Self {
        Self {
            name,
            about,
            ground: Ground::Bone,
            room: Room::Some,
            body,
        }
    }

    /// The same component as somebody with a phone sees it.
    pub fn responsive(about: &'static str, body: Html) -> Self {
        Self {
            room: Room::Phone,
            ..Self::new("Responsive", about, body)
        }
    }
}

/// The paper below a story.
#[derive(Clone, Copy)]
pub enum Ground {
    /// The page.
    Bone,
    /// A dark band.
    Espresso,
}

/// How much room a story gets.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Room {
    /// The page, with a margin.
    Some,
    /// The whole page, for what reaches from edge to edge.
    All,
    /// The middle of the page, for what opens around itself.
    Middle,
    /// The whole page, to be looked at as wide as a phone.
    Phone,
}

/// Everything there is to look at.
pub fn components() -> Vec<Component> {
    [
        actions::components(),
        brand::components(),
        data::components(),
        feedback::components(),
        forms::components(),
        navigation::components(),
        surfaces::components(),
    ]
    .into_iter()
    .flatten()
    .collect()
}
