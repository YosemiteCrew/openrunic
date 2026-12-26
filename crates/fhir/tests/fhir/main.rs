//! Whether a resource says what the rows say.
//!
//! What goes missing on the way out is what these tests are after. Nobody notices a column that is not
//! in a resource: the resource is still valid, and whoever receives it does not know what was left out.
//! So for every resource there is a test that names the columns that are not in it.

#[cfg(test)]
mod answers;
#[cfg(test)]
mod care;
#[cfg(test)]
mod clinical;
#[cfg(test)]
mod codes;
#[cfg(test)]
mod financial;
#[cfg(test)]
mod forms;
#[cfg(test)]
mod inbox;
#[cfg(test)]
mod incoming;
#[cfg(test)]
mod orders;
#[cfg(test)]
mod patient;
#[cfg(test)]
mod practice;
#[cfg(test)]
mod records;
#[cfg(test)]
mod registration;
#[cfg(test)]
mod scheduling;
#[cfg(test)]
mod stock;
#[cfg(test)]
mod support;
