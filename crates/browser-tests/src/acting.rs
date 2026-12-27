//! Doing what somebody would do on a page.

use crate::failure::Trouble;
use crate::find::{Find, tidy};
use crate::page::Page;
use crate::snapshot::Area;
use crate::told::{list, word};
use crate::{Failure, Words};
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

/// Something that moves for longer than this is not finished moving.
const A_FRAME: Duration = Duration::from_millis(20);

/// The keys with a name: what the browser calls them, the number they have had since the first
/// keyboards, and what they write.
const KEYS: &[(&str, u32, &str)] = &[
    ("Enter", 13, "\r"),
    ("Tab", 9, ""),
    ("Escape", 27, ""),
    ("Space", 32, " "),
    ("Backspace", 8, ""),
    ("Delete", 46, ""),
    ("ArrowLeft", 37, ""),
    ("ArrowUp", 38, ""),
    ("ArrowRight", 39, ""),
    ("ArrowDown", 40, ""),
    ("Home", 36, ""),
    ("End", 35, ""),
    ("PageUp", 33, ""),
    ("PageDown", 34, ""),
];

/// The keys that are held down with another one, and the number each adds.
const HELD: &[(&str, u32)] = &[("Alt", 1), ("Control", 2), ("Meta", 4), ("Shift", 8)];

/// What is in the way of a press, as its opening tag, or nothing when the press reaches the element
/// or something inside it.
const IN_THE_WAY: &str = "function(x,y){const at=document.elementFromPoint(x,y);\
     return !at||this.contains(at)?(at?'':'the edge of the window'):at.cloneNode().outerHTML}";

const TO_THE_MIDDLE: &str = "function(){this.scrollIntoView({block:'center',inline:'center'})}";

/// What each option says, or nothing where it cannot be chosen.
const OPTIONS: &str = "function(){return [...this.options].map(option=>\
     option.matches(':disabled')?null:option.label)}";

const PICK: &str = "function(at){this.selectedIndex=at;\
     for(const kind of ['input','change'])this.dispatchEvent(new Event(kind,{bubbles:true}))}";

/// For the fields that take a date, a time or a colour, which nobody types into letter by letter.
const SET: &str = "function(value){this.value=value;\
     for(const kind of ['input','change'])this.dispatchEvent(new Event(kind,{bubbles:true}))}";

const IS_TYPED_INTO: &str = "function(){return this.isContentEditable||\
     !['date','time','datetime-local','month','week','color','range'].includes(this.type)}";

