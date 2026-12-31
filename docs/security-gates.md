# Security gates

Every automated control that keeps something harmful out of a change or a release, what it protects, and
where its exception process lives. If you are here because a gate failed, find it in the table and read
its row. [quality-gates.md](quality-gates.md) has the others.

Nothing in this document is aspirational: each gate is a workflow in `.github/workflows/` that runs
today.

## The gates

| Gate                                             | Workflow                | Protects against                                                | Exceptions                                           |
| ------------------------------------------------ | ----------------------- | --------------------------------------------------------------- | ---------------------------------------------------- |
| CodeQL                                           | `codeql.yml`            | Injection, unsafe deserialisation, and the rest of the SAST set | Dismiss in the Security tab                          |
| Secret scan (Gitleaks)                           | `secret-scan.yml`       | Credentials committed to history                                | `.gitleaks.toml`: rotate, do not allowlist           |
| Secret scan (`cargo xtask secrets`)              | `secret-scan.yml`       | A credential in any file as it is now                           | None: rotate it and take it out                      |
| Dependency review                                | `dependency-review.yml` | A pull request introducing a vulnerable package                 | Change the dependency                                |
| SBOM, dependency vulnerabilities, licence policy | `supply-chain.yml`      | Known CVEs in dependencies; non-AGPL-compatible licences        | `.grype.yaml`, `deny.toml`                           |
| **Container image vulnerabilities**              | `container-scan.yml`    | Known CVEs in what the images of a release are made of          | `.grype.yaml` (shared)                               |
| **Infrastructure misconfiguration**              | `iac-scan.yml`          | Production-hostile container and Compose defaults               | `.trivyignore`; `ON_PURPOSE` in `compose.rs`         |
| **Workflow security**                            | `workflow-audit.yml`    | Template injection, credential persistence, over-broad tokens   | `.github/zizmor.yml`                                 |
| **Synthetic data only**                          | `phi-guard.yml`         | Real patient data reaching the repository                       | Allowlists in `crates/xtask/src/phi.rs`              |
| **Release provenance**                           | `release-attest.yml`    | An operator installing an image nobody can trace                | Not applicable                                       |
| **Exception expiry**                             | `exception-expiry.yml`  | An accepted finding outliving the reasoning that accepted it    | None, deliberately                                   |
| **Aikido coverage**                              | `aikido-coverage.yml`   | The Aikido review declining to run and reporting nothing at all | `.github/aikido-plan.json` (see below)               |
| PR governance                                    | `pr-governance.yml`     | Untitled or unscoped changes entering history                   | None                                                 |
| Cited advisories                                 | `advisory-ids.yml`      | An exception that rests on an advisory nobody published         | Two examples, in `crates/xtask/src/advisories.rs`    |
| Named products                                   | `forbidden-terms.yml`   | A public text that names a product of somebody else             | `crates/xtask/src/forbidden-terms-allowed-prose.txt` |
| Promotion                                        | `promotion-guard.yaml`  | Something on `main` that did not come from `dev`                | None                                                 |
| Scorecard                                        | `scorecard.yml`         | Settings of the repository that weaken unnoticed                | It reports, and stops nothing                        |

The gates in bold are the subject of the rest of this page. The others are documented where they are
configured.

## Container image vulnerabilities

`supply-chain.yml` runs `syft scan dir:.`, which inventories the **dependency tree**: everything that
`Cargo.lock` names. It never sees a built image, and what is in one is what somebody runs.

That matters more here than in a typical project: openrunic ships images that clinics install and
run on their own hardware. A vulnerable image is a vulnerable hospital server.

The images start from nothing, so there is no operating system in them whose packages could fall
behind. What is in one is a program, the list of certificate authorities and the licences. The C library
is part of the program. It comes with the compiler, stands on no list, and is replaced by raising the
version in the Dockerfiles, which Dependabot proposes.

`container-scan.yml` builds the image of every Dockerfile in the tree that a release publishes, and runs grype over it with
`--fail-on critical`, the same threshold `supply-chain.yml` uses for dependencies. grype rather than
another scanner so both gates share one vulnerability database, one severity vocabulary, and one
exception file (`.grype.yaml`).

