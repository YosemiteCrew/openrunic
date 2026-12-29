# `openrunic-web-worklists`

The screens of what waits for somebody: the results to review, and the inbox. How a page is made is in the
README of `crates/app-core`.

| Address    | Module    |                                                                           |
| ---------- | --------- | ------------------------------------------------------------------------- |
| `/results` | `results` | the queue, the report that is open, signing one or several                |
|            | `queue`   | what is in the queue, in which order, and what of it is not on the page   |
|            | `reading` | a report with its values, and when it can be signed                       |
| `/inbox`   | `inbox`   | everything that waits, answering, cosigning, approving, taking an item on |
|            | `stream`  | the five kinds of work, and by when an item was promised                  |
|            | `written` | the words behind an item: a conversation, or a form that was sent in      |

Every question has an address of its own, `?report=…&ask=sign`, and what is asked there is posted to that same
address. The pages work without the program in the browser.

## What somebody would otherwise undo

**A critical result is on the page however many there are.** Every other list ends after a hundred rows. The queue
reads every task and not a page of them, because the API does not know which of the reports behind them is critical.
For the list of everybody it reads all reports that nobody has signed, and not only those that came as critical.

**Whatever is not on the page is counted there.** A task about a report that is gone, or in a chart that is
closed, is a number below the queue. When the API keeps back a whole list because of one closed chart, each
report is asked for by itself, so that one closed chart does not hide the results of the others. When all of them
are in closed charts the queue is empty and has the number, and does not say that the role may not see results.
The tasks that are in closed charts themselves are left out by the API, which says how many they are, and so are the
reports for the list of everybody. The page says it as well, with who can open such a chart, and for everybody also how
many of those reports nobody has signed. They count among what waits. As long as there is one in a closed chart it does
not say that all results are reviewed.

**A question without a name is never asked.** The API answers it with the work of everybody. Somebody who may
sign in and does not work here has an empty queue.

**How far from normal a report is does not only depend on its own flag.** A report that came without one is
normal as far as the API knows. Its worst value counts as well, and what is out of range is not among those that
are signed together.

**What is only a text is read before it is signed.** A letter or the report of an X-ray has no values, so nothing in
it is in range or out of it, and only somebody who has read it knows what it says. It is never among those that are
signed together. Neither is a report with a value that nobody has judged, such as the words of a culture, a number
without limits, or ">500" where up to 600 is normal: the row says how many of those there are, and not that all is in
range. The laboratory judges one with its flag or its code, and then it counts like every other.

**What is not final says so, and is signed by itself.** A report that is preliminary, partial, cancelled or entered
in error has that word in its row and above its values, and a value has its own. One that was cancelled or entered in
error is neither in range nor out of it. None of them is among those that are signed together, and neither is a final
report with a gap in it, such as a value that could not be measured because the tube had clotted.

**A signature stays when the report changes later.** The API leaves it and asks nobody to look again. Beside who
signed stands when the report was changed last, so that whoever opens it sees that the signature is the older one. That
is so for a correction and for the rest of a report that was signed when it was preliminary. When a task asks somebody
to look again, "Mark done" beside the signature ends it, because nobody can sign a second time. What each task asks for
stands above the button, because it can be more than another look. The button ends the tasks that were on the page, and
none when the report has changed since. One that comes later asks for something that nobody has seen yet, and stays open.

**An empty queue does not say that everything was looked at.** "Mine" and "Team" hold what a task asks for, and nobody
has to make a task when a result comes. So they say where the others are, and only "Everyone" says that all results
are reviewed.

**A text beside a number stays.** A device that measures no further than 8 says ">8.0", and 8 alone would be a value that
nobody has. When it says so with the code `>` alone, ">8" stands beside it. It is so in the queue, in the values and in
those from before.

**Nobody signs what they could not read.** Without all of the values on the page there is nothing to press. The
question carries when the report was changed last, and when it has changed since, nothing is signed. Signing
several reads each of them again and leaves out what has changed since the question, also when it is still in range. The
signature carries that moment too, as `unchangedSince`, because a report can change between the last look at it and the signature.

**A note goes below what the laboratory wrote.** The API keeps a note where the report has its text, and in its
place. The page sends both, with "Note for the record:" between them, so that nobody takes the note for the words of
the laboratory. It is in the record, so it is in English whatever language the page is in.

**After an answer that did not come nobody knows.** The report is read again, and after a refusal as well. The page
says that somebody has signed it, that it has changed, or that it is not known. The note is still there each time, and
also when the session of whoever wrote it had ended.

**The inbox leads to a result and does not finish it.** Its values are on the other screen. What the office
does, such as faxes and authorisations, is counted and not listed, because nobody can finish it here.

**The card beside the inbox counts every stream, also while one of them is picked.** "Nothing is overdue" beside the
messages would be read as so for the whole inbox while a refill is overdue. How many items a stream has stands on its
button. Only the list is about the one stream. When it is too long for the page, the line that says so names the stream
whose items it counts.

**An item is looked at again before anything is done with it.** A page can be an hour old. What is closed by then is not
done a second time, and what a colleague has taken stays theirs. Taking an item and giving it back carry when it was
read, so that of two people who take it at the same moment one has it and the other is told.

**What an item is about has to belong to the patient whom it names.** The page has the name from the item, and whoever
reads, answers or cosigns goes by that. So when the conversation, the form or the note is about somebody else, nothing
of it is shown, sent or signed, and the page says why.

**Nobody closes what they have not read.** An item about a conversation opens with everything that was said in it, and
one about a form with the questions and their answers. It is answered or closed there and not in the list. When the
words do not come, nothing is sent or closed.

**An answer says who reads it.** The staff talk about a patient among themselves as well, and a program can make an item
about such a conversation. Then the dialog says that the patient does not get the reply.

**A patient can write while somebody answers them.** What is sent carries the moment in which the conversation was
changed last when it was read. When somebody has written in it since, nothing is sent and the item stays open, and the
page has the new words and what was typed. The API is told the same moment, as `unchangedSince`, because a message can
come between the last look and the answer. It is so for closing the item without an answer too. There the API is told
when the item was changed last, because every message changes that as well. And nothing is closed while there is
something in the box.

**A form is read as it was filled in.** The answers stand with their questions in the words of the form, and a question
that somebody has passed over says so. One that another answer has taken off the page is not there. What answers no
question stands at the end under the name it has in the record, and so does everything when nobody can make a form of
the definition.

**One closed chart does not hide the inbox.** What a patient sends in is for whoever is there, and nobody looks after
everybody. The API leaves out what is in closed charts, and the page says how many items that is and who can open such a
chart. As long as there is one it does not say that nothing waits.

**A reply that was sent is never offered again.** Sending it and closing its item are one request, so either both
have happened or neither has. When that request does not go through, the item is read once more. Whoever has closed it
themselves reads that their reply was sent, and everybody else that a colleague was faster. A note is cosigned first
and its item closed after that. When only closing the item has failed, the page says that the note is cosigned, and the
row offers to close the item and nothing else.

**The list in the inbox is always sent to the same address.** To the browser a form with another address is another
form, and whoever works without a mouse would lose their place after every item. What was taken a moment ago is only
in the address of the small form behind "Undo", and in those of the dialogs, which open for nothing that is not in the
list.

**Approving a refill writes down the decision.** No prescription changes and no pharmacy hears of it, and the
message says that.
