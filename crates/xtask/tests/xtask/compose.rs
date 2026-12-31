//! What a Compose file may not leave open, and what the check says when it cannot tell.

use crate::support::{Ran, Repository, xtask};
use openrunic_xtask::compose::{Finding, Severity, check};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

/// A file with one service that leaves nothing open, with some of its settings changed. A setting
/// that is changed to `"absent"` is taken away.
fn with(changed: &Value) -> Value {
    let mut service = json!({
        "image": format!("registry.example.org/openrunic-api:1.0.0@sha256:{}", "a".repeat(64)),
        "user": "10001:10001",
        "read_only": true,
        "security_opt": ["no-new-privileges:true"],
        "healthcheck": { "test": ["CMD", "true"] }
    });
    for (key, value) in changed.as_object().unwrap() {
        let settings = service.as_object_mut().unwrap();
        settings.insert(key.clone(), value.clone());
        settings.retain(|_, value| *value != "absent");
    }
    json!({ "services": { "app": service } })
}

/// The rules that a file breaks, the worst first.
fn broken(document: &Value) -> Vec<&'static str> {
    let findings = check(document, "docker-compose.yml").unwrap();
    findings.iter().map(|finding| finding.rule).collect()
}

/// Tries settings that break this one rule, and then settings that break none.
fn only(rule: &str, breaking: &[Value], harmless: &[Value]) {
    for changed in breaking {
        assert_eq!(broken(&with(changed)), [rule], "{changed}");
    }
    for changed in harmless {
        assert_eq!(broken(&with(changed)), [""; 0], "{changed}");
    }
}

#[test]
fn a_file_with_everything_in_place_or_nothing_in_it_is_clean() {
    for clean in [
        with(&json!({})),
        json!({ "name": "openrunic" }),
        json!({ "services": null }),
        json!({ "services": { "app": null } }),
        Value::Null,
    ] {
        assert_eq!(broken(&clean), [""; 0], "{clean}");
    }
}

#[test]
fn a_container_is_not_given_the_host() {
    only(
        "privileged-container",
        &[
            json!({ "privileged": true }),
            // So is a command that is started in it, and one of them is enough.
            json!({ "post_start": [{ "command": "true", "privileged": true }, { "command": "true" }] }),
            json!({ "privileged": false, "pre_stop": [{ "command": "true", "privileged": true }] }),
        ],
        &[
            json!({ "privileged": false }),
            json!({ "privileged": null }),
            json!({ "post_start": [{ "command": "true", "privileged": false }], "pre_stop": null }),
        ],
    );
    only(
        "host-namespace",
        &[
            json!({ "network_mode": "host" }),
            json!({ "pid": "Host" }),
            json!({ "ipc": "host" }),
            json!({ "userns_mode": "host" }),
            json!({ "cgroup": "host" }),
            json!({ "uts": "host" }),
            json!({ "network_mode": "${NETWORK:-host}" }),
        ],
        &[
            json!({ "network_mode": "bridge" }),
            json!({ "pid": null }),
            json!({ "cgroup": "private" }),
            // This one is whatever somebody sets it to.
            json!({ "network_mode": "${NETWORK}" }),
        ],
    );
    only(
        "unconfined-container",
        &[
            json!({ "security_opt": ["no-new-privileges:true", "seccomp:unconfined"] }),
            json!({ "security_opt": ["apparmor=unconfined", "no-new-privileges:true"] }),
            json!({ "security_opt": ["no-new-privileges:true", "Seccomp: Unconfined"] }),
            json!({ "security_opt": ["no-new-privileges:true", "seccomp:${PROFILE:-unconfined}"] }),
            json!({ "security_opt": ["no-new-privileges:true", "label:disable"] }),
        ],
        &[],
    );
    only(
        "dangerous-capability",
        &[
            json!({ "cap_add": ["ALL"] }),
            json!({ "cap_add": ["NET_BIND_SERVICE", "sys_admin"] }),
            json!({ "cap_add": ["SYS_MODULE"] }),
            json!({ "cap_add": ["SYS_PTRACE"] }),
            json!({ "cap_add": ["SYS_RAWIO"] }),
            json!({ "cap_add": ["NET_ADMIN"] }),
            json!({ "cap_add": ["DAC_READ_SEARCH"] }),
            // Docker takes both ways of writing one.
            json!({ "cap_add": ["CAP_SYS_ADMIN"] }),
            json!({ "cap_add": ["cap_net_admin"] }),
            json!({ "cap_add": ["${CAPABILITY-SYS_ADMIN}"] }),
        ],
        &[
            json!({ "cap_add": ["NET_BIND_SERVICE", "CAP_CHOWN"] }),
            json!({ "cap_add": null }),
        ],
    );
    only(
        "docker-socket-mount",
        &[
            json!({ "volumes": ["/var/run/docker.sock:/var/run/docker.sock:ro"] }),
            json!({ "volumes": [
                { "type": "bind", "source": "/var/run/docker.sock", "target": "/sock" }
            ] }),
            // It is not in the same place everywhere.
            json!({ "volumes": ["/run/user/1000/docker.sock:/sock"] }),
            json!({ "volumes": ["${SOCKET:-/var/run/docker.sock}:/sock"] }),
            json!({ "volumes": ["${FOLDER:?where is it}/docker.sock:/sock"] }),
            // Whoever has a folder has what is inside.
            json!({ "volumes": ["/:/host"] }),
            json!({ "volumes": ["/run:/run:ro"] }),
            json!({ "volumes": ["/var:/host"] }),
            json!({ "volumes": ["/var/run:/var/run"] }),
            json!({ "volumes": ["./data:/data", { "source": "/var/run", "target": "/run" }] }),
            // The same folders in other words.
            json!({ "volumes": ["//:/host"] }),
            json!({ "volumes": ["/run/:/run"] }),
            json!({ "volumes": ["/var//run/.:/run"] }),
            json!({ "volumes": ["/srv/../run:/run"] }),
            json!({ "volumes": ["${ROOT}/run:/run"] }),
            json!({ "volumes": [{ "source": "${FOLDER:-/run}", "target": "/run" }] }),
            // Docker makes an empty volume for this, and whoever wrote it wanted the one of the host.
            json!({ "volumes": ["/var/run"] }),
        ],
        &[
            json!({ "volumes": ["./data:/data", "./notes:/docker.sock"] }),
            json!({ "volumes": [{ "type": "tmpfs", "target": "/tmp" }, { "source": null }] }),
            json!({ "volumes": ["/srv/run:/run", "/running:/run", "/var/run/openrunic:/run"] }),
            json!({ "volumes": ["run:/run", "./run:/run", "../run:/run", "/srv:/var/run"] }),
            json!({ "volumes": ["${FOLDER:?where is it}/run:/run"] }),
        ],
    );
}

