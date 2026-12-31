//! `compose`: a Compose file must not leave a practice's server open.
//!
//! That file decides whether the database of a practice can be reached from the internet, and the
//! scanner that looks at everything else has no rules for it. So they are written out here, each with
//! how much it matters and why.
//!
//! A check begins to pass what it never understood when it guesses. So whatever is not certain in the file is
//! refused, by `yaml.rs`, and here a setting that is written in a way this cannot read, one that this does not know,
//! and `extends` and `include`, which bring in what stands somewhere else.
//!
//! The file is read as Compose reads it when nobody has set a variable. Only `ports` are taken as they are written.
//! What no rule sees is
//!
//! - what somebody sets a variable to, what is in an `env_file`, and what an image brings with it,
//! - what is inside `build`, `deploy` and `healthcheck`, and a volume that only another file describes,
//! - a credential in a command, or in a variable whose name does not say so, such as a password in an address,
//! - a datastore on another port than its usual one, and a capability that is not on the list below,
//! - a tag that moves and is not `latest`,
//! - anything of the host that is mounted, but for the Docker socket and the folders above its usual place, and where
//!   a relative path or a link leads.

use crate::{Failure, each, safe_path::resolve_within, yaml};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::ops::RangeInclusive;
use std::path::Path;
use std::sync::LazyLock;

/// The Compose files, in any folder: what has a name that Compose looks for, and what begins like one.
const TRACKED: [&str; 2] = [":(glob)**/docker-compose*.y*ml", ":(glob)**/compose*.y*ml"];

/// What can stand at the top of a file.
const AT_THE_TOP: &[&str] = &["name", "services", "volumes"];

/// What can stand in a volume at the top of a file.
const IN_A_VOLUME: &[&str] = &["driver_opts", "name"];

/// What can stand in a service. A setting that is not here is refused, because Compose has many more and learns new
/// ones, and some hand over the host.
const IN_A_SERVICE: &[&str] = &[
    // There is a rule for each of these.
    "cap_add",
    "cgroup",
    "environment",
    "healthcheck",
    "image",
    "ipc",
    "network_mode",
    "pid",
    "ports",
    "post_start",
    "pre_stop",
    "privileged",
    "read_only",
    "security_opt",
    "user",
    "userns_mode",
    "uts",
    "volumes",
    // These have none, and are what this repository uses or a finding leads to. They open nothing, but nobody looks at
    // what is inside `build` and `deploy`.
    "build",
    "depends_on",
    "deploy",
    "env_file",
    "expose",
    "restart",
    "shm_size",
    "stop_grace_period",
    "tmpfs",
];

/// What can stand in a command of `post_start` or `pre_stop`. It could have a `user` and an `environment` of its own,
/// which would need the rules of a service.
const IN_A_HOOK: &[&str] = &["command", "privileged"];

/// How much a finding matters.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// Worth doing.
    Low,
    /// Worth stopping for, and where the check stops unless it is told otherwise.
    Medium,
    /// Something can be reached, or done, that should not be.
    High,
    /// The server is lost with the first mistake elsewhere.
    Critical,
}

const SEVERITIES: [(&str, Severity); 4] = [
    ("low", Severity::Low),
    ("medium", Severity::Medium),
    ("high", Severity::High),
    ("critical", Severity::Critical),
];

/// Ports that only the application should reach, and what listens there.
const DATASTORE_PORTS: [(u16, &str); 11] = [
    (1433, "SQL Server"),
    (3306, "MySQL"),
    (5432, "PostgreSQL"),
    (5672, "AMQP broker"),
    (6379, "Redis"),
    (9042, "Cassandra"),
    (9092, "Kafka"),
    (9200, "Elasticsearch"),
    (11211, "Memcached"),
    (15672, "AMQP management"),
    (27017, "MongoDB"),
];

/// Capabilities that hand a container most of what it needs to get out.
const DANGEROUS_CAPABILITIES: [&str; 7] = [
    "ALL",
    "SYS_ADMIN",
    "SYS_MODULE",
    "SYS_PTRACE",
    "SYS_RAWIO",
    "NET_ADMIN",
    "DAC_READ_SEARCH",
];

