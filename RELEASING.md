# Releasing

This document describes openrunic's branching and release model. The rationale is recorded in
[docs/adr/0003-branch-model-main-dev.md](docs/adr/0003-branch-model-main-dev.md).

## Branch model

- **`main`** is the default and release branch. It only moves via promotion PRs from `dev` and via
  hotfixes. What is on `main` is what we consider releasable.
- **`dev`** is the integration branch. **All feature and fix PRs target `dev`.**
- Both branches are protected by rulesets; the "CI Required" aggregate check must pass before
  merge.
- **Only `dev` may merge into `main`.** The "Promotion source" check refuses any pull request into
  `main` whose head is another branch, and the `main` ruleset requires that check. Rulesets cannot
  express "only this branch may be the source", so the rule lives in
  `.github/workflows/promotion-guard.yaml`.
- **Dependency updates never reach `main` directly.** Dependabot targets `dev` and pools every
  update into one pull request. Dependabot _security_ updates are disabled in repository settings
  and must stay that way: they ignore `target-branch` and open one pull request per advisory
  against the default branch. Alerts stay on, and the pooled pull request carries the fix.

```text
feature branch ──PR──> dev ──promotion PR──> main ──tag──> release
```

## Promotion: dev to main

When `dev` is in a state we want to release:

1. Open a PR from `dev` to `main` titled:

   ```text
   chore(repo): promote dev to main - <summary>
   ```

   where `<summary>` briefly describes what the promotion contains (for example
   `chore(repo): promote dev to main - patient scheduling MVP`).

2. Wait for the "CI Required" aggregate check to pass on the promotion PR.
3. Merge. Do not squash promotion PRs; preserve the commit history from `dev`.

## Hotfixes

Urgent fixes take the same route as everything else, because there is only one route:

1. Branch from `dev` (for example `hotfix/audit-event-timestamps`).
2. Open a PR targeting `dev` with a normal conventional title, e.g. `fix(api): ...`.
3. Merge it, then open a promotion PR immediately.

The cost is stated rather than hidden: a promotion carries **everything** on `dev`, so an urgent
fix also ships whatever else is sitting there unreleased. The older model - branch from `main`,
merge to `main`, back-merge into `dev` - avoided that, at the price of a second way into `main`
that skips integration. We chose the single route, and the guard enforces it.

If a genuine emergency ever needs the other shape, it is a deliberate, reviewed change rather than
a workaround: add the branch pattern to the allowed heads in
`.github/workflows/promotion-guard.yaml`, and say in the PR why this fix cannot wait for a
promotion. Do not disable the check.

## Versioning and tags

openrunic's first release is **0.1.0**. It is an early release of software that is not finished:
read the capability map in [docs/emr-capabilities.md](docs/emr-capabilities.md) before installing
anything, and the "What this release does not do" section of the release notes before deploying it
anywhere near patients.

