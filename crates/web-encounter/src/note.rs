//! The note of a visit while somebody writes it.
//!
//! It is one form. While somebody types, the program in the browser sends it again and again and the server keeps what
//! is there as a draft; without the program a button does the same. Whatever happens on the way, the answer has
//! everything in it that was typed.

use jiff::tz::Offset;
use maud::{Html, html};
use openrunic_api_clinical::notes::{NoteAnswer, Seen};
use openrunic_api_clinical::path;
use openrunic_api_core::Nothing;
use openrunic_app_core::{
    Answer, Change, Command, Failure, Form, Id, Message, Mistakes, Page, PostForm, Reply, Tone,
    Visit, address, field,
};
use openrunic_database::tables::clinical::NoteState;
use openrunic_i18n::{Language, say};
use openrunic_ui::{
    Alert, AlertTone, Badge, BadgeTone, Button, ButtonVariant, Card, Control, EmptyState, Icon,
    IconButton, IconButtonVariant, Modal, ModalWidth, Press, Size, Symbol,
};
use uuid::Uuid;

use crate::around::Around;
use crate::commands::COMMANDS;
use crate::draft::{Draft, Kept, SECTIONS, Section, Step, is_closed, keep, more_in, text_of};
use crate::signed::{self, Open};

/// The address of a note. The number in it is that of the note, although the address has the name of the visit.
pub(crate) const NOTE: &str = "/encounters/{id}";

pub(crate) fn address_of(note: Uuid) -> String {
    format!("/encounters/{note}")
}

/// The id of the form, and the beginning of the ids in it.
const FORM: &str = "note";

/// What somebody signs. The words go into the record, so they are the same in every language: whoever signs has to
/// read what the record will say.
pub(crate) const ATTESTATION: &str =
    "I attest that this note records the care I provided at this visit.";

pub(crate) async fn show(visit: Visit, Id(id): Id) -> Answer {
    open(&visit, id, Open::Nothing).await
}

/// The page of a note. `also` is what is open on it when it is signed, and means nothing before.
pub(crate) async fn open(visit: &Visit, id: Uuid, also: Open) -> Answer {
    let t = visit.t;
    let about = |failure: Failure| failure.about(say!(t, "encounter.boundary.subject"));
    let note: NoteAnswer = visit.get(&path::note(id)).await.map_err(about)?;
    if note.state == NoteState::EnteredInError {
        return Ok(nothing(t));
    }
    if is_closed(&note) {
        return signed::show(visit, &note, also).await;
    }
    let around = Around::of(visit, &note).await;
    if !around.may_write() {
        return Ok(framed(t, Some(&note), &around, read_only(t, &note)));
    }
    let draft = Draft::of(&note);
    let form = Form::new(&draft).named(FORM);
    Ok(page(visit, id, &form, Some(&note), &around, &Said::Nothing))
}

/// A note that was entered in error was never a part of the record, so the visit has none.
fn nothing(t: Language) -> Page {
    let body = html! {
        (EmptyState {
            title: say!(t, "encounter.empty.title"),
            message: say!(t, "encounter.empty.message"),
            ..EmptyState::default()
        })
    };
    Page::new(say!(t, "encounter.title"), body)
}

