# `openrunic-client`

The program in the browser, for the staff app and the portal. The servers send whole pages of HTML,
and those pages work without it: every link is a link and every form is a form. The program makes
them behave like an app. It fetches the next page and changes only what differs, keeps the focus and
what somebody has typed, runs dialogs, lists and keys, and does what only a browser can: hear, speak,
copy, notice that nobody is there any more.

A page asks for all of that with attributes. There is no script to write, and this file is the whole
list of what a page can ask for. The program is Rust, compiled to WebAssembly. A browser starts such a
program from JavaScript, and lets it reach the page only through that. So `crates/client-files` builds
two files for the servers to embed: the program, and the JavaScript that loads it, which wasm-bindgen
writes in every build and nobody edits.

Three rules hold everywhere:

- **The server decides what is on the screen.** Its HTML is the only HTML that is ever inserted, from
  our own origin, and it comes back through the same addresses that a browser alone would use. The
  program keeps no page and no answer, neither in memory nor in storage.
- **If the program fails, the browser takes over.** An error takes every listener off the page and
  undoes what kept anything out of reach, and from then on a link is a link again. A page that was
  half changed at that moment is loaded again, because half of one record and half of another must not
  be read by anybody.
- **Nothing changes that somebody cannot notice.** What appears is announced, the focus never falls
  back to the top of the page, and the program moves nothing by itself, so there is no movement to
  reduce.

## Getting it onto a page

```html
<head>
  <meta charset="utf-8" />
  <title>Patients - openrunic</title>
  <link rel="stylesheet" href="/assets/app-3f1c.css" />
  <script type="module" src="/assets/client-0123456789abcdef.js"></script>
</head>
<body data-wait="Loading."></body>
```

`openrunic_client_files::SCRIPT` and `PROGRAM` are the JavaScript and the program, each with its `name`,
its `content_type` and its `bytes`. Serve both in one folder under those names: the script fetches the
program from next to itself, and the names change with the content, so both may be cached for ever.

The pages need this policy, and nothing wider:

```text
script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; connect-src 'self'
```

A practice that has its own voice service adds its origin to `connect-src`, and `media-src 'self' blob:`
for reading aloud. Pages with dictation send `Permissions-Policy: microphone=(self)`. The browser
keeps the policy of the first page it has loaded for every page the program shows after it, so send the
same one with all of them.

The program notices that the server has new files when another page names other ones in its `<head>`. It
then leaves the next link, and the next form that only asks, to the browser, so nobody goes on with
yesterday's program. A change is still sent by the program, which loses nothing when no answer comes.

## What a server can rely on

- **Requests.** `X-Openrunic-Unasked: 1` marks a request nobody asked for: a board that renews itself,
  the question how the server is or whether the session is still there, and what somebody typed while it
  could not be reached and is sent now. Such a request is no sign that somebody is there.
  `X-Openrunic-Stream: 1` marks the request of a `<form data-stream>`. No other request carries a
  header of ours, and without them a page is answered the same way.
- **Answers.** HTML is shown whatever its status is: 422 with the form again, 403, 404 and 503 as pages.
  After a GET the address becomes the one the answer came from, redirects included. After a POST that
  is answered with a page the address stays. What is not HTML is left to the browser. A page without
  the program's script in its head is not one of ours, and the browser shows it instead.
- **A form is sent once.** Until its answer is there it cannot be sent a second time, not even after
  somebody has gone on to something else, and it is never sent again by itself unless it is a draft
  (`data-saves`). It is done when the server leads to another page, as it does after everything that was
  sent. A page in answer to the form itself is about what was sent: a mistake, or a question before
  anything is done. Whoever still has the form in front of them is shown that, also when they have pressed
  a link since. Whoever is on another page by then reads there that it was not finished (`unfinished`) or
  that nobody knows (`unanswered`). When it is done, what the page after it says in its `messages` is said
  on the page they are on, and that page comes anew, because it may be older than the change.
