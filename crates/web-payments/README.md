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

**What two statements ask for is owed once.** A newer statement can ask again for a visit that is not paid yet. Each row
says what its statement asks for. The balance of somebody and the sums by age have the visit once, with the older
statement, and without what was paid since. So they can come to less than the rows, and the page says why. A run of
reminders adds up what its letters say, because it can have the newer one alone.

**A payment brings its statement along.** The API keeps the balance of a statement as the patient was told. Asked with
`settles`, it brings that balance up to date in the same step as the payment, so there is never one without the other. This
app does not work the balance out itself: a visit at a site that the reader has no access to is not on its lines, and a
balance from another program has no visits at all. What came in after the statement is open on its lines and not in its
balance, so the two can differ, and the page of a statement says so.

**What a statement asks for is paid before anything else.** The page divides a payment over the visits, and on each
of them that part comes first, the older visit before the newer one. Then comes what has come in since or what
somebody was let off, and the page says how much of a visit that is. Within a visit the money goes to one part after
the other, in the order in which the API lists them. So whoever pays what the statement says has settled it.

**The form knows what it was filled in for.** Two hidden fields say whose visits were on the page and what was open on
them when somebody began. When anything of that has changed nothing is recorded, also when all of it still comes to as
much, and the page comes back with what is open now. Whoever presses once more has seen it. Two people can press at the
same moment, when neither payment is there yet. So the payment says as well what was open on each statement
(`stillOpen`), and the API compares that while it records it.

**The button says which payment it takes.** Its value is the identifier that the payment gets. So whoever presses twice, or
once more because no answer came, records one payment and is led to its receipt. Taking one back is done once in the same
way: when the receipt already says so for the same reason, that is the answer.

**A payment is taken by its button and by nothing else.** The button is disabled until every cent is for a visit,
and "Allocate oldest first" is a button of the same form, so that holds without the program in the browser too. Enter
in a field presses the first button of its form, so the first one is hidden and only looks over what is there.

**A receipt opens over what is typed.** With nothing typed the way to a receipt is an address. Once there is something,
it is a button of the form. The program in the browser takes what comes back for this form as the server's own word, so a
link to another page of it would empty every field.

**How somebody pays stays for the next payment.** Whoever counts the cash of a morning says once that it is cash. So the
address says how the next payment is paid, beside who is paying. It says neither a name nor an amount, and the number of a
check goes with the payment that it belongs to.

**A payment through a payment service has a receipt like any other.** Whoever paid that way comes to the desk with a
question about it as well. So "Recent" has the newest of both kinds, and one that has not come yet or has failed says so.
"Taken today" has only what was taken at the desk, because somebody counts the drawer against it.

**Two currencies are two amounts.** Nobody here knows what one of them is worth in another, so every sum has one amount for
each: `sums` in `openrunic_app_core::format`.

**A comma is not an amount.** `1,50` is one and a half to some people and a hundred and fifty to others. `cents` in
`crates/web-claims` refuses what can mean two things.

**The number of a receipt is the end of the payment's identifier.** It is always the same, and nobody has to hand
numbers out. A payment that came along with a number keeps it, because the patient has it on paper. The
`reference` of a new payment is the number of the check.

**The lines of a receipt come to what was applied.** A payment for one service can take something back for another, and what it
took back has a line of its own. When the payment is voided or refunded, the API writes an opposite of each part. Those are not
what it paid, so the receipt leaves them out.

**A reason is added to the note.** The page sends only why a payment is voided or refunded. The API puts that behind what
the payment says already, and nothing of it is lost.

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

**Whoever presses a button is told when nothing became of it.** Something that is needed for it may not have come, such
as the list of what is due. Then nothing is sent or recorded, and the page says so and has everything that was typed and
ticked, also when it could read all of it itself a moment later.

**A search posts its words.** They are most often the name of a patient. Once there are words or ticks, every way on
is a form, and there is no link that would lose the words. The ticks go along too, except with a chip and with the command
for the oldest balances: one bucket would hide some of them.

**Only what somebody sees is in a run.** A search or another page of the list can hide what is ticked. It stays ticked and is
there again afterwards, but until then it does not count.

**"Preview statement run" can always be pressed.** Without the program in the browser a tick cannot enable a button. With
nothing ticked the page says that nothing is selected.

**An address never changes anything.** `?step=ask-hold` opens a question. What records something only counts in a form.

**What the API cannot do is not offered:** a card on file, a payment plan, a link to pay by phone, and receipts or
statements by email. It has no table for any of them.
