# `openrunic-api-orders`

Orders, specimens, results and imaging studies: what is asked of a laboratory, what is sent there, what
comes back and who has looked at it. And telling the immunisation registry which doses were given.

| Route                                             | What it does                                    | Permission        |
| ------------------------------------------------- | ----------------------------------------------- | ----------------- |
| `GET /bff/v0/orders`                              | The orders, by patient, state and time          | `order.read`      |
| `POST /bff/v0/orders`                             | Records one                                     | `order.write`     |
| `GET /bff/v0/orders/{id}`                         | Reads one                                       | `order.read`      |
| `PATCH /bff/v0/orders/{id}`                       | Corrects one                                    | `order.write`     |
| `POST /bff/v0/orders/{id}/sign`                   | Signs a draft                                   | `order.write`     |
| `POST /bff/v0/orders/{id}/transmit`               | Records that a signed one was sent              | `order.write`     |
| `POST /bff/v0/orders/{id}/cancel`                 | Calls one off                                   | `order.write`     |
| `GET /bff/v0/specimens`                           | The specimens, by order and by number           | `order.read`      |
| `POST /bff/v0/specimens`                          | Records one                                     | `order.write`     |
| `GET /bff/v0/specimens/{id}`                      | Reads one                                       | `order.read`      |
| `PATCH /bff/v0/specimens/{id}`                    | Corrects one                                    | `order.write`     |
| `POST /bff/v0/specimens/{id}/receive`             | Records that it has arrived                     | `order.write`     |
| `POST /bff/v0/specimens/{id}/reject`              | Turns it down, with a reason                    | `order.write`     |
| `GET /bff/v0/results`                             | The result reports, also those nobody has read  | `result.read`     |
| `POST /bff/v0/results`                            | Records one with what was measured              | `result.write`    |
| `GET /bff/v0/results/{id}`                        | Reads one                                       | `result.read`     |
| `PATCH /bff/v0/results/{id}`                      | Corrects one                                    | `result.write`    |
| `GET /bff/v0/results/{id}/observations`           | What was measured, one by one                   | `result.read`     |
| `POST /bff/v0/results/{id}/review`                | Signs a report off                              | `result.write`    |
| `GET /bff/v0/imaging/studies`                     | The imaging studies, by the numbers they go by  | `result.read`     |
| `POST /bff/v0/imaging/studies`                    | Records one                                     | `result.write`    |
| `GET /bff/v0/imaging/studies/{id}`                | Reads one                                       | `result.read`     |
| `PATCH /bff/v0/imaging/studies/{id}`              | Corrects one, or adds the report                | `result.write`    |
| `GET /bff/v0/immunisations/registry/pending`      | The doses that the registry does not know about | `encounter.read`  |
| `POST /bff/v0/immunisations/registry/message`     | Builds the message about some of them           | `encounter.read`  |
| `POST /bff/v0/immunisations/registry/acknowledge` | Records what the registry answered              | `encounter.write` |

The doses themselves are recorded in `openrunic-api-clinical`, and the tasks that ask somebody to look at a
report are listed in `openrunic-api-inbox`.

## Decisions

- **Nothing here talks to a laboratory.** Transmitting an order records that it was sent, and when. A practice
  that has no interface sends its orders on paper, and `crates/adapters` is where one would be connected.
- **The state of something is no field of a correction.** An order is signed, sent and called off, and a
  specimen is received and turned down, each at an address of its own that refuses what cannot follow.
- **An order follows the reports that name it.** A final one closes it, one from before that says that the work has
  begun, and nobody has to do it by hand. An order that stays open after its result is asked for in vain, and whoever
  orders the same again is held up. When the only report is taken back, its order waits again: an order that looks
  answered and is not is one that nobody asks for. What a laboratory sends after the result opens nothing.
- **A mistake is a state and not a deletion.** Nothing here can be deleted. Whoever checks later has to find
  the order that should not have been there.
- **A specimen that was turned down stays turned down.** It cannot be made good again, and somebody has to take
  another. It says why, because the reason is what whoever takes that one does differently.
- **A specimen arrives after it was taken.** One without a collection time cannot be received: somebody has
  scanned the wrong label. Receiving it again is not refused, and the last time counts.
- **A report is recorded together with everything that was measured, or not at all.** Half a panel looks like a
  whole one. For the same reason there is no route that changes a single analyte.
- **A report says how many things were measured, and which of them is furthest from normal.** Whoever has a list
  of reports can see which one cannot wait. The flag, the code of the laboratory and the limits all say how far from
  normal a value is, and the furthest counts. A value that was cancelled or entered by mistake does not count. It says as
  well how many have no final value: a report can be final and have a gap, because a tube has clotted.
- **A value that nobody has judged is not a normal one.** The table has a flag for each value, and it is `NORMAL` also
  when the laboratory has sent none. So that flag alone says nothing about a value in words or a number without
  limits. The report says how many of those it has, and a laboratory that means normal sends the code `N` with the value.