impl Page<'_> {
    /// Presses something with the mouse, as soon as it has come to rest, can be used, and nothing lies
    /// over it.
    pub fn press(&mut self, what: &Find) -> Result<(), Failure> {
        let (x, y) = self.until(&format!("press {what}"), |page| {
            let node = page.shown(what)?;
            page.reachable(node)
        })?;
        for (kind, button) in [
            ("mouseMoved", "none"),
            ("mousePressed", "left"),
            ("mouseReleased", "left"),
        ] {
            let event = json!({ "type": kind, "x": x, "y": y, "button": button, "clickCount": 1 });
            self.ask("Input.dispatchMouseEvent", event)?;
        }
        Ok(())
    }

    /// The middle of an element, once a press there would reach it.
    fn reachable(&mut self, node: i64) -> Result<(f64, f64), Trouble> {
        if self.is_disabled(node)? {
            return Err(Trouble::NotYet("it is disabled".to_owned()));
        }
        self.ask(
            "DOM.scrollIntoViewIfNeeded",
            json!({ "backendNodeId": node }),
        )?;
        let Some(place) = self.boxes(node)?.first().copied() else {
            return Err(Trouble::NotYet("it has no place on the page".to_owned()));
        };
        self.listen(Instant::now() + A_FRAME)?;
        if self.boxes(node)?.first() != Some(&place) {
            return Err(Trouble::NotYet("it is still moving".to_owned()));
        }
        let (x, y) = middle(place);
        let in_the_way = self.on(node, IN_THE_WAY, &[x.into(), y.into()])?;
        match in_the_way.as_str() {
            Some("") => Ok((x, y)),
            _ => {
                // It may be under something that stays in place while the page moves.
                self.on(node, TO_THE_MIDDLE, &[])?;
                let cover = word(&in_the_way, "");
                Err(Trouble::NotYet(format!("{cover} lies over it")))
            }
        }
    }

    /// Puts something in the focus of the keyboard.
    pub fn focus(&mut self, what: &Find) -> Result<(), Failure> {
        self.until(&format!("go to {what}"), |page| {
            let node = page.shown(what)?;
            page.ask("DOM.focus", json!({ "backendNodeId": node }))
        })?;
        Ok(())
    }

    /// Presses a key, such as `Enter`, or several at once, such as `Shift+Tab`.
    pub fn press_key(&mut self, keys: &str) -> Result<(), Failure> {
        self.note(&format!("press the key {keys}"));
        let mut held: Vec<&str> = keys.split('+').collect();
        let key = held.pop().unwrap_or_default();
        let mut modifiers = 0;
        for name in held {
            let known = HELD.iter().find(|(known, _)| *known == name);
            let (_, adds) = known.ok_or_else(|| unknown(name))?;
            modifiers += adds;
        }
        let mut letters = key.chars();
        let (key, code, writes) = match (letters.next(), letters.next()) {
            (Some(letter), None) => {
                let code = letter.to_ascii_uppercase();
                (key, u32::from(code), key)
            }
            _ => *KEYS
                .iter()
                .find(|(known, ..)| *known == key)
                .ok_or_else(|| unknown(key))?,
        };
        // What is held down together with another key is a command and writes nothing.
        let writes = if modifiers & !8 == 0 { writes } else { "" };
        self.strike(key, code, writes, modifiers, &[])
    }

    fn strike(
        &mut self,
        key: &str,
        code: u32,
        writes: &str,
        modifiers: u32,
        commands: &[&str],
    ) -> Result<(), Failure> {
        let name = if key == "Space" { " " } else { key };
        let down = match writes {
            "" => "rawKeyDown",
            _ => "keyDown",
        };
        let place = match key.chars().next() {
            Some(letter) if key.len() == 1 && letter.is_ascii_alphabetic() => {
                format!("Key{}", letter.to_ascii_uppercase())
            }
            Some(digit) if key.len() == 1 && digit.is_ascii_digit() => format!("Digit{digit}"),
            _ => key.to_owned(),
        };
        for (kind, writes, commands) in [(down, writes, commands), ("keyUp", "", &[][..])] {
            let event = json!({
                "type": kind,
                "key": name,
                "code": place,
                "windowsVirtualKeyCode": code,
                "modifiers": modifiers,
                "text": writes,
                "commands": commands,
            });
            self.ask("Input.dispatchKeyEvent", event)?;
        }
        Ok(())
    }

    /// Types letter by letter into whatever has the focus.
    pub fn type_text(&mut self, text: &str) -> Result<(), Failure> {
        self.note(&format!("type \"{text}\""));
        for letter in text.chars() {
            let letter = letter.to_string();
            self.strike(&letter, 0, &letter, 0, &[])?;
        }
        Ok(())
    }

    /// Writes into a field, in place of what is in it. A date is written as `2026-08-12` and a time as
    /// `09:30`, whatever the language of the page.
    pub fn fill(&mut self, what: &Find, text: &str) -> Result<(), Failure> {
        let node = self.until(&format!("fill {what} with \"{text}\""), |page| {
            let node = page.usable(what)?;
            match page.on(node, IS_TYPED_INTO, &[])? == true {
                true => page.ask("DOM.focus", json!({ "backendNodeId": node })),
                false => page.on(node, SET, &[text.into()]),
            }?;
            Ok(node)
        })?;
        if self.on(node, IS_TYPED_INTO, &[])? == true {
            self.strike("a", 65, "", 0, &["selectAll"])?;
            match text.is_empty() {
                true => self.strike("Backspace", 8, "", 0, &["deleteBackward"])?,
                false => drop(self.ask("Input.insertText", json!({ "text": text }))?),
            }
        }
        Ok(())
    }

    /// Chooses the one option of a list that says this.
    pub fn choose(&mut self, what: &Find, option: impl Into<Words>) -> Result<(), Failure> {
        let option = option.into();
        let pattern = option.pattern()?;
        self.until(&format!("choose {option} in {what}"), |page| {
            let options = page.options(what)?;
            let fits = |option: &Option<String>| {
                option.as_ref().is_some_and(|says| pattern.is_match(says))
            };
            let fitting: Vec<usize> = (0..)
                .zip(&options)
                .filter_map(|(at, option)| fits(option).then_some(at))
                .collect();
            match fitting.as_slice() {
                [only] => page.pick(what, *only),
                others => Err(Trouble::NotYet(format!(
                    "{} of its options are like that. What can be chosen: {}",
                    others.len(),
                    options.into_iter().flatten().collect::<Vec<_>>().join(", ")
                ))),
            }
        })
    }

    /// Chooses an option by where it is in the list, counted from 0, and gives what it says.
    pub fn choose_at(&mut self, what: &Find, at: usize) -> Result<String, Failure> {
        self.until(&format!("choose option {at} of {what}"), |page| {
            let options = page.options(what)?;
            match options.get(at) {
                Some(Some(option)) => page.pick(what, at).map(|()| option.clone()),
                Some(None) => Err(Trouble::NotYet("it cannot be chosen".to_owned())),
                None => {
                    let there_are = options.len();
                    Err(Trouble::NotYet(format!("it has {there_are} options")))
                }
            }
        })
    }

    /// What the options of a list say, in their order, and nothing for one that cannot be chosen.
    fn options(&mut self, what: &Find) -> Result<Vec<Option<String>>, Trouble> {
        let node = self.usable(what)?;
        let options = self.on(node, OPTIONS, &[])?;
        let options = list(&options, "").iter();
        Ok(options.map(|says| says.as_str().map(tidy)).collect())
    }

    fn pick(&mut self, what: &Find, at: usize) -> Result<(), Trouble> {
        let node = self.usable(what)?;
        self.on(node, PICK, &[at.into()]).map(drop)
    }

    /// Hands a file to a field that takes one.
    pub fn upload(&mut self, what: &Find, file: &Path) -> Result<(), Failure> {
        self.until(&format!("hand {} to {what}", file.display()), |page| {
            let node = page.usable(what)?;
            let files = json!({ "backendNodeId": node, "files": [file] });
            page.ask("DOM.setFileInputFiles", files)
        })?;
        Ok(())
    }

    /// Turns the wheel over something, by this many pixels to the right and down.
    pub fn scroll(&mut self, what: &Find, right: f64, down: f64) -> Result<(), Failure> {
        let wanted = format!("scroll {what} by {right} and {down}");
        let (x, y) = self.until(&wanted, |page| {
            let node = page.shown(what)?;
            page.reachable(node)
        })?;
        let turn = json!({ "type": "mouseWheel", "x": x, "y": y, "deltaX": right, "deltaY": down });
        self.command("Input.dispatchMouseEvent", turn)?;
        Ok(())
    }

    /// Puts other markup in the place of an element, to see how the page's stylesheet treats it.
    pub fn replace(&mut self, what: &Find, markup: &str) -> Result<(), Failure> {
        let set = "function(markup){this.outerHTML=markup}";
        self.change(&format!("replace {what}"), what, set, markup.into())
    }

    /// Makes an element this many pixels wide, at once and whatever the page's stylesheet says.
    pub fn set_width(&mut self, what: &Find, pixels: u32) -> Result<(), Failure> {
        // A stylesheet that moves to a new width, however quickly, would leave the old one for whoever
        // measures next.
        let set = "function(pixels){this.style.setProperty('transition','none','important');\
             this.style.setProperty('width',pixels+'px','important')}";
        let wanted = format!("make {what} {pixels} pixels wide");
        self.change(&wanted, what, set, pixels.into())
    }

    fn change(
        &mut self,
        wanted: &str,
        what: &Find,
        set: &str,
        value: Value,
    ) -> Result<(), Failure> {
        self.until(wanted, |page| {
            let node = page.shown(what)?;
            page.on(node, set, std::slice::from_ref(&value)).map(drop)
        })
    }

    /// Something that can be seen and used.
    fn usable(&mut self, what: &Find) -> Result<i64, Trouble> {
        let node = self.shown(what)?;
        match self.is_disabled(node)? {
            true => Err(Trouble::NotYet("it is disabled".to_owned())),
            false => Ok(node),
        }
    }
}

fn middle(place: Area) -> (f64, f64) {
    (
        place.left + place.width / 2.0,
        place.top + place.height / 2.0,
    )
}

fn unknown(key: &str) -> Failure {
    Failure::CouldNotRun(format!("there is no key called {key}"))
}
