# `openrunic-app-core`

What the staff app and the patient portal share: sessions, signing in, asking the API, forms, pages,
and somebody who tries them out in a test.

Both apps are servers that write HTML. A page is an ordinary `async fn`. Its first argument is the
`Visit`, which is whoever has signed in and at the same time the only way to the API. A form comes as
a `Change`, which nobody gets for a form of another website. Whatever goes wrong has a page of its
own. So the short way to write a page is the right one, and most of what could be forgotten cannot be
written.

```rust
pub(crate) async fn blank(visit: Visit) -> Answer {
    empty(&visit).await
}
```

`crates/web-front-desk` is a whole area written this way, and the crate to copy from. What it does not
need is in the tests of this crate. Every example below is taken from one of the two, and a test looks
whether it is still there.

## An area

An area is a crate, `openrunic-web-<area>`. It has

- one module for each screen, with what the address says at the top, the functions that serve it below
  that, and what they draw last,
- a function `pages()` with every address,
- `STYLES`, the rules of its own classes,
- its texts in `crates/i18n/languages/{en,es}/<area>.properties`.

```rust
pub fn pages() -> Router {
    Router::new()
        .route(roster::PATIENTS, get(roster::show).post(roster::search))
        .route(
            registration::NEW,
            get(registration::blank).post(registration::register),
        )
        .route(registration::CHECK, post(registration::check))
        // ...
}
```

It depends on this crate, on `openrunic-ui` for the components, on `openrunic-i18n` for the texts, and
on the crates of the API whose types it reads. It knows the address of a page in another area, and
nothing else about it. Three areas use a piece of another one, so that two pages say the same thing in the
same way: a note shows what the chart shows, payments use the money and the queue of the claims, and the
administration uses the shell of a report. How the app gets one more area is in the README of
`crates/web`.

## A page

```rust
    Ok(Page {
        description: say!(t, "patients.roster.description").to_owned(),
        actions: Some(register(t)),
        commands: Some(commands(t, search)),
        ..Page::new(say!(t, "patients.roster.title"), body)
    })
```

- **`Page::new(title, body)` is enough.** The title is the heading and the name of the tab. The other
  fields are the places that the frame has, and a place that is empty is not there.
- **`visit.t` is the language of whoever reads it.** Every text goes through `say!(t, "…")`, and a
  number of things through `counted!`. A text in quotes on a page does not pass the tests of this
  crate, in whatever crate it stands.
- **`visit.now` is the time,** and nothing else is. Times are written in UTC, and today is
  `Instant::from(visit.now).day()`. `openrunic_app_core::format` writes dates, ages, amounts and
  readings.
- **Two currencies are two amounts.** `format::sums` gives one sum for each, and `format::beside` writes them beside each
  other for a sentence.
- **A date in a list has its year when that is not this one:** `format::recent_date` and `format::recent_moment`. "12 Aug"
  about a value from last year reads as one of this summer.
- **Ask for everything first and draw then.** A table that is half drawn cannot wait for an answer. The compiler says so
  as "the trait `Handler` is not implemented".
- **The tab of a chart names the patient:** set `tab`. The heading of a page about something else says
  what it is about.
- **Everything somebody can see has an address,** except a name they look for.

What the address says is a struct with a default for everything. `Asked` reads it, and `address`
writes it. A value that somebody has typed wrong counts as not there, so an old bookmark shows the page
and not an error.

```rust
async fn visits(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
```

An identifier in the path comes as `Id`, and what is none is an address that does not exist.

## Ask the API

|                            |                                                                         |
| -------------------------- | ----------------------------------------------------------------------- |
| `visit.get(path)`          | one thing                                                               |
| `visit.find(path, &query)` | what matches, with the query struct of the API's own crate              |
| `visit.all(path, &query)`  | every page of a list, for a sum, a file, or medicines: never half of it |
| `visit.all_open(…)`        | the same without what is closed to whoever looks, and how much that is  |
| `visit.named(path, ids)`   | the names for the rows of another list, a hundred in one question       |

The path and the types are those of the crate of the API. Nobody writes them down a second time.

A list that grows or shrinks while `visit.all` reads it is read again from the beginning. When it has changed
five times in a row, that is a failure and not a list with a gap.