- **A question keeps its dialog.** While a form that changes something is on its way, nothing closes the
  dialog it stands in: not its buttons with `data-close`, not Escape and not a press beside it. Whoever
  pressed `Keep the payment` in that moment would believe that nothing has happened. A dialog that only
  asks for something can be closed at any time.
- **Line ends.** What somebody has typed is sent with LF. A browser alone sends CRLF, so a server turns
  one into the other in every form.
- **No copies.** Going back asks the server again, so a record is not shown to somebody who has
  signed out in the meantime. Coming back to a tab or a window asks whether the session is still there
  (`data-present`).

## Links and forms

Every link and form that leads to our own origin is followed by the program. Nothing has to be written
for that.

**What stays the same thing.** The program compares the new page with the one on the screen. An `id`
says that two elements are the same, whatever else has changed about them. Give one to every form
field, dialog, panel and region that is read out, to every row of a list or table, and to a link that
stays while its address changes.

```html
<tr id="patient-1042">
  <td><a id="patient-1042-open" href="/patients/1042?tab=notes">Patientsson, Testina</a></td>
</tr>
```

The `name` of a field in a row of a form goes by the place of the row, and its `id` by what the row is about, as in
`tender-1042-amount`. So what somebody types stays in its row when one above it is gone. `Form::known_as` writes these
ids.

**What somebody has typed** stays while the page changes around it until the server has kept it, as long as
it is the same form: the same `action` and the same hidden fields. Everywhere else the server's value counts. So
name the record in one of the two, and what was written about one patient never appears under another. A hidden
field that changes while the page stands makes another form of it. Only the answer to a form is known by its `id`
and its `action` alone, whatever it carries by then. A redirect is no answer to it, but the way to the next page, and
the form there is a new one if it is about another record. So lead to the next record, and do not draw it as the answer
to a form about the last one. Where somebody chooses the record in the form itself, as at the payment desk, its rows
have ids of their own. A field in no form keeps its text only on the same page.

**`data-version`** on a hidden field says that it is the state in which the page has seen the record, and not which
record it is. After a change was accepted the form is still the same one with another state, so what somebody has
typed meanwhile stays. It counts like any other hidden field when nobody has sent the form: the record was changed
by somebody else then, and whoever is typing has not seen how.

```html
<form id="problem" method="post" action="/problems/7">
  <input type="hidden" name="seen" value="2026-08-12T09:30:00.000Z" data-version />
</form>
```

The answer to a form carries what was sent, as it does for a browser alone. A file and a password are never sent
back, so those stay in a form the server has refused.

```html
<form id="note" method="post" action="/notes">
  <input type="hidden" name="patient" value="1042" />
  <textarea id="note-text" name="text"></textarea>
</form>
```

**`data-plain`** leaves a link or a form, or everything inside an element, to the browser. It belongs on
whatever leads to another site or ends the session, on a form whose answer is a file, and on a link to a page
whose `<head>` says more than its title, because only the title is taken over. A link to a file only needs
`download`.

```html
<form method="post" action="/sign-out" data-plain><button>Sign out</button></form>
<form method="post" action="/reports/visits.csv" data-plain><button>Save as a file</button></form>
<a href="/reports/visits.pdf" download>Save as PDF</a>
```

**`data-into="#id"`** on a link or a form replaces one element with the one from the page that comes back.
Address, title and everything else stay. A form inside the part comes back empty after it was accepted. Without
the program the same link leads to that page.

```html
<a href="/results?before=2026-08-01" data-into="#results">Show older results</a>
<ul id="results"></ul>
```

**`data-busy`** on a button is what it says while the form it has sent is on its way. The form has
`aria-busy="true"` meanwhile and the button `aria-disabled="true"`; it stays focusable.

```html
<button data-busy="Booking…">Book</button>
```

**A page that takes long** sets `data-loading` on `<html>` after 150 milliseconds, for the stylesheet, and
after a second what `data-wait` on `<body>` says is announced.

**`autofocus`** says where the focus goes in a page somebody has asked for: the first field with a mistake,
the field in a dialog that opens. Without it the focus stays where it was. When what had it is gone, it
goes to what took its place, and on another page to `<main>`, which needs `tabindex="-1"` for that. An
answer that nobody waited for never moves the focus.

