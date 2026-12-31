# `openrunic-api-clinical`

What is written down about a patient: visits, notes and their signatures, problems, allergies,
immunisations, observations, and the growth charts of a child.

How a group of routes is written, checked and tested is in the README of
[`openrunic-api-core`](../api-core/README.md). This one only says what is particular here.

| Route                               | What it does                                       | Permission                          |
| ----------------------------------- | -------------------------------------------------- | ----------------------------------- |
| `GET /bff/v0/encounters`            | The visits                                         | `encounter.read`                    |
| `POST /bff/v0/encounters`           | Opens one                                          | `encounter.write`                   |
| `GET /bff/v0/encounters/{id}`       | Reads one                                          | `encounter.read`                    |
| `PATCH /bff/v0/encounters/{id}`     | Corrects one, or says what became of it            | `encounter.write`                   |
| `POST /bff/v0/encounters/{id}/sign` | Signs one that is over                             | `encounter.write`                   |
| `GET /bff/v0/notes`                 | The notes, and which of them still need a name     | `encounter.read`                    |
| `POST /bff/v0/notes`                | Begins one                                         | `encounter.write`                   |
| `GET /bff/v0/notes/{id}`            | Reads one                                          | `encounter.read`                    |
| `PATCH /bff/v0/notes/{id}`          | Edits one until it is signed                       | `encounter.write`                   |
| `POST /bff/v0/notes/{id}/sign`      | Signs one and locks it                             | `encounter.write`                   |
| `POST /bff/v0/notes/{id}/cosign`    | Adds the signature of the cosigner                 | `encounter.write`                   |
| `GET /bff/v0/notes/{id}/addenda`    | What was added since it was signed                 | `encounter.read`                    |
| `POST /bff/v0/notes/{id}/addenda`   | Adds something to a signed one                     | `encounter.write`                   |
| `GET /bff/v0/problems`              | The problems and diagnoses                         | `encounter.read`                    |
| `POST /bff/v0/problems`             | Records one                                        | `encounter.write`                   |
| `GET /bff/v0/problems/{id}`         | Reads one                                          | `encounter.read`                    |
| `PATCH /bff/v0/problems/{id}`       | Corrects one, or says that it is over              | `encounter.write`                   |
| `GET /bff/v0/allergies`             | The allergies                                      | `encounter.read`                    |
| `POST /bff/v0/allergies`            | Records one                                        | `encounter.write`                   |
| `GET /bff/v0/allergies/{id}`        | Reads one                                          | `encounter.read`                    |
| `PATCH /bff/v0/allergies/{id}`      | Corrects one                                       | `encounter.write`                   |
| `GET /bff/v0/immunisations`         | The doses that were given, and those that were not | `encounter.read`                    |
| `POST /bff/v0/immunisations`        | Records one                                        | `encounter.write`                   |
| `GET /bff/v0/immunisations/{id}`    | Reads one                                          | `encounter.read`                    |
| `PATCH /bff/v0/immunisations/{id}`  | Corrects one                                       | `encounter.write`                   |
| `GET /bff/v0/observations`          | What was measured, seen or asked                   | `encounter.read`                    |
| `POST /bff/v0/observations`         | Records one                                        | `encounter.write`                   |
| `GET /bff/v0/observations/{id}`     | Reads one                                          | `encounter.read`                    |
| `PATCH /bff/v0/observations/{id}`   | Corrects one                                       | `encounter.write`                   |
| `GET /bff/v0/patients/{id}/growth`  | Weights, lengths and heads on the growth charts    | `encounter.read` and `patient.read` |

Medicines and prescriptions are another group, and so is what is sent to an immunisation registry.

## Decisions

- **What a signed note says never changes.** Somebody has put their name to it, and others have acted on it.
  Its title and its text are refused from then on, also after it was entered in error. A correction is an
  addendum, which leaves both to be read.
- **Whoever changes or signs a note can say which version they have read.** With `unchangedSince`, the
  `updatedAt` of the note, both are refused when somebody has changed it since then. Without it the last one
  who saves wins, and a name can stand under a text that its owner has never seen.
