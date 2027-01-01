# `openrunic-api-fhir`

The practice's records for other programs, as FHIR R4: everything under `/fhir`. What a resource looks like
is in [`openrunic-fhir`](../fhir/README.md), and how a group of routes works in
[`openrunic-api-core`](../api-core/README.md). This crate says what can be found, by what and by whom.

| Route                                       | What it does                                  | Who             |
| ------------------------------------------- | --------------------------------------------- | --------------- |
| `GET /fhir/metadata`                        | Says what this server can do                  | anybody         |
| `GET /fhir/.well-known/smart-configuration` | Says where a program has somebody sign in     | anybody         |
| `GET /fhir/{kind}`                          | Searches                                      | by the resource |
| `GET /fhir/{kind}/{id}`                     | Reads one                                     | by the resource |
| `POST /fhir/Patient`                        | Registers a patient                           | `patient.write` |
| `GET /fhir/$export`                         | Makes an export of everything                 | `facility.all`  |
| `GET /fhir/Patient/$export`                 | Makes an export of all that is about patients | `facility.all`  |
| `GET /fhir/$export-status/{id}`             | Says which files an export has                | whoever made it |
| `GET /fhir/$export-file/{id}/{kind}`        | Fetches one of them                           | whoever made it |
| `DELETE /fhir/$export-status/{id}`          | Gives an export up                            | whoever made it |
| anything else under `/fhir`                 | Says that it is not served and where to look  | signed in       |

Which kinds there are, and what each can be searched by, is not written here: `RESOURCES` in
`src/resources.rs` is the list, and the capability statement is made of it.

Whoever starts the server tells it what it is, or it does not answer:

```rust
let installation = Arc::new(Installation::from(&settings));
let server = Server::new(database, sign_in, openrunic_api_fhir::routes()).with(installation);
```

## Another kind of resource

One implementation of `Resource` for the rows of its table in `src/resources/<name>.rs`, and one line in
`RESOURCES`. `observation.rs` is all that most of them need. Pages, links, permissions, scopes, the care
relationship, the audit trail and the capability statement follow from it, and the tests in
`tests/api-fhir/every_resource.rs` try it without a line being added there. Two things about it they cannot
know: which permission is the right one, which is in `refusals.rs`, and what comes first, which is in
`orders.rs`.

| What it can be searched by                         | How it is said                         |
| -------------------------------------------------- | -------------------------------------- |
| the patient                                        | `Parameter::patient()`                 |
| its own identifier                                 | `Parameter::id()`                      |
| another resource                                   | `Parameter::reference(…, "Encounter")` |
| codes or numbers, with the system each is from     | `Parameter::token`                     |
| a code from a closed list of FHIR, such as a state | `Parameter::status`, `Parameter::code` |
| a day, a moment, or one side of it                 | `Parameter::date`                      |
| the same, where some rows only have another date   | `Parameter::date_or`                   |
| exactly one day                                    | `Parameter::day`                       |
| how a text begins, or what stands in it            | `Parameter::starts_with`, `::contains` |
| anything else                                      | `Parameter::by`, with a function       |

## Everything at once

What a program does that takes a whole practice with it, which FHIR calls a bulk export:

1. It asks for `/fhir/$export` with `Prefer: respond-async`, and for no more than it needs: `_type` names the
   kinds of resource, and `_since` leaves out what has not changed since.
2. `Content-Location` in the answer says where the export is. There it finds a list of files, one for each
   kind, with a resource on each line. What stands under `error` in that list is missing from them.
3. It fetches the files, gives the export up, and keeps `transactionTime` for the next `_since`.

Exports are in the memory of the server that made them, eight at most and 256 MiB together. The oldest make
room for the next. After a restart they are gone.

One export is made at a time. Whoever asks for another waits for up to twenty seconds, and is then told with a
409 to ask again. One that takes longer than ten minutes is a 500, and nothing of it is kept. Asking for the
same again does not help then: ask for fewer kinds, one after the other.

## Decisions

- **Nothing in a search is ignored.** A parameter that is not known, sent twice or empty is refused, and so
  is a state that no row can have. Whoever asked for one patient and got everybody could not tell.
