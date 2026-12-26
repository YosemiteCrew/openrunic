# `openrunic-terminology`

Bring-your-own code systems: a loader that checks the file a deployment supplies, value sets that
say which codes a field accepts, and lookup, validation and search over whatever was loaded.

| Question                                             | Entry point                                 |
| ---------------------------------------------------- | ------------------------------------------- |
| Is this the file it claims to be, and may we use it? | `load(manifest, content, format)`           |
| Which code is this, and what is it called?           | `terminology.lookup(code)`                  |
| May this code be recorded here, and if not, why not? | `terminology.validate(code, value_set, ..)` |
| Which codes does this field offer?                   | `terminology.expand(value_set, page)`       |
| What is the code for the words somebody typed?       | `terminology.search(text, system, ..)`      |
| Is one code in a value set?                          | `value_set.contains(&concept)`              |

## This project never ships terminology

**No code system release is in this repository. None. Not a sample, not a subset, not a development
fixture drawn from a real publisher.** Every code in this crate is invented, and every system URI is
under `example.invalid`, a domain reserved so that it can never resolve.

The code systems a clinic needs are licensed content. Diagnosis, procedure, laboratory, medication
and clinical-finding vocabularies variously need a paid licence, a national affiliate agreement or
membership of a standards body, and the terms differ per country and per deployment. A project that
bundled them would be redistributing content it has no right to redistribute, and would be making
somebody else's licensing decision for them. So:

1. **The deployer supplies the file**, obtained under whatever licence applies to them.
2. **The loader checks it.** A manifest names the system, the release and a hash of the file, and a
   file with another hash is refused.
3. **The manifest records who signed for it**: who says this deployment holds a licence, when they
   said it, and in their own words. A load without that is refused, which is what makes "who decided
   we could load this" a record and not an argument.

The rest of the repository does carry a small number of single codes in demonstration data and in
tests. `THIRD-PARTY-NOTICES.md` names each vocabulary, where it is used, and the notice its licence
requires. Single identifiers that exercise a codec are not a redistributed code set, and that file
says where they are.

**If you are contributing here: do not add a code-system file.** The bar would be a licence that
unambiguously permits redistribution, everywhere openrunic is deployed, with no agreement between
publisher and deployer. Almost every useful code system fails it. A bundled "development subset"
also becomes a production dependency within a release or two, and there is no partial version of
this decision that stays partial. If you are certain that a file qualifies, its licence goes in full
in the file's header and the reasoning in the pull request.

## Loading a code system

```rust
let loaded = load(manifest, &std::fs::read(path)?, Format::Ndjson)?;
for concept in loaded.concepts { /* insert it for the practice */ }
```

`load` decides nothing from anywhere but its arguments, so a load can be repeated and compared.
Writing the codes is for the caller, in one transaction with a record of `manifest.attestation`.

The checks come in the order a sceptic would make them. The first to fail ends the load, and nothing
is ever partly loaded, because half a code system is worse than none.

| Refusal                          | What it means                                                        |
| -------------------------------- | -------------------------------------------------------------------- |
| `LoadError::InvalidManifest`     | A field is missing or malformed. Every such field is listed          |
| `LoadError::MissingAttestation`  | The manifest is filled in and nobody signed it                       |
| `LoadError::ContentHashMismatch` | This is not the file the manifest describes                          |
| `LoadError::NotText`             | It is not UTF-8, so some names would be misspelled                   |
| `LoadError::InvalidRows`         | Rows cannot be used. The first 50, each with its line and why        |
| `LoadError::EmptyContent`        | There are no codes in it                                             |
| `LoadError::RowCountMismatch`    | It has more or fewer codes than promised: usually a cut-off download |

[`docs/terminology-loading.md`](../../docs/terminology-loading.md) is the guide for a deployer, with
an example manifest. The hash is of the file exactly as delivered, so `shasum -a 256 <file>` prints
the same digits. `licenceHeld` accepts nothing but `true`: there is no default and no missing field
that means yes.

### The two formats

**`ndjson`** is one JSON object on each line with `code` and `display`, and if wanted `system`,
`version`, `parentCode`, `isActive` and `properties`. A field with another name is refused, so a typo
does not silently lose a column.

**`tsv`** is six columns separated by tabs, with no quoting and no escaping:

```text
system    code    display    version    parentCode    isActive
```