/// Settings that share something of the host with a container.
const HOST_NAMESPACES: [(&str, &str); 6] = [
    ("network_mode", "the host network stack"),
    ("pid", "the host process namespace"),
    ("ipc", "the host IPC namespace"),
    ("userns_mode", "the host user namespace"),
    ("cgroup", "the host cgroup namespace"),
    ("uts", "the host UTS namespace"),
];

/// Folders of the host with the Docker socket in them, or in a folder of theirs.
const ABOVE_THE_SOCKET: [&str; 4] = ["/", "/run", "/var", "/var/run"];

/// What the name of a variable has in it when its value is a credential.
const SECRET_WORDS: [&str; 12] = [
    "pass",
    "secret",
    "token",
    "apikey",
    "api_key",
    "api-key",
    "privatekey",
    "private_key",
    "private-key",
    "accesskey",
    "access_key",
    "access-key",
];

/// Values that a person is meant to replace.
const PLACEHOLDERS: [&str; 6] = [
    "changeme",
    "change-me",
    "replaceme",
    "replace-me",
    "example",
    "placeholder",
];

/// The credentials that are in a file on purpose, each with its variable and as it is written there. The same value in
/// another variable is none of them, and neither is one that nobody can replace.
pub const ON_PURPOSE: &[(&str, &str)] = &[
    // For a first look on somebody's own computer. Only the other containers reach that database, the people in it are
    // invented, and `cargo ops setup` puts a password in the place of this one.
    (
        "POSTGRES_PASSWORD",
        "${POSTGRES_PASSWORD:-openrunic-evaluation-only}",
    ),
];

/// Something in a Compose file that should not be as it is.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Finding {
    /// Which rule it breaks.
    pub rule: &'static str,
    /// How much that matters.
    pub severity: Severity,
    /// The service.
    pub service: String,
    /// What it does, and why it should not.
    pub message: String,
    /// The file.
    pub file: String,
}

/// Everything that is wrong in a Compose file, the worst first, or the setting that could not be read.
///
/// A file without services has nothing in it that could be wrong.
pub fn check(document: &Value, file: &str) -> Result<Vec<Finding>, String> {
    let document = mapping("the document", Some(document))?;
    refuse_unknown("", document, AT_THE_TOP)?;
    let devices = devices(document)?;
    let mut findings = Vec::new();
    for (name, service) in mapping("services", document.get("services"))? {
        for (severity, rule, message) in check_service(name, service, &devices)? {
            findings.push(Finding {
                rule,
                severity,
                service: name.clone(),
                message,
                file: file.to_owned(),
            });
        }
    }
    findings.sort_by(|a, b| {
        let by_name = |one: &Finding, other: &Finding| {
            one.service
                .cmp(&other.service)
                .then(one.rule.cmp(other.rule))
        };
        b.severity.cmp(&a.severity).then_with(|| by_name(a, b))
    });
    Ok(findings)
}

fn unreadable(what: &str) -> String {
    format!("{what} is written in a way this check cannot read")
}

/// What is in a mapping, which is nothing when it is not there.
fn mapping<'a>(place: &str, value: Option<&'a Value>) -> Result<&'a Map<String, Value>, String> {
    static NOTHING: LazyLock<Map<String, Value>> = LazyLock::new(Map::new);
    match value {
        None | Some(Value::Null) => Ok(&NOTHING),
        Some(Value::Object(entries)) => Ok(entries),
        Some(_) => Err(unreadable(place)),
    }
}

/// What is in a list, which is nothing when it is not there.
fn list<'a>(place: &str, value: Option<&'a Value>) -> Result<&'a [Value], String> {
    match value {
        None => Ok(&[]),
        Some(Value::Array(list)) => Ok(list),
        Some(_) => Err(unreadable(place)),
    }
}