```html
<main id="main" tabindex="-1">
  <input id="family-name" name="family_name" aria-invalid="true" autofocus />
</main>
```

**`data-needs="#field"`** on a button disables it while that field holds nothing but spaces. Send it
enabled, so that it can be pressed before the program is there; the server checks the text anyway.

```html
<textarea id="reason" name="reason"></textarea>
<button data-needs="#reason">Ask for the appointment</button>
```

## Forms that answer while somebody types

**`<form data-live>`** sends itself 200 milliseconds after the last key, and at once when something is picked.
Only the last answer counts. A form with `method="get"` replaces the address, so that a filtered list can
be shared and is one entry in the history. In a form with `method="post"` the change is sent, one after
the other, and what was typed last goes before somebody goes on. A change is not repeated by itself.

An answer that takes away the form somebody is typing into is not shown, unless it says with 401 or with another
address that they are signed out. When a question gets no answer the banner says so (`data-connection`), and it is
asked again when the server is back.

What somebody has typed or picked before the program is there is asked as soon as it begins. A change that the
server would keep is not sent then, because a browser also puts back what was in a field on an earlier visit.

```html
<form action="/patients" data-live>
  <label for="q">Name or number</label>
  <input id="q" name="q" type="search" />
</form>
```

**`data-alone`** on a button says that it is only needed where nothing sends the form by itself. A form with
nothing but lists to choose from cannot be sent without a button, so the page has one, and the program hides it.

```html
<form id="filters" action="/worklists" data-live></form>
<select name="assignee" form="filters" aria-label="Assigned to"></select>
<button form="filters" data-alone>Show</button>
```

**`data-live="/address"`** looks a form over somewhere else than where it is sent. The questions go to that
address with the method and all fields of the form, and one more pair `left=NAME` for every field somebody
has been in and left. The address in the browser stays. A mistake can so appear when somebody leaves a
field, and not while they are typing into it. Nothing of it is kept, so what was typed stays theirs until the
form itself is accepted. Only when the address is the one in `action` the answer is the page for what was typed,
as in a search whose words must not stand in any address, and a link to the same page without them empties the
field.

```html
<form id="register" method="post" action="/patients" data-live="/patients/check">
  <label for="born">Born</label>
  <input id="born" name="born" />
  <p id="born-mistake" role="status"></p>
</form>
```

**`data-saves`**, together with `data-live`, is for a text that somebody works on for long. The form with
`method="post"` sends itself to its own address, and what arrives there has to be a draft that can still be
changed. An answer below 400 says that the server has it. Otherwise it is sent again: with the next letter,
as soon as the server can be reached again, and before a link or the back button leads away. As long as the
server has not said that it has all of it, nobody gets away from the page inside the app, and the browser asks
before it closes the tab. When the browser leaves all the same, it delivers what is not saved by itself, and
nobody hears whether that worked. It takes 64 KiB at most. On a phone it may leave without asking. While its
question is open nothing on the page goes on, so a screen that would go dark by then waits for whoever answers.

`data-unsaved` is what the page says meanwhile. `data-discard` on a link, or on what it stands in, gives up what is
not saved as soon as somebody presses the link. **`data-keeps`** is for a page that has such a text in it and is the
only one that has it. Nobody gets away from that page inside the app, except with the form that has the text, and the
browser asks before it closes the tab. Only another page of the app takes its place. When the text is refused and
stands in a form with `data-saves` again, that form holds it like any other that is not saved.

```html
<form id="note" method="post" action="/notes/1042" data-live data-saves>
  <textarea id="text" name="text" aria-label="Note"></textarea>
  <p role="status"><span data-unsaved hidden>This may not be saved yet.</span></p>
  <a href="/notes/1042" data-discard>Give up my text</a>
</form>
```

**`data-enter`** on a text area sends the form with Enter. Shift and Enter starts a new line, and Enter does
nothing while letters are still being put together.

## Messages

