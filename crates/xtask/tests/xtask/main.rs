//! What each check catches, and what it leaves alone.
//!
//! A check that has only ever seen a clean repository may as well not look, so every test here makes a
//! small repository of its own with the thing in it that the check is there to find.

#[cfg(test)]
mod advisories;
#[cfg(test)]
mod aikido_coverage;
#[cfg(test)]
mod blobs;
#[cfg(test)]
mod chosen_files;
#[cfg(test)]
mod commit_message;
#[cfg(test)]
mod compose;
#[cfg(test)]
#[cfg(unix)]
mod coverage;
#[cfg(test)]
mod css;
#[cfg(test)]
mod curl;
#[cfg(test)]
#[cfg(unix)]
mod drill;
#[cfg(test)]
#[cfg(unix)]
mod each;
#[cfg(test)]
mod empty_files;
#[cfg(test)]
mod exceptions;
#[cfg(test)]
mod feature_map;
#[cfg(test)]
mod fold_traffic;
#[cfg(test)]
mod forbidden_terms;
#[cfg(test)]
mod format;
#[cfg(test)]
mod gallery;
#[cfg(test)]
#[cfg(unix)]
mod hooks;
#[cfg(test)]
mod image_contents;
#[cfg(test)]
mod image_matrix;
#[cfg(test)]
mod images;
#[cfg(test)]
#[cfg(unix)]
mod infrastructure;
#[cfg(test)]
#[cfg(unix)]
mod migration_notes;
#[cfg(test)]
mod migrations;
#[cfg(test)]
mod only_rust;
#[cfg(test)]
mod packages_listed;
#[cfg(test)]
mod phi;
#[cfg(test)]
mod pipelines;
#[cfg(test)]
mod repo;
#[cfg(test)]
mod roadmap;
#[cfg(test)]
mod safe_path;
#[cfg(test)]
mod secrets;
#[cfg(test)]
mod server;
#[cfg(test)]
mod sonar_settings;
#[cfg(test)]
mod sonar_thresholds;
#[cfg(test)]
#[cfg(unix)]
mod staged_files;
#[cfg(test)]
#[cfg(unix)]
mod stand_in;
#[cfg(test)]
mod support;
#[cfg(test)]
#[cfg(unix)]
mod verify;
#[cfg(test)]
mod version_claims;
#[cfg(test)]
#[cfg(unix)]
mod within;
#[cfg(test)]
#[cfg(unix)]
mod workflow_audit;
#[cfg(test)]
mod workflows;
#[cfg(test)]
mod yaml;