/// Refuses a setting that is not among the known ones. This check would pass it, whatever it says.
fn refuse_unknown(
    place: &str,
    settings: &Map<String, Value>,
    known: &[&str],
) -> Result<(), String> {
    // What begins with `x-` is a note, and Compose leaves it alone.
    let is_known = |key: &str| key.starts_with("x-") || known.contains(&key);
    let Some(key) = settings.keys().find(|key| !is_known(key)) else {
        return Ok(());
    };
    let dot = if place.is_empty() { "" } else { "." };
    let what = format!("{place}{dot}{key}");
    Err(match key.as_str() {
        "extends" | "include" => format!(
            "{what} brings in settings from somewhere else, and this check does not follow it. \
             Write them out here, or take them over from another service of this file with `<<`."
        ),
        _ => unknown(&what),
    })
}

fn unknown(what: &str) -> String {
    format!(
        "{what} is a setting that this check does not know. In crates/xtask/src/compose.rs it \
         needs a rule, or a place among those that open nothing."
    )
}

/// The volumes at the top of a file that are something of the host, and what that is.
fn devices(document: &Map<String, Value>) -> Result<BTreeMap<&str, String>, String> {
    let mut devices = BTreeMap::new();
    for (name, volume) in mapping("volumes", document.get("volumes"))? {
        let place = format!("volumes.{name}");
        let volume = mapping(&place, Some(volume))?;
        refuse_unknown(&place, volume, IN_A_VOLUME)?;
        let place = format!("{place}.driver_opts");
        if let Some(device) = set(mapping(&place, volume.get("driver_opts"))?, "device") {
            let device = text(device).ok_or_else(|| unreadable(&format!("{place}.device")))?;
            devices.insert(name.as_str(), device);
        }
    }
    Ok(devices)
}