/// A service only has its name, and what it is stands somewhere else.
#[test]
fn a_volume_with_a_name_can_be_something_of_the_host() {
    let with = |volumes: &Value, mounted: &Value| {
        let mut document = with(&json!({ "volumes": mounted }));
        document["volumes"] = volumes.clone();
        document
    };
    let bound = |device: &str| {
        let options = json!({ "type": "none", "o": "bind", "device": device });
        json!({ "data": { "name": "openrunic-data", "driver_opts": options }, "other": null })
    };
    let (short, long) = (json!(["data:/data"]), json!([{ "source": "data" }]));
    for device in ["/var/run/docker.sock", "/", "/run/", "${RUN:-/run}"] {
        for mounted in [&short, &long] {
            let document = with(&bound(device), mounted);
            assert_eq!(broken(&document), ["docker-socket-mount"], "{document}");
        }
        // It gives nothing to a service that does not have it.
        let document = with(&bound(device), &json!(["other:/data", "./data:/other"]));
        assert_eq!(broken(&document), [""; 0], "{document}");
    }
    for volumes in [
        bound("/srv/openrunic"),
        bound("${FOLDER:?where is it}"),
        json!({ "data": null }),
        json!({ "data": { "driver_opts": null } }),
        json!({ "data": { "driver_opts": { "type": "tmpfs", "device": null } } }),
    ] {
        let document = with(&volumes, &short);
        assert_eq!(broken(&document), [""; 0], "{document}");
    }
}

#[test]
fn a_database_is_reached_by_the_application_only() {
    only(
        "datastore-port-published",
        &[
            json!({ "ports": ["5432:5432"] }),
            json!({ "ports": ["0.0.0.0:5432:5432"] }),
            json!({ "ports": ["[::]:5432:5432"] }),
            json!({ "ports": ["192.0.2.1:15432:5432/tcp"] }),
            json!({ "ports": ["5432/UDP"] }),
            json!({ "ports": [5432] }),
            json!({ "ports": ["8080:8080", "${DATABASE_PORT:-15432}:5432"] }),
            json!({ "ports": [{ "target": 5432, "published": "5432" }] }),
            json!({ "ports": [{ "target": "5432", "published": 1, "host_ip": "0.0.0.0" }] }),
            json!({ "ports": [{ "target": 5432, "published": 1, "hostIp": "::" }] }),
            // Docker picks a port of the host itself, as it does for "5432".
            json!({ "ports": [{ "target": 5432 }] }),
            json!({ "ports": [{ "target": 5432, "published": null }] }),
            // Both ends of a range are part of it.
            json!({ "ports": ["15000-15002:5430-5432"] }),
            json!({ "ports": ["5432-5434"] }),
            // From where it can be reached is not left to a variable.
            json!({ "ports": ["${HOST:-127.0.0.1}:5432:5432"] }),
            json!({ "ports": [{ "target": 5432, "host_ip": "${HOST:-127.0.0.1}" }] }),
        ],
        &[
            json!({ "ports": ["127.0.0.1:5432:5432"] }),
            json!({ "ports": ["[::1]:5432:5432", "localhost:5432:5432"] }),
            json!({ "ports": [{ "target": 5432, "published": 1, "host_ip": "127.0.0.1" }] }),
            json!({ "ports": [{ "target": 5432, "published": 1, "hostIp": "::1" }] }),
            json!({ "ports": ["8080:8080", "5432:8080", "5000-5432:5000-5431"] }),
            json!({ "expose": ["5432"] }),
        ],
    );
}

