//! What a Compose file may not leave open, and what the check says when it cannot tell.

use crate::support::{Ran, Repository, xtask};
use openrunic_xtask::compose::{Finding, Severity, check};
use serde_json::{Value, json};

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
        &[json!({ "privileged": true })],
        &[
            json!({ "privileged": false }),
            json!({ "privileged": null }),
        ],
    );
    only(
        "host-namespace",
        &[
            json!({ "network_mode": "host" }),
            json!({ "pid": "Host" }),
            json!({ "ipc": "host" }),
        ],
        &[json!({ "network_mode": "bridge" }), json!({ "pid": null })],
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
        ],
        &[
            json!({ "volumes": ["./data:/data", "./notes:/docker.sock"] }),
            json!({ "volumes": [{ "type": "tmpfs", "target": "/tmp" }, { "source": null }] }),
        ],
    );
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
        ],
        &[
            json!({ "image": "postgres:17.2-alpine" }),
            json!({ "image": "registry.example.org:5000/app:1.2.3" }),
            json!({ "image": digest }),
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
        ],
        &[json!({ "user": "10001" }), json!({ "user": 10001 })],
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
        ],
        &[json!({ "security_opt": ["label:disable", "No-New-Privileges: true"] })],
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
        "${A}${B}",
        "a${B}",
        "${A",
        "$",
        "$1",
        "$A-B",
        "$Ä",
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
        "${}",
        "$API_KEY",
        "$_",
        "$a1",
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
        ("ports", json!([{ "published": 1, "target": "${PORT}" }])),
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
    ] {
        let why = format!("services.app.{key} is written in a way this check cannot read");
        let found = check(&with(&json!({ key: value })), "x");
        assert_eq!(found, Err(why), "{key}: {value}");
    }
}

/// The finished program. JSON is YAML already.
mod running {
    use super::*;
    use std::fs;
    use std::path::Path;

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
            let elsewhere = format!("open: &open {{ privileged: true }}\nrest: &rest {rest}\n");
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
