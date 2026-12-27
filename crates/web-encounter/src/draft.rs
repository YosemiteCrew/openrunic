//! What somebody types into a note, and how it gets into the record without ever taking the place of what somebody
//! else has written there.
//!
//! A note is saved again and again while somebody writes, and the same note can be open in two windows. So every
//! window has a number, and a draft says which window has written it. What this window wrote may be replaced by what
//! it writes next. Anything else that is there stays, until somebody has seen it and decides.

use jiff::Timestamp;
use openrunic_api_clinical::notes::{Block, NoteAnswer, NoteChange, Seen};
use openrunic_api_clinical::path;
use openrunic_app_core::{Change, Failure, FailureKind, Mistakes, address};
use openrunic_database::tables::clinical::NoteState;
use openrunic_i18n::{Message, message, say};
use openrunic_schema::Instant;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::commands::{COMMANDS, append};

/// One of the four blocks that every note has.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Key {
    Subjective,
    Objective,
    Assessment,
    Plan,
}

/// A block, with its name in the record and what it is called on the page.
pub(crate) struct Section {
    pub key: Key,
    pub id: &'static str,
    /// Its heading.
    pub label: Message,
    /// The same inside a sentence.
    pub name: Message,
    /// What belongs there.
    pub hint: Message,
}

pub(crate) const SECTIONS: [Section; 4] = [
    Section {
        key: Key::Subjective,
        id: "subjective",
        label: message!("encounter.section.subjective.label"),
        name: message!("encounter.section.subjective.name"),
        hint: message!("encounter.section.subjective.hint"),
    },
    Section {
        key: Key::Objective,
        id: "objective",
        label: message!("encounter.section.objective.label"),
        name: message!("encounter.section.objective.name"),
        hint: message!("encounter.section.objective.hint"),
    },
    Section {
        key: Key::Assessment,
        id: "assessment",
        label: message!("encounter.section.assessment.label"),
        name: message!("encounter.section.assessment.name"),
        hint: message!("encounter.section.assessment.hint"),
    },
    Section {
        key: Key::Plan,
        id: "plan",
        label: message!("encounter.section.plan.label"),
        name: message!("encounter.section.plan.name"),
        hint: message!("encounter.section.plan.hint"),
    },
];

/// What was pressed.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Step {
    /// Nothing: the program in the browser sends what is there while somebody types.
    #[default]
    Typing,
    /// The button that saves.
    Save,
    /// The button that asks whether to sign.
    Sign,
    /// Yes, sign it.
    Confirm,
    /// Back to the text.
    Back,
}

/// A note as somebody writes it.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Draft {
    /// Tells this window from every other one that has the note open. It is the same for as long as the page stands,
    /// because the browser would take a form with another one for the form of another note.
    pub window: Option<Uuid>,
    /// The version of the note that this window was opened with.
    pub seen: Option<Instant>,
    pub subjective: String,
    pub objective: String,
    pub assessment: String,
    pub plan: String,
    pub step: Step,
    /// Somebody else's version, which stands on the page and which this text is to take the place of.
    pub over: Option<Instant>,
    /// The block whose list of commands is to be opened, where the browser cannot do it by itself.
    pub commands: Option<Key>,
    /// The command chosen from that list, behind the name of the block: `plan.ros`.
    pub insert: String,
    /// Whose name stood in the question whether to sign.
    pub signer: Option<Uuid>,
}

impl Draft {
    /// The note as it is kept, for a window that is opened with it.
    pub fn of(note: &NoteAnswer) -> Self {
        let text = |section| text_of(&note.blocks, section).to_owned();
        Self {
            window: Some(Uuid::now_v7()),
            seen: Some(note.updated_at),
            subjective: text("subjective"),
            objective: text("objective"),
            assessment: text("assessment"),
            plan: text("plan"),
            ..Self::default()
        }
    }