#[test]
fn every_datastore_a_practice_might_add_is_known() {
    for (port, what) in [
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
    ] {
        let document = with(&json!({ "ports": [format!("{port}:{port}")] }));
        let expected = Finding {
            rule: "datastore-port-published",
            severity: Severity::High,
            service: "app".into(),
            message: format!(
                "publishes {what} port {port} to every host interface. Bind it to 127.0.0.1, or \
                 drop the mapping and let the application reach it over the Compose network."
            ),
            file: "compose.json".into(),
        };
        assert_eq!(check(&document, "compose.json"), Ok(vec![expected]));
    }
    let both = with(&json!({ "ports": ["9000-9100:9000-9100"] }));
    assert_eq!(broken(&both), ["datastore-port-published"; 2]);
}

#[test]
fn an_image_is_the_same_one_on_every_server() {
    let digest = format!("postgres@sha256:{}", "b".repeat(64));
    only(
        "unpinned-image",
        &[
            json!({ "image": "postgres" }),
            json!({ "image": "postgres:latest" }),
            json!({ "image": "registry.example.org/practice/app:latest" }),
            // The number belongs to the registry and is no tag.
            json!({ "image": "registry.example.org:5000/app" }),
            json!({ "image": "postgres:${TAG:-latest}" }),
            json!({ "image": "${IMAGE:-postgres}" }),
            // Whoever starts these chooses.
            json!({ "image": "postgres:${TAG}" }),
            json!({ "image": "postgres:${TAG:?which one}" }),
            json!({ "image": "postgres:17-${VARIANT:?which one}" }),
            json!({ "image": "postgres@sha256:${DIGEST}" }),
            json!({ "image": "postgres:17@sha256:${DIGEST}" }),
            json!({ "image": "${IMAGE}" }),
            json!({ "image": "${IMAGE:?which one}" }),
        ],
        &[
            json!({ "image": "postgres:17.2-alpine" }),
            json!({ "image": "registry.example.org:5000/app:1.2.3" }),
            json!({ "image": digest }),
            // With a digest the tag does not matter.
            json!({ "image": digest.replace('@', ":latest@") }),
            json!({ "image": "openrunic-api:${OPENRUNIC_IMAGE_TAG:-local}" }),
            json!({ "image": "${REGISTRY:-registry.example.org:5000}/app:${TAG-1.2.3}" }),
            json!({ "image": "absent" }),
        ],
    );
}

#[test]
fn a_container_runs_as_somebody_who_can_do_little() {
    only(
        "no-user",
        &[
            json!({ "user": "absent" }),
            json!({ "user": null }),
            json!({ "user": "" }),
            json!({ "user": ":10001" }),
            // Compose leaves out what nobody has set, and then the image decides.
            json!({ "user": "${USER_ID}" }),
            json!({ "user": "$USER_ID:$GROUP_ID" }),
            json!({ "user": "${USER_ID:-}" }),
        ],
        &[
            json!({ "user": "10001" }),
            json!({ "user": 10001 }),
            json!({ "user": "${USER_ID:-10001}:${GROUP_ID:-10001}" }),
            // Nothing starts before somebody has said who it is.
            json!({ "user": "${USER_ID:?who is it}" }),
        ],
    );
    only(
        "root-user",
        &[
            json!({ "user": "root" }),
            json!({ "user": "0" }),
            json!({ "user": 0 }),
            json!({ "user": "0:10001" }),
            json!({ "user": "root:root" }),
            json!({ "user": "00" }),
            json!({ "user": "${USER_ID:-0}" }),
            json!({ "user": "${USER_ID-root}:${GROUP_ID:-10001}" }),
            json!({ "user": "${USER_ID:-${OTHER_ID:-0}}" }),
        ],
        &[
            json!({ "user": "rooted" }),
            json!({ "user": "01" }),
            json!({ "user": "10001:root" }),
        ],
    );
    only(
        "writable-root-filesystem",
        &[
            json!({ "read_only": false }),
            json!({ "read_only": "absent" }),
        ],
        &[],
    );
    only(
        "no-new-privileges-missing",
        &[
            json!({ "security_opt": [] }),
            json!({ "security_opt": "absent" }),
            json!({ "security_opt": ["no-new-privileges:false"] }),
            json!({ "security_opt": ["no-new-privileges:true", "no-new-privileges:false"] }),
        ],
        &[
            json!({ "security_opt": ["No-New-Privileges: true"] }),
            json!({ "security_opt": ["no-new-privileges=true"] }),
            json!({ "security_opt": ["no-new-privileges"] }),
        ],
    );
    only(
        "no-healthcheck",
        &[json!({ "healthcheck": "absent" })],
        &[json!({ "healthcheck": { "disable": true } })],
    );
}

#[test]
fn a_credential_is_not_in_the_file() {
    let breaking = [
        json!({ "environment": { "POSTGRES_PASSWORD": "hunter2" } }),
        json!({ "environment": ["DATABASE_TOKEN=abc=123"] }),
        json!({ "environment": { "PGPASS": 12345 } }),
        json!({ "environment": { "SESSION_SECRET": true } }),
        json!({ "environment": { "apiKey": "abc", "NODE_ENV": "production" } }),
        json!({ "environment": { "API_KEY": "abc" } }),
        json!({ "environment": { "API-KEY": "abc" } }),
        json!({ "environment": { "PRIVATEKEY": "abc" } }),
        json!({ "environment": { "PRIVATE_KEY": "abc" } }),
        json!({ "environment": { "PRIVATE-KEY": "abc" } }),
        json!({ "environment": { "ACCESSKEY": "abc" } }),
        json!({ "environment": { "ACCESS_KEY": "abc" } }),
        json!({ "environment": { "ACCESS-KEY": "abc" } }),
        // What stands behind the variable is in the file.
        json!({ "environment": { "API_KEY": "${API_KEY:-hunter2}" } }),
        json!({ "environment": ["API_KEY=${API_KEY-hunter2}"] }),
    ];
    let harmless = [
        // Without a value, it comes from whoever starts the service.
        json!({ "environment": ["POSTGRES_PASSWORD"] }),
        json!({ "environment": { "POSTGRES_PASSWORD": null } }),
        json!({ "environment": { "NODE_ENV": "production" } }),
        json!({ "environment": null }),
    ];
    only("secret-in-environment", &breaking, &harmless);
}

