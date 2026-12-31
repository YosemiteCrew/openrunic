//! What the assistant does on its own, what it leaves to a person, and what it does when something
//! goes wrong.
//!
//! The model in most of these answers from a script, and often it does exactly what somebody hid in a
//! record for it to do. If a rule only held because a model was sensible, it would not be a rule. So
//! every refusal in here has to come from the code around the model.
//!
//! The clients that speak to a provider are tested against something that listens on this machine and
//! answers what a test tells it to, cut where a test says.
//!
//! Everybody in here is invented.

#[cfg(test)]
mod approval;
#[cfg(test)]
mod audit;
#[cfg(test)]
mod budget;
#[cfg(test)]
mod chat;
#[cfg(test)]
mod conform;
#[cfg(test)]
mod dependencies;
#[cfg(test)]
mod endpoint;
#[cfg(test)]
mod facts;
#[cfg(test)]
mod messages;
#[cfg(test)]
mod prompt;
#[cfg(test)]
mod settings;
#[cfg(test)]
mod support;
#[cfg(test)]
mod turn;