/// Somebody types, saves, or wants to sign.
pub(crate) async fn write(Id(id): Id, mut change: Change<Draft>) -> Answer<Reply> {
    let has_chosen = change.values.insert_chosen().is_some();
    if change.values.step == Step::Confirm && !is_signer(&change).await {
        // Somebody else has signed in since, or nobody could say who was asked. They are asked with their own name.
        change.values.step = Step::Sign;
    }
    let draft = &change.values;
    let t = change.t;
    let none = Mistakes::default();
    let note = match keep(&change, id, draft.step == Step::Confirm).await {
        Kept::Saved(note) => note,
        Kept::Closed(note) => return closed(&change, &note).await,
        Kept::Changed(there) => {
            let around = Around::of(&change, &there).await;
            let form = change.form(&none).named(FORM);
            let said = Said::Changed(&there);
            return change.again(
                &none,
                page(&change, id, &form, Some(&there), &around, &said),
            );
        }
        Kept::Failed(mistakes, there) => {
            let around = match &there {
                Some(there) => Around::of(&change, there).await,
                None => Around::default(),
            };
            let form = change.form(&mistakes).named(FORM);
            let page = page(&change, id, &form, there.as_ref(), &around, &Said::NotSaved);
            return change.again(&mistakes, page);
        }
    };
    match draft.step {
        Step::Confirm => sign(&change, note).await,
        Step::Typing if draft.commands.is_none() => {
            // The program in the browser takes only the form out of the answer, so nobody is asked for what stands
            // around it. This comes every time somebody stops typing for a moment. Whoever has pressed something gets
            // the whole page, and so does whoever sends a text again that was kept when their session had ended.
            let is_pressed = has_chosen || draft.over.is_some() || change.is_sent_again();
            let around = if is_pressed {
                Around::of(&change, &note).await
            } else {
                Around::default()
            };
            let form = change.form_so_far(&none).named(FORM);
            let said = if is_pressed {
                Said::Kept(say!(t, "encounter.saved.pressed", time = time(&change)))
            } else {
                Said::Saved(say!(t, "encounter.saved.byItself", time = time(&change)))
            };
            change.ask(page(&change, id, &form, Some(&note), &around, &said))
        }
        step => {
            let around = Around::of(&change, &note).await;
            let form = change.form(&none).named(FORM);
            let said = match step {
                Step::Sign => Said::Asks,
                _ => Said::Kept(say!(t, "encounter.saved.pressed", time = time(&change))),
            };
            change.ask(page(&change, id, &form, Some(&note), &around, &said))
        }
    }
}

/// Whether the question was about the one who is signing now. One without a name was about nobody.
async fn is_signer(change: &Change<Draft>) -> bool {
    change.values.signer == Around::who(change).await
}

/// When this was, on the clock of the practice: "10:21".
fn time(visit: &Visit) -> String {
    visit.t.time(Offset::UTC.to_datetime(visit.now).time())
}

/// Signs the note as it is now. Nobody can have changed it since: the API refuses that.
async fn sign(change: &Change<Draft>, note: NoteAnswer) -> Answer<Reply> {
    let seen = Seen {
        unchanged_since: Some(note.updated_at),
    };
    let path = address(&path::sign_note(note.id), &seen);
    let mistakes = match change.post::<NoteAnswer>(&path, &Nothing {}).await {
        Ok(signed) => return change.done(address_of(signed.id), is_signed(change.t)),
        Err(mistakes) => mistakes,
    };
    // Perhaps it is signed, by us or by somebody else, and only the answer to that got lost.
    if let Ok(there) = change.get::<NoteAnswer>(&path::note(note.id)).await
        && is_closed(&there)
    {
        return closed(change, &there).await;
    }
    let around = Around::of(change, &note).await;
    let form = change.form(&mistakes).named(FORM);
    let page = page(change, note.id, &form, Some(&note), &around, &Said::Asks);
    change.again(&mistakes, page)
}

fn is_signed(t: Language) -> Message {
    Message::done(
        say!(t, "encounter.toast.noteSigned"),
        say!(t, "encounter.toast.message"),
    )
}

/// The note was signed while this window still had it open. What was typed here and is not in it goes into an addendum,
/// which is the only way in that is left.
async fn closed(change: &Change<Draft>, note: &NoteAnswer) -> Answer<Reply> {
    let t = change.t;
    let draft = &change.values;
    let missing: Vec<String> = draft
        .differs_from(&note.blocks)
        .map(|section| (section, draft.text(section.key).trim()))
        .filter(|(_, text)| !text.is_empty())
        .map(|(section, text)| format!("{}: {text}", t.text(section.label)))
        .collect();
    if !missing.is_empty() {
        return signed::instead(change, note, missing.join("\n\n")).await;
    }
    let around = Around::of(change, note).await;
    let is_mine = around.here().is_some() && around.here() == note.signed_by_id;
    let message = if is_mine && draft.step == Step::Confirm {
        is_signed(t)
    } else {
        Message {
            tone: Tone::Info,
            ..Message::done(
                say!(t, "encounter.closed.title"),
                say!(t, "encounter.closed.same"),
            )
        }
    };
    change.done(address_of(note.id), message)
}