Hardly anybody may open every chart of a practice, and the API keeps a whole list back because of one that is closed.
So a page about many patients asks with `visit.all_open`, or with `leave_out_closed` in the `Paging` of `visit.find`.
Both say how many rows are missing, and the page has to say it as well: `closed(t, Closed::Charts, count)` draws the
line, with who can open them. A sum says what it is without, and nothing may say "there is nothing to do" while
something is closed.

```rust
    let found = visit
        .find::<Rows<PatientAnswer>>(path::PATIENTS, &search.query())
        .await;
```

Every one of them gives an `Answer`, and `?` is all there is to do about a failure. The page then says
what went wrong, with a button to try again where that can help. Somebody whose session is over signs
in and comes back. `failure.about(…)` says what it was that did not load. The words are for the staff. The frame
of an app for others finds what went wrong in `Page::failure` and where to try again in `Page::again`, and says it
in its own. With `Page::for_patients` the banner about the connection speaks to a patient.

```rust
    let patient = patient.map_err(|failure| failure.about("this patient"))?;
```

When the rest of the page is worth something without it, only that part fails:

```rust
    let body = visit.part(
        "this visit",
        found,
        |visited| html! { p { "Number " (visited.id) } },
    )?;
```

A list that did not come never looks like an empty one, because there is nothing to draw until there is
an answer.

To look at a page changes nothing. All that a page can tell the API is that somebody was shown something, such as a
message: `visit.seen(&read_message(id)).await`. The page stands without an answer to it.

## A list with pages

The number of the page stands in the address. The API says how many there are.

```rust
    let page = shown.page.map_or(1, NonZeroU64::get);
    let found: Rows<Visited> = visit
        .find(
            VISITS,
            &Paging {
                page,
                page_size: 25,
                ..Paging::default()
            },
        )
        .await?;
```

```rust
        nav aria-label="Pages" {
            @if page > 1 { a href=(other(page - 1)) { "Newer" } }
            @if page < found.page.total_pages { a href=(other(page + 1)) { "Older" } }
        }
```

A table is `openrunic_ui::Table`, and below it stands how much of the whole somebody sees, in the
numbers of the API. The list of patients shows both.

## Look for somebody

No address holds a name, because it stays behind in the history of a computer that others use too. So
whatever searches for people is a form that posts its words and gets the page back. `live` sends it
while somebody types.

```rust
                (PostForm {
                    live: PATIENTS,
                    ..PostForm::new(t, &form, PATIENTS, html! {
```

```rust
pub(crate) async fn search(change: Change<Search>) -> Answer<Reply> {
    change.ask(page(&change, &change.values).await?)
}
```

`change.ask` shows a page as the answer to a form that has changed nothing. What such a page asks for
goes through `form.part` in place of `visit.part`, so that trying again sends the same words. A search
for things, such as a medicine, can be a `<form method="get">`.

## A form

What somebody types is a struct. It says every field of the form and every button with a value, it has
a default for all of them, and its names are those of the API.

```rust
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Draft {
    pub mrn: String,
    pub given_name: String,
```

The form is drawn from it. `field!` gives a control its name, its id, what was typed, and what is wrong
with it. It does not compile for a field that the struct does not have.

```rust
        (Input {
            required: true,
            autocomplete: "off",
            ..field!(form.given_name).input(say!(t, "patients.field.given"))
        })
```

`select`, `radio`, `checkbox`, `switch`, `textarea` and `hidden` work the same way. `option` is one of
several that may all be ticked, for a list such as `Vec<Uuid>`, `rows!` is for the lines of an order, and
`draw` for a control that is none of them. A form is written with `PostForm`.
There is no other way to one that posts: it lists the mistakes above the fields, with a link to each, and
says what the program in the browser needs. The page that comes back starts with that list. A form with a
single field has none, and the cursor is in the field.

```rust
    let body = html! {
        (PostForm {
            live: CHECK,
            kept: true,
            class: "or-register",
            heading: say!(t, "patients.register.errorSummaryTitle"),
            ..PostForm::new(t, form, NEW, fields)
        })
    };
```

In a list that can lose a row, each row has an `id` with what it is about, and so have its fields:
`line.known_as(number)`. What somebody chooses in one of them then stays there when another one is gone.

Checking it gives what the API is to have, or the mistakes. Then there is no way to send something that
nobody has checked.

```rust
    fn checked(&self, t: Language, now: Timestamp) -> Result<NewPatient, Mistakes> {
```

