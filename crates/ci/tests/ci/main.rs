//! What the workflows do besides running checks, tried on this computer.
//!
//! Every test starts the finished program, as a step does. In the place of GitHub, of Docker and of whatever else is
//! outside are programs of the test's own, first on the path.

#[cfg(test)]
#[cfg(unix)]
mod from_tag;
#[cfg(test)]
#[cfg(unix)]
mod gitleaks;
#[cfg(test)]
#[cfg(unix)]
mod image;
#[cfg(test)]
#[cfg(unix)]
mod install;
#[cfg(test)]
#[cfg(unix)]
mod notices;
#[cfg(test)]
mod program;
#[cfg(test)]
#[cfg(unix)]
mod promotion;
#[cfg(test)]
#[cfg(unix)]
mod release;
#[cfg(test)]
#[cfg(unix)]
mod releases;
#[cfg(test)]
#[cfg(unix)]
mod results;
#[cfg(test)]
#[cfg(unix)]
mod runner;
#[cfg(test)]
#[cfg(unix)]
mod support;
#[cfg(test)]
#[cfg(unix)]
mod traffic;
