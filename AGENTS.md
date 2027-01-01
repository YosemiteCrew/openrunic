# AGENTS.md

Instructions for coding agents working in this repository. CLAUDE.md carries the same content for
other agent runtimes; keep the two files in sync when editing either.

## What this repo is

openrunic: open-source operating system for human health (AGPL-3.0-only). It has four pillars: practices and
hospitals (the staff app), patients (the portal), developers (the API and its open standards), and pharma (a
workspace of its own, which is planned and not built). Name all four when you say what openrunic is: it is more
than software for a practice.

What we write is Rust in one Cargo workspace: the API, both apps, the program in the browser, the commands for
operators, and the checks that CI runs. ADR-0009 lists what is not, and why. Tests are `cargo test`, lint is
Clippy, and formatting is rustfmt for Rust and `cargo xtask format` for Markdown, YAML, JSON and CSS.

## Layout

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
  crates/fhir               FHIR R4: the types, and the way between them and our own tables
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

docs/adr                    Architecture decisions. Read them before the code they govern:
                            0002 relational Postgres with FHIR at the boundary (tables and FHIR)
                            0004 no ML runtime in the core deployment
                            0005 the assistant, and its binding rules
                            0006 the assistant of the patients
                            0009 Rust: what is written with what, and why
docs/quality-gates.md       Every gate CI enforces, what it is for, and where its exceptions live
```

Each crate has a README with what is specific to it: what it is for, how it is used, and what was
decided there. Read the one of the crate you are working in; it says the things that are true there and
nowhere else.

## Commands

Always scope commands to the crates you are touching; a run over the whole workspace is the slow path.

```bash
cargo test -p openrunic-<crate>              # its tests
cargo test -p openrunic-<crate> -- <words>   # those with these words in their name
cargo clippy -p openrunic-<crate> --all-targets --all-features -- -D warnings
cargo fmt --all && cargo xtask format        # lays out everything
cargo xtask verify                           # every gate that needs no scanner, browser or internet
cargo xtask                                  # lists the other checks and chores
```

Most tests need a Postgres of their own in `DATABASE_URL`. The README of `crates/database` has the
commands that start one, and `docs/quality-gates.md` lists the programs that some tests start.
CONTRIBUTING.md says how to run the API and the apps from the sources.

`cargo xtask hooks`, once in every clone, sets up the checks before a commit and before a push.

## Repo-wide gates

CI runs every gate on every pull request, whatever it changes: nothing works out which part of the
repository a change touches, because a mistake in that would let something through that nobody has
looked at. `cargo xtask verify` runs every one that needs no scanner, no browser and no internet, the
quickest first. Others are run one by one:

```bash
actionlint                                                      # .github/workflows
zizmor --persona=pedantic --min-severity=low .github/           # and what a workflow may do
cargo xtask each '*Dockerfile' '*Dockerfile.*' ':!*.dockerignore' -- hadolint  # Dockerfiles
cargo deny --locked check                                       # what the programs are built from
cargo xtask coverage                                            # each crate by itself, to 95%
cargo run -p openrunic-browser-tests                            # both apps in a real browser
```

They stay out of `verify` rather than being passed over where a program is missing - a `verify` that
skipped a gate would report clean because it could not run. Which side a gate is on is not a
convention: `cargo xtask pipelines` fails when CI runs a command of cargo or of our own programs that is
neither a step of `verify` nor left out there with a written reason, and `cargo xtask only-rust` does the
same for every other program and for every action. So a new gate cannot be added to CI and forgotten here.

Nothing here is a script but three files in `.husky`, for clones that are older than 0.6.0.
`cargo xtask only-rust` refuses a file of a kind that nobody has written down there, and a step of a
workflow that does more than call programs. What has to be decided or read out of an answer belongs in
`crates/xtask`, or in `crates/ci` when the job can publish something or is given a secret.

`cargo xtask roadmap --check` catches the one most people meet first: `docs/roadmap.md` is made from
`docs/emr-capabilities.md`, the FHIR modules the API serves and the texts of the apps, so adding,
removing or splitting a text makes the committed page stale. `docs/feature-map.md` is made from the
capability map and `docs/planned-features.md`: a feature that ships moves from the second to the first.
`cargo xtask roadmap` writes both again.

## The bar

Numbers, not adjectives. CI enforces all of these, so a change that lowers one is a change that
needs an argument rather than a nudge.

- **Coverage**: every crate at 95% of its lines, its functions and its regions, each crate by itself.
  The number is `BAR` in `crates/xtask/src/coverage.rs`. Never lower it to land a change.
- **Clippy**: every warning is an error. Library code does not panic: the lints are in the root
  `Cargo.toml`.
- **Sonar**: 95% coverage, zero duplication and zero open issues. Whole-branch figures on a push
  to `main`; on a pull request, coverage and duplication are whole-project figures while
  `violations` counts the issues open on the PR itself (see `docs/quality-gates.md` for the scope
  semantics). Enforced by `cargo xtask sonar-thresholds` in `ci.yaml`,
  because this organisation's SonarCloud plan will not accept a custom quality gate;
  `docs/quality-gates.md` has the detail. A finding that is genuinely wrong gets a narrow exclusion
  in the `sonar-project.properties` of its project, with rationale and a revisit condition - never a
  lower number.
- **Accessibility**: every example in the gallery of the design system passes axe in CI, and so does every
  screen that the walk through a working day opens. A new component needs an example in each state it can
  be in.

## Writing for the next reader

This codebase is commented unusually heavily and deliberately so. Match it.

- A comment says **why**, in full sentences. What the code does is already on the screen.
- **A comment must be true of the code it sits on.** More review rounds have been spent here on
  comments that described the code as it used to be than on any other class of defect: a header
  saying "from the three routes that exist" after a fourth was added, a doc claiming a hash proved
  something it never compared, a security note promising a property the code did not have. A stale
  comment is worse than none, because the next reader trusts it.
- The same applies to a PR body, an ADR and a README. If you change what the code does, find every
  sentence that described the old behaviour.
- When you suppress a finding, the rationale goes next to the suppression, names what was verified,
  and carries a revisit condition. `crates/api/sonar-project.properties` is the worked example.

## Definition of done

Before declaring a task finished, run and pass, scoped to what you changed:

1. `cargo fmt --all` and `cargo xtask format`
2. `cargo clippy -p openrunic-<crate> --all-targets --all-features -- -D warnings`
3. `cargo test -p openrunic-<crate>`, for each crate you changed and for those that use it
4. `cargo run -p openrunic-browser-tests` when a screen, a stylesheet or the program in the browser changed
5. `cargo xtask verify`, plus `actionlint` or `hadolint` if you touched a workflow or a Dockerfile

## Commit and PR conventions

- Conventional Commits, enforced by a hook and in CI. Types:
  `build|chore|ci|docs|feat|fix|perf|refactor|revert|style|test`. Scopes:
  `web|portal|api|database|fhir|types|ui|lib|repo|ci|docs`. `crates/xtask/src/commit_message.rs` has
  the list that both read; keep this line matching it.
- **PR titles require a scope**: `type(scope): subject`. A scopeless title fails the "Validate PR
  title" CI check even though the hook accepts scopeless commits.
- **All PRs target `dev`**, never `main`. Releases are promotion PRs (see RELEASING.md).
- **Close the issue by hand after merging, and keep writing the keyword.** `Fixes #N` /
  `Closes #N` does not fire on a merge into `dev`: GitHub honours it only when the commit
  reaches the default branch, `main`. It does fire later, at the next `dev` -> `main`
  promotion - 11 issues closed exactly that way between 2026-08-14 and 2026-08-17, each within
  three seconds of the promotion merge, at promotions of 7, 6 and 8 commits (`git rev-list
  --count <merge>^1..<merge>^2`, which excludes the merge commit, the same basis as
  `main..dev`). It has never had the chance to fire at a larger one: the 76-commit promotion
  (PR #230) named 11 issues and all 11 had been closed by hand seven days earlier. The absence
  of evidence above 8 commits is an absence of subjects, not an absence of firings - do not
  read a size limit into it. So the keyword is a backstop, not a no-op; close the
  issue by hand as well, with a comment naming the PR and the `dev` commit.
  **Unless the issue says it is being held.** An issue may be deliberately left open as a
  subject for the next promotion, to measure whether the keyword fires at a push size nobody
  has observed; such an issue carries a comment saying so. Read the issue before closing it,
  and leave a held one alone. Between the `dev`
  merge and the promotion an issue sits fixed-and-open for hours or days, and five were found
  in that state on 2026-09-06. **An open issue is not evidence that anything is broken.**
  `git log origin/dev --grep '#N'` settles it before you claim one - `--grep` reads the whole
  message, and the keyword is usually in the body rather than the subject.
- Header max length 100.

## Hard rules

- **Never edit an applied migration** (anything already merged to `dev` or `main`), not even a comment
  in it. Create a new migration instead.
- **Never commit secrets or `.env` files.** Only `.env.example` with placeholder values belongs in
  git. If a secret leaks: rotate immediately and tell maintainers; history rewriting is not
  sufficient.
- **Synthetic data only** in tests, fixtures, seeds, screenshots, and logs. Never real patient
  data (PHI/PII). Use Synthea output or obviously invented identities ("Testina Patientsson").
- **Do not add `#[allow]` to silence a lint.** Fix the root cause; if a lint is genuinely wrong for the
  repo, change it in the root `Cargo.toml` or in `clippy.toml` with justification.
- **The same rule applies to stylesheets.** If a rule of `cargo xtask css` is wrong for this codebase,
  change it in `crates/xtask/src/css` and say why. A comment that lifts one for the next line,
  `/* css-allow-next-line <rule> -- <reason> */`, is acceptable only for a single genuine exception.
- **No colour literals in CSS.** Colour reaches a component through a design token, never as a hex
  value, a named colour or one made of numbers, as with `rgb()`; `cargo xtask css` enforces this for
  every property that is not a custom property definition. If a value seems to need a new colour, propose
  a token in `crates/ui/styles/tokens/colors.css` in the pull request rather than inlining it.
- Keep files formatted (the pre-commit hook formats staged files; do not fight or bypass it). CI checks
  this independently, so a `--no-verify` commit does not get past it.
- Workflows, Dependabot config, and CI files are governance-sensitive; do not modify them unless
  the task explicitly asks for it.
