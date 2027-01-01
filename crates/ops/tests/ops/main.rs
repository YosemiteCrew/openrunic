//! What somebody who hosts openrunic relies on: that a backup can be restored, that an upgrade says
//! what it will do before it does it, and that no secret is ever printed.

#[cfg(test)]
mod arguments;
#[cfg(test)]
mod backup;
#[cfg(test)]
mod environment;
#[cfg(test)]
mod linter;
#[cfg(test)]
mod manifest;
#[cfg(test)]
mod programs;
#[cfg(test)]
mod setup;
#[cfg(test)]
mod support;
#[cfg(test)]
mod terminology;
#[cfg(test)]
mod upgrade;
