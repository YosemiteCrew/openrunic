//! Whether somebody can read what openrunic says to them, and believe it.
//!
//! A misspelled word is seen by whoever reads it. These tests are after what nobody sees: a
//! language that quietly lacks a text, a sentence that lost its value, an amount with its point in
//! the wrong place, a date that can be read in two ways.

#[cfg(test)]
mod choice;
#[cfg(test)]
mod dates;
#[cfg(test)]
mod languages;
#[cfg(test)]
mod money;
#[cfg(test)]
mod numbers;
#[cfg(test)]
mod texts;