    pub fn text(&self, key: Key) -> &String {
        match key {
            Key::Subjective => &self.subjective,
            Key::Objective => &self.objective,
            Key::Assessment => &self.assessment,
            Key::Plan => &self.plan,
        }
    }

    fn text_mut(&mut self, key: Key) -> &mut String {
        match key {
            Key::Subjective => &mut self.subjective,
            Key::Objective => &mut self.objective,
            Key::Assessment => &mut self.assessment,
            Key::Plan => &mut self.plan,
        }
    }

    /// Writes the sentence that was chosen from a list on the page behind what is in its block.
    pub fn insert_chosen(&mut self) -> Option<Key> {
        let chosen = std::mem::take(&mut self.insert);
        let (section, command) = chosen.split_once('.')?;
        let section = SECTIONS.iter().find(|known| known.id == section)?;
        let command = COMMANDS.iter().find(|known| known.id == command)?;
        append(self.text_mut(section.key), command.text);
        Some(section.key)
    }

    /// The blocks in which this text is another one than in the note.
    pub fn differs_from<'a>(
        &'a self,
        blocks: &'a [Block],
    ) -> impl Iterator<Item = &'static Section> + 'a {
        let differs = |section: &&Section| self.text(section.key) != text_of(blocks, section.id);
        SECTIONS.iter().filter(differs)
    }

    /// Whether this window may write over what is there: it is what the window was opened with, or what it has
    /// written itself, or what somebody has looked at and decided against.
    fn may_replace(&self, note: &NoteAnswer) -> bool {
        let version = Some(note.updated_at);
        let is_own = mark(&note.blocks).is_some_and(|mark| Some(mark.window) == self.window);
        self.seen == version || self.over == version || is_own
    }

    /// The blocks of the note with this text in them.
    ///
    /// The API replaces all of them at once. So whatever this page does not know goes along as it was, or saving a
    /// note would quietly take something out of it.
    fn blocks(&self, there: &[Block], mark: Option<Mark>) -> Vec<Block> {
        let mut others: Vec<Block> = there.to_vec();
        others.retain(|block| key_of(block) != Some(MARK));
        let mut all = Vec::with_capacity(others.len() + SECTIONS.len() + 1);
        for section in &SECTIONS {
            let known = others
                .iter()
                .position(|block| key_of(block) == Some(section.id));
            let mut block = known.map_or_else(
                || block(&[("type", "paragraph"), ("key", section.id)]),
                |place| others.remove(place),
            );
            block.insert("text".to_owned(), self.text(section.key).as_str().into());
            all.push(block);
        }
        all.append(&mut others);
        all.extend(mark.map(Mark::block));
        all
    }
}

fn block(fields: &[(&str, &str)]) -> Block {
    let fields = fields.iter();
    fields
        .map(|(name, value)| ((*name).to_owned(), Value::from(*value)))
        .collect()
}

fn key_of(block: &Block) -> Option<&str> {
    block.get("key").and_then(Value::as_str)
}

fn text(block: &Block) -> &str {
    block
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// What a block of the note says. One that is not there says nothing.
pub(crate) fn text_of<'a>(blocks: &'a [Block], key: &str) -> &'a str {
    let block = blocks.iter().find(|block| key_of(block) == Some(key));
    block.map(text).unwrap_or_default()
}

/// What a note says besides its four blocks.
pub(crate) fn more_in(blocks: &[Block]) -> Vec<&str> {
    let mut known: Vec<&str> = SECTIONS.iter().map(|section| section.id).collect();
    let mut more = Vec::new();
    for block in blocks {
        // The first one of a name is the block itself. A second one would never be seen if it counted as that.
        let place = known.iter().position(|id| key_of(block) == Some(id));
        if let Some(place) = place {
            known.remove(place);
        } else if !text(block).is_empty() {
            more.push(text(block));
        }
    }
    more
}

/// The name of the block that says who has written a draft. It has no text, so everybody else passes over it, and a
/// note that is signed does not have it.
const MARK: &str = "draft";

