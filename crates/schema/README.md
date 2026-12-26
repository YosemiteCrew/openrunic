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
    day: NaiveDate,
    #[schemars(range(min = 5, max = 240))]
    minutes: Option<u32>,
}

let visit: NewVisit = openrunic_schema::read(body)?;
```

| Question                                                  | Entry point                          |
| --------------------------------------------------------- | ------------------------------------ |
| Is this value a `T`, and if not, everything wrong with it | `read::<T>(value)`                   |
| The same, for many values of one kind                     | `Reader::<T>::default().read(value)` |
| What does a `T` look like, as JSON Schema?                | `document::<T>()`                    |
| A value as JSON, with numbers the way JavaScript has them | `json::write(&value)`                |

Reading gives a `T` or a list of `Issue`, each with the field as `lines.0.quantity` and a sentence.
Serde alone stops at the first problem, and somebody correcting a form or a manifest needs the list.

## Rules worth knowing

- **Left out is not null.** Serde reads the two alike. In a change to a record one means "leave it"
  and the other "clear it", so an `Option` field may be left out and may not be null. Where null
  means something, the field says so with `#[schemars(extend("x-null" = true))]`.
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
- **A rule this crate cannot check refuses everything.** If a type's description uses a word of JSON
  Schema that is not implemented here, no value is accepted and the message says which word. The
  other choice would be to publish a rule and not apply it.

## Rules a description cannot hold

A type can refuse a value while it is read, by implementing `Deserialize` itself: a quantity with
too many decimals, a code that is not in a list. Its message is reported at its own path, once the
shape of the whole value is right. A rule between two fields belongs to the code that uses them.

## Writing

`json::write` is `serde_json::to_vec` for whoever has been reading these answers from a JavaScript
program all along: `30.0` is written as `30` and a very large number as `1e+21`. The hashes of the
audit log depend on it as well.

## Text formats

| Format      | What it accepts                                                                   |
| ----------- | --------------------------------------------------------------------------------- |
| `date`      | `YYYY-MM-DD`, and only a day that exists                                          |
| `date-time` | RFC 3339 with seconds and a zone                                                  |
| `uuid`      | The hyphenated form, versions 1 to 8, or all zeros or all `f`                     |
| `email`     | An address with a domain that has a dot in it                                     |
| `uri`       | Whatever a URL parser reads, kept as it was written without spaces or line breaks |

`NaiveDate`, `DateTime` and `Instant` declare their formats themselves. An `Instant` is a moment to
the millisecond, and is always written as `2026-08-17T09:30:00.000Z`. For text there are
`#[schemars(url)]`, `#[schemars(email)]` and `#[schemars(extend("format" = "uuid"))]`.
