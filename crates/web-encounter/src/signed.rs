//! A note that is signed: what it says, who has put their name to it, and what was added since.
//!
//! Its text cannot be changed any more, so there is no field with it on this page. What was wrong or missing is added
//! below, with a name and a time of its own.

use maud::{Html, html};
use openrunic_api_clinical::notes::{AddendumAnswer, Block, NewAddendum, NoteAnswer};
use openrunic_api_clinical::path;
use openrunic_api_core::{Direction, Nothing};
use openrunic_app_core::{
    Answer, Change, Command, Form, Id, Message, Mistakes, Page, PostForm, Reply, Visit, field,
    format, name,
};
use openrunic_i18n::{Language, say};
use openrunic_schema::Instant;
use openrunic_ui::{
    Alert, AlertTone, Badge, BadgeTone, Button, ButtonVariant, Card, Control, Icon, Modal,
    ModalWidth, Press,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::around::Around;
use crate::draft::{Draft, SECTIONS, text_of};
use crate::note::{ATTESTATION, address_of, blocks, framed, open};

/// Where something is added to a note.
pub(crate) const ADDENDA: &str = "/encounters/{id}/addenda";

/// Where a note is cosigned.
pub(crate) const COSIGN: &str = "/encounters/{id}/cosign";

/// The id of the form for an addendum, and the beginning of the ids in it.
const ADDENDUM: &str = "addendum";

fn addenda_of(note: Uuid) -> String {
    format!("{}/addenda", address_of(note))
}

fn cosign_of(note: Uuid) -> String {
    format!("{}/cosign", address_of(note))
}

/// What is open on the page.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Open {
    /// Only the note.
    Nothing,
    /// The form for an addendum.
    Addendum,
    /// The question whether to cosign it.
    Cosignature,
}

/// What somebody adds.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Addition {
    pub text: String,
    pub step: Step,
    /// How many addenda the note had when this one was begun. The same words among those were written on another day, and
    /// this is not one of them that is sent a second time.
    pub there: usize,
}

/// Which button of the addendum was pressed.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Step {
    /// The one below the text: it asks whether to sign it.
    #[default]
    Review,
    /// It is to be signed.
    Confirm,
    /// Back to the text.
    Back,
}

/// The second signature has nothing to fill in.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub(crate) struct Cosignature {}

pub(crate) async fn adding(visit: Visit, Id(id): Id) -> Answer {
    open(&visit, id, Open::Addendum).await
}

pub(crate) async fn cosigning(visit: Visit, Id(id): Id) -> Answer {
    open(&visit, id, Open::Cosignature).await
}

/// The page of a signed note.
pub(crate) async fn show(visit: &Visit, note: &NoteAnswer, also: Open) -> Answer {
    let sheet = Sheet::of(visit, note.id, Some(note)).await;
    let addition = sheet.begun(String::new());
    let doing = match also {
        Open::Addendum if sheet.around.may_write() => Doing::Adding {
            form: &Form::new(&addition).named(ADDENDUM),
            begins: true,
            asks: false,
        },
        Open::Cosignature if sheet.may_be_cosigned() => {
            Doing::Cosigning(&Form::new(&Cosignature {}))
        }
        _ => Doing::Reading,
    };
    sheet.page(None, doing)
}

/// The page for somebody who was still writing when the note was signed. `text` is what they have typed and what is not
/// in it, ready to be added.
pub(crate) async fn instead(
    change: &Change<Draft>,
    note: &NoteAnswer,
    text: String,
) -> Answer<Reply> {
    let t = change.t;
    let sheet = Sheet::of(change, note.id, Some(note)).await;
    let addition = sheet.begun(text);
    let notice = html! {
        (Alert {
            title: say!(t, "encounter.closed.title"),
            message: say!(t, "encounter.closed.message"),
            id: "note-closed",
            ..Alert::new(AlertTone::Caution, say!(t, "common.tone.caution"))
        })
    };
    let doing = Doing::Adding {
        form: &Form::new(&addition).named(ADDENDUM),
        begins: false,
        asks: false,
    };
    change.again(&Mistakes::default(), sheet.page(Some(notice), doing)?)
}

