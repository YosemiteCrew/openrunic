# Contributing to openrunic

Thank you for your interest in contributing. openrunic is an open-source operating system for
human health, and we want contributing to it to be straightforward and safe. This document covers
the workflow, conventions, and the non-negotiable rules for a health-data project.

By participating, you agree to our [Code of Conduct](CODE_OF_CONDUCT.md).

## Reporting bugs and requesting features

- **Bugs**: open an issue using the bug report template. Fill in the reproduction steps and
  environment sections; incomplete reports are much harder to act on.
- **Features**: open an issue using the feature request template before writing significant code,
  so we can agree on scope first.
- **Security vulnerabilities**: never open a public issue. Follow [SECURITY.md](SECURITY.md).

## Development setup

You need:

- [rustup](https://rustup.rs). It reads `rust-toolchain.toml` and installs the right Rust the first time cargo
  runs.
- A C compiler. Rust links every program with it, and it compiles the cryptography of the servers. On Debian
  and Ubuntu `build-essential` has one, and on a Mac `xcode-select --install` brings it.
- Docker, which runs the database.

Some of the tests start other programs, such as `openssl` and [`jq`](https://jqlang.org), and those that use a
browser need Chrome or Chromium. [docs/quality-gates.md](docs/quality-gates.md#on-your-own-computer) has the
whole list.

```bash
git clone https://github.com/YosemiteCrew/openrunic.git
cd openrunic
git switch dev        # where every change starts
cargo xtask hooks     # once in every clone: the checks before a commit and before a push
```

Most tests need a Postgres of their own. This one forgets everything when it is stopped, and it can
serve for trying things out as well:

```bash
export PGPASSWORD="$(openssl rand -hex 16)"
docker run --rm --detach --name openrunic-tests --publish 127.0.0.1:5432:5432 \
  --env POSTGRES_PASSWORD="$PGPASSWORD" postgres:17-alpine
export DATABASE_URL="postgresql://postgres:$PGPASSWORD@127.0.0.1:5432/postgres"
```

Common commands, first for one crate and then for all of them:

```bash
cargo test -p openrunic-fhir             # the tests of one crate
cargo test -p openrunic-fhir -- patient  # those with this word in their name
cargo clippy -p openrunic-fhir --all-targets --all-features -- -D warnings

cargo fmt --all        # lays out the Rust code
cargo xtask format     # lays out Markdown, YAML, JSON and CSS
cargo xtask verify     # every gate that needs no scanner, browser or internet
cargo xtask            # lists the other checks and chores
```

### Run it from the sources

The API and the apps are three programs. This gives them a database with the demo practice in it:

```bash
docker exec openrunic-tests createdb -U postgres openrunic
docker exec openrunic-tests psql -U postgres -c "CREATE ROLE openrunic_app" \
  -c "ALTER ROLE openrunic_app LOGIN PASSWORD '$PGPASSWORD'"
DATABASE_URL="postgresql://postgres:$PGPASSWORD@127.0.0.1:5432/openrunic" \
  cargo run -p openrunic-database -- migrate
```

The tests make that role as well, but one that nobody can connect as. When you ran them before, the first
command about the role says that it is there already, and the second one is what counts.

Then start the API in the same terminal, which has the password:

```bash
OPENRUNIC_ENV=development \
DATABASE_URL="postgresql://openrunic_app:$PGPASSWORD@127.0.0.1:5432/openrunic" \
  cargo run -p openrunic-api                              # http://localhost:4000
```

And the apps, each in a terminal of its own:

```bash
OPENRUNIC_ENV=development cargo run -p openrunic-web      # http://localhost:3000, the staff app
OPENRUNIC_ENV=development cargo run -p openrunic-portal   # http://localhost:3300, the patient portal
```

In development both apps have buttons for signing in as somebody of the demo practice. The settings
are in the README of each program.

### Run it like a practice does

```bash
cargo ops setup
```

That writes an `.env` with a password of its own for everything that needs one, builds the images,
starts Postgres, the API and the staff app, applies every migration and adds the demo practice. To sign
in to the staff app as somebody of that practice, put `OPENRUNIC_DEMO_MODE=true` into `.env` and run
`docker compose up --detach`. With Docker and no Rust, the same takes a few more steps:

```bash
cp .env.example .env
chmod 600 .env
# Replace every `generate-me` in .env with a fresh value:
openssl rand -hex 32
docker compose up --build
```

[`docs/self-hosting.md`](docs/self-hosting.md) is the operator's guide to that stack: backups,
restores, upgrades, and what has to be true before it can hold a real record.

### Optional tools

Three gates about workflows and Dockerfiles need programs that do not come with cargo. `actionlint` has
shellcheck read the commands of each step when it is there:

```bash
brew install actionlint shellcheck hadolint   # or your distribution's equivalent
cargo install zizmor --version 1.17.0 --locked
```

## Repository structure

Everything is in one Cargo workspace. Each crate has a README that says what it is for and what was
decided there, so read the one of the crate you are changing first.

```text
The programs
  crates/api                The API: every route, the partners and the settings in one server
  crates/web                The staff app
  crates/portal             The patient portal
  crates/database           Every table, the migrations, and the program that applies them
  crates/ops                What an operator runs: install, backup, restore, upgrade
  crates/xtask              The checks and chores of this repository
  crates/ci                 What the workflows do besides that: install, sum up, promote, release, publish

The API
  crates/api-core           What every route shares: who is asking, what they may open, what is written
                            down. Its README says how to add a route
  crates/api-*              The routes, a crate for each area

The apps
  crates/app-core           What the pages of both apps share. Its README says how to write a page
  crates/ui                 The design system: tokens, components and their gallery
  crates/i18n               The texts of both apps in every language
  crates/web-*              The screens of the staff app, a crate for each area
  crates/portal-*           The bigger areas of the portal
  crates/assistant-panel    The conversation with an assistant, the same in both apps
  crates/client             The program in the browser, compiled to WebAssembly
  crates/client-files       Builds it for the servers, and tests it in a real browser
  crates/browser-tests      The tests that use the apps and the gallery as a person does

Health data
  crates/fhir               FHIR R4: our records as resources, and a patient read from one
  crates/ccda               C-CDA R2.1 documents, written and read
  crates/hl7v2              HL7 v2: ADT, ORU, ORM, VXU and acknowledgements
  crates/x12                X12 5010: eligibility, claims, remittance, prior authorisation
  crates/cds-hooks          CDS Hooks 2.0: discovery, requests and cards
  crates/terminology        Bring your own terminology; nothing licence-restricted is committed

The rules of a practice
  crates/clinical-safety    Allergies and duplicate therapy, looked at when something is prescribed
  crates/growth             Growth percentiles from the reference data of the CDC
  crates/forms-engine       The definition of a form, and what an answer to it has to look like
  crates/inventory          Stock, lots and dispensing, from a ledger that is only added to
  crates/pricing            Fee schedules and sliding-scale discounts
  crates/collections        Chasing an unpaid balance: the next notice, and when to stop
  crates/quality            Electronic clinical quality measures
  crates/mips               The MIPS categories that follow from them
  crates/adapters           The partners: prescriptions, payments, video, claims, each with a demo

The assistant
  crates/agent              The loop, the approvals and the budget (ADR-0005)
  crates/agent-tools        The tools it may use, and which records each may reach

Shared
  crates/schema             What a value has to look like, said once: checked and published

docs/                       Decisions, the capability map, self-hosting, and the gates
```

Architectural decisions are recorded as ADRs in [docs/adr/](docs/adr/). If your change reverses or
significantly extends a recorded decision, include a new ADR in the same PR.

## Quality gates

Before you open a PR, `cargo xtask verify` should pass. It runs every gate that needs no scanner, no
browser and no internet, the quickest first, and stops at the first that fails. While you are still at
work, the tests and Clippy for the crates you touch are enough:

```bash
cargo test -p openrunic-fhir
cargo clippy -p openrunic-fhir --all-targets --all-features -- -D warnings
```

One of those gates compares the migrations with `origin/dev`. A fork that was made with the main branch
alone does not have it: add `dev` to the fork, and fetch it.

New code comes with tests. CI holds every crate to 95% of its lines, functions and regions. The tests of
`crates/fhir` know every column of every record, so a new one fails them until a resource says it or the
list of what is left out names it.

CI runs every gate on every pull request, whatever it changes. Two of them need something that GitHub
gives to no fork. The analysis that looks for copied code and open findings is left out there, and
`No named external product` ends red whatever is in the change. There is nothing for you to put right: a
maintainer looks at both before it is merged.

The other gates are not part of `verify`, because a `verify` that left one out when its program is missing
would report clean without having looked. These can be run one by one:

| Gate                   | Local command                                                                   |
| ---------------------- | ------------------------------------------------------------------------------- |
| Workflows              | `actionlint`                                                                    |
| What a workflow may do | `zizmor --persona=pedantic --min-severity=low .github/`                         |
| Dockerfiles            | `cargo xtask each '*Dockerfile' '*Dockerfile.*' ':!*.dockerignore' -- hadolint` |
| Licences, advisories   | `cargo deny --locked check`                                                     |
| Coverage               | `cargo xtask coverage`                                                          |
| A day at the practice  | `cargo run -p openrunic-browser-tests`                                          |
| Install, backup, again | `cargo ops setup`, on a machine that has no installation you want to keep       |

[docs/quality-gates.md](docs/quality-gates.md) lists every gate CI enforces and what each one is for.

**`docs/roadmap.md` is the one most people meet first.** It is made from
`docs/emr-capabilities.md`, the FHIR modules the API serves and the texts of the apps, so a text that is
added or removed makes the committed page out of date. `cargo xtask roadmap` writes it again, together
with `docs/feature-map.md`, which shows what there is and what is planned for each pillar of the product.
When you finish a planned feature, move its row from `docs/planned-features.md` to the capability map.

**The hooks do a part of this earlier.** Before a commit they format what is staged and look for
secrets in it, and before a push they run Clippy. Do not go round them: CI asks for the same, so a
commit with `--no-verify` fails there instead.

### Rust in this repository

- **A library does not panic.** `unwrap`, `expect`, `panic!` and indexing are errors outside of tests.
  A panic in a request is an outage for whoever is at the desk, so a function answers with a value that
  its caller has to deal with.
- **There is no `#[allow]` in the code.** If a lint is wrong for this repository, change it in the root
  `Cargo.toml` or in `clippy.toml`, with the reason. Where it is wrong for one place, `#[expect]` with a
  `reason` says so, and it fails as soon as it is no longer needed.
- **No `unsafe`.** The workspace forbids it.
- **A comment says why.** What the code does is already on the screen. Everything public has a comment
  that says what it is for.
- **A test is named after what it shows**, as a sentence:
  `two_changes_of_one_carton_take_turns`.

### CSS and the design system

`crates/ui` is the design system, and its stylesheets are source code. `cargo xtask css` checks every
one of them, and the README of `crates/xtask` has its rules. Two are worth knowing before you write any
CSS:

- **No colour literals.** A hex value, a named colour or one made of numbers, as with `rgb()`, is
  rejected in any property that is not a custom property definition. Colour reaches a component through a
  token. If you need a colour that no token provides, propose the token in
  `crates/ui/styles/tokens/colors.css` as part of your PR rather than writing the value where it is used.
- **BEM class names**: `block`, `block__element`, `block--modifier`, kebab-case within each part.

A genuine one-off exception is a comment on the line before that names the rule and gives a reason:
`/* css-allow-next-line color-named -- The reason. */`. If a rule is wrong for this repository, change the
rule in `crates/xtask/src/css`, and say why.

**Every new component needs an example in the gallery**, in every state it can be in. `cargo xtask
gallery` fails without one, and CI draws each example in a real browser and checks it with axe.

## Commit messages and PR titles

We use [Conventional Commits](https://www.conventionalcommits.org/). A hook checks every message, and CI
checks them again.

Allowed **types**:

`build`, `chore`, `ci`, `docs`, `feat`, `fix`, `perf`, `refactor`, `revert`, `style`, `test`

Allowed **scopes**:

`web`, `portal`, `api`, `database`, `fhir`, `types`, `ui`, `lib`, `repo`, `ci`, `docs`

Examples:

```text
feat(api): add Patient read endpoint
fix(database): make AuditEvent actor index case-insensitive
docs(repo): clarify release promotion flow
```

> **Warning**: the PR title is validated in CI and the **scope is required** there. A title like
> `feat: add patient search` is accepted for a commit but fails the "Validate PR title" check on your
> PR. Always use `type(scope): subject` for PR titles.

## Pull requests

- **All PRs target the `dev` branch.** `main` is the release branch and only receives promotion
  PRs from `dev`, a hotfix among them (see [RELEASING.md](RELEASING.md)).
- Keep PRs focused. Unrelated cleanups belong in separate PRs.
- Fill in the PR template, link the issue you are addressing, and confirm the checklist.
- The "CI Required" aggregate check must be green before merge.

## Database migrations

**Never edit a migration that has already been applied** (that is, any migration already merged into
`dev` or `main`). Create a new migration instead. Editing applied migrations breaks every existing
database, including other contributors' local environments. The README of
[crates/database](crates/database/README.md#changing-the-tables) says how to write one.

## Secret hygiene

- Never commit `.env` files or credentials of any kind. `.env.example` with placeholder values is
  the only environment file that belongs in git.
- Secret scanning runs before every commit, and with more than one scanner on every pull request.
- **If a secret leaks anyway**: rotate it immediately and tell the maintainers (see
  [SECURITY.md](SECURITY.md)). Removing the commit from history is NOT enough; assume anything
  that was pushed is compromised.

## Synthetic data only

This is critical for a health project and is enforced without exception:

- **Never include real patient data (PHI/PII) anywhere**: not in issues, PRs, commit messages,
  code, tests, fixtures, seed data, screenshots, or logs.
- Use obviously synthetic data: [Synthea](https://github.com/synthetichealth/synthea)-generated
  records, or invented identities that could not be mistaken for real people (for example
  "Testina Patientsson", born 1900-01-01).
- If you need to report a bug that involves real data, reproduce it with synthetic data first and
  report that.
- Any issue, PR, or attachment containing real patient data will be scrubbed or deleted on sight,
  and we will treat it as a data incident.

### The guard that enforces it

`cargo xtask phi` runs on every pull request (the "Synthetic data only" check) and is a part of
`cargo xtask verify`. It takes a few seconds, so run it yourself before pushing.

It reports the file, the line and the rule, and **redacts the middle of every value**, so a finding
never puts an identifier into a public CI log.

**What trips it, and what to write instead.**

| It fails on                                                      | Write this instead                                                                    |
| ---------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| A US Social Security number that could have been issued          | The never-issued ranges: area `000`, `666`, or `900`-`999`; group `00`; serial `0000` |
| An NHS number that passes its mod-11 checksum                    | The reserved synthetic range, which starts `999`                                      |
| A card number that passes Luhn with a real issuer prefix         | A publicly documented test card number                                                |
| An email on a real domain                                        | `example.com`, `example.org`, or anything on a `.invalid` / `.test` domain            |
| A routable phone number                                          | NANP `555-0100` to `555-0199`, or an Ofcom drama range for UK numbers                 |
| A name next to a date of birth, where the name could be a person | A name that obviously could not be: `Testina Patientsson`, `Exampla Testperson`       |

That last one is the only rule that needs judgement, so here is exactly how it works. When a
fixture pairs a full identity with a date of birth, the guard checks the identity for a marker that
makes it unmistakably invented - `test`, `example`, `demo`, `mock`, `fixture`, `placeholder`,
`synth`, `stub`, `sample`, and others. The patients in `crates/database/seed/demo.jsonl` are the
reference: every one carries a marker across the given and family name. Follow that convention and the
rule never fires. Invent a plausible-sounding person and attach a birth date, and it will.

**Where it looks.** In every tracked file with text in it, and for all of the above: a test is often in the
same file as the code it tests.

**If you believe a finding is wrong**, do not silence it in passing. Either the fixture needs
fixing, or the rule needs calibrating in `crates/xtask/src/phi.rs` - with a test that pins the new
behaviour, and a comment saying why. The allowlists in that file each carry a reason and a revisit
condition; anything added to them should too.

A broader map of every automated control is in [docs/security-gates.md](docs/security-gates.md).

## Licensing of contributions

We keep the process simple: there is no CLA and no DCO sign-off requirement. By submitting a
contribution, you agree that it is your own work (or that you have the right to submit it) and
that it is provided under the project license, [AGPL-3.0-only](LICENSE).