- **A number and what stands beside it are one value.** A machine that counts no further than 500 sends 500 with `>500`
  beside it, or with nothing but the code `>`. That is above a limit of 500, and nobody can tell whether it is above one of
  600. Any other words, such as `haemolysed`, can take back what the number says, and so can a `valueCode` in their place,
  `AC`, `QCF` and `TOX`, the codes for a test that has failed, and a sign that contradicts the number or the code. So it is
  not normal by its limits alone, and out of them it stays.
- **That normal begins at zero does not say that nothing can be below it.** An osmolal gap can be, and no field says of
  what else that is true. So nobody can tell whether `<5` is within 0 and 10. It is normal when there is only a highest
  limit, or when the laboratory says so with the code `N`.
- **The database says which reports are not normal.** A practice has years of results, and the first page of the staff
  app counts them each time it is opened. So `not_normal` in `src/results.rs` says as conditions what `distance` says of a
  value, and a test holds the two against each other. What the database cannot read is a sign in words, such as `>500`. A
  value with one that has reached a limit is read, one after the other.
- **What was measured comes with what it was the last three times,** in whichever report that was. A value that
  was taken back is left out, and so is one from a report that was taken back.
- **A number that the table cannot keep is refused.** It has room for so many digits and decimals, and a trace of
  something must not be read back as nothing.
- **A report is signed off once, and by a person.** The name and the time come from whoever is signed in and never
  from the request. Of two people who do it at the same moment one is told that it was done.
- **Whoever signs a report off can say which version they have read.** With `unchangedSince`, the `updatedAt` of
  the report, it is refused when the laboratory has corrected it since then. Without it a name can stand under
  values that its owner has never seen.
- **A signature names its note also when there is none.** `reviewNote` is what somebody wrote when they signed, and null or
  left out when they wrote nothing. The pages always name it. So an API of release 0.6.0 or before, which does not know it,
  refuses all of their signatures and records nothing, whether there is a note or not.
- **Signing a report off ends every task that asks for it,** also those of a colleague or of a team, in the same
  transaction. Otherwise it stays in an inbox after somebody has acted on it, and is acted on again. A task
  about it in the chart of somebody else is a mistake that those who look after that patient have to see, and
  is left alone.
- **There are no pictures here.** An imaging study says that they exist, how many there are and where a viewer
  finds them. The archive has them.
- **A new imaging study has no report.** Nobody has read pictures that have just been taken. The report is
  added when somebody has.
- **An imaging study is always the same one.** Its DICOM identifier, its patient and its time never change,
  because an archive files the pictures under them.
- **The results and the orders of a whole practice can be read without those in closed charts.** Nobody looks after
  everybody, and one closed chart keeps back the whole page that it is on. That would hide a critical result from those
  who could act on it. `leaveOutClosed=true` is for that, as in every list
  ([`openrunic-api-core`](../api-core/README.md)).
- **Whoever records something does not have to look after the patient.** A laboratory and an archive send what they
  have about anybody in the practice. Reading or changing it afterwards takes more.
- **Building a message for the registry records nothing.** Nobody here can tell a message that was sent from one that
  was thrown away. A dose counts as reported when the registry has said so with `AA`, or when somebody who reports in
  another way has written that moment into it. After any other answer it
  stays on the list, where somebody sees it. A dose that is changed after it was reported is on the list again, because the
  registry has what the record said before: a dose that nobody was given, or the wrong lot. One that is changed after the
  message was sent and before the answer is recorded stays there for the same reason, so `reportedAt` is the moment at
  which the message was sent.
- **A message is about one patient and about every dose that was named.** If one of them is missing there is no
  message. Otherwise the answer for five doses would be recorded although four were sent.
- **A dose is reported for the day that it was at the practice.** A registry reads the day and pays no heed to an
  offset, and in UTC the afternoon in California is the next day already. When the sites of a practice are in
  different time zones, the moment is sent as it is. Midnight in UTC stands for a day of which nobody knows the
  time, and that day is sent.
- **A dose that somebody refused is reported with that reason,** and one that was not given for another reason, such as
  one that was out of stock, as not given. One that was recorded by mistake is taken back: the registry is asked to
  delete what it has.
- **Whoever gave a dose is named by their NPI, or not at all.** The number that they have here means nothing to a
  registry.
- **How and where a dose was given is said in the codes of a registry.** The record has the ones that FHIR uses as
  well, and a registry reads an older list. One that has no counterpart there goes out as it is, without the name
  of a list.
- **The answer of the registry says which doses were recorded,** and not which ones somebody asked for. One that is
  not there is left out, and so is one that was changed after the registry was told. One in a chart that whoever is asking may not open keeps all of them back. The number of
  the message that the answer quotes is compared with nothing, because a message that was built is not kept.

## Tests

They need the Postgres that the README of [`openrunic-database`](../database/README.md) describes. Each
one has a copy of the demo practice to itself.

```sh
cargo test -p openrunic-api-orders
```