type Findings = Vec<(Severity, &'static str, String)>;

/// What an entry of `ports` says about a datastore that every host interface can reach, or nothing when it cannot be
/// read.
fn open_datastores(entry: &Value) -> Option<Vec<String>> {
    let (ports, host) = published(entry)?;
    let open = DATASTORE_PORTS
        .iter()
        .filter(|(port, _)| is_public(&host) && ports.contains(port));
    let said = open.map(|(port, what)| {
        format!(
            "publishes {what} port {port} to every host interface. Bind it to 127.0.0.1, or drop \
             the mapping and let the application reach it over the Compose network."
        )
    });
    Some(said.collect())
}

/// The names of the credentials that stand in the file itself, or nothing when it cannot be read.
fn secrets(environment: &Value) -> Option<Vec<String>> {
    let mut secrets = Vec::new();
    for (key, value) in variables(environment)? {
        let Some(value) = value.filter(|_| is_secret(&key)) else {
            continue;
        };
        let is_on_purpose = ON_PURPOSE.contains(&(&key, &value));
        if !is_on_purpose && !is_placeholder(&filled(&value, false)?.0) {
            secrets.push(key);
        }
    }
    Some(secrets)
}

/// Whether a service is privileged. A command that is started in it can be so by itself.
fn is_privileged(place: &str, service: &Map<String, Value>) -> Result<bool, String> {
    let of = |place: &str, settings| flag(settings, "privileged").ok_or_else(|| unreadable(place));
    let mut is_privileged = of(&format!("{place}.privileged"), service)?;
    for key in ["post_start", "pre_stop"] {
        let place = format!("{place}.{key}");
        for hook in list(&place, set(service, key))? {
            let hook = mapping(&place, Some(hook))?;
            refuse_unknown(&place, hook, IN_A_HOOK)?;
            is_privileged |= of(&place, hook)?;
        }
    }
    Ok(is_privileged)
}

/// What `security_opt` takes away of what Docker puts between a container and its host, and whether it keeps a program
/// from gaining privileges.
fn protections(place: &str, options: &[Value]) -> Result<(Vec<String>, bool), String> {
    let (mut taken_away, mut is_confined) = (Vec::new(), false);
    for option in options {
        let option = text(option).ok_or_else(|| unreadable(place))?;
        let option: String = option.to_ascii_lowercase().split_whitespace().collect();
        // Docker takes `=` as well, and an option alone is one that is on.
        match option.split_once([':', '=']).unwrap_or((&option, "true")) {
            // The last one counts.
            ("no-new-privileges", value) => is_confined = value == "true",
            (_, "unconfined" | "disable") => taken_away.push(format!(
                "sets `{option}`, which takes away a protection that Docker puts between a \
                 container and its host."
            )),
            // A profile stands in another file, and it can allow everything.
            _ => return Err(unknown(&format!("`{option}` in {place}"))),
        }
    }
    Ok((taken_away, is_confined))
}

fn check_service(
    name: &str,
    service: &Value,
    devices: &BTreeMap<&str, String>,
) -> Result<Findings, String> {
    if service.is_null() {
        return Ok(Vec::new());
    }
    let place = format!("services.{name}");
    let service = mapping(&place, Some(service))?;
    refuse_unknown(&place, service, IN_A_SERVICE)?;
    let refused = |key: &str| unreadable(&format!("{place}.{key}"));
    let text = |key: &str, value: &Value| text(value).ok_or_else(|| refused(key));
    let list = |key: &str| list(&format!("{place}.{key}"), set(service, key));
    let mut findings = Findings::new();
    let mut found = |severity, rule, message: &str| {
        findings.push((severity, rule, message.to_owned()));
    };

    if is_privileged(&place, service)? {
        found(
            Severity::Critical,
            "privileged-container",
            "runs privileged, which gives it the host kernel. A privileged container on a clinic \
             server is a host compromise waiting for one application bug.",
        );
    }
    for (key, what) in HOST_NAMESPACES {
        let shares = set(service, key)
            .map(|value| text(key, value))
            .transpose()?;
        if shares.is_some_and(|shares| shares.eq_ignore_ascii_case("host")) {
            let message = format!(
                "shares {what} ({key}: host), which removes the isolation the container was \
                 supposed to provide."
            );
            found(Severity::High, "host-namespace", &message);
        }
    }
    for capability in list("cap_add")? {
        let capability = text("cap_add", capability)?;
        let name = capability.to_ascii_uppercase();
        // Docker takes it with this in front as well.
        if DANGEROUS_CAPABILITIES.contains(&name.strip_prefix("CAP_").unwrap_or(&name)) {
            let message = format!(
                "adds capability {capability}, which is close enough to privileged to be treated \
                 the same way."
            );
            found(Severity::High, "dangerous-capability", &message);
        }
    }
    for volume in list("volumes")? {
        let source = source(volume).ok_or_else(|| refused("volumes"))?;
        if has_socket(devices.get(source.as_str()).unwrap_or(&source)) {
            found(
                Severity::Critical,
                "docker-socket-mount",
                "mounts the Docker socket or a folder above it, which is root on the host by \
                 another name.",
            );
        }
    }
    for entry in list("ports")? {
        for message in open_datastores(entry).ok_or_else(|| refused("ports"))? {
            found(Severity::High, "datastore-port-published", &message);
        }
    }
    if let Some(image) = service.get("image")
        && !is_pinned(&text("image", image)?)
    {
        let image = written(image).unwrap_or_default();
        let message = format!(
            "uses \"{image}\", which is not pinned. The same Compose file then produces a \
             different container on every clinic's server, and a scan of one says nothing about \
             the others."
        );
        found(Severity::High, "unpinned-image", &message);
    }
    let user = set(service, "user")
        .map(|user| text("user", user))
        .transpose()?
        .unwrap_or_default();
    // What follows the colon is the group.
    let user = user.split(':').next().unwrap_or_default();
    if user.is_empty() {
        found(
            Severity::High,
            "no-user",
            "sets no `user`, so it runs as whatever the image defaults to - root, unless the image \
             says otherwise.",
        );
    } else if user == "root" || user.parse::<i64>() == Ok(0) {
        found(Severity::High, "root-user", "runs as root.");
    }
    if let Some(environment) = set(service, "environment") {
        for key in secrets(environment).ok_or_else(|| refused("environment"))? {
            let message = format!(
                "has a literal value for {key}. Credentials belong in an env file, never in a file \
                 that ships in the repository."
            );
            found(Severity::Critical, "secret-in-environment", &message);
        }
    }
    if !flag(service, "read_only").ok_or_else(|| refused("read_only"))? {
        found(
            Severity::Low,
            "writable-root-filesystem",
            "has a writable root filesystem. `read_only: true` plus a tmpfs for anything genuinely \
             mutable makes a foothold much harder to keep.",
        );
    }
    let options = list("security_opt")?;
    let (taken_away, is_confined) = protections(&format!("{place}.security_opt"), options)?;
    for message in taken_away {
        found(Severity::High, "unconfined-container", &message);
    }
    if !is_confined {
        found(
            Severity::Low,
            "no-new-privileges-missing",
            "does not set `security_opt: [\"no-new-privileges:true\"]`, so a setuid binary inside \
             the container can still gain privileges.",
        );
    }
    if !service.contains_key("healthcheck") {
        found(
            Severity::Low,
            "no-healthcheck",
            "declares no healthcheck, so an operator has no way to tell a hung container from a \
             healthy one and `depends_on: condition: service_healthy` cannot be used.",
        );
    }
    Ok(findings)
}

/// What a key is set to, if anything. A key with nothing after it is not set.
fn set<'a>(entries: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    entries.get(key).filter(|value| !value.is_null())
}

