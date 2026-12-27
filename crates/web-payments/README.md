# `openrunic-web-payments`

The screens for what patients owe: taking a payment, and sending statements. The other billing pages, and the look that
all of them share, are in `crates/web-claims`. How a page is made is in the README of `crates/app-core`.

| Address                                  | Module                 |                                                             |
| ---------------------------------------- | ---------------------- | ----------------------------------------------------------- |
| `/billing/payments`                      | `desk`                 | the form, the total of the day, and the last receipts       |
| `/billing/payments?receipt=`             | `receipt`              | one receipt                                                 |
| `/billing/payments/{id}/void`, `/refund` | `receipt`              | taking a payment back                                       |
| `/billing/statements`                    | `statements`           | the balances by age, a search, and what is ticked           |
| `/billing/statements?statement=`         | `statement`            | one statement: sending it, putting it on hold, giving it up |
|                                          | `run`                  | the next statement for everybody who is ticked              |
|                                          | `accounts` and `money` | who owes what for which visit, and the amounts people type  |

## What somebody would otherwise undo

**An account is a patient.** Somebody can have several open statements. The payments page adds them up, because
whoever stands at the desk pays what they owe and not one sheet of paper. The list of statements has a row for
each, because each is sent, put on hold and given up by itself.

**A payment brings its statement along.** The API keeps the balance of a statement as it was written down. Asked with
`settles`, it moves that balance in the same step as the payment, so there is never one without the other. It moves it by
what has changed on the visits and never sets it to what they come to: a visit at a site that the reader has no access to
is not in that sum, and a balance from another program has no visits at all.

**The form knows what it was filled in for.** Two hidden fields say whose visits were on the page and how much was
open on them when somebody began. When that has changed nothing is recorded, and the page comes back with what is open
now. Whoever presses once more has seen it.

**The button says which payment it takes.** Its value is the identifier that the payment gets. So whoever presses twice, or
once more because no answer came, records one payment and is led to its receipt. Taking one back is done once in the same
way: when the receipt already says so for the same reason, that is the answer.

**A payment is taken by its button and by nothing else.** The button is disabled until every cent is for a visit,
and "Allocate oldest first" is a button of the same form, so that holds without the program in the browser too. Enter
in a field presses the first button of its form, so the first one is hidden and only looks over what is there.

**A receipt opens over what is typed.** With nothing typed the way to a receipt is an address. Once there is something,
it is a button of the form. The program in the browser takes what comes back for this form as the server's own word, so a
link to another page of it would empty every field.

**A comma is not an amount.** `1,50` is one and a half to some people and a hundred and fifty to others. `cents` in
`crates/web-claims` refuses what can mean two things.

**The number of a receipt is the end of the payment's identifier.** It is always the same, and nobody has to hand
numbers out. A payment that came along with a number keeps it, because the patient has it on paper. The
`reference` of a new payment is the number of the check.

**A reason is added to the note.** The API has one note for a payment, and replaces it when the payment is voided
or refunded.

**What was recorded closes what lies open.** Nobody can reach the page behind a dialog, and the message about what was just
done is there. Only a payment that was just taken opens its receipt, because that says all of it.

**Paper is for the patient.** Whoever prints while a receipt or a statement is open gets that and nothing else. What is
for the office, such as the note about a payment or why a balance is on hold, has the class `or-office` and is not
printed.

**Nothing here says that a letter was sent.** The API records that a statement went out, and how: it is in the patient
portal, or somebody prints it. The page says which of the two it is.

**The API decides what is due.** A page offers what its worklist says. Otherwise the button is disabled, and the line
beside it says until when.

**Nobody decides about something else than they saw.** A question carries when its statement was changed last. When somebody
else has changed it since, nothing is recorded: the question comes back with what was typed and with what the statement says
now, such as the hold that somebody has just put on it.

**The first notice is the statement itself.** The API has a second route that sends a statement and does not count it as a
notice. After that the first notice is due at once, so whoever presses twice would have a patient chased twice on one
day. No page uses it.

**A run asks what became of it.** Every statement is sent by itself. When one of them fails the list is read once
more, because an answer that got lost does not say whether the statement went out. What did not go out stays ticked.

**A search posts its words.** They are most often the name of a patient. Once there are words or ticks, every way on
takes them along in a form, and there is no link that would lose them.

**Only what somebody sees is in a run.** A search or another page of the list can hide what is ticked. It stays ticked and is
there again afterwards, but until then it does not count.

**"Preview statement run" can always be pressed.** Without the program in the browser a tick cannot enable a button. With
nothing ticked the page says that nothing is selected.

**An address never changes anything.** `?step=ask-hold` opens a question. What records something only counts in a form.

**What the API cannot do is not offered:** a card on file, a payment plan, a link to pay by phone, and receipts or
statements by email. It has no table for any of them.