pub(crate) async fn add(Id(id): Id, change: Change<Addition>) -> Answer<Reply> {
    let t = change.t;
    let addition = &change.values;
    let text = addition.text.trim();
    let mut mistakes = Mistakes::default();
    if text.is_empty() {
        mistakes.at(
            name!(change.values.text),
            say!(t, "encounter.addendum.missing"),
        );
    } else if addition.step == Step::Confirm {
        match record(&change, id, text).await {
            Ok(()) => {
                let message = Message::done(
                    say!(t, "encounter.toast.addendumSigned"),
                    say!(t, "encounter.toast.message"),
                );
                return change.done(address_of(id), message);
            }
            Err(refusal) => mistakes = refusal,
        }
    }
    let note: Option<NoteAnswer> = change.get(&path::note(id)).await.ok();
    let sheet = Sheet::of(&change, id, note.as_ref()).await;
    let asks = addition.step != Step::Back && !mistakes.are_in_fields();
    let form = change.form(&mistakes).named(ADDENDUM);
    let doing = Doing::Adding {
        form: &form,
        begins: false,
        asks,
    };
    let page = sheet.page(None, doing)?;
    if mistakes.is_empty() {
        change.ask(page)
    } else {
        change.again(&mistakes, page)
    }
}

/// Adds a text to the note. When whoever is here has added the same one since they began, only the answer to that got
/// lost, and the record must not say it twice.
async fn record(change: &Change<Addition>, note: Uuid, text: &str) -> Result<(), Mistakes> {
    let path = path::addenda(note);
    let there = everything_added(change, note).await?;
    let here = Around::who(change).await;
    let is_there = |added: &AddendumAnswer| Some(added.author_id) == here && says(added) == text;
    if there.iter().skip(change.values.there).any(is_there) {
        return Ok(());
    }
    let block: Block = [("type", "paragraph"), ("key", "addendum"), ("text", text)]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), Value::from(value)))
        .collect();
    let new = NewAddendum {
        blocks: vec![block],
        reason: None,
    };
    change.post::<AddendumAnswer>(&path, &new).await.map(drop)
}

pub(crate) async fn cosign(Id(id): Id, change: Change<Cosignature>) -> Answer<Reply> {
    let t = change.t;
    let mistakes = match change
        .post::<NoteAnswer>(&path::cosign_note(id), &Nothing {})
        .await
    {
        Ok(_) => {
            let message = Message::done(
                say!(t, "encounter.toast.noteCosigned"),
                say!(t, "encounter.toast.cosignedMessage"),
            );
            return change.done(address_of(id), message);
        }
        Err(mistakes) => mistakes,
    };
    let note: Option<NoteAnswer> = change.get(&path::note(id)).await.ok();
    let sheet = Sheet::of(&change, id, note.as_ref()).await;
    let form = change.form(&mistakes);
    change.again(&mistakes, sheet.page(None, Doing::Cosigning(&form))?)
}

/// What was added to a note, from the oldest to the newest.
async fn everything_added(visit: &Visit, note: Uuid) -> Answer<Vec<AddendumAnswer>> {
    #[derive(Serialize)]
    struct Order {
        order: Direction,
    }
    let order = Order {
        order: Direction::Asc,
    };
    visit.all(&path::addenda(note), &order).await
}

/// The text of an addendum.
fn says(addendum: &AddendumAnswer) -> String {
    let texts = addendum.blocks.iter();
    let texts = texts.filter_map(|block| block.get("text").and_then(Value::as_str));
    texts.collect::<Vec<_>>().join("\n\n")
}

/// What somebody does with the note.
enum Doing<'a> {
    Reading,
    Adding {
        form: &'a Form<'a, Addition>,
        /// Whether somebody has just opened it, and wants to write.
        begins: bool,
        /// Whether it asks if it is to be signed.
        asks: bool,
    },
    Cosigning(&'a Form<'a, Cosignature>),
}

/// A signed note with everything that stands on its page. When the API does not even say what is in the note, there is
/// nothing but what somebody has typed.
struct Sheet<'a> {
    visit: &'a Visit,
    id: Uuid,
    note: Option<&'a NoteAnswer>,
    addenda: Answer<Vec<AddendumAnswer>>,
    around: Around,
}