/// Whether a setting is switched on, and nothing when it is neither on nor off.
fn flag(settings: &Map<String, Value>, key: &str) -> Option<bool> {
    set(settings, key).map_or(Some(false), Value::as_bool)
}

/// A single value as Compose reads it when nobody has set a variable. See [`filled`].
fn text(value: &Value) -> Option<String> {
    Some(filled(&written(value)?, false)?.0)
}

/// A single value as somebody would write it, and nothing for a list or a map.
fn written(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(_) | Value::Bool(_) => Some(value.to_string()),
        _ => None,
    }
}

/// What Compose makes of a text when nobody has set a variable, or nothing when that is not certain or Compose would
/// not take it. A fallback ends with the brace that closes its variable, and what follows is the second half of the
/// answer.
///
/// What stands behind `:-` or `-` is in the file like anything else, and is read like it. A variable without that is
/// blank. One that somebody has to set, as in `${NAME:?why}`, is a `$` here, and a dollar is two, as Compose writes it.
fn filled(text: &str, is_fallback: bool) -> Option<(String, &str)> {
    let is_special = |sign| sign == '$' || is_fallback && matches!(sign, '{' | '}');
    let mut filled = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(is_special) {
        let (before, after) = rest.split_at(at);
        filled.push_str(before);
        let (value, after) = match after.split_at(1) {
            ("$", after) => variable(after)?,
            ("}", after) => return Some((filled, after)),
            // Then it is not certain which brace closes the variable.
            _ => return None,
        };
        filled.push_str(&value);
        rest = after;
    }
    filled.push_str(rest);
    (!is_fallback).then_some((filled, ""))
}

/// What takes the place of a variable that begins behind a `$`, and what follows it. See [`filled`].
fn variable(text: &str) -> Option<(String, &str)> {
    if let Some(after) = text.strip_prefix('$') {
        return Some(("$$".to_owned(), after));
    }
    let braced = text.strip_prefix('{');
    let name = braced.unwrap_or(text);
    let is_letter = |sign: char| sign.is_ascii_alphanumeric() || sign == '_';
    if !name.starts_with(|sign| is_letter(sign) && !sign.is_ascii_digit()) {
        // This is no variable. Without a brace it is a dollar and nothing more.
        return braced.is_none().then(|| ("$$".to_owned(), text));
    }
    let after = name.trim_start_matches(is_letter);
    if braced.is_none() {
        return Some((String::new(), after));
    }
    if let Some(after) = after.strip_prefix('}') {
        return Some((String::new(), after));
    }
    let after = after.strip_prefix(':').unwrap_or(after);
    if let Some(why) = after.strip_prefix('?') {
        return Some(("$".to_owned(), filled(why, true)?.1));
    }
    // What stands behind `+` is there only when somebody has set the variable. There would be two values to judge.
    filled(after.strip_prefix('-')?, true)
}

