# `openrunic-api-forms`

Forms: drawing one up, publishing a version of it, and what was filled in.

How a group of routes is written, checked and tested is in the README of
[`openrunic-api-core`](../api-core/README.md). This one only says what is particular here.

| Route                                          | What it does                                      | Permission   |
| ---------------------------------------------- | ------------------------------------------------- | ------------ |
| `GET /bff/v0/forms/definitions`                | The forms of the practice, each version in a row  | `form.read`  |
| `POST /bff/v0/forms/definitions`               | Records one, usually as a draft                   | `form.write` |
| `GET /bff/v0/forms/definitions/{id}`           | Reads one                                         | `form.read`  |
| `PATCH /bff/v0/forms/definitions/{id}`         | Changes a draft, or what a form is called         | `form.write` |
| `POST /bff/v0/forms/definitions/{id}/publish`  | Compiles it, and from then on it can be filled in | `form.write` |
| `POST /bff/v0/forms/definitions/{id}/retire`   | From then on it cannot be begun any more          | `form.write` |
| `GET /bff/v0/forms/submissions`                | What was filled in, by the moment it is about     | `form.read`  |
| `POST /bff/v0/forms/submissions`               | Begins a form for a patient                       | `form.write` |
| `GET /bff/v0/forms/submissions/{id}`           | Reads one                                         | `form.read`  |
| `PATCH /bff/v0/forms/submissions/{id}`         | Saves the answers while somebody fills it in      | `form.write` |
| `POST /bff/v0/forms/submissions/{id}/complete` | Says that it is finished                          | `form.write` |
| `POST /bff/v0/forms/submissions/{id}/sign`     | Signs it                                          | `form.write` |
| `POST /bff/v0/forms/submissions/{id}/amend`    | Replaces the answers of a signed one              | `form.write` |

What a form can be made of is in [`openrunic-forms-engine`](../forms-engine/README.md), and what other
programs are told about one in [`openrunic-fhir`](../fhir/README.md).

## Decisions

- **A version that somebody could have filled in never changes again.** Its key, its questions and the place
  where it is filled in are frozen when it is published, because another question would change what the
  answers mean that are there already. The title and the description can still be corrected.
- **A change replaces every question at once,** so whoever has read a draft can say which one that was
  (`?unchangedSince=`, its `updatedAt`). When somebody else has changed it in between, nothing is done.
  Otherwise the second of two people would throw away what the first has added, and neither would know.
  Publishing takes the same, or somebody would freeze questions that they have never seen.
- **A form is compiled when it is published,** and one that does not compile is refused with the place of
  every mistake. Afterwards it would be too late: a patient sits in front of it, and nobody can change it
  any more. A form that is recorded as a published one from the beginning is looked at in the same way. A
  draft may be wrong, because nobody finishes a form in one go.
- **What is compiled here is what the practice drew up.** `compiled` comes from whoever published the form. It
  is kept for them as it was sent, and nothing in this repository reads it.
- **A form that is published without a manifest says itself which answers are indexed.** The fields are marked
  in it already, and two lists that have to agree would not do so for long. The manifest is kept with the form.
  Nothing fills or reads the index yet.
- **Publishing names the form in the address and in the body.** It cannot be taken back, so an app that has
  mixed up two forms is told before it has frozen the wrong one.
- **A form belongs to the whole practice and what was filled in to one chart.** So everybody with the permission
  gets at a form, and only whoever has to do with the patient gets at the answers.
- **Patients fill forms in and do not draw them up.** They have the same permission as the staff, because what
  they fill in is written with it too. A form is for everybody, so changing one is refused to them.
- **Patients answer the forms of the portal, and nothing else about a form is theirs to say.** Which visit it
  belongs to, that it was a mistake, that it was finished on another day and what takes the place of a signed
  answer is for the staff, and so is every form that is not for the portal. The permission does not tell them
  apart, so each of these is refused to them here, and a form that a patient begins or finishes never says that
  the staff has filled it in.
- **A form can be begun for every patient of the practice.** It can be the first thing that somebody does for
  a patient, before there is a visit that would open the chart to them. Everything after that takes more, also
  reading it.
- **Only a published version is begun, and a begun one can always be finished.** Retiring a version is about
  who comes next, not about whoever has half of it filled in.
- **The answers of a finished form are not changed in place.** Somebody stands by them. An amendment replaces
  all of them and says so, and it can be amended again. The answers that were there are not kept, and the
  signature stays the one that was given to them.
- **Nothing is deleted.** What was filled in by mistake is said to be entered in error. That is the one state a
  change can give to it. Every other step has an address of its own, where the moment and the name are
  written together with the state.
- **A signature has the name of whoever is signed in.** The body has no place for one, and the chart does not
  say it either: a parent who signs for a child has the chart of the child open. A program signs nothing and
  publishes no draft, because nobody would have done it.
- **What was finished somewhere else is recorded as it is.** A form can be published and an answer completed or
  signed from the beginning. Nobody took that step here, so there is no name for it.
- **The answers are kept as they were sent.** They are not held against the form, and finishing a form writes
  nothing else into the chart.
- **What a patient sends in waits in the inbox of the practice.** Finishing a form makes a task for the team in
  the same step, and it has the title of the form. What the staff fill in makes none, because one of them has read it.

## Tests

They need the Postgres that the README of [`openrunic-database`](../database/README.md) describes. Each
one has a copy of the demo practice to itself.

```sh
cargo test -p openrunic-api-forms
```