- **A signature is a name, a moment and a lock, written together.** So nobody can begin a note as `SIGNED` or
  `AMENDED`, or move one there with a change. It would look signed, and nobody would have signed it.
- **Whoever signs is somebody who works here.** A program can write down what it was told, and nobody can ask it
  later what it meant by a signature. A token that is good for one chart only does not sign either.
- **A second signature is refused, and a second cosignature gets the first one as its answer.** Whoever signs a
  note that is signed believes that their name is under it, and it is somebody else's. The cosigner is one
  person whom the note names. When that person asks again they did not see the first answer, or could not
  finish the task that goes with it.
- **Only the person whom the note names can cosign it,** and once they have, nobody else can be named. An
  addendum does not get in the way of that, because it takes no signature away.
- **An addendum is signed as it is written, by whoever is signed in.** A body that names an author is refused
  and not passed over, or whoever sent it would believe it. No address changes an addendum: a correction of a
  correction is another one. There is none to a note without a signature, which can still be edited.
- **A visit is signed when it is over.** One that is completed or cancelled does not begin again, because that
  is another visit. The only step left is to say that it was entered in error.
- **Nothing here is ever deleted.** What is wrong is marked as entered in error, and stays there with it.
- **What a record is about does not change:** the patient, the visit, the code and the time. Somebody has read
  it already. It was entered in error, and the right one is recorded next to it.
- **A change is held against what is there, but only where it touches it.** So a visit cannot end before it
  began, and one that was recorded like that can still be marked as entered in error.
- **Recording something does not take a reason to open the chart.** Whoever types in what came by post does not
  look after the patient, and it must not be lost. Reading or changing it afterwards takes one.
- **A refusal that becomes a dose loses its reason.** When a change says that the vaccine was given, the reason why it
  was not is taken away, and so is one that comes with the same change.
- **A problem that comes back loses the day on which it was over,** unless the same change says a new one. A chart that
  has both would say of a problem that it is there and that it is not.
- **What a patient has now is one question.** `currentOnly=true` lists the problems that are active or have come back, and
  none that was ruled out or entered in error. `clinicalStatus=ACTIVE` leaves out a relapse and has what was ruled out.
- **A diagnosis of a visit stays one.** The charges of the visit say by number which of its diagnoses they are for, and the
  numbers go by the order in which those were recorded. If one became a surgery, or a surgery one of them, each charge
  behind it would be for something else. So such a change of the `category` is refused for whatever names a visit.
- **A dose that is changed waits for the registry again.** It loses `reportedToRegistryAt`, unless the change brings one.
- **What was said about a wrong value goes with it.** When a reading gets another value or another unit, the code that
  called the old one high goes. With another number, code, or yes or no the code, the yes or no and the words that stood
  beside the old one go as well. All of it stays when the change brings it.
- **What nobody has said is not made up.** An allergy has no severity until somebody gives it one, and how
  dangerous it is has not been assessed, which is not the same as harmless.
- **A number is kept as 0 only when it is 0.** A dose has three decimals in the database and a result six, and
  what has more is rounded. Where nothing would be left of it, it is refused: a dose of 0 was never given, and
  0 is another result.
- **The code decides which growth chart a reading is on, and not the age.** A child is about a centimetre longer
  lying down than standing up, and the two have codes of their own. Nobody would notice the wrong chart.
- **A reading that is on no chart is in the answer, with the reason.** Left out it would look as if nobody had
  ever measured it. One in pounds is among them, because the chart is in kilograms and nothing is converted. So is one
  with a sign beside its number, such as "<9", because a point says that exactly this was measured.
- **The lines are those of the charts the points were held against.** A child who was weighed as a baby and
  later on has points on two, and gets the lines of both.

## Tests

They need the Postgres that the README of [`openrunic-database`](../database/README.md) describes. Each
one has a copy of the demo practice to itself.

```sh
cargo test -p openrunic-api-clinical
```