```rust
        if typed(&self.given_name).is_empty() {
            mistakes.at(name!(self.given_name), say!(t, "patients.validation.given"));
        }
```

The function that gets the form gives one of three answers: the same page with what is wrong, the page
with a question, or another page with a message.

```rust
    let new = match draft.checked(change.t, change.now) {
        Ok(new) => new,
        Err(mistakes) => {
            let form = change.form(&mistakes).named(FORM);
            return change.again(&mistakes, page(&change, &form, known, false).await?);
        }
    };
```

```rust
    match change.post::<PatientAnswer>(path::PATIENTS, &new).await {
        Ok(patient) => change.done(NEW, registered(change.t, &patient)),
        Err(mistakes) => {
```

- **An address of the API that needs no words** gets `&()`.
- **What the API has against it comes back as `Mistakes` too.** What names a field stands at that field,
  and the rest above the form.
- **Everything typed is still there,** whatever the API has answered, except a password. When the session is
  over, or a `?` ends it before the form is drawn again, it is gone, unless the form has `kept: true` (see below).
- **Nothing says that it is done before the API has said so.** What cannot be done yet has no button, and
  the page says that too.
- **No answer is not a refusal.** The page says that it is not certain whether it was saved. Never
  write "not saved" yourself.
- **What was not there is named by the API,** in its own words: "No such patient."
- **After a change comes another page,** so that loading it again changes nothing. To answer a form with
  a page that would do it again is an error that the first test finds.
- **`change.go` leads on without a word.** It is for a button that saves on the way to somewhere else, when
  there was nothing to save.
- **A form for a record says which one** in its address or in a hidden field. What says only in which state the page
  has seen the record goes into `field!(form.seen).version()`. What somebody types while the form is being saved is
  still in it when the same page comes back.
- Mistakes in a line of a list go into the whole with `mistakes.within("lines", row, …)`.

When every row of a list has a form, each of them needs an id, and its fields get theirs from it.

```rust
            @let id = format!("letter-{}", which.letter);
            @let form = Form::new(which).named(&id);
```

A form that says something about a field as soon as somebody has left it has `live: ADDRESS`. The
function at that address changes nothing and draws the same page.

```rust
    let form = change.form_so_far(&mistakes).named(FORM);
    change.ask(page(&change, &form, known, false).await?)
```

A text that somebody works on for long has `saves: true`. The program in the browser then sends it while they type,
again whenever that did not work, and before they leave the page. What arrives has to be kept as a draft that they
can still change. `kept: true` is for every other form that nobody wants to fill in twice: when the session ends
before it is sent, the answer is a page that still has everything, and sends it once they have signed in again. The
same page comes when something that the form needs cannot be read for a moment, and it can be sent again at once.
When the API was asked to save something before that and has not said no, it may be saved already. The page then says
that nobody knows, and what is sent again saves nothing by itself: the form comes back as it was typed, and whoever
typed it looks at the record before they press the button once more.
Nobody else can read it there or send it. It keeps what somebody sends: after fifteen minutes without a key or a press
the program in the browser empties the page, and a form that does not save itself is gone. A page that answers with
less than all of it while somebody types asks `change.is_sent_again()`, because what comes from there needs the whole
page.

`form_so_far` keeps quiet about the fields that nobody has come to yet. Once the form was sent and came
back, every field speaks, and what is put right goes away while somebody types. What the API has said
stays until the form is sent again, and so does a dialog that asks.

## A dialog

There are two kinds, and neither needs a script.

**One that is opened** from a list has an address, and the page draws it over the list. To close it is a
link to the page without it.

```rust
        (Drawer {
            title: "Visit",
            body,
            close: Some(Control { label: "Close", press: Press::Open(list) }),
            ..Drawer::default()
        })
```

**One that asks** before something is done is part of the form. The buttons send a step, and the page
that comes back has the question in it.

```rust
pub(crate) enum Step {
    /// The one above the form: it asks whether all of it is right.
    #[default]
    Review,
    /// It is right.
    Confirm,
```

```rust
        (Modal {
            alert: true,
            width: ModalWidth::Decision,
            title: say!(t, "patients.register.confirmTitle"),
```

While a question is open the form behind it cannot be read. So it repeats what counts, and has
`form.summary(t)` in it for what the API says.