A region is only read out when it was on the page before its words were. So every page has it, empty,
and the message goes inside.

```html
<div id="messages" role="status">
  <p id="saved" data-dismiss-after="5">
    The note is saved.
    <button type="button" data-dismiss="#saved" hidden>Close</button>
  </p>
</div>
```

**`data-dismiss-after="5"`** removes a message after so many seconds, unless somebody points at it or has the
focus in it.

**`data-dismiss`** on a button removes a message at once: the one named, or without a value the one the button
stands in, which is the nearest element around it with `data-dismiss-after`, `role="status"` or
`role="alert"`.

Every message that can go away is gone when the next page somebody asked for arrives, so the same words
can be read out a second time.

## Dialogs, drawers and panels

**`<dialog data-modal open>`** is a dialog the server has drawn open. It stays where the page has put it, and
everything else is out of reach while it is there. The focus goes to `autofocus` inside, or to the
dialog, which needs `tabindex="-1"`. Tab goes round inside. When it is gone, the focus is back on what
opened it. Locking the page behind it is for the stylesheet.

**`data-close`** is the link or the button that closes it, and Escape presses it. A dialog without one has to
be answered. Use a button where the dialog stands inside a form, so that nothing typed is lost.

**`closedby="any"`** closes it with a press beside it as well. Drawers and the command palette have it, and
dialogs that ask something do not.

```html
<div class="or-modal">
  <dialog id="dialog" data-modal open tabindex="-1" aria-labelledby="dialog-title">
    <h2 id="dialog-title">Register a patient</h2>
    <input id="family-name" name="family_name" autofocus />
    <a href="/patients" data-close>Cancel</a>
  </dialog>
</div>
```

**`<nav popover data-modal>`** is a drawer the browser itself opens, with `popovertarget` on a button. It works
without the program, which adds the rest while it is open: it is a dialog for a screen reader, the page
behind it is out of reach, the focus goes to its first link, and Tab goes round inside.

```html
<button popovertarget="navigation">Menu</button>
<nav id="navigation" popover data-modal tabindex="-1" aria-label="Main">
  <a href="/patients">Patients</a>
</nav>
```

A link inside any open `popover` closes it on the way to the next page.

**`data-panel`** is something that opens beside the page and leaves the page usable, such as the assistant.
The focus goes in when it opens and back when it closes, and Escape inside it presses `data-close`. It can
come and go with the pieces of a `data-stream` as well. A page that changes beside it leaves the focus on the
page.

```html
<aside id="assistant" data-panel tabindex="-1" aria-label="Assistant">
  <textarea id="question" autofocus></textarea>
  <a href="/patients/1042" data-close>Close</a>
</aside>
```

**`command="show-modal"` and `commandfor`** are HTML. The program does the same for a browser that does not
know them yet.

**`role="tooltip"`** shows while the pointer or the focus is on what it stands in, which the stylesheet does.
Escape hides it: it gets `data-closed` until both have left.

## Keys

**`data-key`** is the key that presses an element from anywhere on the page: any of `mod`, `ctrl`, `alt` and
`shift`, joined to a key with plus signs. `mod` is Cmd or Ctrl, whichever a keyboard has. A key alone does nothing
while somebody is typing, and nothing behind a dialog can be pressed.

```html
<a href="/appointments/new" data-key="n">New appointment</a>
```

## Lists somebody picks from

**`role="combobox"` with `aria-controls`** is a field with a list. The focus stays in the field; the arrow keys,
Home and End move through the options, and Enter chooses one. Every option has an `id` and `role="option"`,
and is a link or a button with `tabindex="-1"`, or has one inside. Choosing presses that. The program sets
`aria-activedescendant` and `aria-selected`, which the stylesheet draws. While the options still belong to what
was typed before, Enter does nothing until the new ones are there, unless somebody has moved to one of them.

