# `openrunic-web-front-desk`

The screens of the front desk: the list of patients and registering one, the day with its visits, and the flow
board. It is also the area to copy from when another one is written: the list and the form are the plain case.
How a page is made is in the README of `crates/app-core`.

| Address                | Module         |                                                              |
| ---------------------- | -------------- | ------------------------------------------------------------ |
| `/patients`            | `roster`       | a search, four views, a table                                |
| `/patients/new`        | `registration` | the form, and the question before somebody is registered     |
| `/patients/new/check`  | `registration` | what the form asks while somebody fills it in                |
| `/schedule`            | `schedule`     | a day at one site: a column for each clinician, and the rail |
| `/schedule/find`       | `finding`      | the same day with the search for a free time above it        |
| `/schedule/book`       | `booking`      | the question who is booked, over that                        |
| `/schedule/check-in`   | `check_in`     | the question before a check-in, over the day or the search   |
| `/schedule/flow-board` | `flow_board`   | who is in the building, where, and for how long              |

`day` reads a day from the API, `clock` which day and time it is, `states` what each state of a visit means,
`grid` and `places` where a visit stands, and `request` reads the sentence that somebody types into the search.

## Patients: what somebody would otherwise undo

**A search posts its words.** They are most often the name of a patient, and an address stays behind in
the history of a computer that others use too. The view, which says nothing about anybody, stands in the
address until there are words.

**The views are a form of their own.** Enter in the search presses the first button of its form, and that
must not change the view.

**The list has at most 100 people,** which is as many as the API gives at once. The line below it says how
many there are in all. Whoever looks for one of the others types a name.

**The number of a new record comes from the clock.** Two desks that open the form in the same minute get the
same one. The API refuses the second, and the question then says so with everything still filled in.

**A likely duplicate holds the registration.** `duplicates` counts what speaks for two records being the same
person. The date of birth and the given name count most, because families share a name and a telephone. Twins
who share everything but the given name are not held, and somebody whose name has one letter wrong is still
shown. When nobody could be compared the page says that, and does not look as if there were no duplicates.
Registering is still possible then, because a patient is waiting.

**Whether it is somebody else is not written down anywhere yet.** The API has no field for it, so the page does
not say that it is.

## The day: what somebody would otherwise undo

**A day comes as a whole or not at all.** The schedule, the search and the flow board read it with the same function.
A day without some of its visits would show times as free that are not, so the page says that it did not come. Only
names may be missing, and then the visit says so.

**Every time is in UTC,** as on all other pages, whatever the computer at the desk is set to. A site has a time zone, and
no page goes by it yet. The visits that are booked already were booked like that, so this changes on all pages together,
and somebody has to say then what becomes of them.

**Somebody sees the site where they work.** With several sites the address says which one is shown. Without an address
it is the main one of whoever is signed in, and not the first of the alphabet.

**The place of a visit is a class.** It is computed, and the pages of this app have no style of their own, because the
browser is told not to accept one. So `places` writes a rule for each of the 144 rows, 30 lanes, 10 minutes and 6
colours that there can be. A row is ten minutes.

**Visits that share a row stand beside each other,** also when one is over before the other begins. They would cover
each other otherwise, because the grid has nothing smaller than ten minutes. "Double-booked" stands only on those that
are at the same time.

**While the search is open, everything on the page sends its form.** A sentence such as "tomorrow with Okafor" can have
the name of a patient in it and stands in no address. If the other day were a link, it would be gone when somebody goes
there. The question that books and the one that checks somebody in have the search in their own form, for the way back.
Only after a change is the sentence gone, because that page has an address, and what it was read into is still there.
What the search remembers is in fields that are not shown, and not in ones of the type `hidden`: the program in the
browser would take it for another form after each sentence, and put the cursor in front of what somebody has typed.
Enter presses the first button of a form, and that would be the one for the day before. So a button that nobody sees
stands before all the others: Enter reads a new sentence, and never turns the page.

**What the sentence leaves open is asked.** A name that two clinicians have, or "after 2", is said beside the fields
until somebody has answered. A time that was guessed looks like an answer. When the sentence names another day than the
one that is shown, no time is offered until somebody has said which one is meant.

**The button that books has a name on it, and books nobody else.** It sends whom it names. When somebody has chosen
another patient without the program in the browser, the button still has the old name, and pressing it only draws the
question again. Enter does the same.

**A free time has its length with it.** Somebody without an appointment gets the usual twenty minutes, also while the
panel looks for an hour. If the length came from the panel, the question would say one end and the API would get another.

**What somebody presses is compared with how it is now.** The API accepts two visits at the same time and any change of
a state, because a practice needs both. So a time is looked up again before somebody is booked into it, and a visit
before it is checked in or moved, with the state and the room that stood on the page. When somebody else was quicker,
nothing is sent, and the page says so. Between looking and sending there is still a moment in which both can happen.

**What is there already was done.** Without the program in the browser a second click sends a form again, and so does
somebody who never got an answer. If the page then said that the time was taken, they would book the same patient at
another one as well. So when exactly this appointment, this state or this room is found, the page says that it is done,
and sends nothing.

**Nobody is moved to another time and nothing is cancelled here.** The API can do both, and there is no screen for them
yet. A day has no view of a whole week either.

## The flow board: what somebody would otherwise undo

**How long somebody has been where they are comes from the history of the visit.** `statusSince` is the moment at which
its last change was recorded. Where nothing was recorded there is no time, and nobody is said to wait.

**Rooms are typed.** The API has no list of the rooms of a site. Those that are in use on the day are suggested.

**One step at a time, and one step back.** "Undo" stands in the message after a step and is a form with what it takes
back in it, so it works in a browser without the program too. It is refused when somebody has moved the visit since.
Somebody who had no room cannot be put back into none.

**The room goes along with every button of its card.** Whoever types a room and then presses "Roomed" means both, so
both are sent at once. A room that was refused stays in its field. One that nobody has typed does not: somebody else may
have changed it, and the next press would change it back.

**A board that is empty because of a filter says so.** "Nobody is here" would be wrong then. A filter for a room ends
with the last visit in it, because the list of rooms has nothing left to choose that would explain it.

**The board does not read itself again.** It says when it was read. A board that changes under somebody's hand moves the
button that they are about to press.