## A message

What was done is said on the next page, once. It repeats what the API has recorded, and not what was
typed.

```rust
fn registered(t: Language, patient: &PatientAnswer) -> Message {
    let (name, mrn) = (patient.name.full(), format::mrn(&patient.mrn));
    let text = say!(t, "patients.register.toastMessage", name = name, mrn = mrn);
    Message {
        link: Some(Link::new(say!(t, "patients.register.findTime"), FIND)),
        ..Message::done(say!(t, "patients.register.toastTitle"), text)
    }
}
```

What can be taken back has an `undo` in place of the link. It is a button that sends a form.

```rust
    let undo = Undo {
        label: "Undo".to_owned(),
        address: "/both/back".to_owned(),
        fields: vec![("letter".to_owned(), letter.clone())],
    };
```

A message waits for the page it belongs to for one minute, and nobody else sees it. It is said there even if nothing
else of the page has come. It goes by itself after
five seconds, and one with something to press stays until somebody goes on. What somebody has to act on is an
`Alert` on the page itself.

## A file

```rust
    Ok(Reply::file("visits.csv", "text/csv; charset=utf-8", table))
```

`visit.all` reads all of the list or fails, and `format::csv` writes a cell that a spreadsheet would
calculate as text. The name of a file has no name of a patient in it. The link to it is `Press::Download`.

## An answer that comes bit by bit

For the assistant. `change.stream` asks, and `events.next` gives one event after the other.

```rust
    if change.takes_pieces() {
        return change.pieces("#answer", "this answer", async move |pieces| {
            pieces.replace_if_stopped("#state", html! { "Stopped." });
            pieces.replace_if_lost("#state", html! { "Lost." });
            while let Some(said) = events.next::<Said>().await? {
                pieces.append("#answer", html! { (said.text) });
            }
            pieces.replace("#state", html! { "Done." });
            Ok(())
        });
    }
```

Without the program in the browser the same answer is one page when all of it is there. A piece is HTML
that `html!` has escaped, like everything else.

The form with the question has `stream: true`, otherwise the program asks for a page. In a test
`visitor.takes_pieces()` is somebody who has the program, and `visitor.stops_at("The last visit")`
somebody who stops the answer there.

## A command

What a page can do is in the command palette as well, under the words that others use for it.

```rust
        (Command {
            words: say!(t, "patients.command.clearSearch.keywords"),
            ..Command::new(
                "clear-search",
                Icon::X,
                say!(t, "patients.command.clearSearch"),
                Press::Open(&same_view),
            )
        })
```

## A page for everybody

A page that needs no session takes a `Guest`, and its address stands in `App::open`. Every other address
leads to signing in, also one that does not exist. A page that search engines may show sets `public`.
Signing in takes an `Entry`, the only one that can begin a session.

## Styles

The classes are those of `openrunic-ui`, and `or-<area>-…` for what is only there once. The rules are in
`styles.css` beside the pages. Colours, sizes and distances are the variables of the design system. No
page has a `style`, because browsers are told to ignore it.

## Tests

A test does what a person does. It opens an address, fills in what has a label, presses what has a name,
and reads the page as a screen reader would. So it breaks when somebody could not go on, and not when a
class gets another name.

**An API that says what the test wants** is for what a page shows:

```rust
async fn a_list_that_did_not_come_says_so_and_is_asked_for_once_more() {
    let (api, _, mut visitor) = stand_in().await;
    api.says("GET", PATIENTS, 500, &json!({}));
    visitor.open("/patients").await;
    assert_eq!(visitor.status(), 200);
    visitor
        .find(Role::Alert)
        .says("The server could not answer");
```

- `api.answers(…)` is a 200, `api.says(…)` any status, and `api.is_silent(…)` no answer. What was said
  last counts. What the page asks for and no test has said is an error that names it.
- `api.took("POST", path)` is the last question of that kind, with `.json()`, `.address` and `.token`.

**The API itself on the demo practice** is for what is saved. The practice belongs to this test alone.

```rust
    let question = visitor.find(Role::AlertDialog.named("Register this patient"));
    question.says(
        "Create a record for Kai Mockstrom, born 1991-02-17, under OR-775500. The record becomes bookable \
         immediately.",
    );
    assert!(
        desk.with_number("OR-775500").await.is_empty(),
        "nobody has said yes yet"
    );

    visitor.press(REGISTER).await;
    visitor.finds_no(Role::AlertDialog);
```

