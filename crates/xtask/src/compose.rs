//! `compose`: a Compose file must not leave a practice's server open.
//!
//! That file decides whether the database of a practice can be reached from the internet, and the
//! scanner that looks at everything else has no rules for it. So they are written out here, each with
//! how much it matters and why.
//!
//! `yq` turns the file into JSON first. Reading YAML by hand is how a check begins to pass files it
//! never understood, and for the same reason a setting that is written in a way this cannot read is
//! refused and not passed over.

use crate::{Failure, each};
use openrunic_ci::program;
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::ops::RangeInclusive;
use std::path::Path;
use std::process::Command;

/// The Compose files, in any folder: what has a name that Compose looks for, and what begins like one.
const TRACKED: [&str; 2] = [":(glob)**/docker-compose*.y*ml", ":(glob)**/compose*.y*ml"];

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
const HOST_NAMESPACES: [(&str, &str); 3] = [
    ("network_mode", "the host network stack"),
    ("pid", "the host process namespace"),
    ("ipc", "the host IPC namespace"),
];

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
    let none = Map::new();
    let services = match document {
        Value::Null => &none,
        Value::Object(document) => match document.get("services") {
            None | Some(Value::Null) => &none,
            Some(Value::Object(services)) => services,
            Some(_) => return Err(unreadable("services")),
        },
        _ => return Err(unreadable("the document")),
    };
    let mut findings = Vec::new();
    for (name, service) in services {
        for (severity, rule, message) in check_service(name, service)? {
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
    let variables = variables(environment)?.into_iter();
    let secrets = variables.filter(|(key, value)| {
        is_secret(key) && value.as_ref().is_some_and(|value| !is_placeholder(value))
    });
    Some(secrets.map(|(key, _)| key.to_string()).collect())
}

fn check_service(name: &str, service: &Value) -> Result<Findings, String> {
    let service = match service {
        Value::Null => return Ok(Vec::new()),
        Value::Object(service) => service,
        _ => return Err(unreadable(&format!("services.{name}"))),
    };
    let refused = |key: &str| unreadable(&format!("services.{name}.{key}"));
    let text = |key: &str, value: &Value| text(value).ok_or_else(|| refused(key));
    let flag = |key: &str| match set(service, key) {
        None => Ok(false),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(_) => Err(refused(key)),
    };
    let list = |key: &str| match set(service, key) {
        None => Ok([].as_slice()),
        Some(Value::Array(list)) => Ok(list.as_slice()),
        Some(_) => Err(refused(key)),
    };
    let mut findings = Findings::new();
    let mut found = |severity, rule, message: &str| {
        findings.push((severity, rule, message.to_owned()));
    };

    if flag("privileged")? {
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
        if source.contains("docker.sock") {
            found(
                Severity::Critical,
                "docker-socket-mount",
                "mounts the Docker socket, which is root on the host by another name.",
            );
        }
    }
    for entry in list("ports")? {
        for message in open_datastores(entry).ok_or_else(|| refused("ports"))? {
            found(Severity::High, "datastore-port-published", &message);
        }
    }
    if let Some(image) = service.get("image") {
        let image = text("image", image)?;
        if !is_pinned(&image) {
            let message = format!(
                "uses \"{image}\", which is not pinned. The same Compose file then produces a \
                 different container on every clinic's server, and a scan of one says nothing \
                 about the others."
            );
            found(Severity::High, "unpinned-image", &message);
        }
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
                "has a literal value for {key}. Credentials belong in an env file or a Compose \
                 secret, never in a file that ships in the repository."
            );
            found(Severity::Critical, "secret-in-environment", &message);
        }
    }
    if !flag("read_only")? {
        found(
            Severity::Low,
            "writable-root-filesystem",
            "has a writable root filesystem. `read_only: true` plus a tmpfs for anything genuinely \
             mutable makes a foothold much harder to keep.",
        );
    }
    let options = list("security_opt")?.iter();
    let options = options.map(|option| text("security_opt", option));
    let options = options.collect::<Result<Vec<_>, _>>()?;
    let is_confined = options.iter().any(|option| {
        let option = option.to_ascii_lowercase();
        option.split_whitespace().collect::<String>() == "no-new-privileges:true"
    });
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