impl<'a> Sheet<'a> {
    async fn of(visit: &'a Visit, id: Uuid, note: Option<&'a NoteAnswer>) -> Self {
        let addenda = everything_added(visit, id).await;
        let around = match note {
            Some(note) => Around::of(visit, note).await,
            None => Around::default(),
        };
        Self {
            visit,
            id,
            note,
            addenda,
            around,
        }
    }

    /// An addendum that somebody begins with this text.
    fn begun(&self, text: String) -> Addition {
        Addition {
            text,
            there: self.addenda.as_ref().map_or(0, Vec::len),
            ..Addition::default()
        }
    }

    /// Whether whoever is looking is the one person who can cosign it, and has not done so yet.
    fn may_be_cosigned(&self) -> bool {
        let waits = |note: &NoteAnswer| note.cosigned_at.is_none() && note.cosigner_id.is_some();
        self.note
            .is_some_and(|note| waits(note) && note.cosigner_id == self.around.here())
            && self.around.may_write()
    }

    fn page(self, notice: Option<Html>, doing: Doing<'_>) -> Answer {
        let t = self.visit.t;
        let (adds, cosigns) = (self.around.may_write(), self.may_be_cosigned());
        let (to_addenda, to_cosign) = (
            // The form is at the end of the page, and somebody who opens it wants to see it.
            format!("{}#{ADDENDUM}", addenda_of(self.id)),
            cosign_of(self.id),
        );
        let banner = self.note.map(|note| {
            let buttons = html! {
                @if cosigns {
                    (Button {
                        label: say!(t, "encounter.action.cosignNote"),
                        icon: Some(Icon::PenLine),
                        press: Press::Open(&to_cosign),
                        ..Button::default()
                    })
                }
                @if adds {
                    (Button {
                        label: say!(t, "encounter.action.addAddendum"),
                        icon: Some(Icon::FilePlus),
                        variant: ButtonVariant::Secondary,
                        press: Press::Open(&to_addenda),
                        ..Button::default()
                    })
                }
            };
            banner(t, note, &self.around, &buttons)
        });
        let signature = match self.note {
            Some(note) => {
                let subject = say!(t, "encounter.signature.addendaSubject");
                let around = &self.around;
                let addenda =
                    (self.visit).part(subject, self.addenda, |added| list(t, &added, around))?;
                Some(signature(t, note, around, &addenda))
            }
            None => None,
        };
        let body = html! {
            @if let Some(notice) = notice { (notice) }
            @if let Some(banner) = banner { (banner) }
            @if let Some(note) = self.note { (blocks(t, note)) }
            @if let Some(signature) = signature { (signature) }
            @match doing {
                Doing::Reading => {}
                Doing::Adding { form, begins, asks } => (addendum(t, self.id, form, begins, asks)),
                Doing::Cosigning(form) => (cosignature(t, self.id, form, &self.around)),
            }
        };
        let page = framed(t, self.note, &self.around, body);
        let commands = html! {
            (page.commands.unwrap_or_default())
            @if cosigns {
                (Command {
                    words: say!(t, "encounter.command.cosign.keywords"),
                    ..Command::new(
                        "note-cosign",
                        Icon::PenLine,
                        say!(t, "encounter.action.cosignNote"),
                        Press::Open(&to_cosign),
                    )
                })
            }
            @if adds {
                (Command {
                    words: say!(t, "encounter.command.addendum.keywords"),
                    ..Command::new(
                        "note-addendum",
                        Icon::FilePlus,
                        say!(t, "encounter.action.addAddendum"),
                        Press::Open(&to_addenda),
                    )
                })
            }
        };
        Ok(Page {
            commands: Some(commands),
            ..page
        })
    }
}

fn banner(t: Language, note: &NoteAnswer, around: &Around, buttons: &Html) -> Html {
    let detail = say!(
        t,
        "encounter.banner.signedDetail",
        signer = signer(t, note, around),
        when = moment(t, note.signed_at),
    );
    html! {
        (Card {
            class: "or-note__banner or-note__banner--signed",
            body: html! {
                div class="or-note__banner-row" {
                    (Badge {
                        label: say!(t, "encounter.banner.signedTitle"),
                        tone: BadgeTone::Success,
                        icon: Some(Icon::Lock),
                        ..Badge::default()
                    })
                    p class="or-body" { (detail) }
                    (buttons)
                }
            },
            ..Card::default()
        })
    }
}