- We follow [Semantic Versioning](https://semver.org/). While the major version is `0`, a minor
  bump may carry a breaking change.
- Tags are created on `main` only.
- Components are tagged independently with component-scoped tags:

  ```text
  web-vX.Y.Z    # apps/web
  api-vX.Y.Z    # apps/api
  ```

  Packages (`types`, `fhir`, `database` and the rest of `packages/`) version with the app releases
  unless they are published independently later.

- Every tag points at a commit on `main` that passed the full CI matrix.

### Why `apps/portal` has no component tag

The patient portal ships in the source tree and its `package.json` version moves with the apps at
every release, but it deliberately has **no `portal-vX.Y.Z` tag**.

A component tag exists to publish and attest one container image. The discovery job in
`.github/workflows/release-attest.yml` finds images by looking for Dockerfiles, and the tree
contains exactly two: `apps/api/Dockerfile` and `apps/web/Dockerfile`. The portal has none, so
there is no image a portal tag could point at.

Worse than nothing, in fact. That job recognises a component-scoped tag by matching `api-v*` or
`web-v*`; an unrecognised tag is treated as unscoped and publishes **every** image it finds. A
`portal-v0.1.0` tag would therefore republish the api and web images under a portal version number,
which is the opposite of what the tag claims. The portal gets a component tag when it gets a
Dockerfile and the discovery job learns to match it, and not before.

## Files that must stay identical on dev and main

Some files are read by GitHub from the **default branch** (`main`) regardless of which branch you
edit, or otherwise behave badly when the two branches diverge. Keep these identical on `dev` and
`main`, and include them in every promotion PR rather than editing them on `main` directly:

| File / directory                   | Why it must stay in sync                                                                                                              |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| `.github/dependabot.yml`           | Dependabot reads only the default branch copy; a dev-only edit does nothing, and a divergent copy causes conflicts on every promotion |
| `.github/workflows/**`             | Scheduled and default-branch triggers run from `main`; drift means CI behaves differently per branch                                  |
| `.github/CODEOWNERS`               | Review routing should not depend on which branch a PR targets                                                                         |
| `.github/ISSUE_TEMPLATE/**`        | Issue forms are served from the default branch                                                                                        |
| `.github/PULL_REQUEST_TEMPLATE.md` | Served from the default branch                                                                                                        |
| `SECURITY.md`                      | The Security tab reads the default branch copy                                                                                        |

Three of those are configuration; `SECURITY.md`, the pull-request template and the issue forms are
prose, which is the half that rots quietly, because nothing bumps a sentence at release time.
`check:version-claims` holds those three to naming no version - see step 3.

The practical rule: change these files on `dev` like everything else, then promote. Never patch
them on `main` alone, and if a hotfix touches them, back-merge immediately.

## Release checklist

The order matters. Steps 2 to 5 change files, so they have to land on `dev` and travel through the
promotion; doing them afterwards means patching `main` directly, which this model does not allow.

1. `dev` is green and contains everything intended for the release.

2. **Bump the version on `dev`, before the promotion PR is opened.** Nothing in this repository
   derives a version from a tag: the version a released commit advertises is whatever is written in
   its `package.json` files. The root package and the three apps currently sit at `0.0.0`, so a tag
   pushed today would name `0.1.0` while the code inside it still says `0.0.0`, and every SBOM,
   image label and `--version` output taken from that commit would repeat the wrong number. Set the
   root `package.json`, every workspace under `apps/` and `packages/`, and `[workspace.package]` in
   the root `Cargo.toml` (then `cargo update --workspace`) to the release version in one commit on
   `dev`, and check the result with `git grep -n '"version"' -- '**/package.json'`.

   Two documents report a version in prose and are part of this step, because nothing else opens
   them: the **Project status** heading in `README.md`, which names the current release, and the
   worked image tags in `docs/verifying-releases.md`, which a reader pastes. `docs/roadmap.md`
   also carries the number and is not in this step: it is generated, and `pnpm run roadmap:check`
   fails if it is stale.

3. **Retire the statements that say openrunic has no releases.** Several files assert it, and each
   becomes false the moment the release is published. They are not all in this document, so find
   them rather than trying to remember them:

   ```bash
   git grep -nEi "nothing (is )?(released|tagged)|no (versioned )?releases (yet|exist)"
   ```

   At the time of writing that finds `docs/verifying-releases.md`, the marketing site footer in
   `apps/web`, and the header comment in `.github/workflows/release-attest.yml`. Correct what is
   now untrue; do not delete the warnings that are still true.

   That grep is not a gate and cannot become one: it matches a fixed phrase, and the stale claim
   that reached a published page was not a phrase but a _number_ - `SECURITY.md` named `0.1.x` as
   the supported line and went on naming it for three weeks after the next minor retired it. No
   fixed pattern finds the next one of those.

   So the documents GitHub serves from the **default branch** name no version at all. They state
   the rule and link the Releases page, which has no release at which it becomes false, and
   `pnpm run check:version-claims` (`scripts/ci/version-claims.mjs`, in `verify` and in CI) keeps
   them that way. There is nothing to do in this step for those files, which is the point of
   spending a gate on them. Everywhere else a version is named on purpose and step 2 owns it.

4. **Write the release notes as a file on `dev`**, at `docs/releases/<version>.md`, drafted from
   the conventional commit history since the last tag. They are a file rather than text typed into a
   form at the end so that they are reviewed with the promotion, like every other claim the release
   makes, and so that the release itself needs no writing.

5. **The release notes carry a "What this release does not do" section**, under exactly that
   heading. Build it from [docs/emr-capabilities.md](docs/emr-capabilities.md): every row whose
   state is not **Done** goes in, which means the **Seam only**, **Partial**, **Missing** and
   **Not startable** rows, each with the reason the map already gives (buildable, needs licensed
   content, or needs certification). This is the part of the notes that matters most. Someone
   evaluating an open-source EMR is deciding whether it can run their clinic, and a release note
   listing only what shipped invites them to assume the rest is there. Say what is absent in the
   same breath as what is present.

6. Promotion PR opened with the correct title format and merged. Two checks guard it besides CI:
   "Promotion source" refuses any head but `dev`, and "Promotion drift" refuses the promotion while
   `main` holds a change `dev` does not have. If the second one fails, bring that change into `dev`
   with a pull request first.

7. Wait for "CI Required" to pass on the merge commit on `main`.

8. **Run the Release workflow from `main`** with the version as its only input:

   ```bash
   gh workflow run release.yml --ref main -f version=<version>
   ```

   `.github/workflows/release.yml` is the whole of the release, done the same way every time. It
   refuses to start unless every workspace reports that version, the notes file from steps 4 and 5
   is in the tree, and CI passed on the commit. Then it creates `api-v<version>` and
   `web-v<version>` on that commit, publishes the two GitHub Releases, and for each tag starts
   `.github/workflows/release-attest.yml`, which builds, publishes and attests the container image
   and attaches its SBOMs, and `.github/workflows/supply-chain.yml`, which attaches the source
   SBOMs. Until those have run there are no images, no signed provenance for an operator to verify
   with `gh attestation verify`, and no SBOM files on the release, so check the release page for
   them before announcing.

   Each step checks before it acts, so a run that failed half way is simply started again. A run
   for a version that is already fully published changes nothing, and a published image is never
   built again over its tag: the image workflow refuses a tag that already exists in the registry.
   Do not create the tags or the releases by hand: a release published by hand is one nobody can
   say was made the same way as the last.

## Rolling back a release

A release that turns out to be wrong is withdrawn by releasing again, not by rewriting what was
published.

**What never happens.** A published tag is not moved or deleted, and a published image is not
overwritten. Operators verify what they run against the tag and its attestation; a tag that changed
under them is indistinguishable from a compromised one. The Release workflow refuses to reuse a tag
that points anywhere else.

**For maintainers:**

1. Point people back at the last good release straight away, so nobody new installs the bad one:

   ```bash
   gh release edit api-v<previous> --latest
   gh release edit api-v<bad> --prerelease
   ```

   and add one line at the top of the bad release's notes saying it is withdrawn and which version
   to use instead.

2. Revert the change on `dev` with a pull request (`git revert -m 1 <merge commit>` for a merged
   pull request), bump the patch version in the same pull request, and write its notes file.
3. Promote and run the Release workflow as usual. The fix reaches operators as a new version, with
   its own images and provenance.

**For operators.** `pnpm ops:upgrade` does not start without a verified backup behind it, and that
backup is the way back:

```bash
docker compose stop web api
git checkout api-v<previous>
pnpm ops:restore -- --yes        # only if the upgrade applied database changes
docker compose up -d
```

Most releases only add to the database, and the previous version runs unchanged against the newer
schema, so the restore is often unnecessary: check out the previous tag and start it. When a release
removed or narrowed something, its notes say so, and going back means restoring the backup taken
before the upgrade. Anything recorded after that backup is not in it; export or note it before
restoring. [docs/self-hosting.md](docs/self-hosting.md) covers backup, verification and restore in
full.

**What is tested.** CI restores a backup into an empty database on every change and fails if that
takes longer than fifteen minutes, and it checks that the upgrade pre-flight refuses to start
without a backup. The maintainer steps above are ordinary pull requests and the ordinary Release
workflow, so they pass through the same gates as any release.
