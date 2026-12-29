# `openrunic-quality`

Electronic clinical quality measures: what a practice did, and what this will not claim it did.

| Question                                  | Entry point                                             |
| ----------------------------------------- | ------------------------------------------------------- |
| How did the practice do on this measure?  | `evaluate_measure(measure, subjects, period, options)`  |
| Can this measure be computed here at all? | the `Err` of the same call, which names what is missing |
| Which measures does this build carry?     | `MEASURES`, `measure_by_id(id)`                         |

Pure and IO-free. It reads no clock, opens no socket and knows no database: the measurement period
is passed in, which is what makes a report reproducible when somebody asks a year later why a number
was what it was.

## A patient with no reading is not a patient who passed

This is the defect that inflates every quality score that has ever been reported wrongly, and it is
easy to write by accident. "Blood pressure under 140/90" implemented as "systolic is not 140 or
more" counts a patient with no blood pressure recorded at all as controlled. The number goes up,
nothing fails, and the practice believes it is doing better than it is, which is the exact opposite
of what a quality measure is for.

So numerator criteria answer three ways, not two: met, not met, or **unknown**. Unknown never counts
towards the numerator unless the measure says so, and it is reported separately as
`numerator_unknown` so a practice can see how much of its score is unmeasured rather than
unachieved. Those two call for completely different work: one is a data-capture problem, the other
is a care problem.

Both count against the rate, which is correct. An unrecorded result is not a result.

## A number is not always what was measured

A laboratory that can go no further says ">14.0", and a sample can be "haemolysed". Whoever took these
for 14 and for whatever number stands beside the word would answer for a value nobody has seen. So a
`Reading` says what the value can have been, and each measure says what that proves:

| What came out                        | `CMS122`: is it above 9%?             | `CMS165`: is it under the limit?    |
| ------------------------------------ | ------------------------------------- | ----------------------------------- |
| A number                             | The number decides                    | The number decides                  |
| A range on one side of the limit     | It decides: ">14.0" is, "<4.0" is not | ">200" is not. "<120" shows nothing |
| A range on both sides of it          | Unknown                               | Unknown                             |
| A number that something takes back   | Unknown                               | Unknown                             |
| A number in another unit, or in none | Unknown                               | Unknown                             |
| No number                            | Unknown                               | Not a blood pressure                |

The specification of `CMS165` takes no ranges and wants a distinct number for each half. That of `CMS122`
says nothing about ranges, so one counts when there is no other answer in it.

A unit counts when it is written in one of the ways that `MMHG` and `PER_CENT` in `src/measures.rs` list.
Any other is another unit, however much it looks like it: `mm[Hg]2`, `%/min`. If a laboratory writes one
of the two in a way of its own, it belongs into the list.

What a remark means nobody can tell here, so any remark takes the number back, in words or as a code. So
does a sign that contradicts the number.

The most recent day decides, also when nobody knows what came out on it. A good reading from March says
nothing about one from November. On one day a reading that is low enough settles it, whatever the others
leave open.

## The measure logic is public; the code lists are not

CMS publishes the specifications. The value sets they reference live in VSAC and need a UMLS
licence, and this project does not redistribute licensed terminology (see `crates/terminology`).

So a measure declares which value sets it reads, by canonical VSAC URL, and the deployment supplies
them. A measure whose value sets are not loaded reports that it **cannot be computed**, naming
exactly which ones are missing.

It does not compute a rate from a partial code list. A denominator built from half a value set is a
smaller, wronger denominator, and it looks exactly like a real one.

## The rules that are applied, and the ones that are not

Both measures apply the 2026 age band, taken on the last day of the period, an office visit during
it, the diagnosis, the thresholds, and the exclusions for hospice and palliative care. `CMS165` also
excludes pregnancy and end-stage renal disease. The reading that counts is the lowest of the most
recent day, and a blood pressure needs both halves on that day. Whoever supplies the readings leaves out
what is not final: the published logic counts a value that is final, amended or corrected.

The specifications say more than that. These rules of theirs are not applied:

- Hypertension has to have been there in the first half of the period. The date of a diagnosis is
  often only the day it was recorded, so a later one counts here.
- A pregnancy excludes a patient only from the periods it falls in. A subject does not carry when a
  condition ended, so an earlier one still excludes them here.
- Patients of 66 and over who live in a nursing home, and many who are frail, are excluded.
- `CMS165` also excludes patients on dialysis, with a transplanted kidney or with chronic kidney
  disease in stage 5. Here the chart has to say end-stage renal disease.
- Hospice and palliative care also exclude a patient when they are recorded as a visit, an order or a
  diagnosis. Here it has to be a procedure.
- A patient seen only at a preventive visit, at home or on the telephone is counted.
- So is a patient who died during the period. Leaving them out is a decision made here.
- A blood pressure taken in hospital or in an emergency department is not read.
- A blood pressure with a unit other than mmHg is left out, and the one before it decides. Here the
  patient counts as unknown, because the last one can have been high.
- A glucose management indicator is read like an HbA1c. Here a patient who has one and no HbA1c is
  untested.

## Exclusions and exceptions are different things

An **exclusion** means the measure was never about this patient: they are pregnant, or their kidneys
have failed, or they are receiving hospice care. An **exception** means it was, and a clinician
documented a valid reason not to act.

They are reported separately and both are subtracted from the denominator, never from the numerator.
Subtracting from the numerator is a real implementation mistake, and it moves the rate in the
flattering direction, which is how it survives review.

## Higher is not always better

`CMS122` counts patients whose diabetes is poorly controlled, so a lower rate is a better practice.
Every measure carries `higher_is_better`, because a dashboard that sorted them all one way would show
a practice its worst measure as its best.

`CMS122` also has the one inverted rule in this crate: a patient with no HbA1c result counts as
poor control, per the specification. A year with no test is a year of unmonitored diabetes, and the
measure refuses to let an absent result look like a good one. So does a result that leaves open on which
side of 9% it is. Both are still reported in `numerator_unknown`, so the practice can see how much of the
number nobody knows.

## What is not here

No persistence, no scheduling, no submission. This crate says what the numbers are; `crates/api-platform`
supplies the population and answers with the report, which is not stored.

Nothing here submits to CMS. MIPS reporting is built on top of these numbers and is a separate
concern.
