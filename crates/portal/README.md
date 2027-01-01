# `openrunic-portal`

The patient portal: the frame around every page, the way in and out, the first page, appointments,
messages and bills. An area that is bigger has a crate of its own, whose name begins with `openrunic-portal-`:
the health record with the forms is in `openrunic-portal-record`, and the assistant in `openrunic-portal-assistant`.

The people here are patients. They are often on a phone and often unwell, and some of them read for a child or
a parent. Whoever changes something here writes for somebody who sees the page for the first time.

- **Plain words.** No shorthand of a clinic, and nothing that has to be looked up.
- **Calmer than the staff app,** and with less on a page. What the staff needs in one look is too much here.
- **"Ask your care team" is an answer,** when it is the honest one, with the way to do it. Nothing here
  reads like advice, a diagnosis or a score.
- **One record, and it is theirs.** Whose it is comes from who has signed in, never from an address or a form.

How a page is written is in the README of `crates/app-core`. This is about what is here.

| Module         |                                                                    |
| -------------- | ------------------------------------------------------------------ |
| `sections`     | every section: its address, its name, and its words for a failure  |
| `frame`        | whose record it is, the navigation, the heading, the last lines    |
| `sign_in`      | the page for signing in with the token of the care team            |
| `home`         | the first page: what needs attention, and nothing louder than that |
| `appointments` | what is booked and what has happened                               |
| `messages`     | the conversations with the care team, and the box to answer in     |
| `bills`        | the statements, and the lines of one of them                       |
| `words`        | facts, days, times and amounts as a patient reads them             |

## Run it

It needs an API. This starts the portal at <http://localhost:3300> for a laptop, where the page for signing in
has a button for the patient of the demo practice:

```sh
OPENRUNIC_ENV=development cargo run -p openrunic-portal
```

`openrunic-portal health` asks a server that is running whether it draws pages. The settings are in the README
of `crates/app-core`.

## Add an area

1. Name the crate in `Cargo.toml`.
2. Merge its pages and add its styles, in `src/lib.rs`:

   ```rust
           pages: Router::new()
               // …
               .merge(openrunic_portal_record::pages()),
           // …
           styles: &[include_str!("styles.css"), openrunic_portal_record::STYLES],
   ```

3. Look whether `src/sections.rs` has its section. The navigation, the line above the heading and the words for a
   page that did not load all come from there, so a page of a section says none of them itself.

A page fills in the title, the sentence below it (`description`) and the body. The frame writes the heading, so a
body begins with `h2`. What does not come from the API is returned with `?`, and the frame says it in the words of
the section.

## Who may see what

**There is no patient in an address, and none may ever be.** The API knows whose record it is from the session. The
pages for one conversation and for one statement look for the number in the list that the API gives for this patient. What
is not in that list is not there, whoever it belongs to, and the page for it is the one for an address that somebody
has made up. `tests/portal/own_record.rs` goes through all of it with the API itself behind the pages, and with a second
patient in the practice.

**The name at the top is that of the patient** and not of whoever has signed in, because somebody may be here for
somebody else and has to see whose record is open.

**Whoever works at the practice is not let in.** The page for signing in asks the API for the patient behind a token
before there is a session. It says the same for a token that nobody has and for one of the staff, and it does not blame a
token when it was the API that did not answer. A blank before or behind a token comes along when somebody copies it, and is
taken away first.

## Decisions somebody would otherwise undo

**What the practice does not take here is not offered.** There is no button for asking for an appointment, for moving or
cancelling one, and for paying: no page of the practice answers such a wish, and nothing takes the money. A button that
has to fail costs somebody who is unwell more than its absence.

**Below zero, the practice owes the patient.** An amount says so with the word credit, and never with a minus, which is
easily overlooked. The first page calls nothing due that is not: a balance of zero or below says that there is
nothing to pay, and statements in several currencies are not added up. The API leaves the amount on a statement that
was paid, so it is `left_to_pay` in `src/bills.rs` that says that nobody owes it any more. Whoever adds up what is left on
two statements about the same visit comes to more than the first page says, so the earlier of them says what is on a later
one as well.

**Nothing on the first page is red.** A balance and a form that is not filled in yet are ordinary. Red is for a value
outside of its range, in the health record.

**A page that failed has words of its own.** What `crates/app-core` says then is for the staff, who can ask an admin for
another role. `frame::failed` says it for a patient, and leaves out why. The banner for a lost connection does the
same, because the frame and the page for signing in say `for_patients`.

**The frame survives an API that does not answer.** It asks for the name and for the tools of the assistant with
every page. When one of them does not come, its place is empty and everything else is there. An assistant that is not
there has no tab, because a tab that leads to an error is worse than none, and its address is one like any other that leads
nowhere.

**What somebody has sent stays with them until the API has it.** It comes back when the message was not taken, when no
answer came, when the conversations did not load either, when the practice closed the conversation in between, and when
the session was over. Without an answer the page says that it is not certain whether the message was saved, because it
is not. Only a refusal is a reason to say that it was not sent.

**A link that comes from outside opens only if it leads to a website.** The addresses for a video call and for the way to
the practice are not written here, and without one that can be opened there is no button.

**The box says that it is not for emergencies above itself,** where somebody reads it before they write, and the last lines
of every page with the navigation say it as well.

**What the practice has said is read once its conversation was open.** The page tells the API, and stands also when the
API does not take it: then the message is new again the next time. The conversation that is open has no mark, because
somebody is reading it.

**The button into a video call does not let anybody in by itself.** Each person has a link of their own, which the
practice sends them, and that stands beside it.

**There is one navigation for every width.** On a phone the same links stand at the lower edge. Two of them would be read
out twice. What appears at that edge, such as the message about something that was done, stays above it:
`--portal-bar` in `src/styles.css` is how high it is.