One image is not among them. It prepares the database, `docker compose` builds it from
`crates/api/Dockerfile` in each installation, and no release publishes it. Its packages are in `Cargo.lock`
like all others, so `supply-chain.yml` looks at them.

A program written in Rust does not say what it was built from. So the Dockerfiles build with
`cargo auditable`, which writes the list into the program, and `cargo xtask image-contents` fails when an
image comes without one. An image with an old package in it would otherwise look as clean as one without.

It also runs weekly on a schedule, because a package becomes vulnerable when a CVE is published, not when
somebody commits.

## Infrastructure misconfiguration

Two scanners, for a reason worth knowing before you go looking for the second one:

- **Trivy in config mode** covers Dockerfiles, and Kubernetes, Terraform, Helm and CloudFormation if
  any of those arrive. Any finding fails the build, whatever its severity: a root user, a missing
  `USER` directive, privileged mode, an unpinned base image tag, a missing `HEALTHCHECK`. Trivy
  passes over a file it does not recognise, so `cargo xtask infrastructure` also fails when a Dockerfile
  is not among the files that Trivy has read. With Trivy installed it runs here as well:
  `RUNNER_TEMP=$(mktemp -d) cargo xtask infrastructure`.
- **`cargo xtask compose`** covers the Compose file, because Trivy has no Docker Compose policy set -
  `trivy config docker-compose.yml` reports the file as "not scanned" - and Checkov has no
  `docker_compose` framework either. The Compose file is what decides whether a clinic's Postgres is
  reachable from the internet, so leaving it to nothing was not an option. It fails on medium and
  above, and reports the rest.

What `cargo xtask compose` finds, and why each one matters:

| Check                       | Severity | What it finds in a service                                                                                                                                                                          | Why                                                                          |
| --------------------------- | -------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| `privileged-container`      | critical | `privileged: true`, for itself or for a command in `post_start` or `pre_stop`                                                                                                                       | Privileged is the host kernel; one application bug becomes host access       |
| `secret-in-environment`     | critical | A value in `environment` whose name has one of `SECRET_WORDS` in it, such as `pass` or `token`, or the password in an address there, unless it is blank or meant to be replaced, such as `changeme` | The file ships in the repository, so everybody has it                        |
| `docker-socket-mount`       | critical | `docker.sock`, `/`, `/run`, `/var` or `/var/run` in `volumes`, or as the `device` of a volume that is named there                                                                                   | The Docker socket is root on the host by another name                        |
| `datastore-port-published`  | high     | A port of `DATASTORE_PORTS`, the usual ones of databases, caches and message brokers, in `ports` on any address but loopback                                                                        | Only the application should reach a database                                 |
| `host-namespace`            | high     | `host` for `network_mode`, `pid`, `ipc`, `userns_mode`, `cgroup` or `uts`                                                                                                                           | It removes the isolation                                                     |
| `unconfined-container`      | high     | An option of `security_opt` that is `unconfined` or `disable`, such as `seccomp:unconfined`                                                                                                         | It takes away a protection that Docker puts between a container and its host |
| `dangerous-capability`      | high     | `ALL`, `SYS_ADMIN`, `SYS_MODULE`, `SYS_PTRACE`, `SYS_RAWIO`, `NET_ADMIN` or `DAC_READ_SEARCH` in `cap_add`                                                                                          | They are privileged with extra steps                                         |
| `unpinned-image`            | high     | An `image` without a tag, with `latest`, or with a tag or digest that is not there until somebody sets a variable                                                                                   | Every clinic runs something slightly different                               |
| `no-user` / `root-user`     | high     | No `user`, or `root` or `0`                                                                                                                                                                         | The container runs as root unless told otherwise                             |
| `writable-root-filesystem`  | low      | No `read_only: true`                                                                                                                                                                                | It makes a foothold much harder to keep                                      |
| `no-new-privileges-missing` | low      | No `no-new-privileges:true` in `security_opt`                                                                                                                                                       | A setuid binary inside the container can still escalate                      |
| `no-healthcheck`            | low      | No `healthcheck`                                                                                                                                                                                    | An operator cannot tell a hung container from a healthy one                  |

