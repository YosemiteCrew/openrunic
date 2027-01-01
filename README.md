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
  <b>One free, self-hostable, agent-first platform</b><br />
  for practices, for patients, for developers and for pharma.
</p>

<p align="center">
  From the first molecule of a new medicine to the person who takes it,<br />
  and for everybody who looks after people's health on the way.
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

<p align="center">
  <a href="#what-you-can-do-with-it">What it does</a> ·
  <a href="#try-it-on-your-computer">Try it</a> ·
  <a href="#project-status">Project status</a> ·
  <a href="#get-help-and-take-part">Get help</a> ·
  <a href="#for-developers">For developers</a>
</p>

## openrunic in 20 seconds

https://github.com/user-attachments/assets/cffe6bef-a7e6-465f-b339-c8fc9bd6743e

The launch film of version 0.7.0. It has sound, which GitHub leaves off until you press the loudspeaker. Its screens show
three things that are new for practices: what you type stays when it could not be saved, a critical result is marked as
critical, and every visit counts once in what a patient owes.

<details>
<summary>The film in words</summary>

Nobody speaks in it. It starts with the logo and falls into the point of light at its centre, which is an atom of iron.
These words appear on the way:

1. **There is iron in your blood.** Around the atom grows heme, the part of the blood that holds on to oxygen.
2. **It carries every breath you take.** Red blood cells stream past. Then they stand still and turn to rust.
3. **Now Rust carries the record.** The words rise out of the rust in large letters. Rust is also the name of the
   language that openrunic is written in.
4. **What you type stays.** A note could not be sent. The app says so, and the note is still there.
5. **Critical is marked critical.** A potassium value of 6.2 has the label "Critical value".
6. **Every visit counts once.** The billing page shows what patients owe.

The page turns into cloth, and the cloth winds itself into the logo. Below the logo stand the tagline, the four pillars
and the version, and the advice to try openrunic with sample data and not with real patients yet.

You hear a heartbeat at first. The music starts with "Now Rust carries the record" and ends with a long chord.
Everybody on the screens is invented, and the sound was made for this film.

</details>

## What is openrunic?

openrunic is an open-source operating system for human health. Giving care, receiving it, building software for it and
developing new medicines belong together, but today each of them runs on systems that hardly know of the others.
openrunic puts all four on one open foundation. Each is a pillar with an app or a workspace of its own:

| Pillar                      | Who it is for                                                | What it is for                                                                                            | Today                            |
| --------------------------- | ------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------- | -------------------------------- |
| **Practices and hospitals** | The front desk, doctors, nurses and the billing team         | The whole working day: appointments, medical records, orders and results, prescriptions and billing       | Ready to try                     |
| **Patients**                | Patients, and those who look after them                      | Their own record, appointments, forms, messages and statements                                            | Ready to try                     |
| **Developers**              | Everybody who builds software for health                     | Open standards such as FHIR R4 and SMART on FHIR, and every line of the source code                       | Ready to try, and still changing |
| **Pharma**                  | Everybody who discovers, tests, makes and supplies medicines | Drug discovery, clinical trials, drug safety, approvals and supply, with less idle time between the steps | Planned                          |

**Why together?** Because each pillar has something that another one needs. Once pharma is there, doctors will be able to
tell their patients about a study that suits them. If a patient agrees, the study will take what it needs from the
medical record, and nobody has to type it a second time. Without that agreement it will not even learn who the patient
is. And whoever develops a medicine will see what the next step is waiting for. Pharma calls the idle time between two
steps white space. For patients it is a longer wait for a medicine that they need.

You install openrunic on a computer you control, so the records stay with you. The code is open: anybody can read it, use
it and make it better.

