# `openrunic-api-medications`

What a patient takes, prescriptions from the first draft to the pharmacy, what was handed out for them,
and the check of a medicine against the chart before it is prescribed.

How a group of routes is written, checked and tested is in the README of
[`openrunic-api-core`](../api-core/README.md). This one only says what is particular here.

| Route                                                          | What it does                                     | Permission        |
| -------------------------------------------------------------- | ------------------------------------------------ | ----------------- |
| `GET /bff/v0/medications/statements`                           | What patients take                               | `encounter.read`  |
| `POST /bff/v0/medications/statements`                          | Records that somebody takes something            | `encounter.write` |
| `GET /bff/v0/medications/statements/{id}`                      | Reads one                                        | `encounter.read`  |
| `PATCH /bff/v0/medications/statements/{id}`                    | Corrects one, or says that it is over            | `encounter.write` |
| `GET /bff/v0/medications/prescriptions`                        | The prescriptions                                | `encounter.read`  |
| `POST /bff/v0/medications/prescriptions`                       | Writes one                                       | `encounter.write` |
| `GET /bff/v0/medications/prescriptions/{id}`                   | Reads one                                        | `encounter.read`  |
| `PATCH /bff/v0/medications/prescriptions/{id}`                 | Changes what is on one                           | `encounter.write` |
| `POST /bff/v0/medications/prescriptions/{id}/sign`             | Signs one                                        | `encounter.write` |
| `POST /bff/v0/medications/prescriptions/{id}/transmit`         | Sends one, or asks what became of one            | `encounter.write` |
| `POST /bff/v0/medications/prescriptions/{id}/cancel`           | Cancels one, and takes it back from the pharmacy | `encounter.write` |
| `GET /bff/v0/medications/prescriptions/{id}/refills-remaining` | How often it can still be repeated               | `encounter.read`  |
| `GET /bff/v0/medications/prescription-fills`                   | What was handed out                              | `encounter.read`  |
| `GET /bff/v0/medications/prescription-fills/{id}`              | Reads one                                        | `encounter.read`  |
| `POST /bff/v0/medications/screen`                              | Holds a medicine against the chart               | `encounter.write` |

An installation that has a prescribing network hands it to the server. Without one everything here works
except sending:

```rust
let server = Server::new(database, sign_in, routes()).with(Arc::new(Network::from(partner)));
```

## Decisions

- **A prescription that has a reference is not sent again.** Whoever tries that asks the network what became of
  it, because a second one is a second bag at the pharmacy. The network gives the reference, and it is kept even
  when the prescription was cancelled in the meantime. Without it nobody could take it back.
- **One that has none is sent, also when somebody has tried before.** There is none when the network gave no
  answer, or when its answer could not be written down. So before a practice is connected to a real network, the
  record has to say that an answer is missing.
- **Sending and cancelling one prescription take turns,** also while the network is being asked. Two people who
  send it at the same moment would both find that it was not sent yet. Somebody who cancels it at that moment
  would find that there is nothing to take back. When the network does not say whether it has the prescription,
  whoever waited is told to find out first, because they asked before anybody could know. The turns are known to
  one program only, so an installation must not start a second one that serves the API.
- **What the network says is applied to the prescription as it is when the answer comes,** which can be minutes
  later. A prescription that was cancelled in between stays cancelled.
- **What the network has done is written down with more patience than anything else.** It cannot be undone here,
  so when somebody holds the row or the database does not answer, it is tried again for half a minute. If that is
  of no use, whoever sent the prescription is told that the network has it, and the log has the reference.
- **`TRANSMITTED` means that the network has passed it on.** One that waits there is still `SIGNED`, and the
  time it was sent is the one that the network gives. It is written once and stays, also when the prescription
  is cancelled.
- **An answer says whether the network can have the prescription.** After an error it is not there. After no
  answer nobody knows, so whoever sent it is told to ask the pharmacy before they send it again or cancel it: the
  network could not be told which one to take back. What exactly went wrong is in the log.
- **The pharmacy is told before the chart says cancelled.** If the network does not confirm it, or confirms
  another one, nothing changes here, and cancelling again takes it back again. A network that cannot do that, or
  none at all, does not keep anybody from recording that the patient must not have it.
- **A controlled substance needs a network that carries them and a practice that is enrolled.** That is looked
  at before anything is sent, so nobody reads that a network failed when it was never asked.
- **Signing, sending and cancelling are no fields of a change.** `status` is refused there, or one word would do
  what the three steps are careful about.
- **The first time a medicine is handed out is no repetition.** Two refills are three bags altogether. Every
  fill counts, however many there are.
- **A fill is written by the counter that hands it out,** together with what leaves the shelf. Here it can only
  be read.
- **The answer of a check says what was looked at and what was not.** Nobody compares two medicines with each
  other here, or looks at a dose or a pregnancy, and an empty list must not be read as if somebody had. It also
  says whether a prescriber has to confirm that they saw the findings, so that no screen decides it on its own.
- **What was prescribed here counts as taken.** A prescription that is signed, sent, active or on hold is held against a
  medicine like an entry of the list, unless the list has said since then that the patient does not take it. What the list
  has only put on hold goes on one day, so it counts. One that is named in `prescriptionId` is not held against itself.
- **`besideTheList=true` answers with what somebody has to be shown beside the list,** for one patient, who does not have
  to be named when they ask themselves: what the practice has prescribed and the list does not have, each medicine once. What the list has put on hold since then stands there
  already. An entry whose last day was over when the prescription was given is about an earlier time, whatever it says. So
  the prescription is in the answer, and its directions are the ones that count. The rule is in one place, `screening` of `openrunic-api-core`, so nobody who shows both lists has to work it
  out again.
- **A medicine is held against everything on the chart,** and not against a first page of it. Allergies that are
  over, and those to something else than a medicine, are left out: a warning that is wrong too often is not read
  any more.
- **A biologic counts as a medicine.** An antibody, an insulin or a vaccine is given like one, and the chart records an
  allergy to it as one to a biologic.
- **A medicine with a code is not called something else.** The code stays as it is, and the pharmacy, the check and every
  other program go by it. So another name beside it is refused, and another medicine is another entry. The network is
  told the name as well, so that somebody at the pharmacy can see when the two are not the same.
- **A medicine that is taken again does not keep a last day that is over.** To every other program an end means that they
  do not take it any more. So when a change says that they take it, or are about to, that day goes, unless the change
  brings one. Otherwise it stays: a medicine that ran out is still on the list with its last day, and whoever reads the
  chart next has to know that.
- **Whoever changes or signs a prescription can say which version they have read.** With `unchangedSince`, the
  `updatedAt` of the prescription, both are refused when somebody has changed it since then. Without it nothing is
  compared, and a name can stand under directions that its owner has never seen.
- **Writing something down does not take a reason to open the chart.** The first prescription of a new patient
  comes before anybody looks after them. Reading or changing it takes one, and so does every step to the
  pharmacy.

## Tests

They need the Postgres that the README of [`openrunic-database`](../database/README.md) describes. Each
one has a copy of the demo practice to itself. The network is one that says what a test tells it, and once
the one for trying things out.

```sh
cargo test -p openrunic-api-medications
```