/// Where a volume comes from: what is in front of the first colon, or the `source` of the long form,
/// which one that is kept in memory does not have.
///
/// One part alone counts as well. Docker makes an empty volume for it, and that is seldom what somebody meant.
fn source(volume: &Value) -> Option<String> {
    match volume {
        Value::String(_) => text(volume)?.split(':').next().map(str::to_owned),
        Value::Object(volume) => set(volume, "source").map_or(Some(String::new()), text),
        _ => None,
    }
}

/// Whether something of the host is the Docker socket, or a folder that it is in.
fn has_socket(source: &str) -> bool {
    // There are many ways to write the same folder, such as `/run/` and `/var/../run`.
    let folder = resolve_within(Path::new("/"), source);
    let is_folder = |above: &&str| folder.as_deref() == Some(Path::new(above));
    source.contains("docker.sock")
        || source.starts_with('/') && ABOVE_THE_SOCKET.iter().any(is_folder)
}

/// The ports of the container that an entry publishes, and the address of the host it publishes them
/// on, which is empty for every address the host has. The port of the host does not matter. Docker
/// picks one when none is given.
///
/// Whether a database can be reached is not left to a variable, so an entry is taken as it is written. A port of the
/// container that is a variable cannot be read. An address that is one is open, and so is any in front of a fallback.
fn published(entry: &Value) -> Option<(RangeInclusive<u16>, String)> {
    let (ports, host) = if let Value::Object(entry) = entry {
        let host = set(entry, "host_ip").or_else(|| set(entry, "hostIp"));
        let host = host.map_or(Some(String::new()), written)?;
        (written(set(entry, "target")?)?, host)
    } else {
        // `<address>:<port of the host>:<port of the container>/<protocol>`. Only the port of the
        // container has to be there, and an address may have colons of its own.
        let entry = written(entry)?;
        let entry = entry.split('/').next().unwrap_or_default();
        let mut parts: Vec<_> = entry.split(':').collect();
        let ports = parts.pop().unwrap_or_default();
        parts.pop();
        (ports.to_owned(), parts.join(":"))
    };
    let (first, last) = ports.split_once('-').unwrap_or((&ports, &ports));
    let (first, last) = (first.parse().ok()?, last.parse().ok()?);
    // The wrong way round it would have no port in it, and there would be nothing to find.
    (first <= last).then_some((first..=last, host))
}

/// Whether an address of the host can be reached from anywhere but the host itself.
fn is_public(host: &str) -> bool {
    let host = host.strip_prefix('[').unwrap_or(host);
    let host = host.strip_suffix(']').unwrap_or(host);
    !matches!(host, "127.0.0.1" | "::1" | "localhost")
}

/// Whether the file says which image it is, with a digest or with a tag other than `latest`.
///
/// A tag that is only a variable is chosen by whoever starts the service, and the next practice chooses another one. In
/// docker-compose.yml each such variable has a fallback, so whoever sets nothing runs the tag that is in the file.
fn is_pinned(image: &str) -> bool {
    // The host of a registry may have a port, so only what follows the last slash can have the tag.
    let name = image.rsplit('/').next().unwrap_or_default();
    // The digest comes last, and then the tag does not matter.
    let version = name.rsplit_once(':').map(|(_, version)| version);
    version.is_some_and(|version| !matches!(version, "" | "latest") && !version.contains('$'))
}

