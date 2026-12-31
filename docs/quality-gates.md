# Quality gates

What is checked before a change is merged, what each check is for, and where somebody had to decide.
A gate nobody understands is a gate somebody eventually deletes.

## On your own computer

```bash
cargo xtask verify
```

runs every gate that needs no scanner, no browser and no internet, the quickest first, and stops at the
first one that does not pass. The tests come last, and some of them start other programs. This is all
that has to be there:

| What                                                                                   | What it is for                                                                                                                       |
| -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| cargo, Git and a C compiler                                                            | cargo fetches the packages, and Rust links every program with the C compiler, which also compiles the cryptography of the servers    |
| A Postgres in a container on this machine, its address in `DATABASE_URL`, and `docker` | What keeps a record is tested on a real database, and `crates/ops` runs `psql` and `pg_dump` in that container                       |
| `openssl`                                                                              | The certificates of an encrypted connection, in `crates/database`                                                                    |
| `curl`                                                                                 | Asking a service on the same machine, in `crates/xtask` and `crates/api-platform`                                                    |
| `sh`, and the small programs of every Unix                                             | What stands in for `docker`, `gh` and others in a test, and the commands of a guide                                                  |
| `bash`, `jq`, `tar` and `sha256sum`                                                    | The steps of a workflow, run as GitHub runs them, and what `crates/ci` asks for a release, with such stand-ins for Docker and GitHub |

