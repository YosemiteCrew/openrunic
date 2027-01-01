# `openrunic-web-chart`

The chart of a patient: who they are, what is known about them, and everything that can be written into it. How a
page is made is in the README of `crates/app-core`, and the area to copy from is `crates/web-front-desk`.

| Address                                               | Module                            |                                               |
| ----------------------------------------------------- | --------------------------------- | --------------------------------------------- |
| `/patients/{patient}?tab=…`                           | `chart`, and one for each section | the header, the rail and ten sections         |
| `/patients/{patient}/allergies/new`, `/{allergy}`     | `allergies`                       | recording one, changing or ending it          |
| `/patients/{patient}/problems/new`, `/{problem}`      | `problems`                        | the same, with the ICD-10 code list           |
| `/patients/{patient}/medications/new`, `/{medicine}`  | `medicines`, `screening`          | the same, with the check before it            |
| `/patients/{patient}/immunisations/new`, `/{vaccine}` | `immunisations`                   | the same, with the lot and the reason         |
| `/patients/{patient}/vitals/new`, `/{reading}`        | `vitals`, `growth`                | what was measured at one moment, a correction |

`rail` is for every page about a patient, also those of other areas: `openrunic_web_chart::rail(&visit, patient)`.
`record` reads what the rail and the sections share, `sheet` is what the forms have in common, `codes` finds a code
by what it means, `words` has the words for every state, and `reading` writes a value with its unit.

## What somebody would otherwise undo

**A list that did not come is a failure and never an empty list.** `Record` keeps the answer of the API for each of
them, so whoever draws one has to say which of the two it is. The tab of such a list has no number, and the summary
does not call the chart empty. It does that only when every list came and has nothing in it, the vaccines, the documents
and the vital signs as well as the visits. Only an appointment on another day may be there: it is in the diary and not
in the chart. When nobody can say who is looking, the chart can be read all the same, and nothing can be written into
it.

**A visit somewhere else is not none.** The API answers with the visits at the sites of whoever is asking and with every
note. So a note without its visit belongs to one at another site, and the page counts those. "No visits recorded" stands
there only when there is no such note.

**That nobody has asked is not that there is none.** "Allergies not recorded" stands there as loudly as an allergy.
The API has no way to record that somebody asked and there was none, so the page does not offer it.

**A value without its unit says so,** and a value without limits is not called normal. Neither is a number when what stands
beside it leaves that open, such as ">500" where up to 600 is normal, or "<5" where 0 to 10 is. What a lab has marked as
critical is critical, whatever the limits say, and what it calls normal is normal where nobody else can compare it.

**The rail has every allergy and three of the rest.** It says how many more there are. The most dangerous allergy is
the first, and one whose severity nobody has judged comes before a moderate one, because it may be any of them.

**The tab counts what its section lists.** A medicine that is on hold is on the chart, and so is one that was only
prescribed. A number of the active ones alone would hide that there is more to see.

**What somebody has at the moment is on their list or was prescribed here.** The rail and the summary name both, and each
medicine once. When it was prescribed again after the last day of what the list says, the directions of the prescription
count. Whether a prescription still counts is decided in `openrunic_api_core::screening`, where the check of a
medicine and the summary for another practice ask as well: what the list has said since then counts more. "No current
medications" stands there only when both lists came and neither has one.

**Nothing is written in the chart of somebody who has died,** and their age stops on that day.

**Money is only asked for on behalf of somebody who may see it.** The API writes down every refusal, and one with each
chart that is opened would hide the few that matter. What a patient owes is what was sent to them and nobody has paid,
and a visit on two statements counts once. The API works it out, and the portal tells them the same.

**The check of a medicine is a question that somebody answers.** What it found and a check that could not be made both
stand in a dialog, and "Record it all the same" sends back every sentence that was in it. If something new has come up
by then, it is asked about again. The page afterwards says what was checked and what was not, because "nothing was
found" is worth nothing without that. A medicine that they do not take is not checked until they begin to. What was
prescribed here counts as taken, so whoever puts it on the list is asked about it once.

**Enter looks a code up and never records.** The button that finds a code is the first of its form. What was typed is
posted and stands in no address, because it is what a patient has.

**Whatever is there already is not recorded twice.** The API has no key that would tell two posts of the same form
apart, so each form looks at the list first: the same substance, the same code and name, the same vaccine on the same
day, the same sign at the same moment. Something that is over may have been there before, so an entry that is not
active is only taken for the same when it has the same state and the same days. When the list did not come nobody
knows, and nothing is recorded. Whoever did not want a vaccine can have it later on the same day, and both are on the
chart then.

**A form that is sent after the session has ended is kept.** `sheet::form` is the one place where a form of a chart is
drawn, and the answer keeps what was typed until whoever typed it has signed in again. What nobody has sent is not kept:
after fifteen minutes without a key or a press the program in the browser empties the page, and what was typed is gone.
The program cannot send it at that moment, because the server would record what nobody has finished. To keep it all the
same, one request would have to end the session and leave the form with the server, which records nothing and gives it
back to be finished.

**A code belongs to the name that was taken with it.** The check of a medicine, a bill and the registry of vaccines all go
by the code. So a name that is typed over that of the code list is refused as long as its code stands beside it.

**A medicine is checked again when they begin to take it.** One that was only planned was checked on the day it was
planned, and an allergy may have been found since. An entry is not held against itself, so putting its name right is not
a duplicate.

**A diagnosis of a visit is not offered another kind.** The charges of the visit go by the number of the diagnosis, and the
API refuses what would shift them.

**A change is held against the row as it is at that moment.** The form carries the moment at which its row was changed
last, and what its fields said then. When the row has moved, the page comes back with what is on the chart now above the
form and in every field that nobody has typed into. What was typed stays, and only that is sent the next time. So two
people who change different fields do not undo each other's work.

**What is recorded can be replaced and not emptied.** The API takes nothing for "stays as it is", so an emptied field
is a mistake that says that, and not a change that quietly does nothing. Three things go with a change of the status, and
the API sees to it: a last day that is over, when they take the medicine again, the day on which a problem was over, when
it comes back, and the reason why a vaccine was not given, when it was. An active medicine that went on after its last
day loses it when somebody empties that field.

**Vital signs go out one after the other,** because the API takes one at a time. When one fails, the page comes back
with that one and those behind it, and names what is on the chart. The limits of a field only catch a slip, such as a
temperature in Fahrenheit or a height in metres. They say nothing about what is normal.

**Children are measured lying down until they are two and standing from three on,** and either way in between. The
growth charts have a line for each, and the difference is a whole centimetre.
