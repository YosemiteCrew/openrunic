# `openrunic-forms-engine`

A clinical form is data. Whoever runs a practice draws it up, it is compiled when it is published, and
from then on the page, the check of the answers, the index and the print are all made from the same
thing. The pages of the portal use it for what they show and for what they take. The API keeps the answers
as they come, and does not hold them against the form.

| Question                                                             | Entry point                                 |
| -------------------------------------------------------------------- | ------------------------------------------- |
| Is this definition a form, and if not, everything that is wrong      | `Form::compile(definition)`                 |
| What is on the page, and what has to be answered?                    | `form.states(&answers)`                     |
| May these answers be handed in, and if not, everything that is wrong | `form.check(&answers)`                      |
| Which answers are indexed, and as what?                              | `form.promote(&answers)`, `form.manifest()` |
| What does it look like on paper?                                     | `form.paper()`                              |

All of it depends on its arguments and on nothing else: no database, no network and no clock. So what
a page asks and what is accepted afterwards cannot differ.

Rows and practices belong to `openrunic-database`, FHIR to `openrunic-fhir`, and pages to whoever
draws them. A page goes through the fields of the form and asks the states what to show.

## Fields

There are fifteen kinds, and no way to add one from outside.

| Kind                          | What an answer to it is                                                            |
| ----------------------------- | ---------------------------------------------------------------------------------- |
| `shortText`, `longText`       | text                                                                               |
| `number`                      | a number, in the unit of its field if the field has one                            |
| `scale`                       | a whole number between two ends                                                    |
| `boolean`                     | `true` or `false`                                                                  |
| `date`                        | `2026-08-17`, a day that exists                                                    |
| `datetime`                    | `2026-08-17T09:30:00+02:00`, with seconds and a zone                               |
| `singleSelect`                | the value of one choice                                                            |
| `multiSelect`                 | a list of such values                                                              |
| `codedValue`                  | `{ "code", "system", "display" }`, or a code alone, which is of the field's system |
| `signature`, `fileReference`  | the reference under which the file is kept                                         |
| `sectionHeader`, `staticText` | nothing: it is there to be read                                                    |
| `repeatingGroup`              | nothing itself. Its fields are asked again in each repetition                      |

A unit belongs to the field and is never part of an answer. A line drawn through kilograms and pounds
is a line through nothing.

## A published form does not change

A definition has a key and a version, and what was published under them stays as it is. A change is a
new version. Everything a patient handed in points at the version they saw: if that one could be
edited, a new required field would make years of finished forms invalid, another key would leave
their answers without a question, and a choice taken away would leave answers that the form calls
impossible. Nobody could repair that, because the form they filled in would not exist any more.

So it is compiled when it is published, and refused then. Whether a set of answers is valid has the
same answer next year as today.

## Conditions are data and never an expression

```json
{
  "effect": "show",
  "when": {
    "kind": "all",
    "of": [
      { "kind": "compare", "field": "pregnant", "operator": "equals", "value": true },
      { "kind": "ordering", "field": "weeks", "operator": "greaterThanOrEqual", "value": 20 }
    ]
  }
}
```

A condition compares an answer (`compare`, `membership`, `ordering`, `presence`) or joins others
(`all`, `any`, `not`). What follows from it is one of `show`, `hide`, `require` and `optional`. There
is no text to be evaluated. Forms are drawn up by the people of a practice and kept with its data. If a
definition could carry an expression, to add a question would be to install a program. As it is, the
worst a definition can do is describe a form that nobody wants to fill in. It is also why a condition
can be drawn in an editor, compared with an earlier one, and said in FHIR.

These always hold, and each has a test:

1. **The order of the fields makes no difference.** A field is looked at when everything that its
   conditions read is settled. It may read one that comes after it on the page.
2. **What is not on the page counts as unanswered**, and so does an answer that is blank. Otherwise
   closing one branch of a form would leave the questions below it open, because of an answer nobody
   can see any more.
3. **What is not on the page is not required.** Nobody is held up by a question they cannot see.
4. **A circle is refused when the form is published.** "A is shown when B is answered, and B when A
   is" has no right answer. Afterwards there is a list to go through once and nothing that could hang
   while a patient waits.
5. **A repetition knows nothing about the others.** A field in a group reads the answers of its own
   repetition and of fields outside every group. If one line of a list of medicines could look at
   another, their order would mean something.

