//! No tool can reach a database, because nothing this crate is built from can open one.
//!
//! ADR-0005 has a tool ask the API with the person's own credential, so that practice, consent,
//! permission and the audit trail are looked after where they always are. A tool with a connection of
//! its own would be a second door with other locks. That is not left to whoever reviews a change:
//! this follows what the lock file says this crate is built from, down to the last of it.

use std::{
    collections::{BTreeSet, HashMap},
    fs,
};

/// What opens a database here, or would.
const DATABASES: [&str; 9] = [
    "openrunic-database",
    "deadpool-postgres",
    "diesel",
    "libpq",
    "postgres",
    "postgres-protocol",
    "sqlx",
    "sqlx-core",
    "tokio-postgres",
];

/// Everything a package in the lock file is built from, itself and tests' needs included.
fn built_from(lock: &str, package: &str) -> BTreeSet<String> {
    let mut needs = HashMap::<&str, BTreeSet<&str>>::new();
    for entry in lock.split("[[package]]").skip(1) {
        let mut quoted = entry.split('"').skip(1).step_by(2);
        let name = quoted.next().unwrap();
        let (_, list) = entry.split_once("dependencies = [").unwrap_or_default();
        let list = list.split('"').skip(1).step_by(2);
        // `name`, or `name version` where there are two of a name. Both of them count as one.
        let list = list.map(|need| need.split(' ').next().unwrap());
        needs.entry(name).or_default().extend(list);
    }
    let mut found = BTreeSet::new();
    let mut left = vec![package];
    while let Some(name) = left.pop() {
        if found.insert(name.to_owned()) {
            left.extend(&needs[name]);
        }
    }
    found
}

#[test]
fn nothing_the_tools_are_built_from_can_open_a_database() {
    let lock = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock");
    let lock = fs::read_to_string(lock).unwrap();

    let tools = built_from(&lock, "openrunic-agent-tools");
    let is_database = |name: &&String| DATABASES.contains(&name.as_str());
    let databases: Vec<_> = tools.iter().filter(is_database).collect();
    assert_eq!(databases, [""; 0]);
    // The list was really followed: nobody here asks for this one, only what is asked for does.
    assert!(tools.contains("hyper"), "{tools:?}");
    // And it would have led to a database.
    assert!(built_from(&lock, "openrunic-database").contains("postgres-protocol"));
}
