# `openrunic-fhir`

How a practice's record is said to other programs. The record is kept in Postgres, and this crate is
the boundary where its rows become FHIR R4 resources, as
[ADR-0002](../../docs/adr/0002-relational-postgres-fhir-boundary.md) decides. It also reads the one
resource that the API accepts, a `Patient`.

| Direction | Entry point                                                                         |
| --------- | ----------------------------------------------------------------------------------- |
| write     | one function for each resource, such as `encounter(&row)`                           |
| read      | `read_patient(resource)`, which gives the columns of a patient or says why not      |
| answer    | `searchset(..)` for what a search found, `operation_outcome(..)` for what was wrong |

Rows go in and JSON comes out. Who may see a row, how it is found and what can be searched for belong
to the API, which declares each search parameter next to the code that answers it.

## Resources

| Group              | Resources                                                                                                                       |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------- |
| Registration       | Patient, RelatedPerson, Coverage, DocumentReference                                                                             |
| The practice       | Organization, Location, Practitioner, PractitionerRole                                                                          |
| Scheduling         | Appointment, Encounter                                                                                                          |
| Clinical           | Condition, Procedure, AllergyIntolerance, MedicationRequest, MedicationStatement, MedicationDispense, Immunization, Observation |
| Care               | CareTeam, CarePlan, Goal, Device                                                                                                |
| Orders and results | ServiceRequest, Specimen, DiagnosticReport, ImagingStudy                                                                        |
| Work, money, audit | Task, Claim, Provenance                                                                                                         |

`Questionnaire` and `QuestionnaireResponse` are not here. They are compiled from the forms a practice
writes for itself.

## The rules they all follow

1. **What is left out is named.** A resource does not say everything about its rows, and it should
   not: where a file is stored is nobody else's business. Every column that makes no difference to the
   resource is on a list in its test, and the function says why. A column that is added is on that list
   or in the resource, or the test fails.
2. **A resource has one function.** There was once a second mapping of `Patient`, and it had lost race,
   ethnicity and sex at birth without anybody noticing.
3. **Nothing is empty.** FHIR has no null, no empty text, no empty list and no element without
   content. That is seen to in one place, `src/element.rs`, so a column that is empty needs no attention
   where a resource is written. What is made around a value goes when the value does: there is no code
   system without a code.
4. **A code is one that FHIR has.** The practice's own states are finer than FHIR's. Somebody can be in
   a room, and FHIR only knows that they checked in. The standard element always has a code from the
   standard list, and where that loses something the exact state goes into the extension `local-status`
   or `local-priority`. `src/code.rs` has a table for every such list.
5. **A resource changed when any part of it did.** A claim is made of its lines too. `lastUpdated` is
   when the last of its rows changed, or a program that asks for what is new would miss one.
6. **What is only ours does not pretend.** A task can be about a thread of messages, which is no kind
   of resource. It goes by an identifier, `https://openrunic.org/fhir/sid/record`, and not by an address
   that leads nowhere.
7. **A unit is a UCUM code or a word.** Tablets are not in UCUM, so they are said in words.
8. **No terminology comes with it.** `src/system.rs` has the names of code systems and nothing that is
   in them.

## Extensions

FHIR's own elements come first, then the extensions of US Core: race, ethnicity, sex at birth and
gender identity. Where neither has a place for a fact there is an extension of ours, under
`https://openrunic.org/fhir/StructureDefinition/`:

| Extension                     | What it says                                                         |
| ----------------------------- | -------------------------------------------------------------------- |
| `local-status`                | the exact state, where FHIR's code stands for several                |
| `local-priority`              | the same for how urgent a task is                                    |
| `abnormal-flag`               | how far from normal a report is                                      |
| `audit-outcome`, `breakglass` | how something ended, and whether it was opened in an emergency       |
| `claim-frequency`             | whether a claim is the first, a correction or a cancellation         |
| `dispense-lot-number`         | the lot a medicine was taken from, once for each lot                 |
| `document-sha256`             | the digest of a file. FHIR's own `hash` is for another kind          |
| `document-source`             | how a document came in                                               |
| `medication-source`           | whether a medicine was prescribed here or somebody says they take it |
| `related-person-portal-proxy` | that somebody may use the portal for the patient                     |
| `specimen-type`               | what a laboratory wants collected                                    |

## A patient from elsewhere

FHIR says more about a person than there are columns for, and what has none is passed over. What has
one is never dropped without a word. The shape of the document is checked first, and everything that is
wrong with it is reported at once, by where it is: `telecom.0.value`.

Where FHIR has a list and the chart has one place, the first that is still true counts. A name before a
marriage, an address somebody moved away from and a number that was replaced are not taken for the
current ones. One that is only for a time, such as the name a newborn is given on the ward, counts when
there is no other.

It refuses a patient when keeping only what there is a place for would change what was said: one who has
died and nobody says when, one whose record was replaced by another, and one with a modifier it does
not know. Null and empty text count as nothing, because many programs send them for what they do not
know.

The columns that come out are then checked by the same rules as those of a patient who was typed in.
There is no second, looser idea of what a patient is.

## Testing

Each resource has the whole of it written out in a test, for a row with every column filled. Then comes
the question that such a test cannot answer, which is what the resource does not say. For that, every
column of the row goes through values of every kind it can hold, every one on a closed list among them.
When two of them give the same resource, whoever reads it cannot tell them apart, and the column has to
be on the list of what is left out. The same is asked of a row with as little in it as there can be,
where a unit without a number shows.

A patient is also written and read back, with each of those values in each column.

The codes are held against FHIR's lists, copied from the standard into `tests/fhir/codes.rs` and not
from the tables they check.

```bash
cargo test -p openrunic-fhir
```
