# Third-party notices

openrunic is licensed under AGPL-3.0-only. That licence covers the code in this repository. It does
not cover the small amount of third-party reference content the repository redistributes alongside
it, which arrives under its own terms and carries its own attribution requirements. This file is
where those requirements are met.

This file is about content, and not about the packages that our programs are compiled from. The texts of
their licences are in `PACKAGE-LICENCES.txt`, which is beside this file in every image. It is written while
the image is built, from the sources of what is linked into the programs, and a package without a text ends
the build. `crates/ci/README.md` says how to have it written for a program that you compile yourself, and
`deny.toml` names the licences that are allowed.

Two rules keep this file true:

- If you add third-party reference content to the repository, add its notice here in the same pull
  request, and name the file that carries it. A notice that does not name a file cannot be checked.
- If you remove the last file a notice covers, remove the notice. A stale attribution is a claim
  about content that is not here.

## LOINC

**Carried by:** `crates/database/seed/demo.jsonl` and `crates/database/seed/day.jsonl` (the demo
vitals and laboratory panels).

LOINC codes and their names also appear as literals across the crates that read, write or show
results, and in their tests: `crates/adapters`, `crates/agent`, `crates/api-*`, `crates/ccda`,
`crates/fhir`, `crates/forms-engine`, `crates/hl7v2`, `crates/web-chart` and `crates/web-worklists` among
them. This notice covers all of them.