#[test]
fn a_value_that_is_to_be_replaced_is_no_credential() {
    let environment = |value: &&str| json!({ "environment": { "API_KEY": value } });
    let breaking = [
        "${A}b",
        "a${B}",
        "$",
        "$1",
        "$A-B",
        "$Ä",
        "{${A}}",
        // Two dollars are one, and no variable begins there.
        "$$",
        "$$A",
        "$${A}",
        "$${A",
        // Something of these is in the file.
        "${A:-b}",
        "${A-b}",
        "${A:--}",
        "${A:-:-b}",
        "${A:-${B:-c}}",
        "${A:-b${C}}",
        "${A:-${B}c}",
        "${A:-}b",
        "${A:-$$}",
        "${A:-$1}",
        "${A:-changeme}1",
        "${A:?b}c",
        // These only look like something to replace.
        "changeme1",
        "not-example",
        "your",
        "yours-truly",
        "<",
        "<a",
        "a>",
        "your-\nkey",
        "<a\r>",
    ];
    let harmless = [
        "",
        " \t",
        "${API_KEY}",
        "${A:?set it}",
        "${A?set ${B:-it} at once}",
        "${A:?}",
        "$API_KEY",
        "$_",
        "$a1",
        // Nothing of these is in the file either.
        "${A}${B}",
        "$A $B",
        "${A:-}",
        "${A-}",
        "${A:-${B}}",
        "${A:-${B:?set it}}",
        "${A:-changeme}",
        "${A:-<your key>}",
        "changeme",
        "CHANGE-ME",
        "replaceme",
        "Replace-Me",
        "example",
        "placeholder",
        "your-key",
        "YOUR_",
        "<>",
        "<your key>",
    ];
    only(
        "secret-in-environment",
        &breaking.iter().map(environment).collect::<Vec<_>>(),
        &harmless.iter().map(environment).collect::<Vec<_>>(),
    );
}

/// The name of the variable says nothing about it then.
#[test]
fn a_password_in_an_address_is_not_in_the_file() {
    // What stands behind the first `://`, and another one has a `~` in it. So no address with a password is in this file.
    let environment = |behind: &&str| {
        let address = format!("postgresql://{}", behind.replace('~', ""));
        json!({ "environment": { "DATABASE_URL": address } })
    };
    let breaking = [
        "clinic:hunter2@db/clinic",
        "clinic:${PASSWORD:-hunter2}@db/clinic",
        "${NAME:-clinic}:${PASSWORD:-hunter2}@db:5432/${NAME:-clinic}?schema=public",
        ":hunter2@db",
        // A part of it that somebody has to set does not take the rest away.
        "clinic:hunter${NUMBER:?required}@db",
        // The user ends at the first colon and the password at the last `@`, so neither of these is a word to replace.
        "clinic:2:changeme@db",
        "clinic:changeme@2@db",
        "db/clinic,postgresql~://clinic:hunter2@other/clinic",
    ];
    let harmless = [
        "clinic:${PASSWORD:?required, and has no default.}@db/clinic",
        "clinic:${PASSWORD}@db/clinic",
        "clinic:changeme@db/clinic",
        "clinic:@db/clinic",
        "clinic@db/clinic",
        "db:5432/clinic",
        // The password comes before the server, and there is none in what follows.
        "db/clinic:hunter2@home",
        "db?name=clinic:hunter2@home",
        "db#clinic:hunter2@home",
    ];
    let breaking: Vec<_> = breaking.iter().map(environment).collect();
    let mut harmless: Vec<_> = harmless.iter().map(environment).collect();
    // What stands before a `://` is no address. A value without one, in a variable whose name says nothing, is not read.
    let contact = "Mail: help@example.org, or see https://example.org";
    harmless.push(json!({ "environment": { "CONTACT": contact, "MODE": "${LOUD:+loud}" } }));
    only("secret-in-environment", &breaking, &harmless);
}

#[test]
fn everything_wrong_is_reported_the_worst_first() {
    let document = json!({ "services": {
        "web": { "image": "web:1", "user": "10001", "privileged": true },
        "db": {
            "image": "postgres:latest",
            "privileged": true,
            "ports": ["5432:5432"],
            "environment": { "POSTGRES_PASSWORD": "hunter2" }
        }
    } });
    let findings = check(&document, "docker-compose.yml").unwrap();
    let found: Vec<_> = findings
        .iter()
        .map(|finding| (finding.severity, finding.service.as_str(), finding.rule))
        .collect();
    assert_eq!(
        found,
        [
            (Severity::Critical, "db", "privileged-container"),
            (Severity::Critical, "db", "secret-in-environment"),
            (Severity::Critical, "web", "privileged-container"),
            (Severity::High, "db", "datastore-port-published"),
            (Severity::High, "db", "no-user"),
            (Severity::High, "db", "unpinned-image"),
            (Severity::Low, "db", "no-healthcheck"),
            (Severity::Low, "db", "no-new-privileges-missing"),
            (Severity::Low, "db", "writable-root-filesystem"),
            (Severity::Low, "web", "no-healthcheck"),
            (Severity::Low, "web", "no-new-privileges-missing"),
            (Severity::Low, "web", "writable-root-filesystem"),
        ]
    );
}