/// A single value as somebody would write it, and nothing for a list or a map.
fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(_) | Value::Bool(_) => Some(value.to_string()),
        _ => None,
    }
}

/// Where a volume comes from: what is in front of the first colon, or the `source` of the long form,
/// which one that is kept in memory does not have.
fn source(volume: &Value) -> Option<String> {
    match volume {
        Value::String(volume) => volume.split(':').next().map(str::to_owned),
        Value::Object(volume) => set(volume, "source").map_or(Some(String::new()), text),
        _ => None,
    }
}

/// The ports of the container that an entry publishes, and the address of the host it publishes them
/// on, which is empty for every address the host has. The port of the host does not matter. Docker
/// picks one when none is given.
fn published(entry: &Value) -> Option<(RangeInclusive<u16>, String)> {
    let (ports, host) = if let Value::Object(entry) = entry {
        let host = set(entry, "host_ip").or_else(|| set(entry, "hostIp"));
        let host = host.map_or(Some(String::new()), text)?;
        (text(set(entry, "target")?)?, host)
    } else {
        // `<address>:<port of the host>:<port of the container>/<protocol>`. Only the port of the
        // container has to be there, and an address may have colons of its own.
        let entry = text(entry)?;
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

/// Whether an image is always the same one: it has a digest, or a tag that does not move.
fn is_pinned(image: &str) -> bool {
    // The host of a registry may have a port, so only what follows the last slash can have the tag.
    let name = image.rsplit('/').next().unwrap_or_default();
    let tag = name.split_once(':').map(|(_, tag)| tag);
    image.contains("@sha256:") || tag.is_some_and(|tag| tag != "latest")
}

/// The variables of a service, from a list or a map. One without a value is taken from whoever starts
/// the service.
fn variables(environment: &Value) -> Option<Vec<(String, Option<String>)>> {
    match environment {
        Value::Array(entries) => entries
            .iter()
            .map(|entry| {
                let entry = entry.as_str()?;
                Some(match entry.split_once('=') {
                    Some((key, value)) => (key.to_owned(), Some(value.to_owned())),
                    None => (entry.to_owned(), None),
                })
            })
            .collect(),
        Value::Object(entries) => entries
            .iter()
            .map(|(key, value)| {
                let value = if value.is_null() {
                    None
                } else {
                    Some(text(value)?)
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

/// Whether a value is obviously no credential: empty, taken from another variable, or a word that a
/// person is meant to replace.
fn is_placeholder(value: &str) -> bool {
    let is_word = |name: &str| {
        let is_letter = |letter: char| letter.is_ascii_alphanumeric() || letter == '_';
        name.starts_with(|first: char| is_letter(first) && !first.is_ascii_digit())
            && name.chars().all(is_letter)
    };
    let braced = value
        .strip_prefix("${")
        .and_then(|rest| rest.strip_suffix('}'));
    if value.trim().is_empty()
        || braced.is_some_and(|inside| !inside.contains('}'))
        || value.strip_prefix('$').is_some_and(is_word)
    {
        return true;
    }
    let value = value.to_ascii_lowercase();
    let is_to_fill_in = value.starts_with("your-")
        || value.starts_with("your_")
        || (value.len() > 1 && value.starts_with('<') && value.ends_with('>'));
    // Something of several lines is a key or a certificate, whatever it begins with.
    PLACEHOLDERS.contains(&value.as_str()) || (is_to_fill_in && !value.contains(['\n', '\r']))
}

/// A Compose file as JSON.
///
/// A service can take over settings from elsewhere in the file, with `<<`, and have some of its own.
/// Then its own count, wherever they stand. Compose reads it like that, and `yq` only when it is told
/// to.
fn read(file: &Path) -> Result<Value, String> {
    let mut yq = Command::new("yq");
    yq.args(["-o=json", "--yaml-fix-merge-anchor-to-spec", "."]);
    let document = program::feed(yq.arg(file), &[])?;
    serde_json::from_slice(&document).map_err(|error| error.to_string())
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