- **A parameter names the column it looks at.** So none can be published that is not answered.
- **The system of a code has to match.** `http://example.org|OR-100482` is somebody else's number, and finds
  nobody. It is not looked at where FHIR allows one system only.
- **A comma between two codes means one or the other,** as FHIR says. `code=8480-6,8462-4` finds both numbers of
  a blood pressure, and each can have a system of its own. That goes for whatever `Parameter::token` and
  `Parameter::by` look for, up to a hundred at once, and a comma that is part of one is written `\,`. Everything
  else is one at a time: two dates, states or patients are refused, and a name is looked for as it is written,
  commas included.
- **The index of patients shows people nobody has to look after, and nothing else does.** Asking for one of
  them, by `_id` or `identifier`, is opening the chart. Somebody whom another site registered is found by `_id` when
  there is a reason to open their chart. `identifier` alone looks among the patients of the own sites, as a name does. Every chart on any other page has to be one that
  whoever asks looks after. Otherwise the whole page is refused, because a page without one of them would be
  wrong in a way nobody sees.
- **How far a request reaches is decided before a resource gets it.** What it reads through `Records` is
  within reach already, for a search as for an export.
- **A row that cannot be a resource leaves its page with a reason.** It still counts in `total`. Asked for by
  itself it is a 501.
- **Which rows are resources at all is said once,** in `only`, for a search and for reading one. A draft of a
  form is not found either way.
- **A dispense is what the stock ledger says, all of it.** The amount is added up from every line, and every
  lot is named. One without a line, or of two products at once, is a row that cannot be a resource: half an
  amount would be taken for the dose. A patient is told the product and the lots of what they were handed,
  at whichever site that was, although the shelves themselves are for the staff. A recall is about a lot.
- **A date is the one that a search is about.** A report is found by the day it is about, and by the day it
  was issued where it does not say. A visit is found by the day it began on, not by the days it lasted, because
  one that nobody closed would be found on every day since.
- **A role and a token both have to allow it.** The scopes say what a program may do for somebody, and the
  permissions what they may do themselves. What either of them refuses is in the audit trail.
- **A scope with a condition grants nothing.** `user/Observation.rs?category=laboratory` is for some of the
  observations, and nothing here keeps to that yet. A program that needs them has to be given the whole kind.
- **A resource is about one patient.** An old claim can name the visit of somebody else, and a row that no route
  here writes, such as a goal, can be in their plan. Such a row is left out, because whoever may see the one
  patient need not know the other, and it does not keep the rest of the page from being found.
- **A role names the sites that whoever asks may see, and no others.** Where a colleague works is as much
  about a site as the role is. Without any there is no list of them, because an empty one would say that the
  colleague works nowhere.
- **An export takes what every search in it would take.** For each kind of resource that is the permission and
  the scope, on top of the permission for all sites. Who looks after whom is not asked, because nobody looks
  after everybody. So a token for one patient gets none, and the audit trail has it twice: when an export is
  made, and when a file of it is fetched. By then the token has to allow everything that is in it. A kind that no
  scope grants is left out without a word, and is a 403 when `_type` names it. So a program should name the
  kinds that it needs. Only a kind whose scope has a condition is named under `error`, because whoever gave it
  that scope meant it to have something.
- **An export says what is missing from it.** That is every row that cannot be a resource, all but the newest
  50,000 of a kind, and what goes beyond 256 MiB in all. A program would take what is in the files for everything
  there is.
- **An export goes from the newest identifier to the oldest,** and each page begins where the one before ended. A
  search has the order that somebody reads it in, by names and times, and those change while others go on working.
  An identifier never does, so everything that was there at the beginning is in the export, and once.
- **An export says that it is five minutes older than it is.** Somebody who is still changing something as it
  begins is not in it, and the change has an earlier time than the export. So the next one asks from before
  that. What changed in those minutes comes twice, and nothing is left out.
- **Links begin where the program asked,** so they work behind any name the server has. What encrypts the
  connection in front of it has to say so with `X-Forwarded-Proto`.
- **Registering somebody has the limits of the front desk.** Both end up in the same columns.

## Tests

They need the Postgres that the README of [`openrunic-database`](../database/README.md) describes. Each one
has a copy of the demo practice to itself. `practice.rs` adds rows where the demo practice has none.

```sh
cargo test -p openrunic-api-fhir
```
