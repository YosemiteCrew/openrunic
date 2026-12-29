//! Asking the API something, and showing the answer while it is being written.
//!
//! The browser gets pieces of HTML, and only this server talks to the API. What a model wrote is a text in them, escaped
//! like everything else that somebody has typed.

use std::ops::RangeInclusive;
use std::time::Duration;

use maud::{Html, html};
use openrunic_api_assistant::path;
use openrunic_api_assistant::turns::{Event, Mode, NewTurn};
use openrunic_app_core::{Answer, Change, Events, Mistakes, Page, Pieces, Reply};
use openrunic_i18n::Language;
use serde::{Deserialize, Serialize};
use tokio::time::sleep;
use uuid::Uuid;

use crate::turn::{Heard, Reader, Turn};

/// The id of the form with the question. Its fields are those of [`Question`].
pub const COMPOSER: &str = "assistant-composer";

/// The id of the list of turns. The voice reads from it.
pub const TURNS: &str = "assistant-turns";

const TRANSCRIPT: &str = "assistant-transcript";
const INTRO: &str = "assistant-intro";
const NEXT: &str = "assistant-next";
const SAID: &str = "assistant-said";

/// What the API says to somebody whose last turn still runs. Every limit of a turn has the same code, so only the sentence
/// tells this one from the others.
const TOO_EARLY: &str = "One turn at a time. The previous one is still running.";

/// What stands in the form.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Question {
    /// What somebody wants to know.
    pub question: String,
    /// The chart that the answer has to stay in. In the portal that is the record of whoever has signed in, and the
    /// API answers about no other there.
    pub chart: Option<Uuid>,
    /// How many questions came before. [`Conversation::transcript`] has the field for it.
    pub turn: u32,
}

/// How an app shows its conversations.
#[derive(Clone, Copy, Debug)]
pub struct Conversation {
    /// Who reads the answers.
    pub reader: Reader,
    /// The class of the list of turns.
    pub list: &'static str,
    /// The class of a turn in it.
    pub item: &'static str,
    /// Draws what stands in a turn, whether it is over or not.
    pub draw: fn(Language, &Turn) -> Html,
    /// Says in one sentence how it is with a turn. A screen reader reads it out.
    pub announce: fn(Language, &Turn) -> String,
}

impl Conversation {
    /// The conversation on a page: `intro` as long as nobody has asked anything, or the turn that was just answered.
    /// `next` is the number of the next question.
    ///
    /// The program in the browser adds every new turn to it and keeps what is in it when the page around it changes. The
    /// server has no memory of a conversation, so what it sends on a new page is an empty one.
    #[must_use]
    pub fn transcript(
        &self,
        t: Language,
        class: &str,
        intro: &Html,
        turn: Option<&Turn>,
        next: u32,
    ) -> Html {
        html! {
            div class=(class) id=(TRANSCRIPT) data-keep {
                div id=(INTRO) { @if turn.is_none() { (intro) } }
                ol class=(self.list) id=(TURNS) { @if let Some(turn) = turn { (self.item(t, turn)) } }
                span id=(NEXT) { (number(next)) }
            }
        }
    }

    /// The same place with nothing in it, for a panel in which nobody can ask anything at the moment.
    ///
    /// The conversation that is on the page stays there. Where there is none yet, the next
    /// [`transcript`](Self::transcript) begins it.
    #[must_use]
    pub fn transcript_so_far(class: &str) -> Html {
        html! { div class=(class) id=(TRANSCRIPT) data-keep {} }
    }

    /// Where a screen reader hears how it is with the last question. `class` hides it from everybody else.
    ///
    /// The conversation itself is not read out while it grows, because a screen reader would begin again with every
    /// word. This says one sentence when an answer begins and one when it ends.
    #[must_use]
    pub fn status(&self, t: Language, class: &str, turn: Option<&Turn>) -> Html {
        html! {
            output class=(class) id=(SAID) aria-live="polite" {
                @if let Some(turn) = turn { ((self.announce)(t, turn)) }
            }
        }
    }