It is slower, because it lays out a whole practice, so one test for each thing that is saved is enough.
The clock of a page stands at 12 August 2026, 10:20, in the middle of the day of that practice, until
`server.passes(…)`. What the API writes has the time of the computer, on the day that all tests live on.

**What to look for:**

- `visitor.find("Family name")` is the one thing of that name that can be used. There is none, or there
  are two, and the test says what is there instead. `Role::Row.named("OR-100482")` says what it is, and
  `.within(Role::Row, "…")` where it stands. A link above a form that leads to a field means the field.
- `sees` and `does_not_see` read the text of the page, without what is hidden. `finds_no` is for a
  control.
- `visitor.find("Email").mistake()` is what is wrong with a field, and `.value()` what is in it.
- `fill`, `choose`, `tick` and `press` do what somebody does with a field, a list, a box and a button.
- `visitor.leave("Given name")` is what `live` waits for, and `press_enter` is Enter in a field.
- `visitor.press_twice("Take payment")` sends the same form twice, as a double click does without the program.
- While a dialog is open, nothing behind it can be reached.
- A command of the page is a `Role::Option`, as in the palette.

Every page that a visitor gets is checked besides: that no id is there twice, that every field and
picture has a name, that the cursor is wanted in one place, that no link leads to a place that is not
there, that no browser has to repair the HTML, and that the token is not in it.

A test that has never failed proves nothing. Break the page once and look whether it notices.

## What nobody has to think of

This crate does it for every page, and there is no switch for it:

- Who has not signed in, or not for a quarter of an hour, is sent to sign in, and comes back to the page.
- Who did not get in at the sign-in server is told whether it did not work or did not answer, and the next attempt
  still leads to the page they wanted.
- A form that did not come from a page of this server changes nothing.
- A change goes out under the name on the page. When somebody else has signed in since, nothing is changed and the
  answer says so, and a form with `kept` or `saves` waits for whoever has typed it.
- An address with a slash too many, such as `/patients/`, leads to the page without it.
- Whoever signs out stays signed out. What is still on its way by then leaves nothing in the browser.
- A page that somebody has left open signs out nobody but them. When its time runs out and somebody else has signed in
  since, it stays dark until somebody looks at it, and then leads to the first page of whoever is there now.
- The token of the API stays on the server. The browser has a cookie that only this server can read.
- Pages of a session are not kept by the browser, so "back" shows nothing after signing out. A page that was left open
  in another tab leads to sign in as soon as somebody comes back to it.
- A page may only run what comes from this server, and no other website can show it inside its own.
- A panic takes one page with it. It says a number that is in the log, too.
- The log has addresses without what is after the `?`, and never a name, a form or an answer. When the API or the
  sign-in server could not be reached, it says why.

## Settings

| Variable                                                                                  |                                                                           |
| ----------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| `SESSION_COOKIE_SECRET`                                                                   | The key of the sessions. Without it the app does not start                |
| `OPENRUNIC_API_INTERNAL_URL`                                                              | Where the API is. `http://localhost:4000`                                 |
| `HOSTNAME`, `PORT`                                                                        | Where the app listens. `0.0.0.0`, and the port that the app names         |
| `OPENRUNIC_ENV`                                                                           | `production`, or `development` for a laptop: it needs no https and no key |
| `OPENRUNIC_DEMO_MODE`                                                                     | `true` makes it a demonstration that anybody may look at                  |
| `OIDC_ISSUER`, `OIDC_CLIENT_ID`, `OIDC_REDIRECT_URI`, `OIDC_CLIENT_SECRET`, `OIDC_SCOPES` | The sign-in server of the practice                                        |
| `OPENRUNIC_HOSTED_VOICE_ENDPOINT`, `…_AGREEMENT`, `…_LANGUAGES`                           | A service that reads aloud, once there is an agreement with it            |

`OIDC_ISSUER` begins with `https://`, unless the sign-in server runs on this computer. With another address signing in
there is not offered, and the log says so. What the sign-in server publishes about itself is held to the same, before
anybody is sent there.

An app is an `App` and one line:

```rust
fn main() -> ExitCode {
    openrunic_app_core::run(openrunic_web::app(), 3000)
}
```
