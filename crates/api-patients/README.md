# `openrunic-api-patients`

Patients and appointments: finding and registering somebody, booking them, and declaring an emergency
to open the chart of somebody one has nothing to do with.

It is also the crate to copy from when another group of routes is written. How that is done is in the
README of [`openrunic-api-core`](../api-core/README.md); this one only says what is particular here.

| Route                                    | What it does                                  | Permission           |
| ---------------------------------------- | --------------------------------------------- | -------------------- |
| `GET /bff/v0/patients`                   | Finds patients by name, record number or date | `patient.read`       |
| `POST /bff/v0/patients`                  | Registers one                                 | `patient.write`      |
| `GET /bff/v0/patients/{id}`              | Reads one                                     | `patient.read`       |
| `PATCH /bff/v0/patients/{id}`            | Corrects one                                  | `patient.write`      |
| `POST /bff/v0/patients/{id}/break-glass` | Declares an emergency                         | `patient.breakGlass` |
| `GET /bff/v0/appointments`               | The diary                                     | `appointment.read`   |
| `POST /bff/v0/appointments`              | Books one                                     | `appointment.write`  |
| `GET /bff/v0/appointments/{id}`          | Reads one                                     | `appointment.read`   |
| `PATCH /bff/v0/appointments/{id}`        | Moves one, or says what became of it          | `appointment.write`  |

An app uses the types and the addresses, and nothing else:

```rust
let sought = PatientQuery { family: Some("Lee".to_owned()), ..PatientQuery::default() };
let address = with_query(path::PATIENTS, &sought)?;
```

What the server answers there is a `Page<PatientAnswer>`.

## Decisions

- **The index and the diary show people nobody has to look after.** Somebody has to be found before it can
  be decided whether to open their chart, and the diary of a day has everybody in it. Both are narrowed to
  the practice, and the diary to the sites that were granted. Opening one of them asks for a relationship.
- **A search finds somebody by their name in any order.** A list writes "Lee, Anna" and people say "Anna Lee",
  so every word of `q` is looked for by itself, in the name, the preferred name and the record number. All
  of them have to be found.
- **The record number never changes.** It is on paper in other places by the time somebody notices a
  mistake. It is no field of a change, so sending one is refused.
- **The patient and the site of an appointment never change either.** That is a cancellation and a new
  booking, and has to look like one afterwards.
- **Every state an appointment was in is kept,** with the moment, the room and who said so. How long people
  wait is counted from there: `statusSince` in an answer is when the state it is in began. It is missing when
  nothing was written down about that, and is never guessed.
- **`checkedInAt` stays that of the first check-in,** also when somebody is sent back and checks in again. It
  says since when they have been there.
- **A cancellation says why.** So does an emergency, and there spaces are no reason.
- **An emergency is limited.** One person can have ten charts open this way at once, and declare twenty in
  a day, because whoever declares one also says how long it lasts. Two declarations at the same moment
  take turns, or both would find room for one more. Declaring it again for the same chart gives the one
  that is there.
- **Moving only the end or only the beginning of an appointment** is checked against the other one as it is
  in the database. One that was recorded the wrong way round long ago can still be cancelled.

## Tests

They need the Postgres that the README of [`openrunic-database`](../database/README.md) describes. Each
one has a copy of the demo practice to itself.

```sh
cargo test -p openrunic-api-patients
```