`less` shows what will be loaded, and a spreadsheet can write it. Look before you load: some
spreadsheets put quotation marks around a name with a comma in it, and `\copy` writes `\N` where
there is no value. Both are loaded as they stand. A name containing a tab or a line break cannot be
written this way, and neither can `properties`. A first line that is exactly these names is skipped.
`isActive` is `true`, `false`, `1`, `0`, or empty for a code in use.

In both, a row may leave out its system and version and gets them from the manifest. If it names
them they have to agree: one file is one release of one system, and a row that says otherwise means
that two exports were joined, which would put half a system's codes under a name where nothing ever
finds them. The same code twice is refused with its line number, and not by the database halfway
through an insert.

## Value sets are data

Which diagnoses an order form takes is a clinical decision the practice makes, and a practice cannot
deploy a function. So a value set is a small JSON document kept with the practice's other settings:

```json
{
  "url": "http://example.invalid/vs/intake-problems",
  "name": "Intake problems",
  "include": [
    { "system": "http://example.invalid/fs/demo-problems", "parentCode": "PB-100" },
    { "system": "http://example.invalid/fs/demo-problems", "codes": ["PB-200", "PB-210"] }
  ],
  "exclude": [{ "system": "http://example.invalid/fs/demo-problems", "codes": ["PB-111"] }]
}
```

A rule names a `system`, and each further field narrows it: `codes` for a list, `parentCode` for
what is directly under a heading, `version` for one release. A code is in when any include selects
it and no exclude does. Retired codes are left out unless the set says `includeRetired`, which is
for a set whose job is to describe old records.

`parentCode` is one level and not every descendant. A set built from a walk through the hierarchy
would change shape whenever a publisher rearranged it. Deeper selections are written as more rules.

A document from a settings screen is read with `openrunic_schema::read::<ValueSet>`, which refuses a
field it does not know. A misspelled `parentcode` that quietly widened a set to a whole code system
would be found by a clinician, not by whoever typed it.

## Finding and checking codes

```rust
let terminology = Terminology::new(store, value_sets);
match terminology.validate(code, Some("http://example.invalid/vs/intake-problems"), false).await? {
    Ok(concept) => { /* record it */ }
    Err(refusal) => { /* `refusal` is a sentence for the clinician */ }
}
```

`validate` has two kinds of "no". A `Refusal` is something a clinician can cause: a system nobody
loaded, a code that does not exist, a retired code, a code this field does not take. An `Error` is
something they cannot: a value set nobody defined, a store that does not answer. Checking never
lists a value set, so it costs one pass over its rules whatever stands behind them.

With no version, the newest release wins. Versions are compared as text, because the column holds
whatever the publisher uses and guessing whether that is a number, a date or a serial would be worse.

### Order and pages

Expansions sort by system, display, code and version, and searches by display, system, code and
version with displays that start with the text first. Both orders are total, so pages never overlap
and a picker does not reshuffle.

Text is compared byte by byte here and by the database's collation in Postgres. For the plain
letters and digits that code systems publish the two agree; for mixed case and punctuation they can
differ at the edges. A deployment that needs them identical gives `display` the `C` collation.

A page is between 1 and 1,000 codes, and a request outside that gets the nearest: a picker that asks
for none or for a million has made a mistake, and a page serves it better than an error it cannot
show. A value set with more than 10,000 codes is refused, because at that size somebody has pointed
it at an entire code system.

## Where the codes are kept

`CodeStore` has two questions, one page of codes and how many there are. A `Vec<Concept>` is already
a store, so a test runs the same service as a deployment, and there is one implementation to trust.

A store answers for one practice, chosen by whoever builds it. A question has no field to name a
practice in, so no request can reach another's codes.

The questions are shaped for the indexes of the `TerminologyCode` table:

| Question            | Filter                                          | Index                                               |
| ------------------- | ----------------------------------------------- | --------------------------------------------------- |
| One code            | practice, system, code; newest version first    | the unique key                                      |
| A value set         | practice, system, in use; by system and display | practice, system, in use; practice, system, display |
| Search, first half  | practice, system, display starts with           | practice, system, display                           |
| Search, second half | the same, text further in                       | none; asked only when the first half left room      |

A value set with one include, no exclude and no text to filter by is counted and paged by the store,
which is the shape almost every field has. Any other is read rule by rule and put together here.
A search that names no system reads a practice's whole terminology, so name it when it is known.