A test that does not find its program fails. [crates/database/README.md](../crates/database/README.md#tests)
has the commands that start the database.

Everything else needs another program, a browser, Docker, or an answer from the internet. A `verify`
that skipped such a gate wherever its program is missing would call a change clean because it could
not look. So each is left out by name and with a reason: a command of cargo or of our own programs in
`crates/xtask/src/verify.rs`, and any other program or action in `crates/xtask/src/only_rust.rs`.
`cargo xtask pipelines` and `cargo xtask only-rust` fail when CI runs something that is neither a step of
`verify` nor on one of these lists, so nobody learns of a gate from the push that fails it.

The Git hooks do a smaller part of it earlier. `cargo xtask hooks` sets them up in a clone.

## Every gate

Every pull request into `dev` or `main` runs all of them, whatever it changes, but for two that have only
`main` to look at: `Promotion source` and `Promotion drift` run on a pull request into it, and
`Scorecard analysis` on what was merged. Nothing works out which part of the repository a change
touches, because a mistake in that would let something through that nobody has looked at.

Two need a secret, and GitHub gives none to a pull request from a fork. `Sonar scan` and `Sonar bar` are
left out there, and for Dependabot too. `No named external product` ends red, because a check that could
not look has found nothing. A maintainer looks at both before such a change is merged.

The first column is the name of the check on the pull request. The jobs of `ci.yaml` come together in
`CI Required`.

### ci.yaml

| Check                             | What it asks                                                                                                                                                                                                                                                                                                                                                                                                                                  | On your own computer                                                                          |
| --------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| `Formatting`                      | Every file is laid out as the formatters do it                                                                                                                                                                                                                                                                                                                                                                                                | in `verify`; `cargo fmt --all` and `cargo xtask format` put it right                          |
| `Lint (Clippy, documentation)`    | Clippy finds nothing, for a server and for a browser, and every link in a comment leads somewhere                                                                                                                                                                                                                                                                                                                                             | in `verify`                                                                                   |
| `Repository checks`               | No tracked file is empty. No document that GitHub serves from the default branch names a version. The stylesheets keep to the design tokens. The gallery has an example of every component. `docs/roadmap.md` and `docs/feature-map.md` say what their sources say. The workflows agree with each other and with `verify`. No file is a script, and a step of a workflow only calls programs. The settings of Sonar only say what is measured | in `verify`                                                                                   |
| `Workflows and Dockerfiles`       | actionlint and hadolint find nothing. actionlint has shellcheck read the commands of each step                                                                                                                                                                                                                                                                                                                                                | `actionlint`; `cargo xtask each '*Dockerfile' '*Dockerfile.*' ':!*.dockerignore' -- hadolint` |
| `Tests and coverage`              | Every test passes, against a real Postgres, and [each crate is covered](#coverage)                                                                                                                                                                                                                                                                                                                                                            | the tests are in `verify`; `cargo xtask coverage`                                             |
| `Agent disabled`                  | Every test passes once more, and so do the examples in the documentation, which the job above leaves out. The tests start the product without a model unless they set one up, and so does the clinical day below: it is complete without one ([ADR-0005](adr/0005-agentic-layer.md))                                                                                                                                                          | the tests are in `verify`                                                                     |
| `Migrations`                      | No migration that was merged has changed, and each is applied. One that takes something away is pointed out in the pull request and does not fail                                                                                                                                                                                                                                                                                             | in `verify`                                                                                   |
| `Clinical day, portal and layout` | A working day of an invented practice against the real API, and the portal of its patients, in a real browser                                                                                                                                                                                                                                                                                                                                 | `cargo run -p openrunic-browser-tests`                                                        |
| `Install drill`                   | What an operator runs installs the product within 30 minutes, with nothing prepared, and an upgrade is not cleared without a backup                                                                                                                                                                                                                                                                                                           | `cargo ops setup`, on a machine that has no installation you want to keep                     |
| `Backup and restore drill`        | A backup is taken. It is restored and compared within 15 minutes, and brings the practice back after a drop, when somebody goes back from a release that took something away, and when an earlier one has left it and is upgraded. Each time somebody can sign in and read patients and payments                                                                                                                                              | the same                                                                                      |
| `Sonar scan`, `Sonar bar`         | [The three numbers](#the-sonar-bar-and-why-it-is-not-a-quality-gate) below                                                                                                                                                                                                                                                                                                                                                                    | no                                                                                            |

### The other workflows

| Check                                                      | Workflow                | What it asks                                                                                                                                                  | On your own computer                                                                              |
| ---------------------------------------------------------- | ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| `Storybook Required`                                       | `storybook.yml`         | Every component in the gallery of the design system, in every state, is drawn in a real browser and axe finds nothing in it                                   | the two commands in [crates/browser-tests](../crates/browser-tests/README.md)                     |
| `Supply Chain Required`                                    | `supply-chain.yml`      | Every package is on the list of what this is made of, nothing critical is known about any of them, and each [is what it has to be](#what-a-package-has-to-be) | `cargo deny --locked check`                                                                       |
| `Scan the image of ...`                                    | `container-scan.yml`    | Nothing critical is known about anything in the images a release publishes, and an image says what it is made of                                              | `docker build`, then `syft`, `cargo xtask image-contents` and `grype`                             |
| `Scan infrastructure files (Trivy config + Compose guard)` | `iac-scan.yml`          | Trivy finds nothing in the Dockerfiles, and the Compose file has nothing on [our own list](security-gates.md#infrastructure-misconfiguration)                 | `RUNNER_TEMP=$(mktemp -d) cargo xtask infrastructure`, with `trivy`; the Compose file in `verify` |
| `Review dependency changes`                                | `dependency-review.yml` | A pull request brings in no package with a known vulnerability that is moderate or worse                                                                      | no                                                                                                |
| `CodeQL`                                                   | `codeql.yml`            | Data from outside reaches nothing it should not, in the Rust sources and in the workflows                                                                     | no                                                                                                |
| `Audit workflow security (zizmor)`                         | `workflow-audit.yml`    | No workflow can be made to run what somebody outside wrote, or has more rights than it needs                                                                  | `zizmor --persona=pedantic --min-severity=low .github/`                                           |
| `Detect secrets (Gitleaks)`                                | `secret-scan.yml`       | No commit has a credential in it, not even one that a later commit takes out                                                                                  | `gitleaks git`                                                                                    |
| `Detect secrets (secretlint)`                              | `secret-scan.yml`       | No file has a credential in it, and no file with settings is tracked                                                                                          | in `verify`; `cargo xtask secrets --tracked`                                                      |
| `Synthetic data only`                                      | `phi-guard.yml`         | No file holds what looks like the details of a real person                                                                                                    | in `verify`                                                                                       |
| `No named external product`                                | `forbidden-terms.yml`   | No change, message or description names a product on a private list                                                                                           | no                                                                                                |
| `Cited advisories exist`                                   | `advisory-ids.yml`      | Every security advisory that a file names is a real one                                                                                                       | `cargo xtask advisories`                                                                          |
| `Accepted findings are still current`                      | `exception-expiry.yml`  | Each exception in `.grype.yaml`, `.trivyignore` and `deny.toml` is dated and not overdue, and [no word](security-gates.md#exception-expiry) mutes a scanner   | in `verify`                                                                                       |
| `Aikido reviewed this pull request`                        | `aikido-coverage.yml`   | The checks of Aikido ran. One that declines looks like one that passed                                                                                        | no                                                                                                |
| `Validate PR title`, `Validate commit messages`            | `pr-governance.yml`     | The title and each commit read `type(scope): subject`                                                                                                         | the `commit-msg` hook                                                                             |
| `Promotion source`, `Promotion drift`                      | `promotion-guard.yaml`  | Only `dev` is merged into `main`, and `main` has nothing that `dev` lacks                                                                                     | no                                                                                                |
| `Scorecard analysis`                                       | `scorecard.yml`         | OpenSSF Scorecard, how well this repository guards its supply chain, published. It fails nothing                                                              | no                                                                                                |

Apps post two more: `GitGuardian Security Checks` and `Aikido Security: check code`.
[security-gates.md](security-gates.md) says more about the ones that are about security.

`Storybook Required` and `Detect secrets (secretlint)` have the name of a tool that is gone, and what
another name calls the Compose guard is `cargo xtask compose` today. The rules of `dev` ask for checks
with these names, so the names stay.

## Coverage

Every crate has at least 95% of its lines, its functions and its regions covered, each crate by
itself. A region is a piece of code that always runs as a whole, so it also shows a condition of which
only one half was ever tried. One number for all of them would hide a crate that nobody tests behind
the others.

All tests run once, and `cargo xtask coverage` reads what that measured. It also names every file with
a function in it that no test was built with, because a report says nothing about such a file, and
nothing is easily taken for nothing wrong.

What counts is the code, and not its tests. Those that stand beside the code have a file of their own,
`src/<module>/tests.rs`, which the report leaves out like everything under `tests/`. A test between the
lines it tests would be counted as code that is covered, so `coverage` names it. It also names a file
with tests that no `mod` line leads to, because those never run.

`crates/client/src/browser` is only in a build for a browser, so the tests of `crates/client-files` drive
it in one, with a page for each line of what it promises to one. In this run their pages have a program
that counts what runs in it. `coverage` puts together what every page has counted, and holds the crate
`client` to the bar with all of its files. [The README of `crates/client-files`](../crates/client-files/README.md#how-much-of-the-program-they-reach)
says how that works, and how to see the lines that no test reaches.

What only runs while something is built is in no number: the `build.rs` of `i18n`, of `client-files` and
of `browser-tests`. When one of them goes wrong there is no build, and what they make is what the tests
of these crates work with.

The number is `BAR` in `crates/xtask/src/coverage.rs`. It is never lowered to get a change through.

## The Sonar bar, and why it is not a quality gate

Every project is held to three numbers:

| Measure                                | Limit  |
| -------------------------------------- | ------ |
| `coverage`                             | >= 95% |
| `duplicated_lines`                     | 0      |
| `violations` (open issues of any kind) | 0      |

There are three projects: `yosemitecrew_openrunic_Web` and `_Portal` for the crates of the two apps,
and `_Api` for every other crate. Each is configured by the `sonar-project.properties` in
`crates/web`, `crates/portal` and `crates/api`.

The obvious place to state those numbers is a SonarCloud quality gate, and that is not where they
live. Attaching a custom gate to a project needs a plan this organisation does not have, so the only
verdict SonarCloud will produce is the built-in **Sonar way**: 80% coverage and 3% duplication on new
code, ratings at A, hotspots reviewed, and no condition on the issue count at all.

`Sonar scan` still waits for that gate, because ratings and hotspot review are real checks and cost
nothing to keep. `Sonar bar` then runs `cargo xtask sonar-thresholds`, which reads what the analysis
published and fails when any of the three numbers is missed.

That also closes two gaps that a gate about new code always has:

- An analysis of a pull request evaluates **conditions about new code only**, and drops even those
  when the pull request brings no new lines. A change can pass a green gate while the project as a
  whole sits well below the bar.
- Sonar way has no condition about issues, so a project accumulating smells passes it indefinitely as
  long as each individual change is clean.

What the three measures mean depends on what is analysed:

- A push to `main` analyses the main branch, and all three are figures for the whole branch: the
  project as a whole must sit at 95% coverage, zero duplication and zero open issues.
- The analysis of a pull request publishes `coverage` and `duplicated_lines` for the whole
  project as of its last commit, while `violations` counts the issues open on the pull request itself.
  So a pull request holds the whole project to coverage and duplication and itself to zero issues, and
  the condition of zero issues on the whole branch is carried by the push to `main`.

Of the lines that are there twice it is the number that counts and not the share. Sonar publishes the
share with one digit, so a large project can have dozens of such lines and 0.0%.

A measure that the analysis did not publish fails the check. Sonar publishes no `coverage` at all
when it found no report, and reading that as zero, or as fine, would turn a broken pipeline into a
verdict.

The scanner holds a token, so the job it runs in builds and runs nothing from this repository. It
reads the sources and the coverage that another job measured. It waits for `Repository checks` as well,
where `cargo xtask sonar-settings` refuses a settings file with anything in it that is not on its list.
Clippy runs in a job of its own, where every warning is an error. Many of Sonar's rules for Rust name a
lint of Clippy, and some report only what Clippy finds. Six of those lints are not among Clippy's `all`,
so the root `Cargo.toml` names them, and that job looks for them as well.

To move a number, change it in `crates/xtask/src/sonar_thresholds.rs` and in this table together. To
exempt a specific finding, the exclusion goes in the `sonar-project.properties` of its project, for
one rule in one file, with its reason and what would bring it back - never by lowering one of these
three.

## What a package has to be

`deny.toml` has the policy for the packages our programs are built from, and `cargo deny` applies it.
Everything is refused unless it is allowed:

- **Its licence** is on a list, each with the reason why it can be combined with AGPL-3.0-only. GPL and
  LGPL packages are not approved in advance: the first one is a decision of its own.
- **Nothing is known to be wrong with it**, whatever the score. A version its author took back is
  refused as well, and so is a package that nobody looks after any more.
- **It comes from crates.io.** No list of advisories covers a package from a Git repository.
- **It has no build script that nobody has read.** Such a script runs on the computer of whoever
  compiles the package, so each package that may have one is named.

syft and grype look at the same packages from another side: syft writes the list of what a release is
made of, and grype compares it with more than one source of vulnerabilities. `cargo xtask packages-listed`
refuses a list that lacks a package of `Cargo.lock`. They also look at the finished images, because what is
in one is what somebody runs.

A licence that is allowed still asks for something, nearly every one that its text goes along with a
copy. An image is a copy. So once the programs are compiled, `ci notices` collects the texts of all that
is linked into them, and where one is missing there is no image.
[`crates/ci/README.md`](../crates/ci/README.md) says what to do then.

An exception in `deny.toml` is **not** a finding that a licence is compatible or a package safe. It
records what was checked and why that is enough here, and each has a date.

It is not a grant of rights over somebody else's content either. The licensed clinical terminology
this project deliberately does not have in it - the code sets behind CPT, the VSAC value sets a
quality measure reads - is governed by its publishers, and nothing openrunic writes in a policy file
changes what a deployment may redistribute. That separation is the subject of `crates/terminology`,
and [THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md) records what actually ships.

## Why a generated page needs a gate at all

`docs/roadmap.md` is made by `cargo xtask roadmap` from the files that already own the truth: the
capability map, the list of FHIR modules the API serves, the translations and the manifests. It is
committed rather than made on demand so that a reader gets the page without running anything and a
reviewer sees, in the diff, what a change does to the published status.

`docs/feature-map.md` comes out of the same command. It draws every feature with the pillars of the
product it is for, from the capability map and from `docs/planned-features.md`.

Committing a generated file creates the one failure it was written to prevent. The day a capability
moves from a seam to shipped, `emr-capabilities.md` changes and the roadmap does not, and nothing
complains: the page keeps saying the old thing, in public, indefinitely. `cargo xtask roadmap --check`
makes both pages again and fails if a committed one differs, which turns that silence into a red check
on the pull request that caused it.

## Which gates block a merge

A gate that cannot block is a gate that reports. Both are useful, but only one of them stops
something reaching a clinic, and the difference has to be a decision rather than an accident of which
check happened to be wired first.

| Branch         | What its rules ask for                                                                                                                                                                                                                                                                                                                                        |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `dev`, `main`  | `CI Required`, `Detect secrets (Gitleaks)`, `GitGuardian Security Checks`, `Aikido Security: check code`                                                                                                                                                                                                                                                      |
| `dev` as well  | `Storybook Required`, `Supply Chain Required`, `CodeQL`, `Scan infrastructure files (Trivy config + Compose guard)`, `Audit workflow security (zizmor)`, `Review dependency changes`, `Detect secrets (secretlint)`, `Synthetic data only`, `No named external product`, `Cited advisories exist`, `Accepted findings are still current`, `Validate PR title` |
| `main` as well | `Promotion source`                                                                                                                                                                                                                                                                                                                                            |

`main` asks for less because everything that reaches it has been through `dev`, and `Promotion source`
is what makes sure of that.

`CI Required`, `Storybook Required` and `Supply Chain Required` each stand for every job of their
workflow. A job that was cancelled or left out has found nothing, so it does not count as passed; the
few that may be left out are named where the results are read, and in `crates/xtask/src/pipelines.rs` with
the reason. `cargo xtask pipelines` fails when a job is missing there, and when a job or a step may fail
without anybody hearing of it. Do not edit one of these three to make a branch green.

Three scanners for secrets is deliberate rather than redundant. Gitleaks matches patterns in every
commit, our own check knows which files may not be there at all, and GitGuardian scores entropy and
validates some findings against live services. In a repository that will hold clinical records,
running all of them costs a few seconds per pull request.

The security scanners are required because "the security scanner is red but the merge went through"
is a sentence that should not be possible in a health record system, whatever the finding turns out
to be. A false positive therefore blocks a merge until somebody looks at it, which is the intended
cost - the alternative is a red badge nobody has to answer for.

The exceptions below are what keeps that cost bounded: a verified false positive is recorded, with
its reasoning and a revisit condition, and stops blocking. What it does not do is stop being read.

## Dependency upgrades

**One toolchain for everybody.** `rust-toolchain.toml` names the compiler, its parts and its targets.
rustup installs them when cargo is first run, so what a contributor sees and what CI sees come from
the same compiler. It is changed by hand, in a pull request of its own, because a new Clippy finds new
things.

**Always with the versions in `Cargo.lock`.** Everything CI builds, it builds with `--locked`. A
manifest that was changed without the lock file fails there, and does not quietly bring in a version
nobody has seen.

**Majors arrive in their own pull request.** Minor and patch updates of crates and actions - which are
nearly always safe, and which carry most security fixes - stay pooled and land quickly. Majors are the
ones that break, and pooling them meant one broken major held every routine patch behind it. Separated, a
broken major blocks only itself. The base images are the exception: all of their updates come together,
so that what builds a program and what runs it do not drift apart.

**Nothing new on its first day.** Dependabot waits five days before it proposes a version, and
fourteen for a major version of a crate. Whoever adds or updates a package by hand gets no version that is younger than
three days: `.cargo/config.toml` says so, and cargo names the newer one it passed over. A release
published with a stolen account is usually taken back within hours. A repair that cannot wait is
brought in with `CARGO_REGISTRY_GLOBAL_MIN_PUBLISH_AGE=0`, and the pull request says why.

**Nothing is held back without a reason.** An `ignore` entry in `.github/dependabot.yml` says why, and
what has to happen before it can go. There is none at the moment.

## Where each gate's exceptions live

A suppression is only defensible if the next reader can find it and see why. Every exception in
this repository sits beside the gate it applies to, names what was verified, and carries a revisit
condition.

| Gate                           | Exceptions                                                               |
| ------------------------------ | ------------------------------------------------------------------------ |
| Clippy                         | The root `Cargo.toml` and `clippy.toml`; no `#[allow]` in the code       |
| Sonar                          | `crates/{api,web,portal}/sonar-project.properties`, one for each project |
| Licences, advisories, origin   | `deny.toml`                                                              |
| Vulnerabilities (grype)        | `.grype.yaml`, for the source tree and for the images                    |
| Dockerfiles and infrastructure | `.trivyignore` for Trivy, `.hadolint.yaml` for hadolint                  |
| Workflow audit (zizmor)        | `.github/zizmor.yml`                                                     |
| CodeQL                         | None in a file: a finding is dismissed in the Security tab               |
| Secrets                        | `.gitleaks.toml`, `.gitguardian.yaml`, `crates/xtask/src/secrets.rs`     |
| Synthetic data only            | `crates/xtask/src/phi.rs`                                                |
| Aikido                         | `.github/aikido-plan.json`, see [security-gates.md](security-gates.md)   |

`cargo xtask exceptions` reads `.grype.yaml`, `.trivyignore` and `deny.toml`. It refuses an entry without
a date, and fails once the date has passed. It does not read the others in this table. It also refuses a
word in any text file that tells a scanner to look away, because that would be an exception in none of
these places. [security-gates.md](security-gates.md#exception-expiry) has the words it knows, and the one
that may stand in Rust code with a date.

`.gitguardian.yaml` ignores **matches, never paths**. Path-ignoring a file means a real credential
pasted there later goes unreported, and the file we would most be tempted to ignore is a test about
credential handling: exactly where a real one is most likely to land by accident.