/// The variables of a service as they are written, from a list or a map. One without a value is taken from whoever
/// starts the service.
fn variables(environment: &Value) -> Option<Vec<(String, Option<String>)>> {
    match environment {
        Value::Array(entries) => entries
            .iter()
            .map(|entry| {
                let entry = entry.as_str()?;
                let (key, value) = match entry.split_once('=') {
                    Some((key, value)) => (key, Some(value.to_owned())),
                    None => (entry, None),
                };
                // Which variable this is has to stand in the file.
                (!key.contains('$')).then(|| (key.to_owned(), value))
            })
            .collect(),
        Value::Object(entries) => entries
            .iter()
            .map(|(key, value)| {
                let value = if value.is_null() {
                    None
                } else {
                    Some(written(value)?)
                };
                Some((key.clone(), value))
            })
            .collect(),
        _ => None,
    }
}

fn is_secret(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    SECRET_WORDS.iter().any(|word| key.contains(word))
}

/// Whether a value is obviously no credential: empty, whatever somebody has to set, or a word that a
/// person is meant to replace.
fn is_placeholder(value: &str) -> bool {
    if value.trim().is_empty() || value == "$" {
        return true;
    }
    let value = value.to_ascii_lowercase();
    let is_to_fill_in = value.starts_with("your-")
        || value.starts_with("your_")
        || (value.len() > 1 && value.starts_with('<') && value.ends_with('>'));
    // Something of several lines is a key or a certificate, whatever it begins with.
    PLACEHOLDERS.contains(&value.as_str()) || (is_to_fill_in && !value.contains(['\n', '\r']))
}

fn read(file: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(file).map_err(|error| error.to_string())?;
    yaml::read(&text)
}

/// The task. It is given files, or `--tracked` for every one that Git tracks, and `--fail-on` with the
/// severity from which a finding counts. `--json` prints for a program.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let could_not_run = |why: String| Err(Failure::CouldNotRun(why));
    let mut is_json = false;
    let mut gate = Some("medium");
    let mut files = Vec::new();
    let mut rest = arguments.iter().map(String::as_str);
    while let Some(argument) = rest.next() {
        match argument {
            "--json" => is_json = true,
            "--fail-on" => gate = rest.next(),
            "--tracked" => files.extend(each::fitting(root, &TRACKED)?),
            option if option.starts_with('-') => {
                return could_not_run(format!("there is no option {option}."));
            }
            file => files.push(file.to_owned()),
        }
    }
    let named = |(name, _): &&(&str, Severity)| Some(*name) == gate;
    let Some((gate, severity)) = SEVERITIES.iter().find(named) else {
        let known = SEVERITIES.map(|(name, _)| name).join(", ");
        return could_not_run(format!("--fail-on must be one of {known}"));
    };
    if files.is_empty() {
        let why =
            "there is no Compose file to look at. Name one, or --tracked for all that Git tracks.";
        return could_not_run(why.to_owned());
    }
    let (mut findings, mut unread) = (Vec::new(), Vec::new());
    for file in &files {
        if !is_json {
            println!("{file}");
        }
        match read(&root.join(file)).and_then(|document| check(&document, file)) {
            Ok(found) => findings.extend(found),
            Err(why) => unread.push(format!("{file}: {why}")),
        }
    }
    if is_json {
        println!("{:#}", json!({ "findings": findings, "failOn": gate }));
    } else if !findings.is_empty() {
        println!("compose: {} finding(s), gating at {gate}\n", findings.len());
        for Finding {
            rule,
            severity,
            service,
            message,
            file,
        } in &findings
        {
            let severity = json!(severity);
            let severity = severity.as_str().unwrap_or_default();
            println!("  {file}  services.{service}  [{severity}] {rule}\n    {message}\n");
        }
    } else if unread.is_empty() {
        println!("compose: clean - no misconfiguration found.");
    }
    if !unread.is_empty() {
        return could_not_run(unread.join("\n"));
    }
    match findings
        .iter()
        .filter(|finding| finding.severity >= *severity)
        .count()
    {
        0 => Ok(()),
        count => Err(Failure::Found(format!(
            "compose: {count} finding(s) at {gate} or above"
        ))),
    }
}