Of several rules that require a field or make it optional, the last one that holds decides. Every rule
that shows it has to hold, and one that hides it is enough.

Two moments are compared as moments, because the same one is written differently in summer and in
winter. Any other text goes by the alphabet, which for days is the calendar.

## Answers that nobody can see are kept

Somebody ticks "currently pregnant", answers three questions, unticks it by mistake and ticks it
again: the three answers are still there. So a document can hold answers that are not on the page, and
the two places where that would do harm pass over them. `check` never refuses a document because of
one, and `promote` never puts one in the index.

## The answers are one document

```json
{
  "preferred_name": "Testina Patientsson",
  "weight": 71.5,
  "symptoms": ["cough", "fever"],
  "med_name": ["Cardiozine", "Painaway"],
  "med_dose": [500, null]
}
```

There is one entry for each field that takes an answer, under its key. A field in a group has a list
with one entry for each repetition, and an entry left empty is `null`. A list of objects, one for each
medicine, would look more natural. This way the number of a repetition is the place in the list, so an
indexed value can be followed back to where it came from without a search. A group has as many
repetitions as the longest list in it, which is counted and not kept, so it cannot disagree with the
answers.

## The index is not the record

A form with ninety questions is one row with one document, and reading it is one look by its key. The
other design is one row for every answer. It needs no document, and every question about a chart
becomes a join of the table with itself.

An author marks the fields that are worth finding or drawing over time, and only the answers to those
belong in a table of their own as well, each with its value in a column of its type. That table is
an index: it can be thrown away and made again from the documents at any time. A blank answer has no
row, so "not answered" is never found as an empty value. Finishing a form does not write to it yet, so
the answers are in their document and nowhere else.

`promote` is the only way into that index, because it is the only place that knows what is on the
page. It says which answers and what they are. Whose they are, and when they were given, belongs to
whoever writes the row.

## What is refused, and how it is said

Both lists are complete, because somebody correcting a form deserves to see all of it at once. Each
entry has the key of its field and a `code`. The code is what a program goes by. The sentence is for a
log: what a page says is a translation chosen by the code.

Before that a definition has to be read, and there the first mistake is the only one that is said: a
kind of field nobody has heard of, a label that is missing, a length of two and a half. A member that
can be left out may be `null`, and a whole number may be written as `10.0`.

A definition:

| Code                         | What is wrong                                                                 |
| ---------------------------- | ----------------------------------------------------------------------------- |
| `invalidFieldKey`            | The key could not be a name in the answers, in FHIR and in the index as it is |
| `duplicateFieldKey`          | Another field has it, in a group or outside                                   |
| `nestedRepeatingGroup`       | A group is in a group, so the number of a repetition would have to be a path  |
| `emptyRepeatingGroup`        | A group has nothing in it                                                     |
| `emptyOptionList`            | There is nothing to choose from                                               |
| `duplicateOptionValue`       | Two choices are kept as the same value                                        |
| `invalidScaleRange`          | The lowest place of a scale is not below its highest                          |
| `missingCodeSystem`          | A coded field does not say from which system its codes are                    |
| `unpromotableField`          | The field is to be indexed, and no column would fit its answers               |
| `unknownConditionField`      | A condition reads a field that is not there                                   |
| `conditionTargetHasNoAnswer` | It reads a heading, a text or a group                                         |
| `crossRepeatReference`       | It reads a field of a group that it is not in itself                          |
| `emptyConditionGroup`        | It wants all of nothing, or one of nothing                                    |
| `conditionCycle`             | Whether a field is shown depends on itself. The error has the whole way round |

Answers, each with the number of its repetition if the field is in a group:

| Code                    | What is wrong                                                                  |
| ----------------------- | ------------------------------------------------------------------------------ |
| `schemaViolation`       | It is not of the kind the field asks for, or outside what the field allows     |
| `unknownField`          | The form has no such field, so the answers were given to another version of it |
| `requiredMissing`       | There is none, and the field needs one                                         |
| `repeatCountOutOfRange` | A group was filled in too often or not often enough                            |

Nothing, an empty text and an empty list are all no answer. Somebody who opens a list of choices and
closes it again has not answered a required question.

## Testing

The names, codes and conditions are what other programs and years of kept answers go by, so the tests
hold the JSON and not only the types.

```bash
cargo test -p openrunic-forms-engine
```
