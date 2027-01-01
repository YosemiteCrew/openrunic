# `openrunic-portal-assistant`

The assistant of the patient portal. Somebody asks what stands in their own record, and every answer shows the records
that it was drawn from. ADR-0006 decides what it may do; this says how the page keeps to it.

The frame around the page is in `crates/portal`. What it shares with the assistant of the staff app, such as how an answer
arrives and what is left of one that was stopped, is in `crates/assistant-panel`. How a page is made is in the README of
`crates/app-core`.

| Address                |                                                                           |
| ---------------------- | ------------------------------------------------------------------------- |
| `/assistant`           | the page, and where a question goes                                       |
| `/assistant?about=`    | the same with a question in the field, for the offers on other pages      |
| `/assistant/dictation` | the way to a service that writes down what somebody says, for the program |

| Module       |                                                                             |
| ------------ | --------------------------------------------------------------------------- |
| `page`       | what it can and cannot do, which model answers, the conversation, the field |
| `turn`       | one question and its answer, as a patient reads them                        |
| `escalation` | which questions are for a person                                            |

## What somebody would otherwise undo

**Without an assistant there is no page.** Every answer to the question what it can do counts as no, unless it is a clear
yes, and the address is then one like any other that leads nowhere. There is no page that says that it is switched off,
because that would tell somebody about something they cannot have.

**The page says first what it cannot do.** The notice stands above the field, with the way to the care team and what to do
in an emergency, and below it which model answers and whether a question leaves the practice for it. Below the field
somebody would read it after they have asked. When the page cannot say where a question goes, there is no field.

**The way to a person is always there and always the same.** It is in the notice whatever has happened, and below every turn
that has no answer, in the same words. One that sounded different would tell somebody how worried to be, and the page does
not know that. It says as well that a reply can take days, who to call instead, and what to do in an emergency.

**What to do in an emergency stands at the field too.** On a phone the notice is out of sight while somebody types, and
"my chest hurts" is no question that the page recognises: it would have to judge what is serious. So the sentence is there for
everybody, and a screen reader says it with the name of the field.

**A question for a judgement is not sent.** `escalation` recognises "should I", "is this normal", a measured value and a plan
for a medicine, and the answer to all of them is the way to the care team. It looks at how somebody asks and not at what
about, it knows no illness and no complaint, and nothing in it weighs more than something else. All languages are looked for in
every question. What it takes by mistake is a detour to the right people, and what it misses reaches an assistant that has no
measured values and may not judge, so a wrong match is better than a missing one. `tests/portal-assistant/questions.rs` has the
questions that have to be answered here, so that it does not swallow those.

**Nobody says whose record it is.** The server takes it from the session and sends it with the question. The form has no
field for it, and whatever a browser sends there is written over.

**An answer without its records is not shown,** and neither is anything of an answer that has failed. So nothing is sent
while it is being written: it comes in one piece with its records, and until then the page says "Still looking." Whoever has no
clinician beside them cannot tell a sentence that is drawn from their record from one that only sounds like it. The page
says why there is nothing, once for each reason, in words of its own: a code or a sentence for whoever runs the API is no use
to a patient. Several limits have one code, so the words for it have to be true for each of them. When the assistant cannot be
reached, perhaps nothing else can either, so the page does not say that the rest still works.

**What the API says in English is translated here.** It has one language for what a tool looks for and for what it is doing.
`turn::translated` finds the text by the English sentence, and a sentence that it does not know stands as it came: the page
must not go on promising the old one. A test compares them with the tools of the API.

**A source leads to a section and never names the record** in the address. The portal has no page for a single one. What stands
in no section is named without a link.

**What goes wrong with a question is said in the conversation.** A page that only said what has failed would take the
conversation away, because nothing of it is kept anywhere. Only a session that is over leads away from it, and then the
question is kept until its author has signed in again.

**An answer arrives where somebody looks.** It grows above the field, and a browser that kept the field in its place would push
the answer out of a small window. The stylesheet tells it not to. Without the program the answer is a new page, and the form
names the place where it begins.

**An offer on another page asks nothing.** It puts a question into the field, where it can be changed. It does so only when
the assistant has the tool that finds the answer.

**Answers are read aloud when somebody has switched it on,** and never before: it may be a waiting room. Only a whole answer
with its records is marked for it, so the voice cannot say what the page does not show.
