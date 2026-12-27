//! The switch that has answers read aloud. What it decides is in [`crate::reading_aloud`]; this
//! shows it and makes the sound.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use js_sys::{JSON, Object, Reflect};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AbortController, AbortSignal, Blob, Element, Event, Headers, HtmlAudioElement, HtmlElement,
    HtmlInputElement, RequestInit, Response, SpeechSynthesis, SpeechSynthesisUtterance,
    SpeechSynthesisVoice, Url,
};

use super::dictation::Speech;
use super::page::{
    Listener, all, around, attempt, begin, children, document, first, is, mark, named, part, says,
    window, write,
};
use crate::language::speaks;
use crate::reading_aloud::{Answer, Ending, Reading, Voice};

struct Control {
    element: HtmlElement,
    /// Whose record it is about.
    record: String,
    speech: Speech,
    voice: Voice,
    reading: Reading,
    /// What makes the sound, and the `id` of the answer it reads.
    playing: Option<(String, Playing)>,
}

thread_local! {
    static CONTROLS: RefCell<Vec<Control>> = const { RefCell::new(Vec::new()) };
    static IS_LISTENING: Cell<bool> = const { Cell::new(false) };
}

fn with<T>(element: &HtmlElement, act: impl FnOnce(&mut Control) -> T) -> Option<T> {
    CONTROLS.with_borrow_mut(|controls| {
        let mut controls = controls.iter_mut();
        controls
            .find(|control| control.element == *element)
            .map(act)
    })
}

/// Looks at which controls there are now, and what for, and offers them the answers on the page.
pub fn settle() {
    let elements = all(&document(), "[data-read-aloud]");
    let gone = CONTROLS.with_borrow_mut(|controls| {
        let gone = controls.extract_if(.., |control| !elements.contains(&control.element));
        gone.collect::<Vec<_>>()
    });
    drop(gone);
    if !elements.is_empty() {
        listen_for_voices();
    }
    for element in elements {
        let record = says(&element, "data-for");
        let speech = Speech::of(&element);
        let is_same = with(&element, |control| {
            let is_same = control.speech == speech;
            if !is_same || control.record != record {
                control.reading.revoke();
            }
            control.record.clone_from(&record);
            control.speech = speech.clone();
            is_same
        });
        if is_same.is_none() {
            CONTROLS.with_borrow_mut(|controls| {
                controls.push(Control {
                    element: element.clone(),
                    record,
                    speech: speech.clone(),
                    voice: Voice::Missing,
                    reading: Reading::default(),
                    playing: None,
                });
            });
        }
        if is_same != Some(true) {
            find_voice(&element);
        }
        offer(&element);
        draw(&element);
    }
}

/// A browser loads its voices when it is asked for them, and says when they are there.
fn listen_for_voices() {
    if let Some(device) = device().filter(|_| !IS_LISTENING.replace(true)) {
        let changed = Closure::<dyn Fn()>::new(|| {
            let elements = all(&document(), "[data-read-aloud]");
            for element in elements {
                find_voice(&element);
                draw(&element);
            }
        });
        let listener = changed.as_ref().unchecked_ref();
        attempt(device.add_event_listener_with_callback("voiceschanged", listener));
        changed.forget();
    }
}

fn find_voice(element: &HtmlElement) {
    let speech = with(element, |control| control.speech.clone());
    let Some(speech) = speech else { return };
    let voice = match &speech.service {
        Some(service) => Voice::of(Some(&service.languages), &speech.language),
        None => {
            let languages = device().map(|device| {
                let voices = voices(&device);
                voices.iter().map(SpeechSynthesisVoice::lang).collect()
            });
            let languages: Option<Vec<String>> = languages;
            Voice::of(languages.as_deref(), &speech.language)
        }
    };
    with(element, |control| {
        control.voice = voice;
        control.reading.silence(voice);
    });
}

/// The turns of the conversation that a control reads from.
fn turns(control: &HtmlElement) -> Vec<Element> {
    let conversation = named(&document(), &says(control, "data-read-aloud"));
    conversation.map_or_else(Vec::new, |conversation| children(&conversation))
}

/// Offers the answers that are complete, in the words that are on the screen.
fn offer(element: &HtmlElement) {
    for turn in turns(element) {
        let answer = if turn.has_attribute("data-answer") {
            Some(turn.clone().unchecked_into())
        } else {
            first(&turn, "[data-answer]")
        };
        if let Some(answer) = answer.filter(|_| !turn.id().is_empty()) {
            with(element, |control| {
                control.reading.offer(&turn.id(), || answer.inner_text());
            });
        }
    }
}