    /// Asks the API, and answers with what comes back: bit by bit where the program in the browser takes it, and with a
    /// whole page otherwise. `page` draws that page, with the turn or without any when nothing was asked. Where the
    /// program takes the answer bit by bit it is never sent.
    ///
    /// It only ever reads. ADR-0005 wants the records read again before a person approves a change, and there is no page
    /// that does so.
    ///
    /// # Errors
    ///
    /// When nobody is signed in any more. Everything else that goes wrong is a part of the turn.
    pub async fn answer(
        self,
        change: &Change<Question>,
        page: impl Fn(Option<&Turn>) -> Page,
    ) -> Answer<Reply> {
        let asked = change.values.question.trim();
        if asked.is_empty() {
            return if change.takes_pieces() {
                change.pieces(&at(TURNS), "", async |_| Ok(()))
            } else {
                change.ask(page(None))
            };
        }
        let number = change.values.turn;
        let mut turn = Turn::new(number, asked, self.reader);
        let question = NewTurn {
            message: asked.to_owned(),
            turn_index: number,
            mode: Mode::Read,
            chart_patient_id: change.values.chart,
            // The page says above the field what the assistant is for and where a question goes.
            disclosure_shown: true,
        };
        match Asked::new(change, question).await {
            Ok(asked) if change.takes_pieces() => self.in_pieces(change, turn, asked),
            Ok(mut asked) => {
                while !turn.is_over() {
                    turn = asked.hear(turn).await.0;
                }
                change.ask(page(Some(&turn)))
            }
            Err(mistakes) => {
                let turn = turn.broken_off();
                // Whoever is not signed in any more is sent to sign in.
                let refused = change.again(&mistakes, page(Some(&turn)))?;
                if change.takes_pieces() {
                    self.whole(change, turn)
                } else {
                    Ok(refused)
                }
            }
        }
    }

    /// Shows a turn that is over already, such as a question that the portal answers itself. `page` is the same as for
    /// [`answer`](Self::answer).
    ///
    /// # Errors
    ///
    /// Never.
    pub fn at_once(
        self,
        change: &Change<Question>,
        turn: Turn,
        page: impl Fn(Option<&Turn>) -> Page,
    ) -> Answer<Reply> {
        if change.takes_pieces() {
            self.whole(change, turn)
        } else {
            change.ask(page(Some(&turn)))
        }
    }

    fn whole(self, change: &Change<Question>, turn: Turn) -> Answer<Reply> {
        let (t, next) = (change.t, change.values.turn.saturating_add(1));
        change.pieces(&at(TURNS), "", async move |pieces| {
            Shown::begin(self, t, turn, next, pieces);
            Ok(())
        })
    }

    fn in_pieces(self, change: &Change<Question>, turn: Turn, mut asked: Asked) -> Answer<Reply> {
        let (t, next) = (change.t, change.values.turn.saturating_add(1));
        change.pieces(&at(TURNS), "", async move |pieces| {
            let mut shown = Shown::begin(self, t, turn, next, pieces);
            while !shown.turn.is_over() {
                let (turn, heard) = asked.hear(shown.turn.clone()).await;
                shown.go_on(turn, &heard);
            }
            Ok(())
        })
    }

    fn item(&self, t: Language, turn: &Turn) -> Html {
        html! { li class=(self.item) id=(turn.id) { ((self.draw)(t, turn)) } }
    }
}

/// A question that the API has been asked.
struct Asked {
    question: NewTurn,
    events: Events,
    /// To ask again with, and how many seconds to wait before it: less often every time, and not quite a minute in all.
    change: Change<Question>,
    pauses: RangeInclusive<u64>,
}

impl Asked {
    async fn new(change: &Change<Question>, question: NewTurn) -> Result<Self, Mistakes> {
        Ok(Self {
            events: change.stream(path::TURNS, &question).await?,
            question,
            change: change.clone(),
            pauses: 1..=10,
        })
    }

