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

**Whoever works at some of the sites is told whom they do not find.** The API leaves out every record that belongs to
another site, from the list, from a search and from what a new record is compared with. The sentence is there before
somebody looks, because an empty list says "not registered yet", and the second record follows. Nobody hears it who has
every site.

**The number of a new record comes from the clock.** Two desks that open the form in the same minute get the
same one. The API refuses the second, and the question then says so with everything still filled in.

**A likely duplicate holds the registration.** `duplicates` counts what speaks for two records being the same
person. The date of birth and the given name count most, because families share a name and a telephone. Twins
who share everything but the given name are not held, and somebody whose name has one letter wrong is still
shown. When nobody could be compared the page says that, and does not look as if there were no duplicates.
Registering is still possible then, because a patient is waiting.

**The API is asked twice who is there already.** Once for the family name: the first 50 people who have it in
their name are compared, and when there are more the page says so. And once for the date of birth, which finds
somebody whose family name was heard wrongly or is in many others. Nobody is held without the same date of
birth, so this misses nobody who would be. Somebody who shares only the birthday is not shown. When the second
answer does not come, whoever the first one has found still counts, and the page says that there may be others.

**Whether it is somebody else is not written down anywhere yet.** The API has no field for it, so the page does
not say that it is.

## The day: what somebody would otherwise undo

**A day comes as a whole or not at all.** The schedule, the search and the flow board read it with the same function.
A day without some of its visits would show times as free that are not, so the page says that it did not come. Only
names may be missing, and then the visit says so.

**A clinician is at one site at a time.** Every clinician can be booked at every site. So whoever looks for a time gets
the day with the visits at every site, and no time is free at which the clinician is somewhere else. Only those of the
site are shown, and a day that is only looked at does not ask for the others. The API tells nobody about a site that they
may not see, so a visit there is not known here either. The day of such a site does not come at all. A question about
every site only leaves it out, so a day without a visit is asked for by its site as well.

**A visit does not end at midnight.** The page of a day has the visits that begin on it. Whoever looks for a time also gets
those from before that are not over yet, and those of the next morning that the longest visit could run into. They take
the time of the clinician, and no page of this day shows them.

**Every time is in UTC,** as on all other pages, whatever the computer at the desk is set to. A site has a time zone, and
no page goes by it yet. The visits that are booked already were booked like that, so this changes on all pages together,
and somebody has to say then what becomes of them.

**Somebody sees the site where they work.** With several sites the address says which one is shown. Without an address
it is the main one of whoever is signed in, and not the first of the alphabet. A site that they may not use is not
offered.

**The place of a visit is a class.** It is computed, and the pages of this app have no style of their own, because the
browser is told not to accept one. So `places` writes a rule for each of the 144 rows, 30 lanes, 10 minutes and 6
colours that there can be. A row is ten minutes.

**Visits that share a row stand beside each other,** also when one is over before the other begins. They would cover
each other otherwise, because the grid has nothing smaller than ten minutes. "Double-booked" stands only on those that
are at the same time.

**While the search is open, the buttons of the page send its form.** A sentence such as "tomorrow with Okafor" can have
the name of a patient in it and stands in no address. If the other day were a link, it would be gone when somebody goes
there. The question that books and the one that checks somebody in have the search in their own form, for the way back.
Only after a change, and when somebody hides the search, is the sentence gone, because the page that comes then has an
address. What it was read into is still there.
What the search remembers is in fields that are not shown, and not in ones of the type `hidden`: the program in the
browser would take it for another form after each sentence, and put the cursor in front of what somebody has typed.
Enter presses the first button of a form, and that would be the one for the day before. So a button that nobody sees
stands before all the others: Enter reads a new sentence, and never turns the page.

**A search that was hidden is opened again with its fields.** The page of the day has the clinician, the length and the
two times in its address then, and so has every form on it. Somebody on the telephone hides the search to see the day,
goes to another day or looks at a visit, checks in whoever comes to the desk, and still finds what the caller asked for. A
search that nobody has touched leaves nothing in the address.

**What the sentence leaves open is asked.** A name that two clinicians have, or "after 2", is said beside the fields
until somebody has answered. A time that was guessed looks like an answer. "After 9 in the morning" leaves nothing open
and says nothing about the end of the day, as "morning" by itself does. "From 2 until 5 in the afternoon" says it for
both. When the sentence names another day than the one that is shown, no time is offered until somebody has said which
one is meant, whatever else they correct meanwhile. Only a length is not asked for: when hours and minutes stand apart,
as in "1 hour, not 30 minutes", neither is read, and the field keeps what it had.
When the sentence is gone, a day that is still open stands in the address and is asked about again. A name or an hour is
not, because only the sentence says what is open about it.

**A second sentence changes what it mentions.** The other fields keep what they have, so "after 10" still looks for
Okafor and for 45 minutes. One thing it takes away: when "in the morning" was read before and "after 2 pm" comes now, the
noon at which that morning ended would leave no time, and the field is emptied.

**Of days, a sentence knows today and tomorrow.** A date or the name of a weekday is passed over, and the times are those
of the day that is shown. The hint below the field says so. The 15 of "after 15 August" or "after 15/8" is a day and not
three in the afternoon.

**The button that books has a name on it, and books nobody else.** It sends whom it names. When somebody has chosen
another patient without the program in the browser, the button still has the old name, and pressing it only draws the
question again. Enter does the same.

**A free time has its length with it.** Somebody without an appointment gets the usual twenty minutes, also while the
panel looks for an hour. If the length came from the panel, the question would say one end and the API would get another.

**Whoever stands at the desk is there now.** Somebody without an appointment is booked on the page of today and on no
other one. Somebody who is expected is checked in less than twelve hours before or after the visit begins, whatever the
date is by then: all times are universal, so in the west of America the next day begins in the afternoon. The flow board
only has the visits of today, so for a visit on the other side of midnight nobody is said to be on it. When a question
has been open for longer, its button is refused, and the page says why. That is why the question before a check-in sends
its day along, although the address of today has none.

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