```html
<label for="medicine">Medicine</label>
<input
  id="medicine"
  name="q"
  role="combobox"
  aria-controls="medicines"
  aria-expanded="true"
  aria-autocomplete="list"
  autocomplete="off"
/>
<ul id="medicines" role="listbox" aria-label="Medicines">
  <li id="medicine-1" role="option">
    <a href="/orders/new?medicine=1" tabindex="-1">Amoxicillin</a>
  </li>
</ul>
```

**`data-filter`** on the field has the program itself look through the options that are there. It compares what
is typed with `data-label` or, without one, with the words of the option, and with more words in
`data-words`. A word there has to begin with what is typed, because Enter chooses the first option. With
`data-filter="apart"` its letters may also stand apart, so that "fesh" finds "Fee sheet". That is only for options
that lead to a page: the wrong one is soon left again, whereas what a button does is done, and a link with `download`
leaves a file on the device.
The closest match comes first in its `role="group"`, and a group without one is hidden.
`data-count` inside a group gets the number of its options. `data-none` is shown when nothing matches, and
`data-typed` inside it gets what was typed. It stands in the list or right behind it, and behind it is better: a
`listbox` that has a text and no option in it is none for a screen reader. The ranking is `openrunic_client::options`, for a server that has to
answer the same way.

**`data-found`** on a group says that the server has chosen these options, so they are neither compared nor
ranked.

This is the command palette, with all of that in it:

```html
<button type="button" command="show-modal" commandfor="palette" data-key="mod+k">Commands</button>
<dialog id="palette" data-modal closedby="any" aria-label="Commands">
  <form action="/find" data-live data-into="#palette-patients">
    <input
      id="palette-field"
      name="q"
      role="combobox"
      aria-label="Find a command or a patient"
      aria-controls="palette-options"
      aria-expanded="true"
      aria-autocomplete="list"
      autocomplete="off"
      data-filter="apart"
      autofocus
    />
  </form>
  <div id="palette-options" role="listbox" aria-label="Commands">
    <div role="group" aria-label="Go to">
      <a id="go-results" role="option" href="/results" tabindex="-1" data-words="labs">Results</a>
      <a id="go-reason" role="option" href="#reason" tabindex="-1">Reason for the visit</a>
      <button id="do-print" type="button" role="option" tabindex="-1" data-print hidden>
        Print
      </button>
    </div>
    <div role="group" aria-label="Patients" id="palette-patients" data-found></div>
    <p data-none hidden>Nothing matches <q data-typed></q>.</p>
  </div>
</dialog>
```

The key that opens it closes it. Choosing closes it first and then presses the option, so `href="#reason"`
can take the focus. The field needs `autofocus`, because the browser would otherwise give the focus to the
first thing in the dialog that can have it. When it closes, everything in it is as the page made it.

**`role="tab"`** is a link in a `role="tablist"`. The arrow keys go round, Home and End jump, and each move shows
that tab; it replaces the address and adds nothing to the history. The strip is one stop for Tab. A tab with
`aria-disabled="true"` is passed over.

```html
<div role="tablist" aria-label="Chart">
  <a id="tab-notes" role="tab" href="?tab=notes" aria-selected="true">Notes</a>
  <a id="tab-results" role="tab" href="?tab=results" aria-selected="false">Results</a>
</div>
```

**`data-arrows`** on a list moves the focus with the arrow keys, Home and End over the first link or button of
each row. It suits a queue somebody works through.

```html
<ul data-arrows>
  <li id="result-7"><a id="result-7-open" href="/results/7">Potassium</a></li>
</ul>
```

## Commands in a text

**`data-slash="#list"`** on a text area opens a list when somebody types a slash at the beginning of a word.
What stands behind the slash narrows it. Enter puts `data-insert` of the option where the slash was, and then
presses the button or link inside the option, if there is one. Escape closes the list and leaves the text.

**`data-slash-open="#field"`** on a button opens the same list where the caret is.

**`<output data-found="#list">`** says how many commands there are, with `data-one` for one and `data-other` for any
other number.