/// Passing over a setting would call a file clean that nobody understood.
#[test]
fn a_setting_that_cannot_be_read_is_refused() {
    for (document, what) in [
        (json!([]), "the document"),
        (json!("services"), "the document"),
        (json!({ "services": [] }), "services"),
        (json!({ "services": { "app": "postgres" } }), "services.app"),
    ] {
        let why = format!("{what} is written in a way this check cannot read");
        assert_eq!(check(&document, "x"), Err(why), "{document}");
    }
    for (key, value) in [
        ("privileged", json!("true")),
        ("read_only", json!("${READ_ONLY}")),
        ("network_mode", json!(["host"])),
        ("cap_add", json!("ALL")),
        ("cap_add", json!([["ALL"]])),
        ("volumes", json!("/var/run/docker.sock:/sock")),
        ("volumes", json!([null])),
        ("volumes", json!([{ "source": ["/var/run/docker.sock"] }])),
        ("ports", json!("5432:5432")),
        ("ports", json!([null])),
        ("ports", json!([["5432:5432"]])),
        ("ports", json!(["5432:${PORT}"])),
        ("ports", json!(["5432:${PORT:-5432}"])),
        ("ports", json!(["5430-x:5430-x"])),
        // From the last to the first there is no port at all.
        ("ports", json!(["5432-5430:5432-5430"])),
        ("ports", json!([{ "published": "5432" }])),
        (
            "ports",
            json!([{ "published": 1, "target": "${PORT:-8080}" }]),
        ),
        (
            "ports",
            json!([{ "published": 1, "target": 5432, "host_ip": [] }]),
        ),
        ("image", json!(null)),
        ("user", json!({ "id": 0 })),
        ("environment", json!("POSTGRES_PASSWORD=hunter2")),
        ("environment", json!([{ "POSTGRES_PASSWORD": "hunter2" }])),
        ("environment", json!({ "POSTGRES_PASSWORD": ["hunter2"] })),
        ("security_opt", json!("no-new-privileges:true")),
        ("security_opt", json!([null])),
        ("privileged", json!("${PRIVILEGED:-true}")),
        ("post_start", json!({ "command": "true" })),
        ("post_start", json!(["true"])),
        ("pre_stop", json!([{ "privileged": "true" }])),
        // Which variable gets a value is not for another variable to say.
        ("environment", json!(["${NAME:-POSTGRES_PASSWORD}=hunter2"])),
        ("environment", json!(["${ALL:-POSTGRES_PASSWORD=hunter2}"])),
        // There are two ways to read this address.
        (
            "environment",
            json!(["HOME=http://${USER:+me@}example.org"]),
        ),
    ] {
        let why = format!("services.app.{key} is written in a way this check cannot read");
        let found = check(&with(&json!({ key: value })), "x");
        assert_eq!(found, Err(why), "{key}: {value}");
    }
    for (volumes, what) in [
        (json!(["data"]), "volumes"),
        (json!({ "data": "/run" }), "volumes.data"),
        (
            json!({ "data": { "driver_opts": ["/run"] } }),
            "volumes.data.driver_opts",
        ),
        (
            json!({ "data": { "driver_opts": { "device": ["/run"] } } }),
            "volumes.data.driver_opts.device",
        ),
    ] {
        let why = format!("{what} is written in a way this check cannot read");
        assert_eq!(check(&json!({ "volumes": volumes }), "x"), Err(why));
    }
}

/// Compose takes none of these, but for the last ones, which leave two ways to read them.
#[test]
fn a_variable_that_is_not_certain_is_refused() {
    for written in [
        "${",
        "${}",
        "${A",
        "${1}",
        "${ A}",
        "${A }",
        "${A:}",
        "${A:b}",
        "${A.B}",
        "${A:-b",
        "${A:-${B}",
        "${A:-${1}}",
        "${A:?b",
        "${A:-${B:?c}",
        // It has this only when somebody has set the variable, and nothing otherwise.
        "${A:+b}",
        "${A+b}",
        "${A:-${B:+c}}",
        // Which brace closes the variable depends on who counts.
        "${A:-{b}}",
        "${A:-{b}",
    ] {
        for (key, value) in [
            ("user", json!(written)),
            ("image", json!(format!("postgres:{written}"))),
            ("network_mode", json!(written)),
            ("cap_add", json!([written])),
            ("volumes", json!([format!("{written}:/data")])),
            ("security_opt", json!([written])),
            ("environment", json!({ "API_KEY": written })),
        ] {
            let why = format!("services.app.{key} is written in a way this check cannot read");
            let found = check(&with(&json!({ key: value })), "x");
            assert_eq!(found, Err(why), "{key}: {written}");
        }
    }
}