/// What the page has to say about the text in it.
enum Said<'a> {
    /// Nothing: somebody has just opened it.
    Nothing,
    /// It was saved, and nobody has asked for that. It stands there for whoever looks, and is not read out.
    Saved(String),
    /// It was saved because somebody wanted it to be.
    Kept(String),
    /// It was not saved.
    NotSaved,
    /// There is another text in the note by now: this one.
    Changed(&'a NoteAnswer),
    /// It was saved, and now the question is whether to sign it.
    Asks,
}

/// The page with the form. When the API is silent there is nothing but the form, and everything somebody has typed is
/// in it all the same.
fn page(
    visit: &Visit,
    id: Uuid,
    form: &Form<'_, Draft>,
    note: Option<&NoteAnswer>,
    around: &Around,
    said: &Said<'_>,
) -> Page {
    let t = visit.t;
    let there = match said {
        Said::Changed(there) => Some(*there),
        _ => None,
    };
    let is_unsaved = matches!(said, Said::NotSaved | Said::Changed(_));
    let more = note.map(|note| more_in(&note.blocks)).unwrap_or_default();
    let fields = html! {
        (field!(form.window).hidden())
        (field!(form.seen).hidden())
        (banner(t, note))
        @if let Some(there) = there { (changed(t, id, there)) }
        div class="or-note__blocks" {
            @for section in &SECTIONS { (block(t, form, section, there)) }
            (others(t, &more))
        }
        div class="or-note__save" {
            p class="or-caption or-note__state" {
                @if let Said::Saved(text) = said { (text) }
            }
            // It is on the page before there is something to say, or a screen reader would not say it.
            output class="or-caption or-note__state" id="note-saved" {
                @if let Said::Kept(text) = said { (text) }
                // The program in the browser shows it as well, when nobody answers and it cannot ask for the page.
                span class="or-note__state-not" data-unsaved hidden[!is_unsaved] { (say!(t, "encounter.saved.not")) }
            }
            // Nobody gets away from here with something unsaved, and some of it can never be saved.
            @if there.is_none() {
                span data-unsaved data-discard hidden[!is_unsaved] { (discard(t, id)) }
            }
            (Button {
                label: say!(t, "encounter.action.saveDraft"),
                variant: ButtonVariant::Secondary,
                press: step("save"),
                ..Button::default()
            })
        }
        @if let Said::Asks = said { (question(t, form, around)) }
    };
    let address = address_of(id);
    let body = html! {
        (PostForm {
            saves: true,
            into: "#note",
            class: "or-note",
            ..PostForm::new(t, form, &address, fields)
        })
        @if let Some(note) = note { (footnote(t, note, around)) }
    };
    let commands = html! {
        (Command {
            words: say!(t, "encounter.command.sign.keywords"),
            form: FORM,
            ..Command::new("note-sign", Icon::PenLine, say!(t, "encounter.action.signNote"), step("sign"))
        })
        (Command {
            words: say!(t, "encounter.command.save.keywords"),
            form: FORM,
            ..Command::new("note-save", Icon::Check, say!(t, "encounter.action.saveDraft"), step("save"))
        })
    };
    let page = framed(t, note, around, body);
    Page {
        commands: Some(html! { (page.commands.unwrap_or_default()) (commands) }),
        ..page
    }
}

/// Everything that is the same for a note that is being written, one that can only be read, and one that is signed.
pub(crate) fn framed(t: Language, note: Option<&NoteAnswer>, around: &Around, body: Html) -> Page {
    let chart = note.map(|note| format!("/patients/{}", note.patient_id));
    Page {
        tab: around.tab(t),
        description: note
            .map(|note| around.description(t, note))
            .unwrap_or_default(),
        rail: around.rail.clone(),
        commands: chart.map(|chart| {
            html! {
                (Command {
                    words: say!(t, "encounter.command.openChart.keywords"),
                    ..Command::new(
                        "note-chart",
                        Icon::UserRound,
                        say!(t, "encounter.command.openChart"),
                        Press::Open(&chart),
                    )
                })
            }
        }),
        ..Page::new(
            say!(t, "encounter.title"),
            html! { div class="or-note" { (body) } },
        )
    }
}

