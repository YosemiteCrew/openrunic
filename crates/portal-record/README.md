# `openrunic-portal-record`

What a patient reads about themselves and what they are asked: their health record, the forms that they fill in, and the
workspace for an expert from outside of the practice. The frame around these pages is in `crates/portal`. How a page is
made is in the README of `crates/app-core`.

| Address               | Module          |                                                                   |
| --------------------- | --------------- | ----------------------------------------------------------------- |
| `/health-record`      | `health_record` | results, conditions, medicines, allergies, vaccinations and files |
| `/health-record?ask=` | `health_record` | what to do about a result, for each of those that are named       |
| `/forms`              | `forms`         | every form, and which of them somebody can go on with             |
| `/forms/{id}`         | `questionnaire` | one form with its questions, or that the practice has it          |
| `/forms/{id}/check`   | `questionnaire` | looks over the answers while somebody gives them                  |
| `/expert`             | `expert`        | the workspace for an expert                                       |

## What somebody would otherwise undo

**A value never stands alone.** It has its unit, what is usual, whether it is within that in words, and a way to ask
about it. A strength without a unit, or a unit without a strength, is no dose, so neither is shown.

**Every digit is shown.** A strength of 0.0625 mg is not one of 0.063 mg, so these pages use `exact_number` and never
`number`. Half of a number on the next line is another number too, so it is in an element of its own that does not break.
The unit beside it may: it is as long as somebody has typed it.

**How to take a medicine is only said while it is to be taken.** Somebody who has stopped it, or whose course is over, would
otherwise read what to take each morning. The page says since when it is over, unless the last day that was planned is still
to come. What the practice has not said is a question for them, and so is a medicine that it has prescribed again after it
was over.

**What nobody has written down is left out, and a part with nothing in it says so.** A guess about a diagnosis is worse
than the word alone, and a part that is missing looks as if it had not come.

**What to do about a result has an address.** The button is in a form that asks and changes nothing, so it works without
the program in the browser, and whoever goes back finds the page as it was. Several can be open at once, because people
compare their results.

**The API says which forms somebody can go on with.** That is a form for the portal that was begun, and that asks for
words, for yes or no, and for one of several. There is no control here for anything else, and a page that left a question
out would look complete.

**The form says what is a question and what is an answer.** `crates/forms-engine` reads it, as it does where the form is
drawn up. The page only draws what comes out: which questions belong to these answers, and what is wrong with one.

**Saving never insists on an answer.** Half a form is of more use to a clinician than one that somebody has given up on.
A question that the practice has marked as needed says so, and only sending the form asks for it. Enter saves and does not
send.

**What is kept does not depend on the language.** Yes is `true`, and a choice is the value that the practice has given
it. If the words were kept, the same question would have two answers.

**An answer stays when its question goes.** Whoever changes "yes" to "no" and back finds what they had written, whether it
was saved or not. What nobody has saved yet waits in a hidden field.

**Nobody sends what they have not seen.** An answer can lead to another question, and somebody who is fast, or who has no
program in the browser, sends the form before it is on the page. An answer can also have been saved on another device
since the page came. The form comes back with that question then, also when it needs no answer, because nobody can go on
with a form that was sent. `unseen` has the questions at which the page says so, until they are answered or the next
press.

**Nothing is written over that nobody has seen.** The page has in `was` what was saved for each of its questions when it
was drawn. What somebody has not changed is not sent back, so it stays as it was saved since, on another device or by the
practice. Where they have changed it and something else was saved since, the question says what that is, and the next
press keeps what is on the page. `told` goes on saying so until that press: the browser has a form looked over whenever
somebody types or leaves a field, and nobody has decided anything by that. So it is looked over with the answers from
which the page was drawn, and nothing changes under anybody's eyes. Where both are the same, nobody is asked.

**What came too late is given back.** When the form was sent from somewhere else in the meantime, the page lists the
answers that did not go along, and leads to the messages. It never says of them that they were sent. When the API refuses
something, the page looks for that first: of two presses at once the second is refused, and the form was sent all the same.

**A page has the answers until the API does.** When not even the questions came, it keeps all of them and can send them
once more. It cannot show them, because what a choice is called comes with the question, and it says that. Only somebody
who may not see the form any more loses what they have typed.

**The tab does not say which form it is.** Its name can say what somebody has, and it stays behind in the history of a
computer that others use too. It is not the name of the list either, so that whoever does not see the page hears that they
have come to another one.

**A refusal is said in the words of the portal.** What the API says about it is for the staff. It is certain then that
nothing was saved, or that the form was not sent. Where nobody has answered it is not, so that has other words.

**Nobody begins a form here.** A form is in the list once it was begun. Nothing says that a patient is to fill in another
one, or until when one is needed, so every form says "No due date recorded".

**Nothing stands behind the workspace for an expert.** The API has no table and no route for it. Every part keeps its place
and says that there is nothing in it, and what would change one of its rows, such as signing an agreement, is not
offered. The field for a deliverable is a real form that needs an entry. Its answer is true: nothing was sent, and what
was typed is still there.
