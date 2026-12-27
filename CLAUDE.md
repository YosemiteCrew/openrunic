# CLAUDE.md

Instructions for coding agents working in this repository. AGENTS.md carries the same content for
other agent runtimes; keep the two files in sync when editing either.

## What this repo is

openrunic: open-source operating system for human health (AGPL-3.0-only). First product is a
lightweight EMR. The repository is moving to Rust (ADR-0009): `crates/` is a Cargo workspace, and
`apps/` and `packages/` are the pnpm 10 + Turborepo monorepo on Node 22 it is replacing. Rust tests
are `cargo test`, lint is Clippy and formatting is rustfmt; TypeScript tests are Vitest, lint is
ESLint 9 flat config and formatting is Prettier (repo config).

## Layout

```text
apps/web              Next.js 16, the staff EMR. Sign-in, schedule, chart, orders, results,
                      billing, admin, plus the public marketing pages and the clinician assistant
apps/portal           Next.js 16, the patient portal, including the patient assistant surface
apps/api              Hono, the FHIR R4 API boundary and the BFF the apps call

packages/types        Shared TypeScript types
packages/fhir         FHIR R4 types and domain<->FHIR mappers; EVERY mapper needs round-trip tests
packages/database     Prisma 7 + Postgres, the relational source of truth, plus row-level security
packages/ui           The design system: tokens, components, Storybook
packages/agent        The assistant loop and provider wiring (ADR-0005)
packages/agent-tools  The tool catalogue, allowlist and compartment rules the loop may reach
packages/collections  Chasing an unpaid patient balance: when the next notice is due, when to stop
packages/quality      Electronic clinical quality measures; what a practice did, and what this will not claim
packages/ccda         C-CDA R2.1 document codec; generate and import, with its own XML reader
packages/inventory    Stock, lots and dispensing: what is on the shelf, which lot it leaves from
packages/i18n         Message catalogues, locale negotiation and the translator the apps render through
packages/hl7v2        HL7 v2 codec: ADT, ORU, ORM, VXU and acknowledgements
packages/cds-hooks    CDS Hooks 2.0 protocol: discovery, request validation, cards
packages/growth       Growth percentiles; CDC LMS reference data, generated and verified
packages/forms-engine The form definition and rendering engine
packages/terminology  Bring-your-own terminology; nothing licence-restricted is ever committed
packages/adapters     Partner seams (eRx, payments, video, clearinghouse), demo implementations

crates/pricing        Fee schedules and sliding-scale discounts; what is billed, what is allowed (Rust)
crates/mips           MIPS scoring: the categories an EMR can compute, and the one it cannot (Rust)
crates/schema         What a value has to look like, said once: checked on the way in and published (Rust)
crates/database       Every table, the migrations, and the one way to reach a practice's rows (Rust)
crates/{ccda,cds-hooks,clinical-safety,collections,fhir,growth,hl7v2,inventory,quality,terminology}
                      The packages of the same name in Rust; each package goes when the API moves
crates/x12            X12 eligibility, claims, remittance and prior-authorisation codecs (Rust)
crates/api-core       What every route of the API shares: who is asking, which charts they may open, what is
                      written down, and how an answer looks. Its README says how to add a route (Rust)
crates/api-*          The routes themselves, a crate for each area (Rust)
crates/api            The API program: every route, the partners and the settings in one server (Rust)
crates/{ui,i18n}      The design system and the texts of both apps (Rust)
crates/app-core       What the pages of both apps share: who is signed in, the one way to the API, forms, and
                      what is said when something fails. Its README says how to write a page (Rust)
crates/assistant-panel
                      The conversation with an assistant, the same in both apps (Rust)
crates/web            The staff app: every screen and the public pages in one server (Rust)
crates/web-*          The screens themselves, a crate for each area (Rust)
crates/portal         The patient portal: the frame of its pages, appointments, messages and bills (Rust)
crates/portal-*       Its bigger areas, a crate for each: the record with the forms, and the assistant (Rust)
crates/client         The program in the browser, compiled to WebAssembly. Its README has every attribute a
                      page can ask it with; there is no script to write (Rust)
crates/client-files   Builds it and gives the servers its two files; its tests drive a real browser (Rust)
crates/browser-tests  The tests that use the apps and the gallery as a person does, in a browser (Rust)

docs/adr              Architecture decisions. Read them before the code they govern:
                      0002 relational Postgres with FHIR at the boundary (schema and FHIR work)
                      0004 no ML runtime in the core deployment
                      0005 the agentic layer, and its binding rules
                      0006 the patient assistant surface
                      0009 the move to Rust: what goes where, and in what order
docs/quality-gates.md Every gate CI enforces, what it is for, and where its exceptions live
```