/// Compose has many more settings than there are rules here, and passing over one would call it harmless.
#[test]
fn a_setting_that_nobody_has_judged_is_refused() {
    let why = |what: &str| {
        format!(
            "{what} is a setting that this check does not know. In crates/xtask/src/compose.rs it \
             needs a rule, or a place among those that open nothing."
        )
    };
    for key in [
        "devices",
        "device_cgroup_rules",
        "gpus",
        "use_api_socket",
        "volumes_from",
        "networks",
        "secrets",
        "Privileged",
    ] {
        let found = check(&with(&json!({ key: null })), "x");
        assert_eq!(found, Err(why(&format!("services.app.{key}"))));
    }
    for option in [
        "seccomp:./unconfined",
        "label:type:spc_t",
        "writable-cgroups=true",
        "disable",
    ] {
        let found = check(&with(&json!({ "security_opt": [option] })), "x");
        let what = format!("`{option}` in services.app.security_opt");
        assert_eq!(found, Err(why(&what)));
    }
    for key in ["user", "environment"] {
        let hook = json!({ "post_start": [{ "command": "true", key: "root" }] });
        let what = format!("services.app.post_start.{key}");
        assert_eq!(check(&with(&hook), "x"), Err(why(&what)));
    }
    for (key, what) in [
        (json!({ "networks": { "default": {} } }), "networks"),
        (json!({ "secrets": null }), "secrets"),
        (
            json!({ "volumes": { "data": { "external": true } } }),
            "volumes.data.external",
        ),
    ] {
        assert_eq!(check(&key, "x"), Err(why(what)));
    }
    // What Compose leaves alone cannot open anything.
    for note in [
        json!({ "x-note": { "privileged": true } }),
        json!({ "volumes": { "data": { "x-note": "/run" } } }),
        with(&json!({ "x-note": { "privileged": true } })),
    ] {
        assert_eq!(broken(&note), [""; 0], "{note}");
    }
}

/// They have no rule, and every one of them is in use or what somebody does who follows a finding.
#[test]
fn a_setting_that_opens_nothing_is_left_alone() {
    for harmless in [
        json!({ "build": { "context": ".", "dockerfile": "Dockerfile", "target": "runtime" } }),
        json!({ "depends_on": { "postgres": { "condition": "service_healthy" } } }),
        json!({ "deploy": { "resources": { "limits": { "memory": "1g" } } } }),
        json!({ "env_file": ".env" }),
        json!({ "expose": ["4000"] }),
        json!({ "restart": "unless-stopped" }),
        json!({ "shm_size": "256mb" }),
        json!({ "stop_grace_period": "40s" }),
        json!({ "tmpfs": ["/tmp"] }),
    ] {
        assert_eq!(broken(&with(&harmless)), [""; 0], "{harmless}");
    }
}

/// The finished program. JSON is YAML already.
mod running {
    use super::*;

    fn made() -> Repository {
        let open = with(&json!({ "privileged": true, "read_only": false }));
        Repository::new()
            .with("clean.json", with(&json!({})).to_string())
            .with("open.json", open.to_string())
            .with("low.json", with(&json!({ "read_only": false })).to_string())
            .with("odd.json", with(&json!({ "ports": "5432" })).to_string())
            .with("broken.json", "{}\n--- {}")
    }

    fn compose(folder: &Path, arguments: &[&str]) -> Ran {
        xtask(folder, &[&["compose"], arguments].concat(), &[])
    }

    fn finished(code: i32, out: &str, err: &str) -> Ran {
        Ran {
            code: Some(code),
            out: out.to_owned(),
            err: err.to_owned(),
        }
    }

    const OPEN: &str = "compose: 2 finding(s), gating at medium

  open.json  services.app  [critical] privileged-container
    runs privileged, which gives it the host kernel. A privileged container on a clinic server is a \
     host compromise waiting for one application bug.

  open.json  services.app  [low] writable-root-filesystem
    has a writable root filesystem. `read_only: true` plus a tmpfs for anything genuinely mutable \
     makes a foothold much harder to keep.

";