```html
<textarea id="plan" name="plan" data-slash="#commands"></textarea>
<button type="button" data-slash-open="#plan" hidden>Commands</button>
<div id="commands" role="listbox" aria-label="Commands" hidden>
  <div
    id="command-ros"
    role="option"
    data-label="Normal review"
    data-words="ros"
    data-insert="No complaints."
  >
    Normal review
  </div>
  <p data-none hidden>No command <span data-typed></span></p>
</div>
<output data-found="#commands" data-one="1 command" data-other="{count} commands"></output>
```

## What happens by itself

**`data-every="30"`** on an element with an `id` asks for the address of the page again every so many seconds and
brings this one element up to date. Nothing is asked while nobody looks at the page or while they wait for
something else, and the element stays as it is as long as somebody's text would go with it. The request carries
`X-Openrunic-Unasked`.

```html
<section id="board" data-every="30"></section>
```

**`<form data-idle="900">`** is sent by the browser itself when nobody has been there for so many seconds. The
page and its title are emptied first, whatever the network does, so a record does not stay on a screen in an
empty room, and nothing that was still on its way is shown. What somebody has typed and not sent goes with it. Keys,
presses and the wheel are signs of somebody; moving the pointer is not.

Any other form with the same `action` and `data-plain` is somebody signing out. With the press the microphone and the
voice end, and the page and its title are emptied in the same way, before the browser sends the form. What was typed in
the last moment into a form that saves itself is delivered before that. Somebody with a text that could not be saved,
or that the browser does not take along, is asked by the browser first, and whoever stays has their page as it was. No
browser says what they have answered, so for whoever leaves all the same the page goes when the next one comes. When a
browser brings an emptied page back from its memory, it is loaded again.

**`data-present="/session"`** on the same form is told that somebody is there: a POST, at most once a
minute, unless something else was asked for in that minute. The time counts from the last time the server
heard of somebody, so the two never disagree. When somebody comes back to the page, because its tab comes into view
or its window gets the focus, it is asked as well, with `X-Openrunic-Unasked`: they may have signed out in another tab.
If it was asked less than three seconds before, that happens three seconds later. After 401, 409 or a way to another
address the page is loaded again. Any other answer, or none, costs nobody what they have typed. While a form is on its
way whose text the server sends back, the page waits for that answer. When it brings no text back, the server is asked
about the session once more, and the page goes unless it says that somebody is there.

**`data-who="..."`** on it says who is signed in, in any words that are the same on every page of theirs. They go with
the POST as `who`, so that the server can answer 409 when somebody else has signed in since. The tabs of one
browser have one session, so they tell each other when the server has heard of somebody: a tab that nobody looks at
does not sign out whoever works in another one. A tab with the record of somebody else goes dark as ever, and asks
before it sends the form. After 409 it stays dark until somebody looks at it, because whatever is loaded there would
count as a sign of whoever is signed in now. So the form says with a field of its own whose page it was, and the server
leaves the session of whoever has signed in since.

**`data-ends="28800"`** on the same form says in how many seconds the session is over whatever somebody does. The
page is emptied then and asked for again, also while somebody is typing. A tab that nobody looks at asks first here as
well, and after 409 it stays dark in the same way.

```html
<form
  method="post"
  action="/sign-out"
  data-idle="900"
  data-present="/session"
  data-who="d1d3a7"
  data-ends="28800"
  hidden
>
  <input type="hidden" name="reason" value="idle" />
  <input type="hidden" name="who" value="d1d3a7" />
</form>
```

**`data-connection="/health"`** is the banner for a server that cannot be reached. The address is asked every ten
seconds, when the browser is online again, and whenever an answer fails to come. 200 means that all is well,
503 that the server is there and cannot work, and everything else that nothing answers, a redirect too. The
words are templates, because they belong to the server. `unanswered` is for a change that was sent and got no
answer: nobody knows whether it was made. `unfinished` is for one that was refused, or led to a question, after
whoever sent it had gone on. `held-back` is for a page that is not shown, because something on this one would be
lost with it. While the words of one are shown, the banner has its name in
`data-status`, for the stylesheet. A button with `data-check` asks at once. The words change as a whole:
whoever has pressed it finds the focus on the button of the next words, or on `<main>` where there is none.