Each app and most packages carry their own `AGENTS.md` with the rules specific to it. Read the one
for the directory you are working in; it says the things that are true there and nowhere else.

## Commands

Always scope commands to the workspaces you are touching; repo-wide runs are the slow path.

```bash
pnpm --filter <workspace> dev|test|lint|type-check
pnpm turbo run build --filter=<workspace>
pnpm verify                     # every gate that runs from this repo's own dependencies

cargo test -p openrunic-<crate>
pnpm run check:rust             # formatting, Clippy and tests over the whole Cargo workspace
```

The tests of `crates/database`, and so `check:rust`, need a Postgres of their own. Its README has the
commands that start one.

## Repo-wide gates

These are not per-workspace. CI runs them on every pull request whatever changed, because the
per-workspace lint and type-check matrix is empty for a change that only touches docs, workflows or
scripts, and that is precisely the change these catch.

```bash
pnpm run format:check           # Prettier, whole tree
pnpm run lint:css               # stylelint, every .css file
pnpm run check:secrets          # secretlint, working tree
pnpm run check:ci-scripts:test  # node --test over scripts/ci and scripts/roadmap
pnpm run roadmap:check          # docs/roadmap.md still matches what it is generated from
pnpm run lint:workflows         # actionlint, .github/workflows (also shellchecks inline run: blocks)
pnpm run lint:shell             # shellcheck, tracked .sh files
pnpm run lint:docker            # hadolint, tracked Dockerfiles
pnpm run check:rust             # rustfmt, Clippy and cargo test, the whole Cargo workspace
```