It is made by [Yosemite Crew](https://github.com/YosemiteCrew), the team behind the open-source operating system
for animal health.

> [!IMPORTANT]
> openrunic is not ready for real patients yet. Try it with the invented practice that comes with it, and keep
> real patient data out. [Project status](#project-status) says what is still missing.

## What you can do with it

### For practices and hospitals

| Your job         | What openrunic helps you with                                                                              |
| ---------------- | ---------------------------------------------------------------------------------------------------------- |
| Front desk       | Registering patients, finding and booking a free time, checking people in, seeing who is waiting and where |
| Doctor or nurse  | Reading and updating the chart, writing and signing notes, ordering tests, signing the results             |
| Billing          | Following every claim, payment and statement, and seeing what is still owed                                |
| Practice manager | Looking after colleagues, sites, forms and reports, and seeing who opened which record                     |

When you add a medicine, openrunic compares it with the patient's allergies, and warns when the same medicine, or one
like it, is already on the list. It does not know which medicines harm each other or which dose is too high, because that
takes data with a licence. It advises, and you decide.

### For patients

The patient portal shows people their own record: conditions, medicines, allergies, vaccinations, appointments and
statements. They can answer a message from the practice, and fill in its forms at home.

### For developers and other systems

openrunic speaks the open standards that other health software already knows: an API in
[FHIR R4](https://hl7.org/fhir/R4/), sign-in for SMART on FHIR apps, bulk export, and CDS Hooks for clinical advice.
[For developers](#for-developers) has the rest.

### For pharma, planned

A workspace with its own sign-in, for the teams who take a medicine from the first molecule to the patient. None of it is
there yet. This is what it will do:

| Your job              | What openrunic will help you with                                                                                                          |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| Drug discovery        | Keeping every molecule with its safety studies, and seeing what has to be finished before the next step can begin                          |
| Clinical trials       | Planning and running studies, inviting participants through their own doctors, and taking data from the medical records of those who agree |
| Drug safety           | Receiving every report of harm, and telling each authority in time                                                                         |
| Regulatory affairs    | Approvals, submissions and labels, each with its deadline                                                                                  |
| Production and supply | Batches, releases, shipments and recalls, down to the practice that has the pack on its shelf                                              |

[The plan](https://github.com/YosemiteCrew/openrunic/issues/675) lists every part, and in which order they come. Do you
work in pharma? Tell us in the [discussions](https://github.com/YosemiteCrew/openrunic/discussions) what costs you the most
time.

### Good to know

- **Everything on one page.** The [feature map](docs/feature-map.md) draws every feature that is there and every one
  that is planned, and shows whom it is for.
- **Languages.** You can use both apps in English or Spanish. The clinical screens are in English only, because a
  wrong medical word can do harm, and a few others still wait for a translation.
- **Assistant.** There is one, and it is off until you switch it on. It looks things up and prepares work, and a
  person decides what happens.
- **Not on a page yet.** Some things work only through the API so far, such as starting a visit or moving an
  appointment. The [capability map](docs/emr-capabilities.md) says which.

## Try it on your computer

You need [Docker](https://docs.docker.com/get-docker/), 4 GB of memory and 20 GB of free disk. Everything
else comes along, so there is no database to install. The commands are for a terminal on Linux or a Mac.

**1. Get the code, and make your settings file from the example.**

```bash
git clone https://github.com/YosemiteCrew/openrunic.git
cd openrunic
cp .env.example .env
chmod 600 .env
```

**2. Open `.env` in a text editor and change four lines.**

- `POSTGRES_PASSWORD`, `OPENRUNIC_DB_APP_PASSWORD` and `SESSION_COOKIE_SECRET` say `generate-me`. Put a secret of its
  own in each of them. This command makes a new one every time you run it:

  ```bash
  openssl rand -hex 32
  ```

- Write `true` after `OPENRUNIC_DEMO_MODE=`, so that you can sign in as somebody of the invented practice.

**3. Start it.** The first time takes about a quarter of an hour, because everything is built from the source. After
that it takes half a minute.

```bash
docker compose up --build
```

**4. Look around.** When you read `openrunic-api listening on port 4000`, open http://localhost:3000/sign-in and pick
one of the six people. You are now in a practice with twenty invented patients, in the middle of a working day. Change
what you like.

Only your own computer can open these pages, because `.env` says `BIND_ADDRESS=127.0.0.1`. Leave it like that: whoever
can open them can sign in as anybody. And write nothing in there about a real patient.

To stop it, press Ctrl and C. To start again from the beginning, run `docker compose down --volumes`. That deletes the
whole database for good, so use it for this demo only. This is the staff app. The patient portal is a program of its own
for now, and [its README](crates/portal/README.md) says how to start it.

**Would you like to keep it running?** The [self-hosting guide](docs/self-hosting.md) is for whoever looks after the
computers at a clinic, and not for programmers. It has an installation with one command, your own sign-in, backups and
upgrades. If you want to show openrunic to others, read [how to run a demonstration](docs/demo.md).

## Project status

**0.7.0 is the newest release.** Of the 53 capabilities on our list for practices, patients and developers, 44 are done and
have tests behind them. The [capability map](docs/emr-capabilities.md) goes through all of them and says how far each one
goes. Pharma is planned, and the [feature map](docs/feature-map.md) shows what it will have.

The other nine wait for something:

| Not there yet                                                                                                      | What it waits for                                                         |
| ------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------- |
| Video visits                                                                                                       | A connection to a video service, and a page that starts the visit         |
| Drug interactions, dose checks, formulary and benefit checks, CPT and ICD-10 codes                                 | Content that needs a licence, and so cannot be part of an open repository |
| Sending prescriptions to a pharmacy, prescribing controlled substances, Direct secure messaging, ONC certification | Approval by a body outside of this project                                |

Three things to know before you rely on it:

- **Keep real patients out.** Do not run it in production, and do not put real patient data into it.
- **You have to set up the sign-in.** openrunic signs people in with the identity provider of your practice, over
  OpenID Connect, and keeps no passwords. Until you have set that up, the API accepts a few demo tokens that everybody
  can read in this repository, and says so whenever it starts. That is fine on your own computer and nowhere else.
- **It still changes.** APIs, the database and the crates can change with every release, without notice.

## Get help and take part

- **You have a question or an idea?** Start a [discussion](https://github.com/YosemiteCrew/openrunic/discussions).
- **Something does not work?** Open an [issue](https://github.com/YosemiteCrew/openrunic/issues/new/choose). The form
  asks what we need to know.
- **You found a security problem?** Please do not open an issue. [SECURITY.md](SECURITY.md) says how to tell us in
  private.
- **You would like to help?** [CONTRIBUTING.md](CONTRIBUTING.md) goes through it step by step, and the
  [Code of Conduct](CODE_OF_CONDUCT.md) says how we treat each other.

Three rules for every change:

- It goes to the `dev` branch.
- The title of the pull request says what kind of change it is and where, as in `feat(api): ...`.
- It never contains real patient data. That goes for issues, code, tests, screenshots and logs as well.

## For developers

openrunic is written in Rust, from the database to the program in the browser.

### Run the tests

You need [rustup](https://rustup.rs), a C compiler, and Docker for the database. rustup installs the right version of
Rust by itself. The C compiler comes with `build-essential` on Debian and Ubuntu, and with `xcode-select --install` on
a Mac.

```bash
# A database for the tests. It forgets everything when it stops.
export PGPASSWORD="$(openssl rand -hex 16)"
docker run --rm --detach --name openrunic-tests --publish 127.0.0.1:5432:5432 \
  --env POSTGRES_PASSWORD="$PGPASSWORD" postgres:17-alpine
export DATABASE_URL="postgresql://postgres:$PGPASSWORD@127.0.0.1:5432/postgres"

cargo test -p openrunic-api-patients   # the tests of one crate
cargo xtask verify                     # every check that needs no scanner, browser or internet
cargo xtask                            # a list of the other checks and chores
```

Some tests start other programs, such as `openssl` and `jq`, and
[docs/quality-gates.md](docs/quality-gates.md#on-your-own-computer) lists them.
[CONTRIBUTING.md](CONTRIBUTING.md#run-it-from-the-sources) says how to start the API and both apps from the sources.

### Tech stack

| Part            | What we use                                                                                 |
| --------------- | ------------------------------------------------------------------------------------------- |
| Language        | Rust, in one Cargo workspace. [ADR-0009](docs/adr/0009-rust.md) says what is not, and why   |
| Web apps        | axum and maud. The server draws every page of the staff app and the patient portal          |
| In the browser  | A small WebAssembly program for what a page cannot do itself. Generated JavaScript loads it |
| API             | axum, with FHIR R4 for everybody outside                                                    |
| Database        | PostgreSQL, where row-level security keeps practices apart                                  |
| Standards       | Our own code for FHIR R4, C-CDA, HL7 v2, X12 and CDS Hooks                                  |
| Design system   | `crates/ui`, with a [gallery](https://yosemitecrew.github.io/openrunic/) of every component |
| Tests           | `cargo test`, and both apps used in a real browser                                          |
| Lint and format | Clippy and rustfmt, and `cargo xtask` for stylesheets, documents and everything else        |

### Where to find things

```text
openrunic/
├── crates/        # Everything that runs. Each crate has a README
├── docs/          # Guides, maps of the features, decisions, and the checks
├── ops/           # What the database container runs when it is made
└── .github/       # The pipelines
```

| In `crates/`          | Where                                                                                                                                |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| The programs          | `api`, `web` (staff app and public pages), `portal` (patients), `client` (in the browser), `ops` (install, backup, restore, upgrade) |
| Their areas           | `api-...`, `web-...` and `portal-...`, one crate each. What they share is in `api-core` and `app-core`                               |
| The foundations       | `schema` (what a value has to look like), `database` (tables and migrations), `ui` (design system), `i18n` (texts and languages)     |
| The standards         | `fhir`, `ccda`, `hl7v2`, `x12`, `cds-hooks`, and `terminology`, to which you bring your own code systems                             |
| Clinical work         | `clinical-safety` (allergies, double therapy), `growth` (percentiles), `forms-engine`, `inventory`, `quality` and `mips` (measures)  |
| Money and partners    | `pricing` (fees and discounts), `collections` (unpaid balances), `adapters` (prescriptions, payments, video, clearinghouses)         |
| The assistant         | `agent` (how it works and what stops it), `agent-tools` (what it may use), `assistant-panel` (the conversation)                      |
| The development tools | `xtask` (checks and chores), `ci` (what the workflows do besides), `browser-tests`                                                   |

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

GitHub forgets its traffic figures after 14 days. A daily job keeps them on the `traffic-data` branch, and
[docs/traffic.md](docs/traffic.md) explains how to read them.

## Code quality

CodeQL, Gitleaks, a review of the dependencies and a scan of everything that goes into a build look at each pull request.
SonarQube Cloud does too, but not at those from forks and from Dependabot, because they have no access to it. A change is
merged when nothing is left to fix, and not before.

The figures below are live. **Web** is the staff app, **Portal** is the patient portal, and **API** is everything else.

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

Security hotspots have no badge, because SonarQube Cloud does not make one. The links lead to the real figures.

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
