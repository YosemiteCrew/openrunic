# `openrunic-fhir`

How a practice's record is said to other programs. The record is kept in Postgres, and this crate is
the boundary where its rows become FHIR R4 resources, as
[ADR-0002](../../docs/adr/0002-relational-postgres-fhir-boundary.md) decides. It also reads the one
resource that the API accepts, a `Patient`.

| Direction | Entry point                                                                         |
| --------- | ----------------------------------------------------------------------------------- |
| write     | one function for each resource, such as `encounter(&row)`                           |
| compile   | `form(&row)`, the form that a questionnaire and the answers to it are written from  |
| read      | `read_patient(resource, now)`, which gives the columns of a patient or says why not |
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
| Forms              | Questionnaire, QuestionnaireResponse                                                                                            |
| Work, money, audit | Task, Claim, Provenance                                                                                                         |

## The rules they all follow

1. **What is left out is named.** A resource does not say everything about its rows, and it should
   not: where a file is stored is nobody else's business. Every column that makes no difference to the
   resource is on a list in its test, and the function says why. Only the two that every table has go
   without a reason: whose row it is, and when it was made. A column that is added is on that list or in
   the resource, or the test fails.
2. **A resource has one function.** Two of them for one kind of row drift apart, and nobody notices what
   one of them loses.
3. **Nothing is empty.** FHIR has no null, no empty text, no empty list and no element without
   content. That is seen to in one place, `src/element.rs`, so a column that is empty needs no attention
   where a resource is written. What is made around a value goes when the value does: there is no code
   system without a code. A code loses the blanks around it, because a receiver turns away one that has them.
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
8. **What nobody knows is not made up.** A vaccine or a death of which only the day is known is kept as midnight in UTC,
   and goes out as that day, without a time. The record has a day for each of them, so a death that comes in with only its
   year or month is kept, and goes out, as the first day of it. A value of which is only known that it is below 20 has `<` as its
   comparator, because nobody has measured 20. When a sign contradicts the number or the code of the laboratory, such as "<2"
   beside 5, there is no value. `dataAbsentReason` says `unknown`, and the note has everything that was recorded. Other words
   beside a number go into the note as well, or its `valueCode` when it has none.
9. **No terminology comes with it.** `src/system.rs` has the names of code systems and nothing that is
   in them.

## Extensions

FHIR's own elements come first, then the extensions of US Core: race, ethnicity, sex at birth and
gender identity. Where neither has a place for a fact there is an extension of ours, under
`https://openrunic.org/fhir/StructureDefinition/`:

| Extension                     | What it says                                                   |
| ----------------------------- | -------------------------------------------------------------- |
| `local-status`                | the exact state, where FHIR's code stands for several          |
| `local-priority`              | the same for how urgent a task is                              |
| `abnormal-flag`               | how far from normal a report is                                |
| `audit-outcome`, `breakglass` | how something ended, and whether it was opened in an emergency |
| `claim-frequency`             | whether a claim is the first, a correction or a cancellation   |
| `dispense-lot-number`         | the lot a medicine was taken from, once for each lot           |
| `document-sha256`             | the digest of a file. FHIR's own `hash` is for another kind    |
| `document-source`             | how a document came in                                         |
| `form-gap`                    | what a form does at a question and FHIR cannot say, in words   |
| `medication-source`           | how it is known that somebody takes a medicine                 |
| `related-person-portal-proxy` | that somebody may use the portal for the patient               |
| `review-note`                 | what somebody wrote about a report when they signed it         |
| `specimen-type`               | what a laboratory wants collected                              |

## Forms

A practice draws up its own forms, and [`openrunic-forms-engine`](../forms-engine/README.md) runs
them. FHIR has fewer rules than the engine does. All conditions of an item are joined in one way, so
one that needs both "and" and "or" has no place, and nothing says that a question has to be answered in
some cases only. A questionnaire that quietly asked something else than the form did would be worse
than none. So every such loss is said at its question, in the extension `form-gap`, and `questionnaire`
gives it back as a `Gap` with the key of its field as well.

What can be said means the same to a program that has only the resource:

- **What is negated is said the other way round**, because FHIR has no "not". A question that nobody
  answered is neither above 5 nor below it, so "not more than 5" is two comparisons: 5 or less, or no
  answer.
- **A question is compared with something that could be its answer**: a weight with a quantity in its
  unit, a day with a day, a code with a code of its system. Anything else is a gap.
- **What is not on the page is not in the response.** The engine keeps the answer in case the question
  comes back, and FHIR says that an item which was not enabled has none. An answer that is not of the
  kind its question asks for is left out too, because one text in the place of a number makes the whole
  resource unreadable.
- **Every repetition of a group is an item**, also one with nothing in it, or the third medicine would
  become the second.
- **A signature or a document is there, and not where it is kept.** FHIR wants an address to lead to
  the file, and ours leads nowhere for anybody else.

A form goes by its address, which is the same for all its versions, and a response names the version
that was filled in.

## A patient from elsewhere

FHIR says more about a person than there are columns for, and what has none is passed over: a third
given name, the telephone number at work, a code from a list that is not the one kept here. What is in
the wrong shape is refused, because nobody would notice that a number is missing until somebody wants to
call. The shape is checked first, and everything that is wrong with it is reported at once, by where it
is: `telecom.0.value`.

Where FHIR has a list and the chart has one place, the first that is true now counts. A name before a
marriage, an address somebody moved away from and a number that was replaced are not taken for the
current ones, whether their `use` says so or the end of their `period`. An end that is only a year or a
month is over when that is. One that is only for a time, such as the name a newborn is given on the ward,
counts when there is no other, and so does one that is still to come, such as the address of next month. An
end or a beginning that is no date of FHIR, such as one in a thirteenth month, says nothing about either.

The record number does not go by its place, because everything else on a chart is found by it. It is the
one with the system of ours, or else the one of type `MR`. One that is only for a time, marked as
secondary or still to come counts when there is no other, and two that could both be it are refused.

The chart keeps the sex at birth. US Core has an extension for that, and it counts before `gender`,
which can be another. When nobody has said the first, `gender` is taken for it.

It refuses a patient when keeping only what there is a place for would change what was said: one who has
died and nobody says when, one who is alive and has a date of death, one whose record was replaced by
another, and one with a modifier it does not know. Null and empty text count as nothing, because many
programs send them for what they do not know.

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

A form has more in it than columns. Every member of every kind of field is changed, and what the
questionnaire does not show is on a list. Each questionnaire is held against the rules that the standard
has for one. Then a reader that knows nothing but the standard goes through a form with every
comparison on every kind of question, alone and joined, and has to show what the engine shows for each
set of answers.

The codes are held against FHIR's lists, copied from the standard into the tests and not from the
tables they check.

```bash
cargo test -p openrunic-fhir
```