`pnpm verify` runs the first five; they need nothing beyond `pnpm install`. The last four need
native binaries (`brew install actionlint shellcheck hadolint`, and a Rust toolchain from
[rustup](https://rustup.rs), or the distribution equivalent), so
they stay out of `verify` rather than failing on a machine that has not installed them - a `verify`
that skipped a gate when its binary is missing would report clean because it could not run. CI
installs its own pinned, checksum-verified copies.

`roadmap:check` catches the one most people meet first: `docs/roadmap.md` is generated from
`docs/emr-capabilities.md`, the served FHIR module list and the message catalogues, so adding,
removing or splitting a catalogue key makes the committed page stale.

Which side of `verify` a gate is on is not a convention. `scripts/ci/verify-covers-gates.test.mjs`
asserts that every root script is either in the chain or excluded with a written reason, so a new
gate cannot be added to CI and forgotten here.

`pnpm run lint:css:fix` applies the stylelint fixes that are safe to automate. Read the diff: a fix
that changes the cascade is not safe to automate, and stylelint does not know the difference.

## The bar

Numbers, not adjectives. CI enforces all of these, so a change that lowers one is a change that
needs an argument rather than a nudge.

- **Coverage floors**: `web`, `api` and `portal` at statements 95, functions 95, lines 95, with
  branches at 90 for the two Next.js apps and 95 for `api`. Set in `COVERAGE_FLOORS` in
  `.github/workflows/_test.yaml`. Raise them as suites grow; never lower one to land a change.
- **Rust**: line coverage of the whole Cargo workspace at 95, in `_repo.yaml`, with every Clippy
  warning an error. Library code does not panic: the lints are in the root `Cargo.toml`.
- **Sonar**: 95% coverage, zero duplication and zero open issues. Whole-branch figures on a push
  to `main`; on a pull request, coverage and duplication are whole-project figures while
  `violations` counts the issues open on the PR itself (see `docs/quality-gates.md` for the scope
  semantics). Enforced by `scripts/ci/sonar-thresholds.mjs` in `_sonar.yaml`,
  because this organisation's SonarCloud plan will not accept a custom quality gate;
  `docs/quality-gates.md` has the detail. A finding that is genuinely wrong gets a narrow exclusion
  in the app's `sonar-project.properties`, with rationale and a revisit condition - never a lower
  number.
- **React Doctor**: 95 minimum, run with `pnpm run doctor`. Note that the score comes from a remote
  service while the diagnostics are computed locally; `docs/quality-gates.md` explains the
  trade-off.
- **Accessibility**: every Storybook story passes axe in CI. `apps/web` has no stories, so its
  accessibility evidence is keyboard-driven tests, named in the file that relies on them.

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
  and carries a revisit condition. `apps/web/sonar-project.properties` and `.github/zizmor.yml` are
  the worked examples.

## Definition of done

Before declaring a task finished, run and pass, scoped to what you changed:

1. `pnpm --filter <ws> lint`
2. `pnpm --filter <ws> type-check`
3. Targeted Vitest run for the changed code (`pnpm --filter <ws> test`)
4. `pnpm turbo run build --filter=<ws>` when the change affects build output
5. `pnpm run format:check`, plus `pnpm run lint:css` if you touched CSS, `pnpm run lint:workflows`
   if you touched `.github/`, `pnpm run lint:shell` if you touched a `.sh` file, and
   `pnpm run lint:docker` if you touched a Dockerfile

## Commit and PR conventions

- Conventional Commits, enforced by commitlint. Types:
  `build|chore|ci|docs|feat|fix|perf|refactor|revert|style|test`. Scopes:
  `web|portal|api|database|fhir|types|ui|lib|repo|ci|docs`. `commitlint.config.cjs` is the
  list CI reads; keep this line matching it.
- **PR titles require a scope**: `type(scope): subject`. A scopeless title fails the "Validate PR
  title" CI check even though commitlint accepts scopeless commits locally.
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

- **Never edit an applied Prisma migration** (anything already merged to `dev` or `main`). Create
  a new migration instead.
- **Never commit secrets or `.env` files.** Only `.env.example` with placeholder values belongs in
  git. If a secret leaks: rotate immediately and tell maintainers; history rewriting is not
  sufficient.
- **Synthetic data only** in tests, fixtures, seeds, screenshots, and logs. Never real patient
  data (PHI/PII). Use Synthea output or obviously invented identities ("Testina Patientsson").
- **Do not add `eslint-disable` comments to silence issues.** Fix the root cause; if a rule is
  genuinely wrong for the repo, change the rule in the flat config with justification.
- **The same rule applies to `stylelint-disable`.** If a stylelint rule is wrong for this codebase,
  turn it off in `stylelint.config.mjs` with the reason and the condition that would bring it back,
  the way every entry in that file already does. A scoped `stylelint-disable-next-line` is
  acceptable only for a single genuine exception and only with a `--` reason attached.
- **No colour literals in CSS.** Colour reaches a component through a design token, never as a hex
  value or a named colour; stylelint enforces this for every property that is not a custom property
  definition. If a value seems to need a new colour, propose a token in
  `packages/ui/src/styles/tokens/colors.css` in the pull request rather than inlining it.
- Keep files Prettier-formatted with the repo config (the pre-commit hook formats staged files;
  do not fight or bypass it). CI checks this independently, so a `--no-verify` commit does not get
  past it.
- Workflows, Dependabot config, and CI files are governance-sensitive; do not modify them unless
  the task explicitly asks for it.
