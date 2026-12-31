# `openrunic-browser-tests`

What only a real browser can show: that the working day of a practice can be walked from the first booking to
the last payment, that nothing runs out of a page on a telephone, that every component keeps the accessibility
rules, and that what a page says about speech is what the browser can do.

```sh
cargo run -p openrunic-browser-tests              # everything
cargo run -p openrunic-browser-tests -- phone     # what has this word in its name
cargo test -p openrunic-browser-tests             # the harness itself
```

It needs Chrome or Chromium, `curl` and `tar`, and in `DATABASE_URL` the Postgres that
[`crates/database`](../database/README.md) is tested with. It serves both apps itself, walks through them and leaves
nothing running. What it saw is in `target/browser-tests`: `report.json`, and for each test that failed a picture, the
words of the page and the steps up to there.

| Suite            | Where                                  | What                                                                                                |
| ---------------- | -------------------------------------- | --------------------------------------------------------------------------------------------------- |
| `clinical-day`   | desk, tablet, phone                    | A scene for each act, from booking to the audit trail, with the axe rules.                          |
| `layout`         | desk, tablet, phone                    | The rail beside a screen, the rows of the inbox, bars to compare, and fields of a different height. |
| `staff`          | desk, tablet, phone                    | Signing in on the page, the assistant beside a chart, two people at one entry, and what Enter adds. |
| `portal`         | 1280 by 720                            | Being signed in and out, dictation, and reading an answer aloud.                                    |
| `portal-answer`  | phone, and a desk at 200 %             | An answer of the assistant arrives inside the window.                                               |
| `portal-layout`  | desk                                   | What may be broken over two lines and what may not.                                                 |
| `portal-screens` | desk, phone, and 320 pixels in Spanish | No screen is wider than the window, whatever the record holds.                                      |
| `components`     | desk, phone                            | Every example of the design system's gallery, with every axe rule.                                  |

It ends with 0 if everything was well, with 1 if a page was wrong, and with 2 if nothing can be said, because there is
no browser, no database or no gallery, or the accessibility rules could not be fetched. Nothing is skipped in silence:
what this computer cannot do, such as speaking when it has no voice, is named, and in the pipeline (`CI=true`) it fails.

`OPENRUNIC_E2E_BROWSER` names another browser than the one that is installed in the usual place, and
`OPENRUNIC_E2E_GALLERY_URL` the gallery of the design system. Without that no component is looked at.

## The gallery

The list of components is read from the page, so an example is tested as soon as it is listed. The page has a
link for each example, called by the component and the example: `Button: Primary`. Behind the link is a page with
that example and nothing else, on the ground it is made for. An example that shows nothing fails. One about a
narrow place puts itself into an element with `data-testid="overflow-wrapper"`, and fails when it runs out of it. If
it is called `No overflow ...`, it fails as well when there is no title and no value in that place.

A web server may have the gallery, or a folder. Nothing has to run for the second:

```sh
cargo run -p openrunic-ui --bin openrunic-gallery -- --write target/gallery
OPENRUNIC_E2E_GALLERY_URL="file://$PWD/target/gallery/index.html" \
  cargo run -p openrunic-browser-tests -- components
```

## Writing a test

A test reads like somebody telling what they do. Elements are found the way people and their screen readers find
them, by role and name, by label or by text; a class is the last resort. Every step waits until it can be done,
and says what was there instead when it cannot. Nothing of a page is looked at before its stylesheets have come,
because a browser does not draw it before that either.

```rust
page.press(&button("Find available"))?;
page.press(&button(matching(r"^Book \d\d:\d\d with")).first())?;
page.sees(&dialog("Book appointment"))
```

- **Exactly one element fits**, or the step fails and lists them. A second "Save" that appears one day should be
  noticed, and not pressed or passed over by chance. `.first()` and `.inside(..)` say what is meant.
- **What cannot be seen is not there**, whether it is hidden, has no size, or is inside something transparent. To be
  gone, something with a name must not be read out by a screen reader either.
- **What nobody expected fails as well**: an error in the console, a script that throws, a request that fails or
  is answered with 400 or more. A test that is about such a thing says so with `tolerates`.
- **Somebody whom the browser asks before it leaves a page** leaves it. `stays_when_asked` is for a test in which they
  do not.
- **A broken accessibility rule fails at the end** and not at once, because the day behind it is worth knowing
  about, too. `Wanted::tolerated` takes a rule together with the reason, and both are in the report.

## Decisions somebody would otherwise undo

**The walks are a program and no part of `cargo test`.** They take minutes, and whoever changes one crate should not
wait for them. `cargo test` has the harness.

**Each scene has a practice of its own**, with its own database, in the middle of the same morning. A scene that fails
takes no other along, they can be run alone and in any order, and nobody has to undo what a test has done. The last
one is played by several people in one practice, and then an administrator reads in the audit trail what each did.

**The apps are served by the program that tests them**, not started. So the day is the one the practice was made for,
whatever the date is, and a session is there without somebody signing in for each scene. One scene does sign in on the
page. That the programs start is tested by the crates of the apps, and by the installation in the pipeline.

**The portal has a stand-in behind it instead of the API.** These tests are about what a browser makes of a record with
a word of 256 letters in every field, and of a voice service that refuses. No practice has that.

**The browser is driven by a small client of our own.** Fewer than fifty commands go to it over a pipe. The crates
that exist bring between 110 and 150 others, and what takes the work here would still be ours: finding by the
accessibility tree the way people are told of a page, and saying what was there instead. What it asks inside a page
is a line of JavaScript in the Rust sources, because the protocol of the browser takes nothing else.

**The accessibility rules are fetched, not kept.** They are axe-core, a library in JavaScript that others write. It
comes from the npm registry and runs in the pages that are tested, and nothing that openrunic ships has it.
`src/accessibility.rs` names the version and its checksum. A run that cannot have exactly these rules ends with 2.

**Nothing outlives a run**, whatever becomes of it. A small program stands between a run and its browser. As soon as the
run is gone, also when somebody killed it, that program ends the browser with everything it has started, and removes its
folder. A browser does not end by itself when its connection closes: on a Mac, Chrome 159 was still there a quarter of an
hour later. The program is the build script of this crate, which says why.

## How the harness is tested

`cargo test` drives the same browser through pages made up for one test each: that the right element is found and
the wrong one is not, that a step waits and what it says when it gives up, that a mouse, its wheel and the keys do
what they do in a hand, that a page that is broken fails, and that a run leaves behind what somebody needs who was
not there. What the portal is answered with is read by the API's own types, so it is something the API can say.