> This material contains content from LOINC (https://loinc.org). LOINC is copyright © 1995 to the
> present, Regenstrief Institute, Inc. and the Logical Observation Identifiers Names and Codes
> (LOINC) Committee and is available at no cost under the licence at https://loinc.org/license/.
> LOINC® is a registered United States trademark of Regenstrief Institute, Inc.

No LOINC release ships in this repository. What ships is a handful of individual codes, written out
by hand for demonstration data, so no release version is claimed for them and they are not a
substitute for a LOINC release. A deployment that needs the vocabulary loads its own copy through
`crates/terminology`.

## CDC growth charts

**Carried by:** `crates/growth/reference/*.csv` (LMS parameters, as published) and
`crates/growth/tests/growth/published/*.csv` (percentiles from the same tables, which the tests compare
with).

The tables are the CDC growth chart z-score data published by the National Center for Health
Statistics, Centers for Disease Control and Prevention. `crates/growth/README.md` names the address each
file came from and its SHA-256. The data is a work of the
United States federal government and is in the public domain, so no permission is required to
redistribute it; the attribution is here because the reader of a percentile deserves to know whose
reference produced it.

## ICD-10-CM and CVX

**Carried by:** `crates/database/seed/demo.jsonl` and `crates/database/seed/day.jsonl` (demo
problem list and immunisations).

ICD-10-CM is maintained by the National Center for Health Statistics and the Centers for Medicare
and Medicaid Services. CVX vaccine codes are maintained by the CDC's National Center for
Immunization and Respiratory Diseases. Both are works of the United States federal government,
published without a redistribution restriction. As with LOINC, only a handful of individual codes
appear, as demonstration data rather than as a release.

## RxNorm

**Carried by:** `crates/database/seed/demo.jsonl` and `crates/database/seed/day.jsonl` (demo
medications and allergy substances).

RxNorm is produced by the United States National Library of Medicine. The RxNorm concept
identifiers and names used here are the freely available part of it. The full RxNorm release draws
on source vocabularies with restrictions of their own, and no part of that release is redistributed
in this repository.

## SNOMED CT

**Carried by:** `allergies.rs`, `problems.rs` and `results.rs` in `crates/ccda/src/sections` (one concept in
each, which C-CDA documents are written with), `crates/database/seed/demo.jsonl` (three answers about
smoking) and `crates/database/seed/day.jsonl` (the role of somebody in a care team).

These seven concepts stand there with their names, and so do single ones in tests. Everything else is a bare
identifier, such as those beside the ICD-10-CM codes of the demo problem list. No hierarchy and no release of
SNOMED CT ships here.

SNOMED CT is licensed by SNOMED International and requires an affiliate licence in most countries. A
deployment that needs the vocabulary loads its own copy through `crates/terminology`.

## PHQ-9

**Carried by:** `crates/database/seed/day.jsonl` (a form of the demo practice, with the first of the nine
questions and its four answers).

> Developed by Drs. Robert L. Spitzer, Janet B.W. Williams, Kurt Kroenke and colleagues, with an
> educational grant from Pfizer Inc. No permission required to reproduce, translate, display or distribute.

## Unicode CLDR

**Carried by:** `crates/i18n/languages/*/formats.properties` (how numbers, dates, money and lists are
written) and `crates/i18n/languages/*/currencies.properties` (the names of currencies).

The values are those of the Unicode Common Locale Data Repository, version 48.

> UNICODE LICENSE V3
>
> COPYRIGHT AND PERMISSION NOTICE
>
> Copyright © 2004-2025 Unicode, Inc.
>
> NOTICE TO USER: Carefully read the following legal agreement. BY DOWNLOADING, INSTALLING, COPYING OR
> OTHERWISE USING DATA FILES, AND/OR SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL
> OF THE TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT DOWNLOAD, INSTALL, COPY,
> DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.
>
> Permission is hereby granted, free of charge, to any person obtaining a copy of data files and any
> associated documentation (the "Data Files") or software and any associated documentation (the
> "Software") to deal in the Data Files or Software without restriction, including without limitation
> the rights to use, copy, modify, merge, publish, distribute, and/or sell copies of the Data Files or
> Software, and to permit persons to whom the Data Files or Software are furnished to do so, provided
> that either (a) this copyright and permission notice appear with all copies of the Data Files or
> Software, or (b) this copyright and permission notice appear in associated Documentation.
>
> THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED,
> INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
> NONINFRINGEMENT OF THIRD PARTY RIGHTS.
>
> IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE BE LIABLE FOR ANY CLAIM, OR
> ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES, OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE,
> DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
> OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA FILES OR SOFTWARE.
>
> Except as contained in this notice, the name of a copyright holder shall not be used in advertising or
> otherwise to promote the sale, use or other dealings in these Data Files or Software without prior
> written authorization of the copyright holder.

## Fonts

**Carried by:** `crates/ui/assets/fonts/*.woff2`.

Bricolage Grotesque (Copyright 2022 The Bricolage Grotesque Project Authors), Fraunces (Copyright 2018
The Fraunces Project Authors) and Spline Sans Mono (Copyright 2022 The Spline Sans Mono Project Authors)
are under the SIL Open Font License, Version 1.1. The licence of each is beside it, in
`crates/ui/assets/fonts/OFL-*.txt`, and both apps serve it together with the fonts.

## Lucide icons

**Carried by:** `crates/ui/src/icon.rs` (the drawings that the screens use).

Copyright (c) Lucide Icons and Contributors, under the ISC licence. Its text is in
`crates/ui/assets/lucide/ISC-Lucide.txt`, and both apps serve it together with the icons.

## The script that starts the program in the browser

**Carried by:** `crates/client-files`, which has it written while a server is compiled, and both apps serve it.

wasm-bindgen writes this script, and much of what is in it is its own. Copyright (c) 2014 Alex Crichton, under
the MIT licence or Apache-2.0. Both texts are in `PACKAGE-LICENCES.txt`, below the name `wasm-bindgen`.

## Certificates

**Carried by:** every image, as `/etc/ssl/certs/ca-certificates.crt`. `crates/api/Dockerfile` and
`crates/web/Dockerfile` copy it from the image that the programs are compiled in.

These are the authorities that Mozilla trusts, as the package `ca-certificates` of Alpine Linux has them. The
list is under the Mozilla Public License, version 2.0, which is at https://mozilla.org/MPL/2.0/. It is made
from `certdata.txt`. Mozilla has that at
https://github.com/mozilla/nss/blob/master/lib/ckfw/builtins/certdata.txt, and Alpine Linux has the one of
each version of its package at https://gitlab.alpinelinux.org/alpine/ca-certificates.

## The grammar of CSS

**Carried by:** `crates/xtask/src/css/language.txt` (every property, at-rule and pseudo-class, and what
may be written in each).

It was put together from css-tree, stylelint, html-tags, mathml-tag-names and svg-tags, which are under
the MIT licence, and from `@csstools/css-syntax-patches-for-csstree` (MIT-0) and mdn-data (CC0-1.0). The
MIT licence asks for its text and the copyright lines to stay with the content, and both are in the head
of that file.

## Identifiers referenced but not redistributed

Some vocabularies are named by this codebase, a few of them with single codes, without any list of theirs
being shipped. Naming a system is not redistributing it, and the distinction is the reason these are listed
separately:

- **Procedure and service code sets used for billing.** Their canonical system URIs appear as
  column defaults in `crates/database/migrations`, and their names appear in comments and in
  `crates/ccda/src/oids.rs`, `crates/fhir/src/system.rs` and `crates/api-exchange/src/chart_summary.rs`.
  **No release, subset or descriptor file from any of them is committed, and nothing that comes with
  openrunic bills one of their procedures**: the demo seed bills invented codes under a system URI on
  `example.invalid`, and the comment at the top of `crates/database/src/demo.rs` says why that must not
  be changed back.

  What does appear, and is deliberately not claimed away: individual five-digit billing code
  numbers are used as test data, most of them in the X12 and pricing suites and a few in those of the
  API, the apps, C-CDA and FHIR, in a few cases beside a short English phrase describing the visit. Those
  are isolated identifiers chosen to exercise a codec, not a code set and not a descriptor
  distribution. They are listed here rather than asserted out of existence, because a notices file
  that overstates its own cleanliness is worth less than one that does not.

  The programs know a few short ones as well. The fee sheet offers the modifiers 25, 59, 76 and 95, each
  beside a few words that are not its descriptor (`crates/web-claims/src/charges.rs`), a finding about a claim
  names 59 (`crates/i18n/languages/*/billing.properties`), and some charges of the demo practice have 25
  (`crates/database/seed/day.jsonl`). A practice chooses between three codes for a place of service
  (`crates/web-admin/src/facilities.rs`), which are from the list of the Centers for Medicare and Medicaid
  Services.

- **The provider taxonomy.** Codes from the list of the National Uniform Claim Committee say what somebody
  in the demo data is (`crates/database/seed/demo.jsonl` and `crates/database/seed/day.jsonl`), and more of
  them are in tests. Where a word stands beside one, it is the everyday name of the speciality. The list does
  not ship here.

- **HL7 and X12.** FHIR canonical URLs, CDA template OIDs and X12 segment and element identifiers
  appear throughout the codecs, because a codec cannot be written without them. No specification
  text and no implementation guide ships in this repository. Some codes for why a payer paid less are in
  `crates/agent-tools/src/tools/denials.rs` and `crates/database/seed/*.jsonl`, and the words beside them are
  ours.

`crates/terminology/README.md` explains the arrangement these last entries follow: the deployer
supplies the code system release under whatever licence applies to them, the loader verifies it
against a content hash, and a load without a licence attestation is refused.