/// Which window has written a draft, and when it sent it.
#[derive(Clone, Copy, Debug, Deserialize)]
struct Mark {
    window: Uuid,
    at: Instant,
}

impl Mark {
    fn block(self) -> Block {
        let (window, at) = (self.window.to_string(), self.at.to_string());
        block(&[("key", MARK), ("window", &window), ("at", &at)])
    }
}

fn mark(blocks: &[Block]) -> Option<Mark> {
    let block = blocks.iter().find(|block| key_of(block) == Some(MARK))?;
    serde_json::from_value(Value::Object(block.clone())).ok()
}

/// Whether nothing can be written into a note any more.
pub(crate) fn is_closed(note: &NoteAnswer) -> bool {
    matches!(note.state, NoteState::Signed | NoteState::Amended) || note.signed_at.is_some()
}

/// What became of a text.
pub(crate) enum Kept {
    /// It is in the note.
    Saved(NoteAnswer),
    /// Somebody else has written something into the note, and nothing was changed.
    Changed(NoteAnswer),
    /// The note is signed, and nothing was changed.
    Closed(NoteAnswer),
    /// The API refused it or did not answer. The note is there as far as it could be read.
    Failed(Mistakes, Option<NoteAnswer>),
}

/// How often a text is tried again when another request was faster. The browser sends one after the other, so there are
/// two at once at most.
const TRIES: usize = 3;

/// Puts the text into the note. With `is_final` it is the one to be signed, and says nothing about windows any more.
pub(crate) async fn keep(change: &Change<Draft>, note: Uuid, is_final: bool) -> Kept {
    let draft = &change.values;
    let t = change.t;
    let path = path::note(note);
    let mut there: NoteAnswer = match change.get(&path).await {
        Ok(there) => there,
        Err(failure) => return Kept::Failed(failure.into(), None),
    };
    let mut refusal = Mistakes::default();
    for _ in 0..TRIES {
        if is_closed(&there) {
            return Kept::Closed(there);
        }
        // The API would take it, but nobody ever reads what is in such a note.
        if there.state == NoteState::EnteredInError {
            let mut withdrawn = Failure::new(FailureKind::Refused);
            say!(t, "encounter.withdrawn").clone_into(&mut withdrawn.detail);
            return Kept::Failed(withdrawn.into(), Some(there));
        }
        let is_there = draft.differs_from(&there.blocks).next().is_none();
        if !is_there && !draft.may_replace(&there) {
            return Kept::Changed(there);
        }
        let mine = draft.window.filter(|_| !is_final);
        let blocks = draft.blocks(
            &there.blocks,
            mine.map(|window| Mark {
                window,
                at: change.now.into(),
            }),
        );
        let is_done = if is_final {
            blocks == there.blocks
        } else {
            is_there
        };
        if is_done || (!is_final && is_overtaken(draft, &there, change.now)) {
            return Kept::Saved(there);
        }
        let seen = Seen {
            unchanged_since: Some(there.updated_at),
        };
        let change_to = NoteChange {
            blocks: Some(blocks),
            ..NoteChange::default()
        };
        refusal = match change.patch(&address(&path, &seen), &change_to).await {
            Ok(saved) => return Kept::Saved(saved),
            Err(refusal) => refusal,
        };
        // Somebody was faster, or it was saved and only the answer got lost. What the note says now decides.
        match change.get::<NoteAnswer>(&path).await {
            Ok(now) if now.updated_at != there.updated_at => there = now,
            _ => return Kept::Failed(refusal, Some(there)),
        }
    }
    Kept::Failed(refusal, Some(there))
}

/// Whether this window has sent a newer text in the meantime, and this one is only late.
fn is_overtaken(draft: &Draft, there: &NoteAnswer, now: Timestamp) -> bool {
    mark(&there.blocks).is_some_and(|mark| Some(mark.window) == draft.window && *mark.at > now)
}