fn moment(t: Language, at: Option<Instant>) -> String {
    format::moment(t, at.map(|at| *at))
}

fn signer(t: Language, note: &NoteAnswer, around: &Around) -> String {
    let unknown = || say!(t, "encounter.signature.unknown").to_owned();
    note.signed_by_id
        .map_or_else(unknown, |id| around.person(t, id))
}

/// Who has signed what and when, and what was added to it since.
fn signature(t: Language, note: &NoteAnswer, around: &Around, addenda: &Html) -> Html {
    let pair = |term: &str, text: &str, class: &str| {
        html! {
            div class="or-signature__pair" {
                dt class="or-overline" { (term) }
                dd class=(class) { (text) }
            }
        }
    };
    let body = "or-body";
    let cosigner = note.cosigner_id.map(|id| around.person(t, id));
    html! {
        (Card {
            class: "or-signature",
            title: say!(t, "encounter.signature.title"),
            body: html! {
                p class="or-body or-signature__attestation" { (ATTESTATION) }
                dl class="or-signature__grid" {
                    (pair(say!(t, "encounter.signature.signedBy"), &signer(t, note, around), body))
                    (pair(say!(t, "encounter.signature.signedAt"), &moment(t, note.signed_at), body))
                    @if let (Some(cosigner), Some(at)) = (&cosigner, note.cosigned_at) {
                        (pair(say!(t, "encounter.signature.cosignedBy"), cosigner, body))
                        (pair(say!(t, "encounter.signature.cosignedAt"), &moment(t, Some(at)), body))
                    }
                    (pair(
                        say!(t, "encounter.signature.fingerprint"),
                        &fingerprint(&note.blocks),
                        "or-body or-mono",
                    ))
                }
                @if let (Some(cosigner), None) = (&cosigner, note.cosigned_at) {
                    p class="or-caption or-signature__awaits" {
                        (say!(t, "encounter.signature.awaitsCosigner", name = cosigner))
                    }
                }
                (addenda)
            },
            ..Card::default()
        })
    }
}

/// What was added, from the oldest to the newest. Nothing stands there when there is nothing.
fn list(t: Language, addenda: &[AddendumAnswer], around: &Around) -> Html {
    if addenda.is_empty() {
        return Html::default();
    }
    html! {
        div class="or-signature__addenda" {
            h3 class="or-h3 or-signature__addenda-title" { (say!(t, "encounter.signature.addenda")) }
            ul class="or-signature__addenda-list" {
                @for addendum in addenda {
                    @let when = addendum.signed_at.unwrap_or(addendum.created_at);
                    li class="or-signature__addendum" {
                        (Badge {
                            label: say!(t, "encounter.signature.addendum"),
                            tone: BadgeTone::Neutral,
                            ..Badge::default()
                        })
                        p class="or-body or-signature__addendum-text" { (says(addendum)) }
                        p class="or-caption" {
                            (around.person(t, addendum.author_id)) ", " (moment(t, Some(when)))
                        }
                    }
                }
            }
        }
    }
}

/// Tells two texts apart that look the same: sixteen digits that are others when one letter is. They prove nothing,
/// because anybody can work them out, and the page calls them a fingerprint for that reason.
///
/// Notes that were printed carry them, so the way they are worked out stays as it is: the four blocks as `key:text`
/// with a stroke between them, a sum over their characters, and the length.
fn fingerprint(blocks: &[Block]) -> String {
    let texts = SECTIONS.map(|section| format!("{}:{}", section.id, text_of(blocks, section.id)));
    let text = texts.join("|");
    let sum = text.chars().fold(5381_u32, |sum, letter| {
        sum.wrapping_mul(33).wrapping_add(u32::from(letter))
    });
    let length = text.encode_utf16().count() % 65_536;
    format!("{:04x}-{:04x}-{length:04x}", sum >> 16, sum & 0xffff)
}