    /// Waits for what the API says next and adds it to the turn. When nothing more comes although the turn is not over, it
    /// has broken off.
    ///
    /// Somebody has one turn at a time there, and one that they have stopped goes on until the model has said what it was
    /// saying. The page lets them ask the next question at once, so it is asked again for them until its turn has come.
    async fn hear(&mut self, mut turn: Turn) -> (Turn, Heard) {
        while let Ok(Some(event)) = self.events.next().await {
            let is_too_early =
                matches!(&event, Event::Failed { detail, .. } if detail == TOO_EARLY);
            let Some(pause) = self.pauses.next().filter(|_| is_too_early) else {
                let heard = turn.hear(event);
                return (turn, heard);
            };
            sleep(Duration::from_secs(pause)).await;
            match self.change.stream(path::TURNS, &self.question).await {
                Ok(events) => self.events = events,
                Err(_) => break,
            }
        }
        (turn.broken_off(), Heard::More)
    }
}

/// How the browser program finds an element.
fn at(id: &str) -> String {
    format!("#{id}")
}

/// The field with the number of the next question. It stands in the conversation, because the two are kept together.
fn number(next: u32) -> Html {
    html! { input type="hidden" name="turn" value=(next) form=(COMPOSER) autocomplete="off"; }
}

/// A turn that somebody is looking at while it grows.
struct Shown {
    conversation: Conversation,
    t: Language,
    turn: Turn,
    pieces: Pieces,
    /// What the browser puts on the page if somebody stops the answer, or if the connection breaks. It has to have that
    /// before, and it takes the last one it was given.
    if_stopped: String,
    if_lost: String,
}

impl Shown {
    /// Puts the question on the page, before the API has said anything.
    fn begin(
        conversation: Conversation,
        t: Language,
        turn: Turn,
        next: u32,
        pieces: Pieces,
    ) -> Self {
        let mut shown = Self {
            conversation,
            t,
            turn,
            pieces,
            if_stopped: String::new(),
            if_lost: String::new(),
        };
        shown.prepare_for_the_end();
        let drawn = conversation.item(t, &shown.turn);
        shown.pieces.replace(&at(INTRO), html! {});
        shown.pieces.append(&at(TURNS), drawn);
        shown.pieces.replace(&at(NEXT), number(next));
        shown.announce();
        shown
    }

    fn go_on(&mut self, turn: Turn, heard: &Heard) {
        self.turn = turn;
        if *heard == Heard::Nothing {
            return;
        }
        self.prepare_for_the_end();
        if let Heard::Words(words) = heard {
            let place = at(&self.turn.growing());
            self.pieces.append(&place, html! { (words) });
            return;
        }
        let drawn = (self.conversation.draw)(self.t, &self.turn);
        self.pieces.replace(&at(&self.turn.id), drawn);
        if self.turn.is_over() {
            self.announce();
        }
    }

    fn announce(&self) {
        let said = (self.conversation.announce)(self.t, &self.turn);
        self.pieces.replace(&at(SAID), html! { (said) });
    }

    /// Tells the browser how the turn has to look if it ends here. That comes before anything is shown, so that whoever
    /// stops the answer a moment later keeps what they were just reading. Most words do not change it: until the records
    /// have arrived there would be nothing to show.
    fn prepare_for_the_end(&mut self) {
        let (turn, said) = (at(&self.turn.id), at(SAID));
        let (draw, announce) = (self.conversation.draw, self.conversation.announce);
        let look = |turn: &Turn| (draw(self.t, turn), html! { (announce(self.t, turn)) });
        let (stopped, lost) = (look(&self.turn.stopped()), look(&self.turn.broken_off()));
        if is_new(&mut self.if_stopped, &stopped.0) {
            self.pieces.replace_if_stopped(&turn, stopped.0);
            self.pieces.replace_if_stopped(&said, stopped.1);
        }
        if is_new(&mut self.if_lost, &lost.0) {
            self.pieces.replace_if_lost(&turn, lost.0);
            self.pieces.replace_if_lost(&said, lost.1);
        }
    }
}

/// Whether the browser does not have this yet. It is written down as what it has.
fn is_new(known: &mut String, drawn: &Html) -> bool {
    let drawn = drawn.clone().into_string();
    let is_new = *known != drawn;
    *known = drawn;
    is_new
}