/// Silences everything and forgets that anybody wanted to be read to.
pub fn stop_everything() {
    let elements = CONTROLS.with_borrow_mut(|controls| {
        let silence = |control: &mut Control| {
            control.reading.revoke();
            control.element.clone()
        };
        controls.iter_mut().map(silence).collect::<Vec<_>>()
    });
    for element in elements {
        // What is on the page already is not read later, when somebody asks to be read to again.
        offer(&element);
        draw(&element);
    }
}

/// Somebody changed something. If it was the switch, this turns it on or off.
pub fn switch(target: &Element) {
    let element = around(target, "[data-read-aloud]");
    if let Some(element) = element.filter(|_| is(target, "[data-part=switch]")) {
        let is_on = target.unchecked_ref::<HtmlInputElement>().checked();
        with(&element, |control| control.reading.switch(is_on));
        draw(&element);
    }
}

/// Says whether somebody pressed the button that stops the voice.
pub fn click(target: &Element) -> bool {
    let stop = around(target, "[data-read-aloud] [data-part=stop]");
    let element = stop.and_then(|stop| around(&stop, "[data-read-aloud]"));
    if let Some(element) = &element {
        with(element, |control| control.reading.interrupt());
        draw(element);
    }
    element.is_some()
}

/// Makes the sound that belongs to what is being read.
fn play(element: &HtmlElement) {
    let changed = with(element, |control| {
        let wanted = control.reading.speaking().cloned();
        let playing = control.playing.as_ref().map(|(id, _)| id);
        let is_same = playing == wanted.as_ref().map(|answer| &answer.id);
        (!is_same).then(|| (control.playing.take(), wanted, control.speech.clone()))
    });
    let Some((before, wanted, speech)) = changed.flatten() else {
        return;
    };
    drop(before);
    let Some(Answer { id, text }) = wanted else {
        return;
    };
    let control = element.clone();
    let read = id.clone();
    let playing = Playing::of(&speech, &text, move |ending| {
        with(&control, |control| control.reading.ended(&read, ending));
        draw(&control);
    });
    with(element, |control| match playing {
        Some(playing) => control.playing = Some((id, playing)),
        None => control.reading.ended(&id, Ending::Failed),
    });
}

/// Says on the page what is going on.
fn draw(element: &HtmlElement) {
    play(element);
    let last = turns(element).pop().map(|last| last.id());
    let drawn = with(element, |control| {
        (
            control.voice,
            control.reading.is_on(),
            control.reading.speaking().is_some(),
            control.reading.says(last.as_deref()),
        )
    });
    let Some((voice, is_on, is_speaking, status)) = drawn else {
        return;
    };
    let sentence = |name: Option<&str>| name.map(|name| says(element, name)).unwrap_or_default();
    mark(element, "hidden", voice == Voice::Missing);
    let switch = first(element, "[data-part=switch]");
    if let Some(switch) = &switch {
        let switch: &HtmlInputElement = switch.unchecked_ref();
        switch.set_checked(is_on);
        switch.set_disabled(voice.note().is_some());
    }
    if let Some(note) = first(element, "[data-part=note]") {
        mark(&note, "hidden", voice.note().is_none());
        write(&note, &sentence(voice.note()));
    }
    if let Some(place) = first(element, "[data-part=status]") {
        write(&place, &sentence(status));
    }
    if let Some(stop) = first(element, "[data-part=stop]") {
        if let Some(switch) = switch.filter(|_| !is_speaking && is(&stop, ":focus")) {
            attempt(switch.focus());
        }
        mark(&stop, "hidden", !is_speaking);
    }
}

/// The voice of the device.
fn device() -> Option<SpeechSynthesis> {
    part(&window(), "SpeechSynthesisUtterance")?;
    part(&window(), "speechSynthesis").map(JsCast::unchecked_into)
}

fn voices(device: &SpeechSynthesis) -> Vec<SpeechSynthesisVoice> {
    let voices = device.get_voices();
    voices.iter().map(JsCast::unchecked_into).collect()
}

/// Whoever is told how an answer ended.
type Tell = Rc<dyn Fn(Ending)>;

/// An answer that is being read. Dropping it makes it silent, and nothing is heard of it any more.
enum Playing {
    Device(Spoken),
    Service(Rc<Sound>),
}

impl Playing {
    fn of(speech: &Speech, text: &str, tell: impl Fn(Ending) + 'static) -> Option<Self> {
        let tell: Tell = Rc::new(tell);
        match &speech.service {
            Some(service) => {
                let sound = Sound::play(service.endpoint.clone(), text, &speech.language, tell);
                attempt(sound).map(Self::Service)
            }
            None => {
                let spoken = Spoken::speak(device()?, text, &speech.language, tell);
                attempt(spoken).map(Self::Device)
            }
        }
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        match self {
            Self::Device(spoken) => spoken.stop(),
            Self::Service(sound) => sound.stop(),
        }
    }
}