const fn step(value: &'static str) -> Press<'static> {
    Press::SubmitAs {
        name: "step",
        value,
    }
}

/// In which state the note is, which decides whether it is a part of the record and whether anybody can write in it.
/// `sign` is the button that ends that, where there is one.
fn state(t: Language, note: Option<&NoteAnswer>, sign: Option<Html>) -> Html {
    let is_draft = note.is_none_or(|note| note.state == NoteState::Draft);
    let (label, detail) = if is_draft {
        (
            say!(t, "encounter.banner.draft"),
            say!(t, "encounter.banner.draftDetail"),
        )
    } else {
        (
            say!(t, "encounter.banner.unsigned"),
            say!(t, "encounter.banner.unsignedDetail"),
        )
    };
    html! {
        (Card {
            class: "or-note__banner or-note__banner--caution",
            body: html! {
                div class="or-note__banner-row" {
                    (Badge { label, tone: BadgeTone::Neutral, icon: Some(Icon::PenLine), ..Badge::default() })
                    p class="or-body" { (detail) }
                    @if let Some(sign) = sign { (sign) }
                }
            },
            ..Card::default()
        })
    }
}

fn banner(t: Language, note: Option<&NoteAnswer>) -> Html {
    let sign = html! {
        (Button {
            label: say!(t, "encounter.action.signNote"),
            icon: Some(Icon::PenLine),
            press: step("sign"),
            ..Button::default()
        })
    };
    state(t, note, Some(sign))
}

/// Leads to the note as it is saved, without what was typed here.
fn discard(t: Language, id: Uuid) -> Html {
    html! {
        (Button {
            label: say!(t, "encounter.changed.open"),
            variant: ButtonVariant::Ghost,
            size: Size::Small,
            press: Press::Open(&address_of(id)),
            ..Button::default()
        })
    }
}

/// Somebody else's text is in the note by now. Nothing is decided here: both texts stand on the page.
fn changed(t: Language, id: Uuid, there: &NoteAnswer) -> Html {
    let version = there.updated_at.to_string();
    html! {
        (Alert {
            title: say!(t, "encounter.changed.title"),
            message: say!(t, "encounter.changed.message"),
            action: Some(html! {
                span class="or-note__choices" {
                    (Button {
                        label: say!(t, "encounter.changed.keep"),
                        variant: ButtonVariant::Secondary,
                        size: Size::Small,
                        press: Press::SubmitAs { name: "over", value: &version },
                        ..Button::default()
                    })
                    span data-discard { (discard(t, id)) }
                }
            }),
            id: "note-changed",
            ..Alert::new(AlertTone::Caution, say!(t, "common.tone.caution"))
        })
    }
}

/// One block to write in, with the list of sentences that a slash opens.
fn block(
    t: Language,
    form: &Form<'_, Draft>,
    section: &Section,
    there: Option<&NoteAnswer>,
) -> Html {
    let (label, id) = (t.text(section.label), section.id);
    let field = form.field(id, form.values.text(section.key));
    field.draw(label);
    let list = format!("{}-commands", field.id);
    let hint = format!("note-block-{id}-hint");
    let is_open = form.values.commands == Some(section.key);
    let other = there
        .map(|there| text_of(&there.blocks, id))
        .filter(|other| other != field.value);
    let body = html! {
        p class="or-caption or-note-block__hint" id=(hint) { (t.text(section.hint)) }
        div class="or-note-block__margin" {
            // The program in the browser opens the list itself. Without it the server does, and the button sends
            // everything that is typed along.
            span data-slash-open={ "#" (field.id) } {
                (IconButton {
                    variant: IconButtonVariant::Ghost,
                    size: Size::Small,
                    press: Press::SubmitAs { name: "commands", value: id },
                    ..IconButton::new(
                        Icon::Slash,
                        &say!(t, "encounter.block.insertCommand", section = t.text(section.name)),
                    )
                })
            }
        }
        @if is_open { (offered(t, section)) }
        textarea class="or-note-block__field" id=(field.id) name=(field.name) rows="6"
            aria-labelledby={ "note-block-" (id) "-title" } aria-describedby=(hint) data-slash={ "#" (list) } {
            // A browser throws away a line break that comes first, so this one goes and whatever somebody typed stays.
            "\n" (field.value)
        }
        (commands(t, &list))
        (dictation(t, section, &field.id))
        @if let Some(other) = other { (beside(t, other)) }
    };
    html! {
        (Card {
            id: &format!("note-block-{id}"),
            class: "or-note-block",
            label,
            heading: Some(html! { span id={ "note-block-" (id) "-title" } { (label) } }),
            body,
            ..Card::default()
        })
    }
}

/// The list that the program in the browser opens when somebody types a slash. It writes a sentence into the block and
/// does nothing else, and says so beside each of them.
fn commands(t: Language, id: &str) -> Html {
    let nothing = say!(t, "encounter.slash.noMatchQuery", query = TYPED);
    let (before, after) = nothing.split_once(TYPED).unwrap_or((&nothing, ""));
    html! {
        div class="or-slash" id=(id) role="listbox" aria-label=(say!(t, "encounter.slash.label")) hidden {
            @for command in &COMMANDS {
                div class="or-slash__option" id={ (id) "-" (command.id) } role="option" data-label=(command.label)
                    data-words=(command.id) data-insert=(command.text) { (offer(t, command)) }
            }
        }
        // Behind the list and not in it, because a list of options has nothing else in it.
        p class="or-small or-slash or-slash__empty" data-none hidden { (before) span data-typed {} (after) }
        output class="or-visually-hidden" data-found={ "#" (id) }
            data-one=(say!(t, "encounter.block.commandsAvailable.one", count = "{count}"))
            data-other=(say!(t, "encounter.block.commandsAvailable.other", count = "{count}")) {}
    }
}

/// Says a sentence instead of typing it. The words go into the block, where somebody can put right a name or a dose
/// that was heard wrongly. The program in the browser shows it where the device writes by itself.
fn dictation(t: Language, section: &Section, field: &str) -> Html {
    let part = |label: &str, icon, part| {
        html! {
            (Button {
                label,
                icon: Some(icon),
                variant: ButtonVariant::Ghost,
                size: Size::Small,
                press: Press::Part(part),
                ..Button::default()
            })
        }
    };
    let speak = say!(
        t,
        "encounter.dictation.speak",
        section = t.text(section.name)
    );
    html! {
        div class="or-note-dictation" data-dictate={ "#" (field) } hidden
            data-hint=(say!(t, "encounter.dictation.hint"))
            data-starting=(say!(t, "assistant.dictation.starting"))
            data-listening=(say!(t, "encounter.dictation.listening"))
            data-denied=(say!(t, "encounter.dictation.denied"))
            data-no-speech=(say!(t, "encounter.dictation.noSpeech"))
            data-no-audio=(say!(t, "encounter.dictation.noAudio"))
            data-off-device=(say!(t, "encounter.dictation.offDevice"))
            data-failed=(say!(t, "encounter.dictation.failed"))
            data-no-language=(say!(t, "assistant.dictation.noLanguage"))
            data-not-installed=(say!(t, "assistant.dictation.notInstalled")) {
            (part(&speak, Icon::Mic, "start"))
            (part(say!(t, "assistant.dictation.stop"), Icon::Square, "stop"))
            output class="or-caption or-note-dictation__status" data-part="status" {}
            p class="or-caption or-note-dictation__heard" data-part="heard" hidden {}
            p class="or-caption" data-part="note" {}
        }
    }
}

/// Stands in the text for what somebody has typed, until the program in the browser knows it.
const TYPED: &str = "\u{0}";

/// The same list from the server, for a browser that cannot open the other one. Each sentence is a button that sends
/// what is typed along.
fn offered(t: Language, section: &Section) -> Html {
    html! {
        ul class="or-slash" aria-label=(say!(t, "encounter.slash.label")) {
            @for command in &COMMANDS {
                li {
                    button class="or-slash__option" type="submit" name="insert"
                        value={ (section.id) "." (command.id) } { (offer(t, command)) }
                }
            }
        }
    }
}

fn offer(t: Language, command: &crate::commands::Command) -> Html {
    html! {
        (Symbol { size: 16, class: "or-slash__icon", ..Symbol::new(command.icon) })
        span class="or-slash__label" { (command.label) }
        " " span class="or-caption or-slash__group" { (command.group) }
        " " span class="or-caption or-slash__preview" { (say!(t, "encounter.slash.textOnly")) }
    }
}

/// What somebody else has saved in this block.
fn beside(t: Language, other: &str) -> Html {
    html! {
        div class="or-note-block__other" {
            p class="or-overline" { (say!(t, "encounter.changed.other")) }
            (written(other, say!(t, "encounter.changed.otherEmpty")))
        }
    }
}

/// A text that nobody can change here, exactly as it is, line breaks included.
pub(crate) fn written(text: &str, absent: &str) -> Html {
    html! {
        div class="or-note-block__locked" {
            @if text.trim().is_empty() {
                p class="or-body or-note-block__absent" { (absent) }
            } @else {
                p class="or-body or-note-block__text" { (text) }
            }
        }
    }
}

/// The blocks of a note that nobody can change here.
pub(crate) fn blocks(t: Language, note: &NoteAnswer) -> Html {
    html! {
        div class="or-note__blocks" {
            @for section in &SECTIONS {
                (Card {
                    id: &format!("note-block-{}", section.id),
                    class: "or-note-block",
                    title: t.text(section.label),
                    body: html! {
                        p class="or-caption or-note-block__hint" { (t.text(section.hint)) }
                        (written(text_of(&note.blocks, section.id), say!(t, "encounter.block.empty")))
                    },
                    ..Card::default()
                })
            }
            (others(t, &more_in(&note.blocks)))
        }
    }
}

/// What the note has besides its four blocks. Whoever signs it signs that as well, so it is never left out.
fn others(t: Language, more: &[&str]) -> Html {
    html! {
        @if !more.is_empty() {
            (Card {
                id: "note-block-more",
                class: "or-note-block",
                title: say!(t, "encounter.section.more.label"),
                body: html! {
                    p class="or-caption or-note-block__hint" { (say!(t, "encounter.section.more.hint")) }
                    @for text in more { (written(text, "")) }
                },
                ..Card::default()
            })
        }
    }
}

/// The note for somebody who may read it and not write in it.
fn read_only(t: Language, note: &NoteAnswer) -> Html {
    html! {
        (state(t, Some(note), None))
        (blocks(t, note))
    }
}

fn footnote(t: Language, note: &NoteAnswer, around: &Around) -> Html {
    html! {
        p class="or-caption or-note__footnote" {
            (say!(
                t,
                "encounter.footnote.unsigned",
                date = around.day(t),
                author = around.person(t, note.author_id),
            ))
        }
    }
}

/// The question before the note is signed, with the sentence that somebody puts their name to.
fn question(t: Language, form: &Form<'_, Draft>, around: &Around) -> Html {
    html! {
        (Modal {
            alert: true,
            width: ModalWidth::Decision,
            title: say!(t, "encounter.confirm.sign.title"),
            description: say!(t, "encounter.confirm.sign.description"),
            body: Some(html! {
                p class="or-body" { (ATTESTATION) }
                // When nobody could be asked who is there, no name stands here that may not be theirs.
                @if let Some(here) = around.here() {
                    p class="or-caption" {
                        (say!(t, "encounter.confirm.sign.signingAs", signer = around.person(t, here)))
                    }
                    input type="hidden" name="signer" value=(here);
                }
                (form.summary(t))
            }),
            close: Some(Control { label: say!(t, "common.close"), press: step("back") }),
            footer: Some(html! {
                (Button {
                    label: say!(t, "encounter.action.cancel"),
                    variant: ButtonVariant::Ghost,
                    press: step("back"),
                    closes: true,
                    ..Button::default()
                })
                (Button {
                    label: say!(t, "encounter.action.signNote"),
                    busy: say!(t, "encounter.action.signing"),
                    press: step("confirm"),
                    ..Button::default()
                })
            }),
            ..Modal::default()
        })
    }
}
