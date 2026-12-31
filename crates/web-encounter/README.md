# `openrunic-web-encounter`

The note of a visit, and the orders. How a page is made is in the README of `crates/app-core`, and the area to copy
from is `crates/web-front-desk`.

| Address                                   | Module          |                                                        |
| ----------------------------------------- | --------------- | ------------------------------------------------------ |
| `/encounters/{note}`                      | `note`, `draft` | writing a note, saving it, signing it                  |
| `/encounters/{note}/addenda`              | `signed`        | what is added to a signed note                         |
| `/encounters/{note}/cosign`               | `signed`        | the second signature                                   |
| `/orders?status=…`                        | `orders`        | every order of the practice, and how far it has got    |
| `/orders/{order}/transmit`, `/cancel`     | `orders`        | the questions before an order goes out or is cancelled |
| `/orders/new?patient=…`, `&order={order}` | `composer`      | writing orders for a patient, signing a pended one     |

`draft` decides whether a text may take the place of what is in the note. `around` reads what stands around the text,
`commands` has the sentences behind the slash, and `catalogue` has what can be ordered.

The number in `/encounters/` is that of the note, although the address has the name of the visit. Links from
the chart and from printed notes have it that way.

## A note is never lost

**It is one form, and it saves itself.** While somebody types, the program in the browser sends all of it
(`PostForm::saves`), and what arrives is kept as a draft. Without the program the button does the same. Every answer
has everything in it that was typed, also when the API refused it, did not answer, or does not even know the note.

**Every window has a number, and a draft says which window has written it.** That is a block named `draft` with no
text, which goes when the note is signed. What a window wrote may be replaced by what it writes next. Anything else
that is in the note stays until somebody has seen it: the page comes back with both texts, and "Save my text instead"
counts only for the version that stood on the page. Without the number a window would take its own last draft for
somebody else's work, and with the time of the last change alone two requests on their way would look like two people.

**The API is asked to refuse a change to anything but the version that was read** (`unchangedSince`), for saving and
for signing. Between looking and writing somebody else can always be faster.

**A late request loses.** The mark has the moment at which a draft was sent, so an older text that took longer
does not take the place of a newer one from the same window.

**What this page does not know goes along as it was.** The API replaces all blocks of a note at once. A block that
something else has written stays in the note, stands on the page, and is signed with the rest, so whoever signs has
seen it.

**When the session has ended, the text is on the page that says so** (`PostForm::kept`), hidden, ready to be sent
again after signing in.

**There is always a way out.** The program in the browser lets nobody leave before the text has arrived. Some of it
never will, because a note that was entered in error takes nothing more. So wherever something is unsaved, the page
has a link that gives the text up and opens the saved note.

## A signed note is never changed

**There is no field with its text.** Whoever was still typing when somebody else signed gets what they typed as an
addendum, to sign or to discard. The API refuses every change as well.

**Whoever signs is asked with their own name.** The question carries who it was about. When somebody else has signed
in at that computer since, or when nobody could say who was there, it is asked again.

**The attestation is the same in every language,** and so are the sentences behind the slash: they go into the
record, and whoever signs has to have read what the record will say.

**An answer that got lost is not a failure.** When the note turns out to be signed by whoever just pressed the
button, or the same author has added the same words since this addendum was begun, it is done. The record must not say
it twice. The same words on another day are another addendum: "Called, no answer." can be true twice. When the page
could not show what had been added before, nobody but the author knows which of the two it is, and it asks.

**The fingerprint proves nothing,** and is called what it is. Notes that were printed carry it, so how it is worked
out stays as it is.

## Orders

**Nobody is chosen until somebody does it.** An order for whoever comes first in the alphabet is an order for the
wrong patient. The patient is in the address and not in the form with the list, so a list can never be sent for
somebody else than the one it was written for. Another patient means another list. A patient whose name did not come
stays chosen and is called "Name not available", because a browser would show the first name of the list instead.

**The whole list is in the form,** and nothing is recorded before it is pended or signed. Every order has a number
from the moment it is on the list, and that becomes the number of its requisition. Before anything is recorded the
ledger is read, so a list that is sent twice is ordered once, and an order that was only recorded the first time is
signed the second time. What went through leaves the list, and the rest stays.

**Warnings are only about what is in the ledger,** and never about what this list has put there itself. The same order
that is still open stops a signature until somebody says why it is needed again, and the reason goes into the order.
No reason is chosen for anybody. Whoever wants the same thing twice can put it on the list twice, and the catalogue
says that it is there already.

**Nobody signs what they have not seen.** When a colleague has changed an order since it was opened, the page shows
what it says now and waits for another press. One that a colleague has signed or cancelled leaves the list, and the
page says so, because what stood there is not what was recorded. When it was signed just as it stood there, only the
answer to the first press got lost, and it goes on. What a colleague changes in the moment between that look and the
signature is not noticed.

**What is noted about an order stays in it.** The page shows it, and the reason why it is needed again goes below.
Nobody is asked why an order is cancelled, so the list of orders shows the diagnoses of a cancelled one like those of
any other, and its note under its own name.

**Nothing is signed on half of the facts.** When the ledger does not answer nobody can say whether it was ordered
before, and when the record of the patient does not come nobody can see for whom it is. The page says which of the two
is missing, and the list stays.

**Signing is one step for whoever signs and three for the API:** record, sign, transmit. An order can stay behind
after the second. The list has a button for that, and says after a day that nobody has confirmed an order that went
out.

**One closed chart does not hide the orders of the others.** The list is about the whole practice, and nobody looks
after everybody. It has the orders in the charts that whoever is signed in may open, and below them how many are in
closed ones and who can open those. When all of them are, it does not say that there are none.

**The catalogue is a fixed list of sixteen in the code,** the same for every practice, with what is true everywhere:
the name, the kind, the specimen and the problems that an order is likely for. Its codes are from a list of our own,
`openrunic_fhir::system::ORDER_CATALOGUE`. A practice that wants its own needs a table for it, and until there is one
nothing else can be ordered here. What somebody types has to stand in the name, the code, the kind or the other words
of an order as it is, because Enter puts the first one on the list. The program in the browser and this server compare
it with the same function, `openrunic_client::options::closeness`.

**Who carries out an order is typed by whoever writes it,** and may be left out. If the catalogue named somebody, that
name would stand in the record of a patient as if the blood had been sent there. What was typed for one order is taken
over for the next one of the same kind on the list. On an order that is recorded already it can be changed and not
emptied, because the API leaves alone what nobody mentions, and the page says so.

## Tests

`cargo test -p openrunic-web-encounter` needs the database of `crates/database`. Every test has a copy of the demo
practice of its own, with the API itself behind the pages. What only the program in the browser does, such as the
list behind a slash and saving before somebody leaves, is tested in `crates/client-files`.
