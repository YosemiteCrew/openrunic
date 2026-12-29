# `openrunic-assistant-panel`

What the assistant of the staff app and the one of the patient portal share: what may be shown of an answer, how it
arrives, and the voice. The words, the classes and what a turn looks like belong to each app, because a patient and a
clinician do not read the same page.

- `Turn` is one question and what came back. `hear` adds an event of the API, and `Turn::settle` decides at the end what
  is shown. `Reader` says who reads it: ADR-0005 is about the staff, and ADR-0006 about patients.
- `Conversation` asks the API and shows the answer while it is written. An app gives it two functions: one that draws a
  turn, and one that says in a sentence how it is with it.
- `Dictation` and `ReadAloud` are the two controls for the voice, and `pass` is the page that opens the way to a service.
- `configured` says whether a practice has an assistant, or that the API has not said so in time.

## How an app uses it

```rust
const CONVERSATION: Conversation = Conversation {
    reader: Reader::Patient,
    list: "portal-assistant__turns",
    item: "portal-assistant__turn",
    draw,
    announce,
};

async fn ask(change: Change<Question>) -> Answer<Reply> {
    let next = change.values.turn.saturating_add(1);
    CONVERSATION.answer(&change, |turn| page(&change, turn, next)).await
}
```

The page has `CONVERSATION.status`, `CONVERSATION.transcript` and a form with `stream: true`, whose id is `COMPOSER` and
whose fields are those of `Question`. A question that the assistant is not to answer is `Turn::redirected`, and `at_once`
shows it.

The stylesheet of the app has two rules for it. The list of turns is hidden while it is `:empty`, so that nobody hears of
a list without an entry. And `[data-answer]` has `display: contents`, because it is around the paragraphs of a complete
answer and must not change how they stand.

## What somebody would otherwise undo

**An answer without its records is not shown.** Not even in part, and not with a warning. The words would read the same
as an answer that somebody can check. The page says that there was one and why it is not there. The staff can read along
while it is being written. A patient reads the first word when the records have come, which is when all of it is there,
because what somebody has read cannot be taken back.

**An answer that is stopped ends with a whole sentence.** Half of one can say the opposite of what it would have said. If
no sentence is complete, nothing is left.

**A patient sees nothing of a turn that failed.** The staff sees the words that have their records, because they can
judge them. For a patient the records go as well: under no words they would look like those of an answer.

**A change that is proposed to a patient is a failure.** Only a practice changes a record.

**A question that comes too early is asked again.** Somebody has one turn at a time at the API. One that they have stopped
goes on there until the model has said what it was saying, and until then the next question is refused, although the
page has just let them ask it. So it is asked again, for not quite a minute and less often every time, because every
refusal is an entry in the audit trail. Meanwhile it is on the page and can be stopped. The refusal has the same code as
every other limit and is only known by its sentence. A test asks the API itself for that.

**Words are added, and everything else is drawn again.** Most of what arrives makes the last paragraph longer. Drawing the
whole turn for every word would take the selection away from whoever is copying a sentence.

**The browser always has the end.** It knows from the first piece on what the turn has to look like if somebody stops it or
the connection breaks, because this server is not asked again then. Those pieces are only sent when they are different
from the last ones. Until the records have arrived they do not change, however long the answer gets.

**One sentence is read out when an answer begins and one when it ends.** A screen reader that reads the conversation while
it grows would begin again with every word.

**Only an answer that stands by itself is read aloud.** With a failure, a draft or something left to a person beside it, the
voice would sound more certain than the page looks. `data-answer` is only on a turn that is over.

**The microphone never sends.** What was heard stands in the field, and whoever has spoken presses the button. The service
is told the language, and not whose record is open.