It reads a file as Docker Compose does when nobody has set a variable. What stands behind `:-` or `-`, as
in `${NAME:-value}`, is in the file and is judged like any other value. A variable without that is blank,
so `user: ${USER_ID}` is no `user`. One that somebody has to set, as in `${NAME:?why}`, is up to them.
`ports` are the exception and are taken as they are written, because whether a database can be reached is
not left to a variable.

A check starts to pass files it never understood as soon as it guesses. So this one fails, whatever
`--fail-on` says, for

- anything that is not certain in the YAML, such as a key that stands twice (`crates/xtask/src/yaml.rs`)
- a setting that is written in a way it cannot read, such as one with `${NAME:+value}`, which has that
  value only when somebody has set the variable
- a setting that it does not know, such as `devices`, `networks` or `secrets`, and any other option of
  `security_opt` than those in the table. A new one gets a rule in `compose.rs`, or a place there among
  those that open nothing
- `extends` and `include`, which bring in settings from somewhere else

What it does not see:

- what somebody sets a variable to, what is in an `env_file`, and what an image brings with it
- what is inside `build`, `deploy` and `healthcheck`, and a volume that only another file describes
- a credential in a command, or in a variable whose name does not say so, unless it is the password in an
  address
- a datastore on another port than its usual one, and a capability that is not in the table
- a tag that moves and is not `latest`
- anything of the host in `volumes` that is not in the table, and where a relative path or a link leads
- a file whose name does not begin with `compose` or `docker-compose`, unless it is named instead of
  `--tracked`

Its tests (`crates/xtask/tests/xtask/compose.rs`) run on **every** pull request, so a regression in
the guard is caught by the change that causes it.

Run it locally:

```bash
cargo xtask compose --tracked
```

## Workflow security

`actionlint` checks whether a workflow is **correct**. It does not check whether a workflow is
**safe**. Much of the workflow YAML here handles untrusted pull-request input, and the failures that
matter there are template injection through `${{ github.event.* }}` interpolated into a `run:` block,
credential persistence leaving `GITHUB_TOKEN` in `.git/config`, over-broad token permissions, and
`pull_request_target` misuse.

`workflow-audit.yml` runs zizmor at the `pedantic` persona, failing on LOW and above. Pedantic is
deliberate: it is what enforces the conventions this repository already writes down - least-privilege
permissions on every job, a documented reason for every permission beyond `contents: read`, and
pinned container images.

