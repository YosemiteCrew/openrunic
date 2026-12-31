# Regulatory posture

This page states openrunic's position on healthcare regulation, for contributors and for anyone
evaluating the software. It is deliberately conservative: we claim nothing we cannot demonstrate.

## What openrunic is not

- **Not a medical device.** openrunic is not certified, cleared, or approved by the FDA, by an EU
  MDR notified body, or by any other regulator, and it is not intended to provide medical advice,
  diagnosis, or treatment recommendations.
- **Not a certified EHR.** openrunic holds no ONC Health IT Certification and no equivalent
  national certification.
- **Not HIPAA-compliant or GDPR-compliant out of the box.** Compliance is a property of a
  deployment: the organization, its agreements (for example HIPAA BAAs), its configuration, its
  operational practices, and its jurisdiction. Source code cannot be "HIPAA-compliant" by itself,
  and we do not describe openrunic that way anywhere. Deployers are responsible for their own
  regulatory obligations, including GDPR Article 9 safeguards for health data and any local law.

## Design principles

While openrunic cannot make a deployment compliant, it is designed so that a competent deployer
can build a compliant deployment on top of it:

- **Audit logging from day one.** The first table in `crates/database` was `AuditEvent`.
  Security-relevant actions (who did what, to which record, when) are recorded as a core feature,
  not a bolt-on, because access accounting is a baseline expectation in every healthcare
  regulatory regime.
- **Least-privilege access design.** Authorization is designed around granting the minimum access
  a role needs, and access decisions are auditable.
- **Encryption guidance, not assumptions.** Deployments are expected to use TLS in transit and
  encryption at rest (Postgres-level or disk-level). [The operator's guide](self-hosting.md#encryption)
  says so and how, rather than assuming that a hosting provider handles it.
- **No telemetry that exfiltrates health data.** openrunic does not phone home with patient data.
  Any future telemetry must be opt-in, documented, and structurally incapable of carrying PHI.

## The synthetic data rule

No real patient data (PHI/PII) may ever appear in this repository or its surrounding spaces:
issues, PRs, commit messages, code, tests, fixtures, seed data, screenshots, or logs. Use
obviously synthetic data such as Synthea-generated records or invented identities like
"Testina Patientsson". Anything containing real data is scrubbed on sight and treated as an
incident. See [CONTRIBUTING.md](../CONTRIBUTING.md) for the full policy.

## Interoperability roadmap notes

Findings that shape the FHIR boundary (researched August 2026):

- **FHIR R4 (4.0.1) exclusively.** US Core/USCDI and the HL7 Europe EHDS implementation guides
  are all R4-based; R4B and R5 have no regulatory driver. The next regulatory jump is R6
  (US Core v10 + USCDI v7, expected around May 2027). Resource handling stays behind the mapping
  layer in `crates/fhir` so a future R4-to-R6 migration is a mapper change, not a rewrite.
- **Terminology is bring-your-own.** SNOMED CT content is license-restricted and must never be
  vendored into this repository. Whoever runs openrunic loads a file that they have the licence for, as
  [terminology-loading.md](terminology-loading.md) describes. LOINC, ICD-10-CM, and RxNorm
  have friendlier licensing but still ship as deployment-time content, not repo content.
- **Auth: OIDC for people, SMART on FHIR for apps.** Bulk export is there: `$export` is served at
  system and Patient-compartment level, and it filters on the caller's own scopes rather than
  handing out everything. With `OIDC_ISSUER`, `OIDC_AUDIENCE` and `OIDC_JWKS_URI` set, the API
  verifies every bearer token against the published keys of that provider, and with
  `OIDC_CLIENT_ID` and `OIDC_REDIRECT_URI` the staff sign-in leads there. openrunic issues no
  credentials of its own. An install with Docker Compose that sets none of these takes the demo tokens, which
  everybody can read in the source, and says so on every boot. openrunic is no authorisation server either: `.well-known/smart-configuration` names the one
  of the deployment when it is set, and claims only the launch modes that exist. SMART Backend
  Services are the outstanding piece. The data-access layer already enforces scope-to-filter
  rules, which is what keeps that layering additive. A token whose scopes name single kinds of records,
  such as `user/Observation.rs`, is accepted under `/fhir` and nowhere else. A scope with a condition,
  such as `user/Observation.rs?category=laboratory`, grants nothing yet.

## Future considerations, not current claims

Two regulatory tracks inform openrunic's architecture (notably the decision to expose FHIR R4 at
the API boundary, see [ADR-0002](adr/0002-relational-postgres-fhir-boundary.md)), but neither is a
claim we make today:

- **US: ONC certification.** Criteria such as §170.315(g)(10) (standardized FHIR API) shape what
  our API surface should be able to do. Pursuing certification is a possible future milestone, not
  a current status.
- **EU: European Health Data Space (EHDS).** EHDS will impose interoperability and access
  requirements on EHR systems in the EU. We track it as a design input; openrunic makes no EHDS
  conformance claim.

If you see wording anywhere in this project that overstates our regulatory status, treat it as a
bug and open an issue.
