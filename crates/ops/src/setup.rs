//! The first run, for somebody who has half an hour and has not seen this repository before.

use std::{path::Path, process::Command, time::Instant};

use crate::{
    Arguments, Check, Error, Output,
    environment::{Prepared, prepare},
    installation::{COMPOSE_FILE, Form, Installation, current_folder, find},
    megabytes,
    process::run,
    seconds,
};

/// The oldest Docker Engine this works with.
const DOCKER: u32 = 24;

/// How much room there has to be, in gigabytes.
const ROOM: u64 = 10;

/// Looks at everything an installation needs, all at once. Whoever finds the fourth problem only
/// after solving three, one long build at a time, has lost the afternoon.
fn checks(installation: Option<&Path>) -> Result<[Check; 4], Error> {
    let docker = run(
        Command::new("docker").args(["version", "--format", "{{.Server.Version}}"]),
        "",
    );
    let docker = docker.unwrap_or_default();
    let docker = docker.trim();
    let numbers = docker.split(|next: char| !next.is_ascii_digit());
    let major: Option<u32> = numbers.filter_map(|number| number.parse().ok()).next();

    let form = Form::find();

    // The database, the images and the backups usually all end up on this one, and in the middle of
    // a restore is the worst time to find out that it is full.
    let folder = installation.map_or_else(current_folder, |path| Ok(path.to_owned()))?;
    let disk = run(Command::new("df").arg("-Pk").arg(&folder), "df failed");
    let available = disk.map(|disk| {
        let line = disk.lines().nth(1).unwrap_or_default();
        let kilobytes = line.split_whitespace().nth(3);
        let kilobytes = kilobytes.and_then(|number| number.parse::<u64>().ok());
        kilobytes.unwrap_or_default()
    });

    Ok([
        Check {
            name: "Docker Engine",
            is_ok: major.is_some_and(|major| major >= DOCKER),
            detail: if docker.is_empty() {
                "not running, or the current user cannot reach it".to_owned()
            } else {
                docker.to_owned()
            },
            fix: Some(
                "Install Docker Engine 24 or newer and start it. If it is running, add your user \
                 to the `docker` group and log in again.",
            ),
        },
        Check {
            name: "Docker Compose",
            is_ok: form.is_ok(),
            detail: form
                .map_or("Docker Compose was not found.", |form| form.name)
                .to_owned(),
            fix: Some(
                "Install the Docker Compose plugin: `sudo apt install docker-compose-plugin`.",
            ),
        },
        Check {
            name: "Free disk space",
            is_ok: matches!(available, Ok(kilobytes) if kilobytes >= ROOM * 1024 * 1024),
            detail: match available {
                // As many gigabytes as it is megabytes when these were bytes.
                Ok(kilobytes) => format!("{} GB available", megabytes(kilobytes)),
                Err(reason) => reason.to_string(),
            },
            fix: Some(
                "Free up space, or move the installation to a larger filesystem. Allow 10 GB for \
                 the images and the database, plus room for backups.",
            ),
        },
        Check {
            name: "Compose file",
            is_ok: installation.is_some(),
            detail: match installation {
                Some(folder) => folder.join(COMPOSE_FILE).display().to_string(),
                None => format!("{COMPOSE_FILE} not found"),
            },
            fix: Some("Run this from the directory the repository was cloned into."),
        },
    ])
}

/// Says how each check went, and answers whether all is well.
fn report(checks: &[Check], output: &mut Output) -> Result<bool, Error> {
    for check in checks {
        output.line(check.line("FAIL", 20))?;
        if let Some(fix) = check.fix.filter(|_| !check.is_ok) {
            output.line(format_args!("        -> {fix}"))?;
        }
    }
    Ok(checks.iter().all(|check| check.is_ok))
}

/// Says whether this machine has what an installation needs.
pub(crate) fn doctor(output: &mut Output) -> Result<bool, Error> {
    output.line("Checking prerequisites\n")?;
    report(&checks(find()?.as_deref())?, output)
}

/// Installs openrunic, from the checks to a practice that somebody can be booked into.
pub(crate) fn setup(arguments: &Arguments, output: &mut Output) -> Result<bool, Error> {
    let started = Instant::now();
    output.line("openrunic self-host install\n")?;
    let root = find()?;
    let is_all_well = report(&checks(root.as_deref())?, output)?;
    let Some(root) = root.filter(|_| is_all_well) else {
        output.line("\nFix the failures above and run this again.")?;
        return Ok(false);
    };

    let Prepared {
        is_new,
        generated,
        missing,
    } = prepare(&root)?;
    let found = if is_new { "created" } else { "found  " };
    output.line(format_args!("\n  {found}  {}", root.join(".env").display()))?;
    if !generated.is_empty() {
        // Their names. What they are is in the file, which only its owner can read.
        output.line(format_args!(
            "  generated secrets for: {}",
            generated.join(", ")
        ))?;
    }
    if !missing.is_empty() {
        let missing = missing.join(", ");
        output.line(format_args!(
            "  note: .env is missing keys the template has: {missing}"
        ))?;
    }

    let builds = !arguments.has("--skip-build");
    let start = if builds {
        "Building images and starting the stack"
    } else {
        "Starting the stack"
    };
    output.line(format_args!(
        "\n{start}\n  (first run compiles the whole workspace; later runs reuse the layers)\n"
    ))?;
    let installation = Installation::at(root)?;
    let mut up = vec!["--detach", "--wait"];
    if builds {
        up.push("--build");
    }
    if !installation.up(&up, output)? {
        output.line(
            "\nThe stack did not start. The output above names the failing container.\n\
             `docker compose logs migrate` is usually the informative one.",
        )?;
        return Ok(false);
    }

    let settings = &installation.settings;
    output.line("\nVerifying the install")?;
    let counts = installation.session(&settings.database)?.row_counts()?;
    let count = |table| counts.get(table).copied().unwrap_or_default();
    let (patients, appointments) = (count("Patient"), count("Appointment"));
    let practice = Check {
        name: "demo practice",
        is_ok: true,
        detail: format!("{patients} patients, {appointments} appointments"),
        fix: None,
    };
    output.line(practice.line("", 20))?;
    output.line(format_args!(
        "
  ------------------------------------------------------------
  openrunic is running.        install took {took}
  ------------------------------------------------------------

  Web      http://localhost:{web}
  API      http://localhost:{api}

  Demo access tokens (send as: Authorization: Bearer <token>)
    dev-clinician-a    Dr. Adaeze Okafor, clinician
    dev-frontdesk-a    Front desk
    dev-biller-a       Billing
    dev-auditor-a      Audita Trailmore, audit trail only
    dev-stockkeeper-a  Stocka Shelfward, stockroom and stock counts
    dev-readonly-a     Reada Overlook, reads everything, writes nothing

  These tokens are published in the source and are not secrets. This
  deployment has no authentication. Read docs/self-hosting.md before
  putting anything real into it.",
        took = seconds(started.elapsed()),
        web = settings.web_port,
        api = settings.api_port,
    ))?;
    Ok(true)
}
