# `openrunic-web-assistant`

The assistant of the staff app: somebody asks about the record in front of them, and every answer shows what it was
drawn from. ADR-0005 says what it may do. What may be shown of an answer, how it arrives, the microphone and the voice
are in `crates/assistant-panel`, which the patient portal uses as well. How a page is made is in the README of
`crates/app-core`.

| Address                | What answers                                                                |
| ---------------------- | --------------------------------------------------------------------------- |
| `/assistant`           | the assistant as a page, and where a question goes. `?chart=` names a chart |
| `/assistant/open`      | the panel beside a page. Without the program in the browser it is the page  |
| `/assistant/close`     | the same place without it                                                   |
| `/assistant/dictation` | the way to the service that writes down what somebody says, for the program |

`panel` draws the button, the panel and the page, and `turn` one question with its answer. The frame of `crates/web`
takes all of it in with `beside`.

## What somebody would otherwise undo

**A practice without an assistant sees nothing of it.** Every page asks the API whether there is one. Anything but an
answer that can be read counts as no: the page is drawn without a button that is grey, a gap or a word about it, and it
does not fail.

**The panel has no address.** Everything else in this app has one. The panel is beside every page, so it would have to
be a part of every address, and a link that somebody passes on would open it for them. The program in the browser
fetches it in pieces and puts it beside the page. Without the program the same button leads to `/assistant`.

**A conversation ends with its screen.** `beside` gets a name for what is open, and puts it into the `id` of the
element that keeps the panel. The program keeps it on the next page that has an element with the same `id`. So the panel
stays while somebody goes through the tabs of a chart, an answer that is being written goes on there, and both are gone
in the next chart. What was asked about one patient must not stand beside another one. A list is one screen, whichever
of its rows is open: its address has the row behind the question mark, and the API is told of no chart there.

**The server does not remember a conversation.** What was said is only on the screen. The number of the next question
stands in the conversation and is kept together with it. A page that is loaded again starts a new one, and so does
every question without the program.

**Closing the panel ends the voice and loses nothing.** What is left of it is hidden. It has the conversation and the
form with whatever somebody has begun to ask, about the same chart, because the program keeps what is typed only as long
as the form is the same. It has no microphone and no voice, because neither may go on without the words beside it.

**The panel is as high as the window.** Beside a chart that is longer than that, the field would otherwise stand at the
end of the page and the answer at its beginning. It is scrolled from its end, with `column-reverse`, so that the newest
words stay in view without a program that scrolls. For that everything in it is in one element.

**The chart comes from the address.** The API is told which chart is open. Only an address with a patient in it says so.
A visit has a patient too, but its address does not name them, and nobody guesses where an answer may look. The panel
says that questions are about that chart and not that answers are limited to it: a tool that looks for a patient finds
everybody whom the person may see.

**Every question only asks to read.** A change that the assistant proposes all the same is shown as a draft, and there is
nothing to press on it. ADR-0005 wants the records read again before a person approves a change, and no page does that
yet. The API has the addresses for it.

**The records stand below the words.** They are what somebody checks the answer against, and nobody opens a remark at the
side. Only what has a page under its own number is a link: patients, notes and claims. Everything else is named with its
number, because a link that leads to a list says that it is there and does not show it. A visit is one of them: it is
read on the page of its note.

**A failure is said in our words.** The code of the API decides which ones. Its own sentence is shown for a code that
nobody has written about here, and for `AGENT_TURN_LIMIT`, which stands for half a dozen limits: only the API knows
which one it was.

**Nobody hears of an answer that is not there.** The sentence for a screen reader says that an answer is ready, or a
part of one, only when there are words. An assistant that ends without any is a failure to whoever has asked.

**The page says before the field where a question goes.** Which model answers, on which computer, and whether the words
leave the practice for it. The microphone and the voice say the same about what they send.