const fn step(value: &'static str) -> Press<'static> {
    Press::SubmitAs {
        name: "step",
        value,
    }
}

/// The form for something that has to be added.
fn addendum(t: Language, note: Uuid, form: &Form<'_, Addition>, begins: bool, asks: bool) -> Html {
    let label = say!(t, "encounter.addendum.label");
    let field = field!(form.text);
    field.draw(label);
    let mistake = field.mistake.map(|_| format!("{}-message", field.id));
    let described_by = match &mistake {
        Some(mistake) => format!("addendum-hint {mistake}"),
        None => "addendum-hint".to_owned(),
    };
    let fields = html! {
        (field!(form.there).version())
        p class="or-caption" id="addendum-hint" { (say!(t, "encounter.addendum.hint")) }
        label class="or-note__addendum-label" for=(field.id) { (label) }
        textarea class="or-note-block__field" id=(field.id) name=(field.name) rows="4"
            aria-describedby=(described_by) aria-invalid=[mistake.as_ref().map(|_| "true")]
            autofocus[begins] {
            // A browser throws away a line break that comes first, so this one goes and whatever somebody typed stays.
            "\n" (field.value)
        }
        @if let (Some(id), Some(mistake)) = (&mistake, field.mistake) {
            p class="or-caption or-note__mistake" id=(id) { (mistake) }
        }
        div class="or-note__addendum-actions" {
            (Button {
                label: say!(t, "encounter.addendum.discard"),
                variant: ButtonVariant::Ghost,
                press: Press::Open(&address_of(note)),
                ..Button::default()
            })
            (Button {
                label: say!(t, "encounter.action.signAddendum"),
                icon: Some(Icon::PenLine),
                press: step("review"),
                needs: &field.id,
                ..Button::default()
            })
        }
        @if asks { (question(t, form)) }
    };
    html! {
        (Card {
            class: "or-note__addendum",
            title: say!(t, "encounter.addendum.title"),
            body: html! {
                (PostForm { kept: true, ..PostForm::new(t, form, &addenda_of(note), fields) })
            },
            ..Card::default()
        })
    }
}

/// The question before an addendum is signed. It repeats the text, because nobody can change it afterwards.
fn question(t: Language, form: &Form<'_, Addition>) -> Html {
    html! {
        (Modal {
            alert: true,
            width: ModalWidth::Decision,
            title: say!(t, "encounter.confirm.addendum.title"),
            description: say!(t, "encounter.confirm.addendum.description"),
            body: Some(html! {
                p class="or-body or-note-block__text" { (form.values.text.trim()) }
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
                    label: say!(t, "encounter.action.signAddendum"),
                    busy: say!(t, "encounter.action.signing"),
                    press: step("confirm"),
                    ..Button::default()
                })
            }),
            ..Modal::default()
        })
    }
}

/// The question before somebody puts the second signature under a note.
fn cosignature(t: Language, note: Uuid, form: &Form<'_, Cosignature>, around: &Around) -> Html {
    let here = around.here().map(|here| around.person(t, here));
    let back = address_of(note);
    let dialog = html! {
        (Modal {
            alert: true,
            width: ModalWidth::Decision,
            title: say!(t, "encounter.confirm.cosign.title"),
            description: say!(t, "encounter.confirm.cosign.description"),
            body: Some(html! {
                @if let Some(here) = here {
                    p class="or-caption" { (say!(t, "encounter.confirm.cosign.signingAs", signer = here)) }
                }
                (form.summary(t))
            }),
            close: Some(Control { label: say!(t, "common.close"), press: Press::Open(&back) }),
            footer: Some(html! {
                (Button {
                    label: say!(t, "encounter.action.cancel"),
                    variant: ButtonVariant::Ghost,
                    press: Press::Open(&back),
                    closes: true,
                    ..Button::default()
                })
                (Button {
                    label: say!(t, "encounter.action.cosignNote"),
                    busy: say!(t, "encounter.action.signing"),
                    ..Button::default()
                })
            }),
            ..Modal::default()
        })
    };
    html! { (PostForm::new(t, form, &cosign_of(note), dialog)) }
}
