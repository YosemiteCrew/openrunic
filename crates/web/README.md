# `openrunic-web`

The app for the staff: the frame around every screen, the command palette, and the way in and out. The
screens are in the crates whose names begin with `openrunic-web-`, one for each area.

How a page is written is in the README of `crates/app-core`, and `crates/web-front-desk` is the area to
copy from. This is about what is here.

| Module       |                                                       |
| ------------ | ----------------------------------------------------- |
| `frame`      | the rail, the top bar, the breadcrumb and the heading |
| `navigation` | every area and every screen that somebody can go to   |
| `palette`    | the command palette, with the patients                |
| `front_door` | `/`, and the addresses that are open to everybody     |
| `sign_in`    | the page for signing in                               |

## Run it

It needs an API. This starts the app at <http://localhost:3000> for a laptop, where one signs in as
somebody of the demo practice:

```sh
OPENRUNIC_ENV=development cargo run -p openrunic-web
```

`openrunic-web health` asks a server that is running whether it draws pages. The settings are in the
README of `crates/app-core`.

## Add an area

1. Name the crate in `Cargo.toml`.
2. Merge its pages and add its styles, in `src/lib.rs`:

   ```rust
           pages: Router::new()
               // …
               .merge(openrunic_web_front_desk::pages()),
           styles: &[
               include_str!("styles.css"),
               // …
               openrunic_web_front_desk::STYLES,
           ],
   ```

3. Look whether `src/navigation.rs` leads to its screens. The rail and the palette both read that
   list, so a screen that is in it can be found. It is in the order of today, and an address in it whose
   screen does not exist yet leads to a page that says so.
4. Say in `tests/web/screens.rs` what the tab of a new screen is called. That test opens every screen
   that the palette leads to, with the whole API behind it, so it needs the Postgres that the tests of
   the API need.

An address belongs to one area. When two areas name the same one, the server does not start, and the
tests say which it was.

A page that somebody can read who has not signed in stands in `OPEN` in `src/front_door.rs`, letter by
letter. There is no pattern on purpose: what only looks like a public page is none.

## What a page can put into the frame

The fields of `openrunic_app_core::Page` are the places. `controls` is left of the palette in the top
bar, `actions` beside the heading, `rail` in the column at the right, and `commands` last in the
palette, below the screens. A place that is empty is not there.

Something that belongs to every page, such as the assistant, is not a field of a page. It is in
`frame::around`: what opens it stands in the top bar before the button of the palette, and what is opened
beside `main` in `.or-app__body`. The frame asks the API whether there is an assistant, and an API that
does not answer must not take the page with it, nor a conversation that is open there.

`navigation::screen` gives a name to what somebody has open: the place in the navigation, and the record
that the address is about. The assistant stays open for as long as that name is the same.

## The palette

It opens with a button, or with Cmd or Ctrl and K. The areas and the commands of the page are in it from
the start, and the program in the browser finds them without asking. Patients come from the server,
which gets what was typed in the body of a request and never in an address. Without the program the same
field leads to a page with the same results.

The letters of what somebody types may stand apart in the name of a screen, so "fesh" finds "Fee sheet": all that comes
of a wrong one is another page. A command that does something or saves a file is only found when what is typed stands in
its name or its other words as it is.

## Sign in

- **At the sign-in server of the practice,** when the settings name one. That is the way for everybody who
  works in a practice. When it does not let somebody in, or does not answer, the page for signing in says so.
- **As somebody of the demo practice,** on a laptop and in a demonstration: with a button, or with the token
  of that person in the field. Everywhere else nobody is offered, and these tokens are refused like any other.

What somebody may do is what the API says. The page never says why a token was not taken, and it does not
blame a token when it was the API that did not answer.
