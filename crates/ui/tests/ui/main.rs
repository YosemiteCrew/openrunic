//! Tests of the design system.
//!
//! What a component writes is read by the rules by which a browser reads it, and then asked what a
//! screen reader would ask: what is this, what is it called, what state is it in, and what is said about
//! it. A label that is not tied to its field looks right on every picture, and only somebody who cannot
//! see it finds out. So a test here follows the ties and does not compare texts of markup.
//!
//! The gallery shows every component in every state, so what has to be true of all of them is asked of
//! its pages.

#[cfg(test)]
mod actions;
#[cfg(test)]
mod brand;
#[cfg(test)]
mod choices;
#[cfg(test)]
mod data;
#[cfg(test)]
mod feedback;
#[cfg(test)]
mod fields;
#[cfg(test)]
mod files;
#[cfg(test)]
mod gallery;
#[cfg(test)]
mod icon;
#[cfg(test)]
mod navigation;
#[cfg(test)]
mod styles;
#[cfg(test)]
mod support;
#[cfg(test)]
mod surfaces;
#[cfg(test)]
mod texts;
