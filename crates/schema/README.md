# `openrunic-schema`

What a value has to look like, said once: checked on the way in, and published as it is.

A type derives `Deserialize` and `JsonSchema`. The API checks a request against that description,
publishes the same description in `/openapi.json`, and shows it to the assistant as a tool's input.
There is one description, so the three cannot disagree.

```rust
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NewVisit {
    /// Why the patient is coming, in their own words.
    #[schemars(length(min = 1, max = 256))]
    reason: String,
    day: Day,
    #[schemars(range(min = 5, max = 240))]
    minutes: Option<u32>,
}

let visit: NewVisit = openrunic_schema::read(body)?;
```

| Question                                                  | Entry point                                |
| --------------------------------------------------------- | ------------------------------------------ |
| Is this value a `T`, and if not, everything wrong with it | `read::<T>(value)`                         |
| The same, for many values of one kind                     | `Reader::<T>::default().read(value)`       |
| The same, and do its fields agree with each other?        | `read_with_rules::<T>(value)`              |
| A query string, where every number is text, as a value    | `Reader::<T>::default().from_text(fields)` |
| What does a `T` look like, as JSON Schema?                | `document::<T>()`                          |
| What does one look like when it is written?               | `document_as_written::<T>()`               |
| Does a text have the format of this name, such as `date`? | `has_format(name, text)`                   |
| A value as JSON, with numbers the way JavaScript has them | `json::write(&value)`                      |
| Is a value within its limits, with all that is beside it? | `Measured { .. }.place(limits)`            |
| Is an address on this computer, or in the own network?    | `Place::of(&url)`                          |
| Is it one with `https://`, or no further away than that?  | `is_https_or_within(address, place)`       |

Reading gives a `T` or a list of `Issue`, each with the field as `lines.0.quantity` and a sentence.
Serde alone stops at the first problem, and somebody correcting a form or a manifest needs the list.
After a thousand problems it stops looking.

## Rules worth knowing

- **Left out is not null.** Serde reads the two alike. In a change to a record one means "leave it"
  and the other "clear it", so an `Option` field may be left out and may not be null. Where null
  means something, the field says so with `#[schemars(extend("x-null" = true))]`. An `Option<Value>`
  cannot keep to this, because null is a value like any other: say what kind of value it is.
- **A field nobody declared is refused** when the type says `deny_unknown_fields`, by name. A
  misspelled field that is ignored is a change that silently did not happen.
- **The value is never repeated in a message.** A refused body carries a patient's details as often
  as an accepted one, and these messages reach logs.
- **A number has to fit the type that keeps it.** An `i32` refuses what an `i32` cannot hold, by
  name, before a database does. `2.0` is a whole number.
- **Text has no null character in it**, whatever the description says. Postgres cannot keep one.
- **A shape that names itself is checked as what it says it is.** For an enum with a tag the
  problems are those of the variant that was named. Without a tag, they are those of the one variant
  the value fits apart from its rules, or a plain "Invalid input" when that is none or several.
- **Without a tag, the first variant that can be read wins.** That is how serde reads one, and it
  knows no limits. A value over the limit of an earlier variant is therefore refused, even where a
  later one would take it. Give variants that look alike a tag. If they cannot have one, let the type
  itself say `deny_unknown_fields`: a description that is stricter than its type does not keep serde
  from reading a value as an earlier variant with fewer fields.
- **A rule this crate cannot check refuses everything.** If a type's description uses a word of JSON
  Schema that is not implemented here, no value is accepted and the message says which word. The
  other choice would be to publish a rule and not apply it.

## Rules a description cannot hold

A type can refuse a value while it is read, by implementing `Deserialize` itself: a quantity with
too many decimals, a code that is not in a list. Its message is reported once nothing else is wrong
with the value, at its own path, or at that of the enum or the flattened part it is in. An enum
without a tag does not pass it on, and says what its `#[serde(expecting = "...")]` tells it to.

A rule between two fields goes into `Rules`. `read_with_rules` reports the ones that are broken
together with the limits that single fields break, once every field is there and can be read. So does a
limit that is narrower than the one in the description, such as what a column has room for: with
`unless_refused` it is only reported where the description has not refused the same field already.

## Writing

`json::write` is `serde_json::to_vec` for whoever has been reading these answers from a JavaScript
program all along: `30.0` is written as `30` and a very large number as `1e+21`. The hashes of the
audit log depend on it as well.

## Text formats

| Format      | What it accepts                                                                           |
| ----------- | ----------------------------------------------------------------------------------------- |
| `date`      | `YYYY-MM-DD`, and only a day that exists                                                  |
| `date-time` | `YYYY-MM-DDThh:mm:ss`, with or without a fraction, and then `Z` or an offset              |
| `uuid`      | The hyphenated form, versions 1 to 8, or all zeros or all `f`                             |
| `email`     | An address with a domain that has a dot in it                                             |
| `uri`       | Whatever a URL parser reads, kept as written without space around it, tabs or line breaks |

Two types declare their formats themselves, and whatever becomes JSON or a row has its time in them:

| Type      | What it is                  | How it is written          | What it gives access to |
| --------- | --------------------------- | -------------------------- | ----------------------- |
| `Day`     | A day of the calendar       | `2026-08-17`               | `jiff::civil::Date`     |
| `Instant` | A moment to the millisecond | `2026-08-17T09:30:00.000Z` | `jiff::Timestamp`       |

`jiff` by itself reads `20260817` as a day and `2026-08-17T09:30+02` as a moment. These two do not. An
`Instant` also reads a moment without a zone, as UTC, because the database writes it so. The last day is
31 December 9999, and the last moment is 22:00 UTC on the day before. A row can hold a later one of that year, which
means "for ever" to some, and it is read as the last one. Somebody who sends a later one is refused.

In the practice's own network are the private addresses, the names without a dot, and those that end in `.local` or
`.internal`. The settings of the assistant tell by it whether a model is outside, and those of the API whether a sign-in
server may do without https.

For text there are `#[schemars(url)]`, `#[schemars(email)]` and `#[schemars(extend("format" = "uuid"))]`.

`#[schemars(regex(pattern = "..."))]` means what it means to whoever reads the published
description: `\d` is one of ten characters, and not a digit of every script. A pattern with `.` or
`[^a]` in it cannot be read that way, and refuses everything.