```html
<div id="connection" role="alert" data-connection="/health">
  <template data-state="offline">
    <p>The server does not answer.</p>
    <button type="button" data-check>Try again</button>
  </template>
  <template data-state="degraded"><p>Nothing can be saved at the moment.</p></template>
  <template data-state="unanswered"><p>It is not certain whether this was saved.</p></template>
  <template data-state="unfinished"><p>Your last change was not finished.</p></template>
  <template data-state="held-back"><p>The answer is not shown.</p></template>
</div>
```

## Only with the program

Send these with `hidden`. The program shows them, so nobody presses something that does nothing.

**`data-print`** prints the page. **`data-copy="#id"`** copies the text or the value of an element; `data-copied` is
said, and shown on the button for two seconds.

```html
<button type="button" data-print hidden>Print</button>
<button type="button" data-copy="#invite" data-copied="Copied." hidden>Copy the link</button>
```

**`data-counter="#field"`** follows what is typed, as `12 / 500` when the field has a `maxlength`, and gets `data-full`
at the end of it. **`data-grow`** has a text area grow with its text in a browser whose stylesheets cannot do
that.

```html
<textarea id="message" name="message" maxlength="500" data-grow></textarea>
<p data-counter="#message">0 / 500</p>
```

## An answer that arrives in pieces

**`<form data-stream>`** is for an answer that is shown while it is being written. The server marks such an answer
with `X-Openrunic-Stream: 1` and sends templates one after the other; any other answer is a page like every
other. `data-into` says which element a piece belongs to and `data-how` whether to `append` it or to `replace`
what is there.

Such a form stands beside what somebody is doing. So a page in answer to it is only shown if nothing gets lost with
the one that is there: a text that is not saved, something typed into another form, or what has come in answer to a
form that is not done and is not at its address. Otherwise the page stays, and the banner says so (`held-back`). What is
no page of ours is never shown, and the banner says that something is wrong. It is brought into the window for whoever
has asked at the end of a long page.

What is added to the place that the address of the form names (`action="/assistant#conversation"`) is brought into the
window if it is not there, so that somebody who asks from the end of a long page has the answer in front of them.
Without the program the next page begins at that place.

A piece with `data-when="stopped"` or `data-when="lost"` is kept, and only used if somebody presses the button with
`data-stop` or the connection breaks. The fields that were sent are emptied when the answer begins. From then on a
new question ends the answer before it. A form without a text field, such as the one that closes a panel, asks nothing
and is sent beside it: the answer goes on, as long as its form and the place for it are still on the page.

**`data-keep`** on an element with an `id` leaves its content as it is when the page changes, as long as the new
page has it too, also with nothing in it. One that is still empty gets its content from the next page. Whoever goes to
another page ends an answer, unless its form is in such an element: then the answer goes on beside the next page, and
ends with the first one that does not have the element.

```html
<div id="conversation" data-keep role="log"></div>
<form method="post" action="/assistant#conversation" data-stream>
  <textarea id="question" name="question" data-enter></textarea>
  <button>Ask</button>
  <button type="button" data-stop hidden>Stop</button>
</form>
```

```html
<template data-into="#conversation" data-how="append"><article id="answer-1"></article></template>
<template data-into="#answer-1" data-how="append" data-when="lost"
  ><p>The answer broke off.</p></template
>
<template data-into="#answer-1" data-how="append">The last visit was </template>
<template data-into="#answer-1" data-how="append">on 4 August.</template>
```

## Speaking instead of typing

**`data-dictate="#field"`** is a control that writes what somebody says into a field, behind what is there and up to
its `maxlength`. Sending it takes the same press as ever, because a name or a number may have been heard wrongly.

Only a press opens the microphone. It is closed when the record changes (`data-for`), when the language
changes, when somebody signs out, and when nobody looks at the page any more. The control says that it listens when
sound arrives and not before.

Speech is turned into text on the device. A browser that cannot say whether it does that is not used, because
it would send the sound away; the control stays hidden then.