A finding that is accepted goes into `.github/zizmor.yml`, with a reason and a revisit condition.
There is none at the moment. So that the allowlist cannot quietly become a graveyard, the workflow
also calls `cargo xtask workflow-audit`, which runs the audit a second time with `--no-config` and
writes the result onto the page of the run: what that file accepts stays visible on every run, it just
does not fail the build. The page would not show what a comment in a workflow accepts, and
[`cargo xtask exceptions`](#exception-expiry) refuses such a comment.

Run it locally:

```bash
cargo install zizmor --version 1.17.0 --locked   # the version that CI runs
zizmor --persona=pedantic --min-severity=low .github/
```

## Synthetic data only

The rule is in `CLAUDE.md`, `AGENTS.md` and `CONTRIBUTING.md`: synthetic patient data only, never
real PHI or PII, in tests, fixtures, seeds, screenshots or logs. `phi-guard.yml` enforces it.

Contributor-facing detail - what trips it and how to write fixtures that will not - is in the
["Synthetic data only" section of CONTRIBUTING.md](../CONTRIBUTING.md#synthetic-data-only). The
rationale for every rule and every allowlist entry is in `crates/xtask/src/phi.rs` itself.

The design constraint worth repeating here: a naive regex sweep over a medical codebase produces
overwhelming false positives, and a gate that cries wolf gets switched off within a week, which is
strictly worse than no gate. So every rule answers one question - what distinguishes real patient
data from the synthetic data this repository legitimately contains - and the guard's tests
assert both halves: that each rule catches its shape, and that it stays silent on the repository's
real fixtures.

## Exception expiry

Three lists of accepted findings are kept with dates: `.grype.yaml`, `.trivyignore` and `deny.toml`.
Each of those files asks an entry for the same three things: a reason, an owner, and a date it must be
looked at again. An exception without all three is a hole.

The date was the part nothing checked. An accepted finding therefore stayed accepted forever: the
comment said November, nobody was told when November arrived, and the exception outlived the
reasoning that justified it. That is the ordinary way a temporary suppression becomes permanent, and
it is worse than having no expiry field at all, because the field makes the process look rigorous
while changing nothing.

`exception-expiry.yml` runs `cargo xtask exceptions` over all three, and fails once a date has passed.
It also looks through every text file that Git tracks for a line that tells a scanner to look away. Six
things about it are deliberate:

- **A missing date fails too.** Requiring the field only where somebody remembered it would let the
  next entry skip it, which is the one outcome that makes the gate decorative.
- **It runs weekly, not only on pull requests.** An expiry reached between merges would otherwise be
  found by whoever opened the next unrelated change, which is late and somebody else's problem. The
  scheduled run checks `dev` and `main` separately, because a scheduled workflow is dispatched from
  the default branch and would otherwise never see an exception that has not been promoted yet.
- **An exception file that is missing or cannot be read is a failure, not an empty scan.** It would
  otherwise produce "0 accepted findings, all current" and exit zero, which is a gate passing because
  it could not do its job.
- **An entry that cannot be read is an error, not a skip.** A suppression the scanner honours and this
  does not know of is an exception with no expiry, which is the state the gate exists to make
  impossible. So an entry has a line of its own, and nothing on a line of a list may go on in the next.
- **`deny.toml` is read only under `ignore` and `exceptions`, and `.grype.yaml` only under `ignore`.**
  Nobody is asked for a date for another setting. The list of allowed licences, for one, is a policy and
  not an exception. Adjacent entries share the comment above them, because a run written with nothing
  between them is one decision; a blank line or an intervening comment ends the run, so a dated entry
  cannot vouch for an unrelated one below it.
- **A word beside a finding does not accept it.** `trivy:ignore`, `tfsec:ignore`, `hadolint ignore`,
  `hadolint global ignore`, `zizmor: ignore`, `gitleaks:allow`, `NOSONAR`, `nosemgrep`, `nosem`,
  `codeql[`, `lgtm[`, `NOAIKIDO` and `NO-AIKIDO` are refused, whatever reason is given with them,
  because no list has them and nobody would read them again. A document can name one in backticks, as
  this one does, on a line that has no `#`, `//`, `--` or `/*` before it. `nosec` is looked for in Rust
  code only. It may stand there, with a date in the comment above it, like an entry. A file with another
  list that a scanner finds by itself is refused too: `deny.exceptions.toml`, `trivy.yaml` and
  `.gitleaksignore`.

It knows no other list, no other word and no other file. `.hadolint.yaml`, `.github/zizmor.yml`, `.gitleaks.toml` and
the rest of [the places where an exception can be](quality-gates.md#where-each-gates-exceptions-live)
have no dates that it reads. It asks an entry for the date alone. Whether the reason still holds, and
who owns it, is for whoever reads it.

An expiry is not an instruction to delete the entry. It is an instruction to re-read it: confirm the
finding is still unreachable, check whether a fix has been published since, then either remove the
exception or renew it with a fresh date and a note saying what was checked.

## Aikido coverage

The two `Aikido Security:` contexts are posted by a GitHub App, so nothing in this repository
decides whether they run. A review that declines reports `skipped`, which is neither a failure nor a
success: it produces no red row, no notification, and no entry in any list a reviewer reads, and the
pull request page renders what it renders when the review passes
([#408](https://github.com/YosemiteCrew/openrunic/issues/408)).

`aikido-coverage.yml` makes that state visible. It reads the check runs the app posted on the
head and fails unless the conclusion is one of the three that mean
Aikido reached a verdict - `success`, `failure`, `timed_out` - printing the check's own
`output.summary`, which names the cause where the conclusion cannot. Everything else declines,
`skipped` and `action_required` included, with one change once a plan file exists: a check outside
this repository's plan that reports `skipped` is a notice rather than a failure (see below).

The list is stated in that direction on purpose, and only the closed side of it is written down
here. Naming the conclusions that decline leaves every value nobody thought of falling through to
the pass, which is this gate's own defect one layer up; and there is no single list to name them
from, because GitHub publishes two enums for this field that differ by `stale` - the request schema
for `POST /check-runs` has it, the response schema for `check-run` does not. An allowlist is correct
against both, and against a third. `failure` and `timed_out` are on it because they are already loud
and already required, not because they are reviews: a second gate re-reporting a finding that is
already red would fire for a reason it was not built for, and then get muted for it.

A pass has to hold across two polls over the same set of contexts; a decline does not. Aikido
creates `check code` up to two seconds before `Deep Review`, so a single poll can land on a head
carrying one completed `success` with nothing outstanding and report a whole review off half of
one. Nothing arriving later turns a declined check into a run one, so the asymmetry is in the
states, not in caution.

Zero Aikido checks on a head fails too, and is reported separately from a head with no checks at
all. The cost is that an uninstalled app, a vendor outage or a renamed check turns every pull
request red; that is the recoverable direction, and staying green while the scanner is absent is
the defect this removes.

It does not run on a draft. Aikido skips a draft on purpose, and keying an exemption on that prose
would put an unchecked claim in the one place the gate may skip itself - `pull_request.draft` is
the fact, and a draft cannot merge. `ready_for_review` is a trigger so the gate starts the moment
the exemption stops applying.

### The checks this repository's plan includes

`.github/aikido-plan.json` lists the Aikido checks this repository's plan includes, as
`{ "included": [<check name>] }`. Each listed check has to be posted on the head and reach a verdict.
An Aikido check that is not listed and reports `skipped` is printed as a notice in the job output
and on the run summary instead of failing the job; one that reports any other conclusion outside
the three that count as a verdict still fails it.
`Aikido Security: check code` has to be listed - the code refuses a plan without it - so a skipped
`check code` fails on every head, bot-authored ones included. A file that is not valid JSON or not
exactly that shape fails the job with a message naming the problem. With no file at all, every
Aikido check has to run, as it did before the file existed.

`Aikido Security: Deep Review` is not listed in that file, so a skipped Deep Review appears as a
notice, except on a pull request whose head commit is bot-authored, where the exemption below
covers it. Once it is added to `included`, a skipped Deep Review fails the job again.

### The bot-authored head exemption, accepted 2026-09-22

Aikido declines `Aikido Security: Deep Review` on any head whose latest commit was authored by a
bot, with the summary _"Aikido skipped this review because the latest commit was authored by a
bot"_. Nothing on such a branch can change that, so every dependabot pull request would otherwise
carry a permanent red row on this check
([#549](https://github.com/YosemiteCrew/openrunic/issues/549)).

The guard excuses that, and only that: the pair `Aikido Security: Deep Review` + `skipped`, on a
head whose **commit author** GitHub reports as a `Bot`, read from `commits/<sha>` as `.author.type`.
It is keyed on that fact rather than on the vendor's sentence, for the same reason the draft
exemption lives in the workflow. `BOT_EXEMPT` in `crates/xtask/src/aikido_coverage.rs` is the pair;
widening either half fails a test that asserts its membership directly.

What is _not_ excused is the head. `Aikido Security: check code` is the required context on both
rulesets and it runs on a bot-authored head, so it stays fully required there, and a head carrying
only the excused check is its own verdict rather than a pass.

Revisit condition: if the vendor adds a way to run Deep Review on a bot-authored head, remove this
exemption rather than keep it.

## Release provenance

See [verifying-releases.md](verifying-releases.md) for the operator-facing side: what is published,
and the exact command to verify an image before installing it.

`release-attest.yml` runs when a release is published, or by hand from its tag. It builds the image of
that release from the tag, refuses one that does not say what our program was built from, pushes it to
the container registry, and records a Sigstore-signed SLSA provenance attestation bound to the image
digest. It never runs on a pull request, and it never publishes an image under a tag that already has
one. A release whose tag names no image publishes none.

A run can break off when the registry has the image and nobody has noted which one it is. So the workflow
also signs for the configuration of the image, and does that before the push. Whatever runs for the tag
afterwards verifies that signature, down to the workflow, the tag and the commit, and goes on with the
image that is there. Without it the image is refused, and so is one with another image beside it for a
different kind of machine. `cargo test -p openrunic-ci -- releases` runs the steps that publish the
image, with a run that is lost right after the push and with images of somebody else.