/// Hears when something ends, and whether it ended well.
fn ending(tell: Tell) -> Listener {
    Listener::new(move |event: Event| {
        tell(match event.type_().as_str() {
            "error" => Ending::Failed,
            _ => Ending::Heard,
        });
    })
}

/// The voice of the device, reading.
struct Spoken {
    device: SpeechSynthesis,
    /// Kept, because a browser may forget one that nobody holds, and then never says that it ended.
    words: SpeechSynthesisUtterance,
    _hear: Listener,
}

impl Spoken {
    fn speak(
        device: SpeechSynthesis,
        text: &str,
        language: &str,
        tell: Tell,
    ) -> Result<Self, JsValue> {
        // Two answers at once would be worse than either, and a browser puts them in a queue.
        device.cancel();
        let words = SpeechSynthesisUtterance::new_with_text(text)?;
        words.set_lang(language);
        // A browser that is only told the language may still take its own voice, and nobody
        // understands Spanish that is read as if it were English.
        let voices = voices(&device);
        let mut voices = voices.iter();
        if let Some(voice) = voices.find(|voice| speaks([voice.lang().as_str()], language)) {
            words.set_voice(Some(voice));
        }
        let hear = ending(tell);
        words.set_onend(Some(hear.as_ref().unchecked_ref()));
        words.set_onerror(Some(hear.as_ref().unchecked_ref()));
        device.speak(&words);
        Ok(Self {
            device,
            words,
            _hear: hear,
        })
    }

    fn stop(&self) {
        self.words.set_onend(None);
        self.words.set_onerror(None);
        self.device.cancel();
    }
}

/// Sound that comes from the service of the practice.
struct Sound {
    asking: AbortController,
    audio: HtmlAudioElement,
    address: RefCell<Option<String>>,
    _hear: Listener,
}

impl Sound {
    fn play(endpoint: String, text: &str, language: &str, tell: Tell) -> Result<Rc<Self>, JsValue> {
        // The service gets the words and their language, and nothing about whose they are.
        let speech = Object::new();
        Reflect::set(&speech, &"text".into(), &text.into())?;
        Reflect::set(&speech, &"language".into(), &language.into())?;
        let body = JSON::stringify(&speech)?;

        let hear = ending(tell.clone());
        let audio = HtmlAudioElement::new()?;
        audio.set_onended(Some(hear.as_ref().unchecked_ref()));
        audio.set_onerror(Some(hear.as_ref().unchecked_ref()));
        let sound = Rc::new(Self {
            asking: AbortController::new()?,
            audio,
            address: RefCell::default(),
            _hear: hear,
        });
        let playing = sound.clone();
        begin(async move {
            let signal = playing.asking.signal();
            let result = playing.fetch(&endpoint, &body.into(), &signal).await;
            if let Err(reason) = result
                && !signal.aborted()
            {
                web_sys::console::error_1(&reason);
                tell(Ending::Failed);
            }
        });
        Ok(sound)
    }

    async fn fetch(
        &self,
        endpoint: &str,
        body: &JsValue,
        signal: &AbortSignal,
    ) -> Result<(), JsValue> {
        let headers = Headers::new()?;
        headers.set("Content-Type", "application/json")?;
        headers.set("Accept", "audio/*, */*")?;
        let request = RequestInit::new();
        request.set_method("POST");
        request.set_headers(&headers);
        request.set_body(body);
        request.set_signal(Some(signal));
        let answer = JsFuture::from(window().fetch_with_str_and_init(endpoint, &request)).await?;
        let answer: Response = answer.unchecked_into();
        if !answer.ok() {
            return Err(format!("The answer was {}.", answer.status()).into());
        }
        let sound: Blob = JsFuture::from(answer.blob()?).await?.unchecked_into();
        if signal.aborted() {
            return Ok(());
        }
        let address = Url::create_object_url_with_blob(&sound)?;
        self.audio.set_src(&address);
        self.address.replace(Some(address));
        JsFuture::from(self.audio.play()?).await?;
        Ok(())
    }

    fn stop(&self) {
        self.asking.abort();
        self.audio.set_onended(None);
        self.audio.set_onerror(None);
        attempt(self.audio.pause());
        if let Some(address) = self.address.take() {
            self.audio.set_src("");
            attempt(Url::revoke_object_url(&address));
        }
    }
}