```html
<div
  data-dictate="#question"
  data-for="patient-1042"
  hidden
  data-hint="Speech stays on this device."
  data-hint-service="Speech goes to Example Voice, under agreement 7."
  data-starting="Allow the microphone to go on."
  data-listening="Listening."
  data-denied="The microphone is not allowed."
  data-no-speech="Nothing was heard."
  data-no-audio="There is no microphone."
  data-off-device="Nothing was sent, because it would have left this device."
  data-failed="That did not work. Type the question instead."
  data-no-language="This device cannot write this language."
  data-no-language-service="The service was not set up for this language."
  data-not-installed="Install this language on the device first."
>
  <button type="button" data-part="start">Speak</button>
  <button type="button" data-part="stop" hidden>Stop</button>
  <output data-part="status"></output>
  <p data-part="heard" hidden></p>
  <p data-part="note"></p>
</div>
```

**The practice's own service** takes the place of the device when `data-service` names its address, `data-agreement` the
agreement that covers it, and `data-languages` the languages it was set up for. All three have to be there, and
the address has to be `https`. `data-mint` is an address of our own server: it is asked with POST and
`language=en-GB`, and answers `{"endpoint": "…", "credential": "…"}` for one conversation. An answer for any
other address than `data-service` opens no microphone. `data-turns` says who decides where a stretch of speech
ends: `server` for the service, `manual` for the person who presses stop. After stop it has ten seconds to write down
the last words, however often somebody presses.

```html
<div
  data-dictate="#question"
  data-service="https://voice.example.org/v1/realtime"
  data-agreement="Agreement 7, Example Voice"
  data-languages="en-GB,es"
  data-turns="server"
  data-mint="/voice/pass"
  hidden
></div>
```

## Having answers read aloud

**`data-read-aloud="#id"`** is a switch that has the next answers read aloud. The element it names has one child with an
`id` for every turn, and what may be read in it is marked `data-answer` once it is complete. Exactly those words are
read, once, and never those that were there before the switch was turned on.

An answer that was stopped is said to have been stopped, and one that could not be read is said not to have
been. Another record (`data-for`), signing out and a page nobody looks at end the voice, and the switch goes off.

`data-service`, `data-agreement` and `data-languages` name the practice's own service, as above. Its address may also be
one of our own server, which passes the words on. It gets them and their language, as
`{"text": "…", "language": "…"}`, and answers with sound.

```html
<div id="conversation">
  <article id="answer-1"><p data-answer>The last visit was on 4 August.</p></article>
</div>
<div
  data-read-aloud="#conversation"
  data-for="patient-1042"
  hidden
  data-reading="Reading aloud."
  data-interrupted="Stopped before the end. The answer is still on the screen."
  data-failed="It could not be read aloud."
  data-no-voice="This device has no voice."
  data-no-language="This device has no voice for this language."
>
  <label><input type="checkbox" data-part="switch" /> Read answers aloud</label>
  <p data-part="note" hidden></p>
  <output data-part="status"></output>
  <button type="button" data-part="stop" hidden>Stop reading</button>
</div>
```

The language is the nearest `lang` around a control, for both.

## How it is made

Everything that decides something is plain Rust in `src/*.rs`, without a browser: which element of a new page is
which on the screen, which option comes next, when somebody is idle, what a word from the microphone does to
a text. `src/browser` is the part that touches the page. It only exists on `wasm32-unknown-unknown`, so for any
other target this is an ordinary library that the workspace checks and tests like every other.

The tests of the first part are in `tests/client`. The second part is tested in a real browser, in
`crates/client-files/tests`, where there is one page for every line of this file.
`cargo xtask coverage` measures both and holds them to one number.

A change of the page is worked out from the outside in. Two elements are the same when they have the same
`id`, then when they hold elements with the same `id`, then when they do the same thing; and what has the
focus is never moved, because a browser takes the focus from an element that is moved.

```sh
cargo test -p openrunic-client
cargo clippy -p openrunic-client --target wasm32-unknown-unknown
cargo test -p openrunic-client-files
```
