# `openrunic-ui`

The design system: colours, type, marks, icons and every component the screens are made of. Bone
paper, espresso ink, and one terracotta that says where to press.

A component is a struct. A page fills in what it has, leaves the rest to `Default`, and draws it
inside `html!` of [`maud`](https://maud.lambda.xyz). What comes out is plain HTML that works without
a script. The browser program (`openrunic-client`) adds to it what HTML alone cannot do.

```rust
use maud::html;
use openrunic_ui::{Button, Card, HeadingLevel, Press, Size};

let vitals = html! {
    (Card {
        overline: "Vitals",
        title: "Blood pressure",
        level: HeadingLevel::H3,
        body: html! { p class="or-body" { "118 / 74 mmHg, in range." } },
        footer: Some(html! {
            (Button {
                label: "History",
                size: Size::Small,
                press: Press::Open("/patients/12/vitals"),
                ..Button::default()
            })
        }),
        ..Card::default()
    })
};
```

| Question                                | Entry point                                                 |
| --------------------------------------- | ----------------------------------------------------------- |
| How does it look, in every state?       | `cargo run -p openrunic-ui --bin openrunic-gallery`         |
| What are the fields of a component?     | `cargo doc -p openrunic-ui --open`; each says what it does  |
| What is the stylesheet of an app?       | `stylesheet(own_rules)`, the design system and then its own |
| What else does its server have to send? | `files()`: fonts, marks and the licences they come with     |
| Which icons are there?                  | `Icon::ALL`, or the page `Symbol: Set` of the gallery       |
| Where does the server put all of that?  | under `FOLDER`, which is where the components look for it   |

## Rules worth knowing

- **Terracotta is for actions and never for a status.** It says "press here", "you are here" or
  "this field has the focus". How something is going is said in olive, red, caramel or hazelnut,
  through the tones of `Badge`, `Alert`, `Toast`, `VitalStat` and `Progress`. `BadgeTone::Accent`
  marks what is new or special, and that is no status.
- **A colour never says something alone.** The word is always there, and icon and colour repeat it.
  `VitalStat` leaves out the icon of a state that has no words.
- **There is no colour outside the tokens.** The rules of an app say `var(--text-secondary)` and
  never `#8c5e3c`, not even in a gradient. Where none of them fits, propose one for
  `styles/tokens/colors.css`. A page has no `style` attributes either. Browsers ignore them here,
  because of the policy that the pages are sent with.
- **A row that is marked needs dark words.** `--surface-wash` over cream leaves every ink but
  `--text-ink` at 4.3 to 1, and 4.5 to 1 is asked for. Such a row says
  `--text-secondary: var(--text-ink)` for whatever stands in it.
- **A background alone draws nothing.** Systems with a high contrast mode take every background away.
  What has neither text nor an edge, such as the thumb of a `Switch`, gets a colour of the system
  under `@media (forced-colors: active)`.
- **Every control that shows only an icon has a name.** `IconButton::new` asks for it. The control
  that removes a tag says which tag. An icon that stands for a word says that word with
  `Symbol::label`.
- **Every word comes from the page**, in the language of whoever reads it (`openrunic-i18n`). The
  components say nothing by themselves but the name `openrunic`. So what only a screen reader says
  is a field as well, and nobody who looks at the page notices when it is empty: `tone_label`,
  `home_label`, `close`, and the `label` of a `Control`, of a row of tabs or of a navigation.
- **One primary button in a view.** The way back is a `Ghost` and stands first, the step itself
  stands last. `Danger` is for what cannot be undone, and a `Modal` asks first.
- **Depth is paper.** Bone is the page, cream a card, white a table or a field. A white card may lie
  in a cream one, and otherwise there are no boxes in boxes. At most one thing on a screen throws a
  shadow.
- **The look leaves things out on purpose.** No frosted glass, no noise or grain, and no gradient but the one at the
  edge of a table that goes on. No emoji. No runes or other northern motifs, in spite of the name, and no cross,
  caduceus or rod of Asclepius. A logo does not lie on a photograph without a solid panel behind it. A button, a row
  or a link that the pointer is on gets darker and never lighter, and nothing grows or bounces. There is no dark theme.
- **What has to stay is an `Alert`, what passes by is a `Toast`.** Something went wrong and somebody
  has to act: an alert.
- **A placeholder is no label.** It is gone with the first letter. If there is no room for a label,
  set `label_hidden`, and a screen reader still says it.
- **What is disabled says why**, in a sentence beside it. A link that cannot be followed has no
  address.
- **Codes are set in mono, and numbers that are compared stand under each other**: `mono` for an MRN
  or a FHIR id, in which every character counts, and `numeric` for a measurement or an amount.
- **Ids are made of names.** Fields and dialogs get an id by themselves, so two of the same name on
  one page need ids of their own: the field `reason` of the page and the one of the dialog in front
  of it.
- **Nothing depends on pointing at it.** There is no pointer on a phone. A tooltip repeats or adds,
  and whatever somebody has to know stands in the page.

## Actions

`Press` says what a button does: send its form, say which button it was, open an address, open a
menu. One with an address is a link and can be opened in a new tab.

```rust
use maud::html;
use openrunic_ui::{Button, ButtonVariant, Icon, IconButton, Press};

let actions = html! {
    (Button { label: "Sign note", icon: Some(Icon::PenLine), busy: "Signing", ..Button::default() })
    (Button {
        label: "Insurance",
        name: "Insurance for Testina Patientsson",
        variant: ButtonVariant::Secondary,
        press: Press::Open("/patients/12/insurance"),
        ..Button::default()
    })
    (IconButton {
        press: Press::Open("/patients/12/edit"),
        ..IconButton::new(Icon::Pencil, "Edit patient")
    })
};
```

## Fields

Label, hint and what is wrong belong to the field, so a screen reader says all three. What is wrong
says the fact first and then what to do.

```rust
use maud::html;
use openrunic_ui::{Checkbox, Choice, Input, InputKind, Radio, Select, Switch, Textarea};

let form = html! {
    (Input {
        label: "Systolic",
        name: "systolic",
        kind: InputKind::Number,
        suffix: "mmHg",
        value: "245",
        error: "This is above 220. Measure again, or say in the note why it is right.",
        ..Input::default()
    })
    (Textarea {
        label: "Reason for visit",
        name: "reason",
        max_length: Some(140),
        ..Textarea::default()
    })
    (Select {
        label: "Provider",
        name: "provider",
        options: vec![Choice::new("", "Everybody"), Choice::new("p1", "Dr. Okafor")],
        value: "p1",
        ..Select::default()
    })
    (Checkbox { label: "Include closed visits", name: "closed", ..Checkbox::default() })
    fieldset {
        legend { "Units" }
        (Radio {
            label: "Metric",
            name: "units",
            value: "metric",
            checked: true,
            ..Radio::default()
        })
        (Radio { label: "US customary", name: "units", value: "us", ..Radio::default() })
    }
    (Switch {
        label: "Remind me by email",
        name: "remind",
        hint: "One day before.",
        ..Switch::default()
    })
};
```

A switch is a check box to the form that sends it. Use it for what is on or off, and a check box for
what somebody confirms or picks out of many.

## Data

A `Badge` says how something is going, a `Tag` says what it is. A `Table` compares many records, and
a `DescriptionList` shows one. The `rows` of a table come first, and the compiler knows from them
what each `cell` gets.

```rust
use maud::html;
use openrunic_ui::{
    Badge, BadgeTone, Column, Description, DescriptionList, StatusTone, Table, Tag, VitalStat,
};

struct Reading {
    code: &'static str,
    value: u32,
}

let readings = [Reading { code: "8867-4", value: 88 }];
let chart = html! {
    (Badge { label: "Above range", tone: BadgeTone::Danger, ..Badge::default() })
    (Tag { label: "Cardiology", ..Tag::default() })
    (Table {
        rows: &readings,
        caption: "Readings of 12 August 2026",
        columns: &[
            Column {
                header: "Code",
                mono: true,
                cell: &|reading| html! { (reading.code) },
                ..Column::default()
            },
            Column {
                header: "Value",
                numeric: true,
                cell: &|reading| html! { (reading.value) },
                ..Column::default()
            },
        ],
        ..Table::default()
    })
    (DescriptionList {
        caption: "Patient",
        items: &[
            Description {
                term: "Name",
                value: html! { "Testina Patientsson" },
                ..Description::default()
            },
            Description {
                term: "MRN",
                value: html! { "OR-100482" },
                mono: true,
                ..Description::default()
            },
        ],
    })
    (VitalStat {
        label: "Heart rate",
        value: html! { "88" },
        unit: "bpm",
        state: StatusTone::Success,
        state_label: "In range",
        captured_at: "Today, 07:12",
        ..VitalStat::default()
    })
};
```

## Feedback

```rust
use maud::html;
use openrunic_ui::{
    Alert, AlertTone, EmptyState, Icon, IconButton, Progress, Toast, ToastTone, Tooltip,
};

let feedback = html! {
    (Alert {
        title: "Unverified source",
        message: "This record came from an outside clinic. Check it before you rely on it.",
        ..Alert::new(AlertTone::Caution, "Caution")
    })
    (Toast {
        title: "Record shared",
        dismiss_after: Some(6),
        ..Toast::new(ToastTone::Success, "Done")
    })
    (EmptyState {
        title: "No records yet",
        message: "Connect a clinic to see its records here.",
        ..EmptyState::default()
    })
    (Progress {
        value: Some(1284.0),
        max: 2000.0,
        show_value: true,
        ..Progress::new("Export")
    })
    (Tooltip {
        id: "format",
        label: "One record per line",
        trigger: html! {
            (IconButton { described_by: "format", ..IconButton::new(Icon::Download, "Export") })
        },
        ..Tooltip::default()
    })
};
```

A tooltip belongs to something that can have the focus, or nobody without a mouse ever reads it.

## Navigation

`SideNav` and `NavBar` need no script to open on a phone. A tab is a link to the same page with
another section open, so the server draws one section and not all of them.

```rust
use maud::html;
use openrunic_ui::{Footer, FooterColumn, Icon, Link, NavBar, SideNav, SideNavItem, Tab, Tabs};

let app = html! {
    (SideNav {
        items: &[
            SideNavItem::new(Icon::Calendar, "Schedule", "/schedule"),
            SideNavItem { count: 4, ..SideNavItem::new(Icon::FlaskConical, "Results", "/results") },
        ],
        active: "/results",
        label: "Main navigation",
        menu_label: "Menu",
        close_label: "Close menu",
        ..SideNav::default()
    })
    (Tabs {
        label: "Sections of the record",
        tabs: &[
            Tab { id: "summary", label: "Summary", href: "/patients/12", ..Tab::default() },
            Tab {
                id: "results",
                label: "Results",
                href: "/patients/12?tab=results",
                ..Tab::default()
            },
        ],
        selected: "results",
        panel: html! { p { "7.4 mmol/L" } },
        ..Tabs::default()
    })
};
let links = [Link { label: "Docs", href: "/docs" }];
let public_page = html! {
    (NavBar {
        home: "/",
        home_label: "openrunic, to the first page",
        links: &links,
        active: "/docs",
        label: "Sections",
        menu_label: "Menu",
        ..NavBar::default()
    })
    (Footer {
        note: "The open-source operating system for human health.",
        columns: &[FooterColumn { title: "Product", links: &links }],
        ..Footer::default()
    })
};
```

## Surfaces

A dialog is part of the page that the server draws when it is open. `close` leads to the same page
without it; Escape does what `close` does, and without `close` there is no way around the question.
A `Modal` asks something, a `Drawer` shows one record next to its list, and there are never two.

```rust
use maud::html;
use openrunic_ui::{Button, ButtonVariant, Control, Drawer, DrawerWidth, Modal, Press};

let back = Some(Control { label: "Close", press: Press::Open("/care-team") });
let question = html! {
    (Modal {
        title: "Revoke access for Dr. Amara Okafor?",
        description: "She will lose access to your records immediately.",
        alert: true,
        close: back,
        footer: Some(html! {
            (Button {
                label: "Cancel",
                variant: ButtonVariant::Ghost,
                press: Press::Open("/care-team"),
                ..Button::default()
            })
            (Button {
                label: "Revoke access",
                variant: ButtonVariant::Danger,
                form: "revoke",
                ..Button::default()
            })
        }),
        ..Modal::default()
    })
};
let record = html! {
    (Drawer {
        title: "Claim CLM-2041",
        close: back,
        width: DrawerWidth::Record,
        body: html! { p { "The payer has no referral on file." } },
        ..Drawer::default()
    })
};
```

## Marks and icons

```rust
use maud::html;
use openrunic_ui::{Glyph, Icon, Logo, LogoVariant, Symbol};

let marks = html! {
    (Logo { variant: LogoVariant::Horizontal, height: 28, ..Logo::default() })
    (Glyph { loading: "Loading the schedule", ..Glyph::default() })
    (Symbol::new(Icon::HeartPulse))
    (Symbol { label: "Verified", ..Symbol::new(Icon::ShieldCheck) })
};
```

`Glyph`, `Symbol` and a `Logo` without a theme take the colour of the text around them. An icon that
is missing is one more line in the table of `src/icon.rs`, in the order of the alphabet and with the
drawing exactly as [Lucide](https://lucide.dev) has it. openrunic draws no icons of its own.

The marks in `assets/logo` are copies of the approved artwork. **They are never redrawn, traced
again, stretched or given another colour**, and a new variant comes out of the design system.
`glyph.svg` and `lockup-horizontal.svg` have no colour of their own and take that of the text; the
others are bone on espresso and espresso on bone, and there are no more than these. Nothing here
uses `assets/icons`: the picture of the app and the one that others show when they link to openrunic
are the sources from which an app makes its raster images.

## Styles

`stylesheet` puts the rules of an app after those of the design system, so the app wins where both
say something. It names itself after its content, and so does every other file, so a browser may
keep them for as long as it likes.

```rust
use openrunic_ui::{FOLDER, File, files, stylesheet};

let styles = stylesheet(".chart__mark { mask: url('glyph.svg') center / contain no-repeat; }");
let address = format!("{FOLDER}{}", styles.name);
let served: Vec<File> = files().cloned().chain([styles]).collect();
```

A page writes with these, and with the tokens in `styles/tokens`:

| For                | Names                                                                                                                                                   |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Text, as a class   | `or-hero`, `or-h1`, `or-h2`, `or-h3`, `or-body-lg`, `or-body`, `or-small`, `or-caption`, `or-overline`, `or-mono`, and `or-editorial` for long articles |
| Said and not shown | `or-visually-hidden`                                                                                                                                    |
| Paper              | `--bg-page`, `--surface-card`, `--surface-field`, `--surface-data`, `--surface-inverse`                                                                 |
| Ink                | `--text-ink`, `--text-heading`, `--text-secondary`, `--text-decorative`, `--text-link`                                                                  |
| Status             | `--status-success`, `--status-neutral`, `--status-danger`, each with a `-wash` to lie on                                                                |
| Room               | `--space-1` (4 pixels) to `--space-10` (128 pixels)                                                                                                     |
| Edges and shadows  | `--border-hairline`, `--radius-sm`, `--radius-md`, `--radius-lg`, `--shadow-raised`                                                                     |

Everything is made for a phone first. From 768 pixels controls get their exact height and a dialog
no longer fills the screen; from 1024 pixels the side navigation is always there. On a phone every
control is at least 44 pixels high.

## What the browser program does

A page works without it, and each type says in its documentation what is missing then. The program
reads these attributes, which the components write:

| Attribute                                    | What happens                                                              |
| -------------------------------------------- | ------------------------------------------------------------------------- |
| `data-modal`                                 | The focus moves in and stays in, and goes back afterwards. Escape closes. |
| `data-close`                                 | This is what Escape presses, and a click beside a drawer.                 |
| `role="tab"`                                 | One stop for the Tab key; arrow keys, Home and End move along the row.    |
| `data-dismiss`, `data-dismiss-after`         | Takes a message away, at once or after so many seconds.                   |
| `data-busy`                                  | What a button says while its form is on its way.                          |
| `data-needs`                                 | Disables a button while there is nothing in the field it sends.           |
| `data-alone`                                 | Hides a button that a form needs only as long as it cannot send itself.   |
| `data-counter`, `data-grow`, `data-enter`    | Counts, grows and sends while somebody types.                             |
| `role="combobox"`, `data-filter`             | Moves through the options below a field, and shows those that match.      |
| `data-print`, `data-stop`, `data-slash-open` | Buttons that do nothing without it. They are hidden until it has loaded.  |
| `data-part`                                  | Says which part of a dictation, or of reading aloud, a control is.        |

A page that hides something with `hidden` can rely on it: no class here shows it again.

## The gallery

Every component in every state, each on a page of its own, at <http://127.0.0.1:6006/>:

```bash
cargo run -p openrunic-ui --bin openrunic-gallery
cargo run -p openrunic-ui --bin openrunic-gallery -- 127.0.0.1:0      # wherever there is room
cargo run -p openrunic-ui --bin openrunic-gallery -- --write FOLDER   # for any web server
```

It has no panel to change properties: a state that is not there gets a story. It does not load the program
that runs in the browser either, so what that adds, such as the arrow keys between tabs, is seen in the apps.

The first page has one link for each story, which says `Component: Story`. That is how
`crates/browser-tests` finds them, opens each, and asks axe about it. Only the text of something
disabled may have less contrast than the rest: it is drawn at 42 percent, and nobody can use it.

A new component goes into the module it belongs to, with its rules in `styles/components` and its
stories in `src/gallery/stories`. Add its texts to `everything` in `tests/ui/texts.rs`: that is
where each is given a text that would break a page if it were not escaped.

## Fonts

Bricolage Grotesque is for everything, Spline Sans Mono for codes, and Fraunces for long articles
only. They are never fetched from somebody else's server, because that would tell it who opens which
chart.

All three are under the SIL Open Font License 1.1, and Lucide is under the ISC licence. Both ask
that their text travels with them, so each `OFL-*.txt` and `ISC-Lucide.txt` is among `files()`. The
fonts may not be sold by themselves, and a changed one may not keep its name.
`BricolageGrotesque-variable.woff2` and `Fraunces-Italic-variable.woff2` were converted from the TTF
files of the original releases, which leaves outlines and axes as they are.
