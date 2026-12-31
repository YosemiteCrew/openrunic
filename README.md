<p align="center">
  <a href="https://github.com/YosemiteCrew/openrunic">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="crates/ui/assets/logo/lockup-horizontal-dark.svg">
      <img src="crates/ui/assets/logo/lockup-horizontal-light.svg" width="360" alt="openrunic">
    </picture>
  </a>
</p>

<h1 align="center">Open-Source Operating System for Human Health</h1>

<p align="center">
  <b>A free, self-hostable agent first electronic medical record</b><br />
  and the open platform that grows around it.
</p>

<p align="center">
  Built for the practices that carry primary care, the people who depend on them,<br />
  and the developers extending both.
</p>

<div align="center">

[![CI](https://github.com/YosemiteCrew/openrunic/actions/workflows/ci.yaml/badge.svg?branch=dev)](https://github.com/YosemiteCrew/openrunic/actions/workflows/ci.yaml)
[![CodeQL](https://github.com/YosemiteCrew/openrunic/actions/workflows/codeql.yml/badge.svg?branch=dev)](https://github.com/YosemiteCrew/openrunic/actions/workflows/codeql.yml)
[![Supply chain](https://github.com/YosemiteCrew/openrunic/actions/workflows/supply-chain.yml/badge.svg?branch=dev)](https://github.com/YosemiteCrew/openrunic/actions/workflows/supply-chain.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/YosemiteCrew/openrunic/badge)](https://scorecard.dev/viewer/?uri=github.com/YosemiteCrew/openrunic)

[![License: AGPL v3](https://img.shields.io/badge/License-AGPL%20v3-4CAF50)](LICENSE)
[![FHIR R4](https://img.shields.io/badge/FHIR-R4-C4552D)](https://hl7.org/fhir/R4/)
[![Contribute](https://img.shields.io/badge/Contribute-FF9800)](CONTRIBUTING.md)
[![Code of Conduct](https://img.shields.io/badge/Code%20of%20Conduct-2E211A)](CODE_OF_CONDUCT.md)
[![Components](https://img.shields.io/badge/Components-gallery-A9714B)](https://yosemitecrew.github.io/openrunic/)
[![Ask DeepWiki](https://deepwiki.com/badge.svg)](https://deepwiki.com/YosemiteCrew/openrunic)

</div>

<div align="center">

[![Rust](https://img.shields.io/badge/Rust-1.101-2E211A?logo=rust&logoColor=white)](rust-toolchain.toml)
[![WebAssembly](https://img.shields.io/badge/WebAssembly-in%20the%20browser-654FF0?logo=webassembly&logoColor=white)](crates/client/README.md)
[![PostgreSQL](https://img.shields.io/badge/PostgreSQL-17-4169E1?logo=postgresql&logoColor=white)](https://www.postgresql.org/)

</div>

<br>

## Project activity

<div align="center">

[![Stars](https://img.shields.io/github/stars/YosemiteCrew/openrunic?style=flat&color=C4552D&logo=github)](https://github.com/YosemiteCrew/openrunic/stargazers)
[![Forks](https://img.shields.io/github/forks/YosemiteCrew/openrunic?style=flat&color=8C5E3C&logo=github)](https://github.com/YosemiteCrew/openrunic/network/members)
[![Contributors](https://img.shields.io/github/contributors/YosemiteCrew/openrunic?color=6B7A4F)](https://github.com/YosemiteCrew/openrunic/graphs/contributors)
[![Open issues](https://img.shields.io/github/issues/YosemiteCrew/openrunic?color=A9714B)](https://github.com/YosemiteCrew/openrunic/issues)
[![PRs welcome](https://img.shields.io/badge/PRs-welcome-C4552D)](CONTRIBUTING.md)
[![Discussions](https://img.shields.io/github/discussions/YosemiteCrew/openrunic?color=2E211A&logo=github)](https://github.com/YosemiteCrew/openrunic/discussions)
[![Last commit](https://img.shields.io/github/last-commit/YosemiteCrew/openrunic/dev?color=8C5E3C)](https://github.com/YosemiteCrew/openrunic/commits/dev)
[![Commit activity](https://img.shields.io/github/commit-activity/m/YosemiteCrew/openrunic?color=A9714B)](https://github.com/YosemiteCrew/openrunic/pulse)
[![Code size](https://img.shields.io/github/languages/code-size/YosemiteCrew/openrunic?color=6B7A4F)](https://github.com/YosemiteCrew/openrunic)

</div>

GitHub keeps only the last 14 days of traffic and discards the rest, so its own graphs cannot answer
"how many clones since launch". A scheduled job snapshots that window daily and folds it into a
running total on the `traffic-data` branch, keeping one record per date so an overlapping window
cannot double-count. Those totals are deliberately not badged here: the history begins at the first
snapshot the job managed to record rather than at the first commit, and a badge on this page would
be read as a count since launch. [`docs/traffic.md`](docs/traffic.md) explains how the history is
collected and how to read it.

<br>

## Code quality

The analysis is kept in three projects: Web and Portal are the crates of the two apps, and API is everything
else.

<div align="center">

[![SonarQube Cloud](https://sonarcloud.io/images/project_badges/sonarcloud-white.svg)](https://sonarcloud.io/organizations/yosemitecrew/projects?search=openrunic)

</div>

| Metric            | Web                                                                                                                                                                                                                                           | API                                                                                                                                                                                                                                           | Portal                                                                                                                                                                                                                                              |
| ----------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Quality gate      | [![Quality gate](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Web&metric=alert_status)](https://sonarcloud.io/summary/new_code?id=yosemitecrew_openrunic_Web)                                              | [![Quality gate](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Api&metric=alert_status)](https://sonarcloud.io/summary/new_code?id=yosemitecrew_openrunic_Api)                                              | [![Quality gate](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Portal&metric=alert_status)](https://sonarcloud.io/summary/new_code?id=yosemitecrew_openrunic_Portal)                                              |
| Coverage          | [![Coverage](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Web&metric=coverage)](https://sonarcloud.io/component_measures?id=yosemitecrew_openrunic_Web&metric=coverage)                                    | [![Coverage](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Api&metric=coverage)](https://sonarcloud.io/component_measures?id=yosemitecrew_openrunic_Api&metric=coverage)                                    | [![Coverage](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Portal&metric=coverage)](https://sonarcloud.io/component_measures?id=yosemitecrew_openrunic_Portal&metric=coverage)                                    |
| Bugs              | [![Bugs](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Web&metric=bugs)](https://sonarcloud.io/project/issues?id=yosemitecrew_openrunic_Web&types=BUG)                                                      | [![Bugs](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Api&metric=bugs)](https://sonarcloud.io/project/issues?id=yosemitecrew_openrunic_Api&types=BUG)                                                      | [![Bugs](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Portal&metric=bugs)](https://sonarcloud.io/project/issues?id=yosemitecrew_openrunic_Portal&types=BUG)                                                      |
| Code smells       | [![Code smells](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Web&metric=code_smells)](https://sonarcloud.io/project/issues?id=yosemitecrew_openrunic_Web&types=CODE_SMELL)                                 | [![Code smells](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Api&metric=code_smells)](https://sonarcloud.io/project/issues?id=yosemitecrew_openrunic_Api&types=CODE_SMELL)                                 | [![Code smells](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Portal&metric=code_smells)](https://sonarcloud.io/project/issues?id=yosemitecrew_openrunic_Portal&types=CODE_SMELL)                                 |
| Vulnerabilities   | [![Vulnerabilities](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Web&metric=vulnerabilities)](https://sonarcloud.io/project/issues?id=yosemitecrew_openrunic_Web&types=VULNERABILITY)                      | [![Vulnerabilities](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Api&metric=vulnerabilities)](https://sonarcloud.io/project/issues?id=yosemitecrew_openrunic_Api&types=VULNERABILITY)                      | [![Vulnerabilities](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Portal&metric=vulnerabilities)](https://sonarcloud.io/project/issues?id=yosemitecrew_openrunic_Portal&types=VULNERABILITY)                      |
| Security rating   | [![Security rating](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Web&metric=security_rating)](https://sonarcloud.io/summary/new_code?id=yosemitecrew_openrunic_Web)                                        | [![Security rating](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Api&metric=security_rating)](https://sonarcloud.io/summary/new_code?id=yosemitecrew_openrunic_Api)                                        | [![Security rating](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Portal&metric=security_rating)](https://sonarcloud.io/summary/new_code?id=yosemitecrew_openrunic_Portal)                                        |
| Reliability       | [![Reliability](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Web&metric=reliability_rating)](https://sonarcloud.io/summary/new_code?id=yosemitecrew_openrunic_Web)                                         | [![Reliability](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Api&metric=reliability_rating)](https://sonarcloud.io/summary/new_code?id=yosemitecrew_openrunic_Api)                                         | [![Reliability](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Portal&metric=reliability_rating)](https://sonarcloud.io/summary/new_code?id=yosemitecrew_openrunic_Portal)                                         |
| Maintainability   | [![Maintainability](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Web&metric=sqale_rating)](https://sonarcloud.io/summary/new_code?id=yosemitecrew_openrunic_Web)                                           | [![Maintainability](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Api&metric=sqale_rating)](https://sonarcloud.io/summary/new_code?id=yosemitecrew_openrunic_Api)                                           | [![Maintainability](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Portal&metric=sqale_rating)](https://sonarcloud.io/summary/new_code?id=yosemitecrew_openrunic_Portal)                                           |
| Duplication       | [![Duplication](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Web&metric=duplicated_lines_density)](https://sonarcloud.io/component_measures?id=yosemitecrew_openrunic_Web&metric=duplicated_lines_density) | [![Duplication](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Api&metric=duplicated_lines_density)](https://sonarcloud.io/component_measures?id=yosemitecrew_openrunic_Api&metric=duplicated_lines_density) | [![Duplication](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Portal&metric=duplicated_lines_density)](https://sonarcloud.io/component_measures?id=yosemitecrew_openrunic_Portal&metric=duplicated_lines_density) |
| Technical debt    | [![Technical debt](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Web&metric=sqale_index)](https://sonarcloud.io/component_measures?id=yosemitecrew_openrunic_Web&metric=sqale_index)                        | [![Technical debt](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Api&metric=sqale_index)](https://sonarcloud.io/component_measures?id=yosemitecrew_openrunic_Api&metric=sqale_index)                        | [![Technical debt](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Portal&metric=sqale_index)](https://sonarcloud.io/component_measures?id=yosemitecrew_openrunic_Portal&metric=sqale_index)                        |
| Lines of code     | [![Lines of code](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Web&metric=ncloc)](https://sonarcloud.io/component_measures?id=yosemitecrew_openrunic_Web&metric=ncloc)                                     | [![Lines of code](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Api&metric=ncloc)](https://sonarcloud.io/component_measures?id=yosemitecrew_openrunic_Api&metric=ncloc)                                     | [![Lines of code](https://sonarcloud.io/api/project_badges/measure?project=yosemitecrew_openrunic_Portal&metric=ncloc)](https://sonarcloud.io/component_measures?id=yosemitecrew_openrunic_Portal&metric=ncloc)                                     |
| Security hotspots | [reviewed](https://sonarcloud.io/project/security_hotspots?id=yosemitecrew_openrunic_Web)                                                                                                                                                     | [reviewed](https://sonarcloud.io/project/security_hotspots?id=yosemitecrew_openrunic_Api)                                                                                                                                                     | [reviewed](https://sonarcloud.io/project/security_hotspots?id=yosemitecrew_openrunic_Portal)                                                                                                                                                        |

Security hotspots are the one row without a badge, and that is a limit of SonarCloud rather than an
omission: its badge endpoint answers HTTP 400 for both `security_hotspots` and
`security_hotspots_reviewed`, so any badge claiming to show them renders as a broken image. The
linked pages carry the real figure.

Every pull request is analysed by CodeQL, Gitleaks, dependency review and an SBOM supply-chain scan, and
by SonarQube Cloud unless it comes from a fork or from Dependabot, which get no access to it. Nothing
merges on a green tick alone: the bar is a clean board.

openrunic is a modern, open platform for healthcare software. It is built by
[Yosemite Crew](https://github.com/YosemiteCrew), the team behind the open-source operating system
for animal health, and applies the same philosophy to human healthcare: open standards, a fast and
pleasant developer experience, and software that clinics of any size can run themselves.

The project is organized around three pillars, mirroring Yosemite Crew:

- **Hospitals** - practice management, scheduling, encounters, and clinical workflows for care
  teams.
- **Patients** - patient-facing access to appointments, records, and communication.
- **Developers** - a clean FHIR R4 API surface and typed crates so others can build on top.

A fourth is planned: **Pharma**, a workspace of its own for the teams who develop, test, make and supply
medicines. [#675](https://github.com/YosemiteCrew/openrunic/issues/675) says what it will do, and in which order.

[`docs/feature-map.md`](docs/feature-map.md) draws every feature that is there and every one that is
planned, and shows which of the pillars each is for.

## What we're building first

A modern, fast, lightweight EMR:

- Patient demographics and registration
- Scheduling and appointment management
- Clinical encounters and documentation
- A FHIR R4 API at the service boundary, so integrations speak an open standard from day one
- Audit logging as a first-class feature, not an afterthought

## Project status

**0.5.0.** Substantial EMR functionality has shipped and has tests behind it.
[`docs/emr-capabilities.md`](docs/emr-capabilities.md) is the capability map: it records 44 of 53
capabilities as Done. Read it before assuming this project is either further along or further behind
than it is. Some of the 44 have no page yet and can only be used through the API, and their rows say so.

The nine that are not Done are worth reading as a group, because only one of them is waiting on
engineering: a video visit needs an adapter for a video service, and a page that starts it. Four need
licensed content that cannot be committed to an AGPL repository: drug-drug interactions, dose range
and renal dosing, formulary and benefit check, and the CPT and ICD-10 code sets. Four need an external
body: Direct secure messaging needs an accredited health information service provider, transmission to
pharmacy needs certification with a national prescription routing network, controlled substances need
DEA identity proofing, and ONC certification needs a testing body rather than a sprint. For the licensed
content and for the pharmacies, the place it plugs into is in the code.

Two things follow from a version that still starts with a zero, and they matter more than the
feature list:

> **Authentication is OIDC, and it is off until you configure it.** Point `OIDC_ISSUER`,
> `OIDC_AUDIENCE` and `OIDC_JWKS_URI` at your provider and the API verifies every bearer token
> against its published keys; add `OIDC_CLIENT_ID` and `OIDC_REDIRECT_URI` and the staff
> application signs people in with the authorization code flow and PKCE. openrunic issues no
> credentials of its own and stores no passwords.
>
> For whoever configures none of that, `docker-compose.yml` sets `OPENRUNIC_AUTH_MODE=demo-tokens`. It
> maps a short list of tokens published in this repository onto demo users, and the API prints a banner
> saying so on every boot. That path is for a laptop, not for a network anyone else can reach. With
> neither of the two, the API starts in development only.
>
> **APIs, schemas, and crate boundaries will change without notice. Do not run this in
> production, and do not put real patient data into it.**

[`docs/self-hosting.md`](docs/self-hosting.md) covers what openrunic is ready for today: an
evaluation on a machine you control, on a network nobody else is on.

[`docs/demo.md`](docs/demo.md) covers the other way to look at it: a public demonstration, which is the
same installation with one setting. Every record in it is invented, everybody who visits can sign in as
somebody of the demo practice, and what they change is kept for everybody to see until its database is
emptied.

## Tech stack

| Layer           | Choice                                                                                       |
| --------------- | -------------------------------------------------------------------------------------------- |
| Language        | Rust, in one Cargo workspace. [ADR-0009](docs/adr/0009-rust.md) says what is not, and why    |
| Web apps        | axum and maud: the staff EMR and the patient portal, with every page drawn on the server     |
| In the browser  | A small WebAssembly program for what a page cannot do itself. Generated JavaScript loads it. |
| API             | axum, serving FHIR R4 at the API boundary                                                    |
| Database        | PostgreSQL, the relational source of truth, with row-level security                          |
| Interop         | Codecs of our own for FHIR R4, C-CDA, HL7 v2 and X12, and CDS Hooks                          |
| Components      | `crates/ui`, the design system, with a gallery that shows every component                    |
| Tests           | `cargo test`, and both apps used in a real browser                                           |
| Lint and format | Clippy and rustfmt, and `cargo xtask` for stylesheets, documents and everything else         |

## Repository layout

```text
openrunic/
├── crates/        # Everything that runs, grouped below. Each crate has a README
├── docs/          # ADRs, the feature and capability maps, self-hosting, the demo, and the gates
├── ops/           # What the database container runs when it is made
└── .github/       # The pipelines
```

**Programs** - `api` (the FHIR R4 API boundary, and what both apps ask), `web` (the staff EMR and the
public pages), `portal` (the patient portal), `client` (the part of both that runs in the browser),
`ops` (install, backup, restore, upgrade).

**Areas** - an area of the API is a crate that begins with `api-`, an area of the staff app begins with
`web-`, and one of the portal with `portal-`. What all of them share is in `api-core` and in `app-core`.

**Foundations** - `schema` (what a value has to look like), `database` (every table, the migrations and
row-level security), `ui` (design tokens, components and their gallery), `i18n` (the texts of both apps,
and their languages).

**Interoperability** - `fhir` (the records as R4 resources, and a patient read from one), `ccda`
(C-CDA R2.1 generate and import), `hl7v2` (ADT, ORU, ORM, VXU and acknowledgements), `x12`
(270/271, 837P, 835, 277, 999, 278), `cds-hooks` (CDS Hooks 2.0 discovery, validation and cards),
`terminology` (bring your own; nothing licence-restricted is committed).

**Clinical and revenue** - `clinical-safety` (allergy and duplicate-therapy screening at
prescribing), `growth` (CDC LMS percentiles), `forms-engine` (form definitions, validation and
answers), `inventory` (stock, lots and dispensing), `quality` and `mips` (clinical quality measures
and their scores), `pricing` (fee schedules and sliding-scale discounts), `collections` (unpaid
balances), `adapters` (partner seams for eRx, payments, video and clearinghouses).

**Assistant** - `agent` (the loop, approval gating, tenant scoping and budget caps; ADR-0005),
`agent-tools` (the tool catalogue and the compartment rules the loop may reach), `assistant-panel`
(the conversation, the same in both apps).

**Development** - `xtask` (the checks and chores of this repository), `ci` (what the workflows do besides
that), `browser-tests` (both apps and the gallery, used as a person does).

## Getting started

Prerequisites: [rustup](https://rustup.rs), a C compiler, and Docker, which runs PostgreSQL. rustup reads
`rust-toolchain.toml` and installs the right Rust the first time cargo runs. Rust links every program with
the C compiler, which `build-essential` brings on Debian and Ubuntu and `xcode-select --install` on a Mac.

```bash
export PGPASSWORD="$(openssl rand -hex 16)"
docker run --rm --detach --name openrunic-tests --publish 127.0.0.1:5432:5432 \
  --env POSTGRES_PASSWORD="$PGPASSWORD" postgres:17-alpine
export DATABASE_URL="postgresql://postgres:$PGPASSWORD@127.0.0.1:5432/postgres"

cargo test -p openrunic-api-patients   # the tests of one crate
cargo xtask verify                     # every gate that needs no scanner, browser or internet
cargo xtask                            # lists the other checks and chores
```

Some of the tests start other programs, such as `openssl` and `jq`.
[docs/quality-gates.md](docs/quality-gates.md#on-your-own-computer) has the list.

[CONTRIBUTING.md](CONTRIBUTING.md#run-it-from-the-sources) says how to start the API and both apps from
the sources, on a database with the demo practice in it.

### Or run the whole thing in Docker

To see openrunic running rather than to work on it, Docker is the shorter path: it needs no Rust and no
PostgreSQL on the host.

```bash
cp .env.example .env
chmod 600 .env
# Replace every `generate-me` in .env with a fresh value:
openssl rand -hex 32
docker compose up --build
```

That brings up Postgres, the API and the staff app, applies every migration, and adds a demo practice.
The public pages are open to everybody. To sign in as somebody of the demo practice, set
`OPENRUNIC_DEMO_MODE=true` in `.env` first. Without that and without an identity provider, nobody can.

Three keys in `.env.example` say `generate-me`: `POSTGRES_PASSWORD`, `OPENRUNIC_DB_APP_PASSWORD` and
`SESSION_COOKIE_SECRET`. Replace all three. The staff app does not start with the last one as it is, but
the database would, and everybody reading this repository knows that word. On a machine that has Rust and
a C compiler, `cargo ops setup` does the same job and makes them for you.

[`docs/self-hosting.md`](docs/self-hosting.md) is the full guide, written for whoever looks after
the computers at a clinic rather than for a developer: what to run, how to back it up and restore
it, how to upgrade, and what has to be true before it can hold a real record.

## Contributing

We welcome contributions. Please read [CONTRIBUTING.md](CONTRIBUTING.md) for the development
workflow, commit conventions, and quality gates, and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) for
community expectations. Security issues should follow [SECURITY.md](SECURITY.md), not the public
issue tracker.

Key rules worth knowing up front:

- All pull requests target the `dev` branch.
- PR titles must follow Conventional Commits with a required scope, e.g. `feat(api): ...`.
- Never include real patient data anywhere: issues, code, tests, fixtures, screenshots, or logs.

## Compliance disclaimer

Please read this carefully before deploying openrunic anywhere near real patient data.

- **openrunic is software, not a certified medical device.** It has not been certified, cleared, or
  approved by any regulatory body (FDA, EU MDR notified bodies, ONC, or others), and no such
  certification is implied.
- **openrunic is not itself HIPAA-compliant or GDPR-compliant.** Compliance is a property of a
  deployment, not of source code. If you deploy openrunic, you are responsible for meeting your own
  regulatory obligations, including HIPAA Business Associate Agreements, GDPR Article 9 safeguards
  for health data, and any local law that applies to you.
- **The software provides building blocks, not guarantees.** Features such as audit logging and
  access control are designed to support compliant deployments, but including them does not make
  any deployment compliant.
- **openrunic does not provide medical advice.** Nothing in this software is intended to provide
  medical advice, diagnosis, or treatment recommendations. Clinical decisions are the
  responsibility of qualified healthcare professionals.

See [docs/compliance.md](docs/compliance.md) for the project's regulatory posture in more detail.

## License

openrunic is licensed under the [GNU Affero General Public License v3.0 only](LICENSE)
(AGPL-3.0-only). If you run a modified version of openrunic as a network service, the AGPL requires
you to offer the source of your modified version to its users.

Copyright (C) 2026 openrunic contributors