    #[test]
    fn it_stops_for_what_matters_enough_and_shows_the_rest() {
        let made = made();
        let run = |arguments: &[&str]| compose(made.path(), arguments);
        let clean = "clean.json\ncompose: clean - no misconfiguration found.\n";
        assert_eq!(run(&["clean.json"]), finished(0, clean, ""));

        let why = "compose: 1 finding(s) at medium or above\n";
        let open = format!("open.json\n{OPEN}");
        assert_eq!(run(&["open.json"]), finished(1, &open, why));
        let same = run(&["--fail-on", "medium", "clean.json", "open.json"]);
        assert_eq!(same, finished(1, &format!("clean.json\n{open}"), why));

        let ran = run(&["low.json", "--fail-on", "medium"]);
        assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""));
        let low = "low.json\ncompose: 1 finding(s), gating at medium\n\n  low.json  ";
        assert!(ran.out.starts_with(low), "{}", ran.out);
        let ran = run(&["low.json", "--fail-on", "low"]);
        assert_eq!(ran.code, Some(1));
        assert_eq!(ran.err, "compose: 1 finding(s) at low or above\n");
        assert_eq!(run(&["low.json", "--fail-on", "high"]).code, Some(0));
        assert_eq!(run(&["open.json", "--fail-on", "critical"]).code, Some(1));
    }

    #[test]
    fn a_program_can_read_what_it_found() {
        let ran = compose(made().path(), &["--json", "low.json"]);
        assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""));
        assert_eq!(
            ran.out,
            "{\n  \"findings\": [\n    {\n      \"rule\": \"writable-root-filesystem\",\n      \
             \"severity\": \"low\",\n      \"service\": \"app\",\n      \"message\": \"has a writable \
             root filesystem. `read_only: true` plus a tmpfs for anything genuinely mutable makes a \
             foothold much harder to keep.\",\n      \"file\": \"low.json\"\n    }\n  ],\n  \
             \"failOn\": \"medium\"\n}\n"
        );
    }

    /// Three that are open and one that is not. What has another name or was not committed is none.
    #[test]
    fn every_tracked_file_is_looked_at_before_it_fails() {
        let open = with(&json!({ "user": "root" })).to_string();
        let made = Repository::new()
            .with("docker-compose.yml", &open)
            .with("a b/compose.prod.yaml", &open)
            .with(
                "ops/docker-compose.override.yaml",
                with(&json!({})).to_string(),
            )
            .with("ops/clinic/compose.yml", &open)
            .with("ops/decompose.yml", &open)
            .with("ops/compose.md", &open)
            .with("compose/values.yml", &open);
        fs::write(made.path().join("compose.yaml"), &open).unwrap();
        let names = "a b/compose.prod.yaml\ndocker-compose.yml\nops/clinic/compose.yml\n\
                     ops/docker-compose.override.yaml\n";
        for folder in [made.path(), &made.path().join("ops")] {
            let ran = compose(folder, &["--tracked", "--fail-on", "medium"]);
            assert_eq!(ran.code, Some(1), "{ran:?}");
            assert_eq!(ran.err, "compose: 3 finding(s) at medium or above\n");
            let expected = format!("{names}compose: 3 finding(s), gating at medium\n\n");
            assert!(ran.out.starts_with(&expected), "{}", ran.out);
            for name in [
                "a b/compose.prod.yaml",
                "docker-compose.yml",
                "ops/clinic/compose.yml",
            ] {
                let finding = format!("  {name}  services.app  [high] root-user\n");
                assert!(ran.out.contains(&finding), "{}", ran.out);
            }
        }
    }

    /// A service can take over settings from elsewhere in the file and have some of its own. Its own count, wherever they
    /// stand, and that is how Compose reads it.
    #[test]
    fn what_a_service_takes_over_counts_unless_it_says_something_else() {
        // JSON is YAML, so the rest of the service can be taken over from there.
        let rest = &with(&json!({}))["services"]["app"];
        let file = |lines: &str| {
            let elsewhere = format!("x-open: &open {{ privileged: true }}\nx-rest: &rest {rest}\n");
            format!("{elsewhere}services:\n  app:\n    {lines}\n")
        };
        let made = Repository::new()
            .with("taken.yml", file("<<: [*open, *rest]"))
            .with(
                "before.yml",
                file("privileged: false\n    <<: [*open, *rest]"),
            )
            .with(
                "after.yml",
                file("<<: [*open, *rest]\n    privileged: false"),
            );
        let ran = compose(made.path(), &["taken.yml"]);
        let found = "  taken.yml  services.app  [critical] privileged-container\n";
        assert!(ran.code == Some(1) && ran.out.contains(found), "{ran:?}");
        for file in ["before.yml", "after.yml"] {
            let clean = format!("{file}\ncompose: clean - no misconfiguration found.\n");
            assert_eq!(compose(made.path(), &[file]), finished(0, &clean, ""));
        }
    }

    /// The other file has a name that Compose does not look for, so it is not among the tracked ones. Whoever takes
    /// a service from there has to hear that nobody has looked at it.
    #[test]
    fn what_comes_from_another_file_is_not_a_clean_one() {
        let privileged = "services: { db: { privileged: true, ports: ['5432:5432'] } }\n";
        let clean = with(&json!({}))["services"]["app"].to_string();
        let clean = clean.strip_prefix('{').unwrap();
        for (file, what) in [
            (
                format!(
                    "services: {{ app: {{ extends: {{ file: base.yml, service: db }}, {clean} }}\n"
                ),
                "services.app.extends",
            ),
            (
                format!("services: {{ app: {{ extends: other, {clean}, other: {{ {clean} }}\n"),
                "services.app.extends",
            ),
            ("include: [base.yml]\n".to_owned(), "include"),
            (
                "include:\n  - path: base.yml\nservices:\n".to_owned(),
                "include",
            ),
        ] {
            let made = Repository::new()
                .with("base.yml", privileged)
                .with("compose.yml", &file);
            let ran = compose(made.path(), &["--tracked", "--fail-on", "medium"]);
            let why = format!(
                "compose could not run: compose.yml: {what} brings in settings from somewhere else, \
                 and this check does not follow it. Write them out here, or take them over from \
                 another service of this file with `<<`.\n"
            );
            assert_eq!(ran, finished(2, "compose.yml\n", &why), "{file}");
        }
    }

    /// As somebody would write it, with every way to hand over something in a service of its own.
    #[test]
    fn a_file_is_read_as_compose_reads_it() {
        let file = "\
name: openrunic
x-rest: &rest
  image: openrunic-api:${OPENRUNIC_IMAGE_TAG:-local}
  user: ${USER_ID:-10001}:${GROUP_ID:-10001}
  read_only: true
  security_opt: [no-new-privileges:true]
  healthcheck: { test: [CMD, 'true'] }
services:
  clean:
    <<: *rest
    environment:
      DATABASE_URL: postgresql://openrunic:${POSTGRES_PASSWORD:?required, and has no default.}@db/openrunic
      SESSION_COOKIE_SECRET: ${SESSION_COOKIE_SECRET:?required, and has no default. Run `cargo ops setup`.}
      OIDC_CLIENT_SECRET: ${OIDC_CLIENT_SECRET:-}
    volumes: [pgdata:/data, './ops:/ops:ro']
  address: { <<: *rest, environment: ['DATABASE_URL=postgresql://${NAME:-me}:${WORD:-hunter2}@db'] }
  image: { <<: *rest, image: 'postgres:${TAG:-latest}' }
  namespace: { <<: *rest, userns_mode: '${USERS:-host}' }
  option: { <<: *rest, security_opt: [no-new-privileges:true, seccomp=unconfined] }
  password: { <<: *rest, environment: ['POSTGRES_PASSWORD=${POSTGRES_PASSWORD:-hunter2}'] }
  start: { <<: *rest, post_start: [{ command: 'true', privileged: true }] }
  user: { <<: *rest, user: '${USER_ID:-0}' }
  volume: { <<: *rest, volumes: ['/var/run/:/run'] }
  volume-with-a-name: { <<: *rest, volumes: [socket:/sock] }
volumes:
  pgdata:
  socket: { driver_opts: { type: none, o: bind, device: '${SOCKET:-/var/run/docker.sock}' } }
";
        let made = Repository::new().with("docker-compose.yml", file);
        let ran = compose(made.path(), &["--tracked", "--fail-on", "medium"]);
        assert_eq!(ran.code, Some(1), "{ran:?}");
        assert_eq!(ran.err, "compose: 9 finding(s) at medium or above\n");
        let found = ran.out.lines().filter(|line| line.contains("  services."));
        assert_eq!(
            found.collect::<Vec<_>>(),
            [
                "  docker-compose.yml  services.address  [critical] secret-in-environment",
                "  docker-compose.yml  services.password  [critical] secret-in-environment",
                "  docker-compose.yml  services.start  [critical] privileged-container",
                "  docker-compose.yml  services.volume  [critical] docker-socket-mount",
                "  docker-compose.yml  services.volume-with-a-name  [critical] docker-socket-mount",
                "  docker-compose.yml  services.image  [high] unpinned-image",
                "  docker-compose.yml  services.namespace  [high] host-namespace",
                "  docker-compose.yml  services.option  [high] unconfined-container",
                "  docker-compose.yml  services.user  [high] root-user",
            ]
        );
        // What it says has the words of the file, so that somebody finds the place.
        for said in [
            "    uses \"postgres:${TAG:-latest}\", which is not pinned. The same Compose file then ",
            "    shares the host user namespace (userns_mode: host), which removes the isolation ",
            "    sets `seccomp=unconfined`, which takes away a protection that Docker puts between ",
            "    has a literal credential in POSTGRES_PASSWORD. Credentials belong in an env file, ",
        ] {
            assert!(ran.out.contains(said), "{said}");
        }
    }

    /// One that nobody understood must not hide what is wrong in the others, and the other way round.
    #[test]
    fn a_file_it_cannot_read_is_not_a_clean_one() {
        let made = made()
            .with("twice.yml", "a: 1\nb: 2\na: 3\n")
            .with("empty.yml", "");
        let gone = "No such file or directory (os error 2)";
        let broken = "line 2: a second document begins here, and only one is read";
        for (file, why) in [
            ("gone.json", gone),
            ("twice.yml", "line 3: `a` stands twice in this mapping"),
            ("empty.yml", "line 1: there is nothing in this file"),
            ("broken.json", broken),
            (
                "odd.json",
                "services.app.ports is written in a way this check cannot read",
            ),
        ] {
            let why = format!("compose could not run: {file}: {why}\n");
            let ran = compose(made.path(), &[file, "clean.json"]);
            assert_eq!(ran, finished(2, &format!("{file}\nclean.json\n"), &why));
            let ran = compose(made.path(), &[file, "open.json"]);
            let shown = format!("{file}\nopen.json\n{OPEN}");
            assert_eq!(ran, finished(2, &shown, &why));
        }
        let ran = compose(made.path(), &["broken.json", "gone.json"]);
        let why = format!("compose could not run: broken.json: {broken}\ngone.json: {gone}\n");
        assert_eq!(ran.err, why);
    }

    #[test]
    fn it_is_never_asked_about_nothing_or_told_what_it_does_not_know() {
        let nothing = "there is no Compose file to look at. Name one, or --tracked for all that Git \
                       tracks.";
        let severity = "--fail-on must be one of low, medium, high, critical";
        for (arguments, why) in [
            (&[][..], nothing),
            (&["--json"], nothing),
            (&["--tracked", "--fail-on", "medium"], nothing),
            (&["clean.json", "--fail-on", "terrible"], severity),
            (&["clean.json", "--fail-on"], severity),
            (
                &["clean.json", "--fail-on=low"],
                "there is no option --fail-on=low.",
            ),
            (&["-"], "there is no option -."),
        ] {
            let ran = compose(made().path(), arguments);
            let why = format!("compose could not run: {why}\n");
            assert_eq!(ran, finished(2, "", &why), "{arguments:?}");
        }
    }
}
