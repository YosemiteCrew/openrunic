//! Two ways to turn speech into words: the browser on this device, and a service of the practice
//! that is spoken to over a live connection.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use js_sys::{Array, Function, JSON, Object, Reflect};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AbortController, AbortSignal, Event, Headers, MediaStream, MediaStreamConstraints,
    MediaStreamTrack, MessageEvent, RequestInit, RequestMode, RequestRedirect, Response,
    RtcDataChannel, RtcDataChannelState, RtcPeerConnection, RtcPeerConnectionState,
    RtcRtpTransceiverDirection, RtcRtpTransceiverInit, RtcSdpType, RtcSessionDescriptionInit, Url,
    UrlSearchParams,
};

use super::dictation::Speech;
use super::page::{Listener, Timer, attempt, begin, part, window};
use crate::dictation::{Failure, Hearing, Report};
use crate::language::speaks;
use crate::realtime::{COMMIT, Message, Question};
use crate::service::Service;

/// How long a service may take for the last words after somebody has pressed stop, in milliseconds.
const LAST_WORDS: f64 = 10_000.0;

/// What a microphone is told to tell.
type Tell = Rc<dyn Fn(Report)>;

/// An open microphone. Dropping it closes it, and nothing is heard of it any more.
pub enum Microphone {
    Device(Device),
    Service(Rc<Live>),
}

impl Microphone {
    pub fn open(speech: &Speech, tell: impl Fn(Report) + 'static) -> Self {
        let tell: Tell = Rc::new(tell);
        match &speech.service {
            Some(service) => Self::Service(Live::open(service.clone(), speech.clone(), tell)),
            None => Self::Device(Device::open(&speech.language, tell)),
        }
    }

    /// What has to be done when somebody presses stop. It is handed out and not done, because it
    /// may report something at once.
    pub fn stop(&self) -> Box<dyn FnOnce()> {
        match self {
            Self::Device(device) => {
                let recognition = device.recognition.clone();
                Box::new(move || {
                    if let Some(recognition) = recognition {
                        recognition.stop();
                    }
                })
            }
            Self::Service(live) => {
                let live = live.clone();
                Box::new(move || live.stop())
            }
        }
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        if let Self::Service(live) = self {
            live.release();
        }
    }
}

/// Whether speech in this language can become text here, and nowhere else than where the page says.
pub async fn hearing(speech: &Speech) -> Hearing {
    match &speech.service {
        Some(service) => {
            let languages = service.languages.iter().map(String::as_str);
            if speaks(languages, &speech.language) {
                Hearing::Ready
            } else {
                Hearing::NotThisLanguage
            }
        }
        None => on_this_device(&speech.language).await.unwrap_or_default(),
    }
}

/// Whether speech can go to a service from here, and only over a connection nobody can listen in
/// on. Otherwise the device does it, or nobody.
pub fn can_reach(service: &Service) -> bool {
    let devices = part(&window().navigator(), "mediaDevices");
    let address = Url::new(&service.endpoint);
    address.is_ok_and(|address| address.protocol() == "https:")
        && devices.is_some_and(|devices| part(&devices, "getUserMedia").is_some())
        && part(&window(), "RTCPeerConnection").is_some()
}

#[wasm_bindgen]
extern "C" {
    /// The speech recognition of the browser. The bindings do not know that it can be kept on the
    /// device.
    #[derive(Clone)]
    type Recognition;
    #[wasm_bindgen(method, setter)]
    fn set_lang(this: &Recognition, language: &str);
    #[wasm_bindgen(method, setter, js_name = processLocally)]
    fn set_process_locally(this: &Recognition, is_local: bool);
    #[wasm_bindgen(method, setter)]
    fn set_continuous(this: &Recognition, is_continuous: bool);
    #[wasm_bindgen(method, setter, js_name = interimResults)]
    fn set_interim_results(this: &Recognition, has_interim: bool);
    #[wasm_bindgen(method, setter)]
    fn set_onaudiostart(this: &Recognition, hear: Option<&Function>);
    #[wasm_bindgen(method, setter)]
    fn set_onresult(this: &Recognition, hear: Option<&Function>);
    #[wasm_bindgen(method, setter)]
    fn set_onerror(this: &Recognition, hear: Option<&Function>);
    #[wasm_bindgen(method, setter)]
    fn set_onend(this: &Recognition, hear: Option<&Function>);
    #[wasm_bindgen(method, catch)]
    fn start(this: &Recognition) -> Result<(), JsValue>;
    #[wasm_bindgen(method)]
    fn stop(this: &Recognition);
    #[wasm_bindgen(method)]
    fn abort(this: &Recognition);
}

/// The browser's own speech recognition, if it can say what it does on the device itself. One that
/// cannot would have to be believed, and most of them send the sound away.
fn recognition() -> Option<Function> {
    let kind = ["SpeechRecognition", "webkitSpeechRecognition"]
        .into_iter()
        .find_map(|name| part(&window(), name))?;
    part(&kind, "available")?.dyn_ref::<Function>()?;
    kind.dyn_into().ok()
}

async fn on_this_device(language: &str) -> Option<Hearing> {
    let kind = recognition()?;
    let query = Object::new();
    Reflect::set(&query, &"langs".into(), &Array::of1(&language.into())).ok()?;
    // Without this the browser answers for its service on the network as well.
    Reflect::set(&query, &"processLocally".into(), &true.into()).ok()?;
    let asking: Function = part(&kind, "available")?.unchecked_into();
    let answer = JsFuture::from(js_sys::Promise::resolve(&asking.call1(&kind, &query).ok()?));
    Some(Hearing::on_the_device(&answer.await.ok()?.as_string()?))
}

/// The browser's own speech recognition, listening on this device.
pub struct Device {
    recognition: Option<Recognition>,
    _hear: Listener,
}

impl Device {
    fn open(language: &str, tell: Tell) -> Self {
        let failed = tell.clone();
        let hear = Listener::new(move |event: Event| hear(&event, &*tell));
        let made = recognition().and_then(|kind| attempt(Reflect::construct(&kind, &Array::new())));
        let recognition: Option<Recognition> = made.map(JsCast::unchecked_into);
        if let Some(speech) = &recognition {
            speech.set_lang(language);
            speech.set_process_locally(true);
            // One press is one question. A microphone that stays open is one somebody forgot.
            speech.set_continuous(false);
            speech.set_interim_results(true);
            let hear = Some(hear.as_ref().unchecked_ref());
            speech.set_onaudiostart(hear);
            speech.set_onresult(hear);
            speech.set_onerror(hear);
            speech.set_onend(hear);
        }
        let is_open = recognition
            .as_ref()
            .and_then(|speech| attempt(speech.start()));
        if is_open.is_none() {
            failed(Report::Failed(Failure::Failed));
        }
        Self {
            recognition,
            _hear: hear,
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        if let Some(speech) = &self.recognition {
            speech.set_onaudiostart(None);
            speech.set_onresult(None);
            speech.set_onerror(None);
            speech.set_onend(None);
            speech.abort();
        }
    }
}

fn hear(event: &Event, tell: &dyn Fn(Report)) {
    match event.type_().as_str() {
        "audiostart" => tell(Report::Listening),
        "end" => tell(Report::Ended),
        "error" => {
            let name = part(event, "error").and_then(|name| name.as_string());
            if let Some(failure) = Failure::of_recognition(&name.unwrap_or_default()) {
                tell(Report::Failed(failure));
            }
        }
        "result" => {
            // The results before this one have been heard already.
            let from = part(event, "resultIndex").and_then(|from| from.as_f64());
            let results = part(event, "results").map(|results| Array::from(&results));
            let results = results.unwrap_or_default();
            for place in from.unwrap_or_default() as u32..results.length() {
                let result = results.get(place);
                let words = part(&result, "0").and_then(|words| part(&words, "transcript"));
                if let Some(words) = words.and_then(|words| words.as_string()) {
                    let settled = part(&result, "isFinal").is_some_and(|is| is.is_truthy());
                    tell(Report::Heard { words, settled });
                }
            }
        }
        _ => {}
    }
}

/// A live connection to the service of the practice.
pub struct Live {
    tell: Tell,
    question: RefCell<Question>,
    stop: Option<AbortController>,
    microphone: RefCell<Option<MediaStream>>,
    peer: RefCell<Option<RtcPeerConnection>>,
    channel: RefCell<Option<RtcDataChannel>>,
    deadline: RefCell<Option<Timer>>,
    hear: RefCell<Option<Listener>>,
    is_over: Cell<bool>,
}

impl Live {
    fn open(service: Service, speech: Speech, tell: Tell) -> Rc<Self> {
        let live = Rc::new(Self {
            tell,
            question: RefCell::new(Question::new(&speech.turns)),
            stop: attempt(AbortController::new()),
            microphone: RefCell::default(),
            peer: RefCell::default(),
            channel: RefCell::default(),
            deadline: RefCell::default(),
            hear: RefCell::default(),
            is_over: Cell::new(false),
        });
        let connecting = live.clone();
        begin(async move {
            if let Err(failure) = connecting.connect(&service, &speech).await {
                connecting.finish(Report::Failed(failure));
            }
        });
        live
    }

    async fn connect(self: &Rc<Self>, service: &Service, speech: &Speech) -> Result<(), Failure> {
        let signal = self.stop.as_ref().ok_or(Failure::Failed)?.signal();
        let credential = pass(speech, service, &signal).await;
        if self.is_over.get() {
            return Ok(());
        }
        // Whatever is wrong with the pass, nobody is asked for their microphone for it.
        let credential = credential.map_err(|reason| self.not_reached(&reason))?;
        let microphone = open_microphone().await.map_err(|reason| {
            let name = part(&reason, "name").and_then(|name| name.as_string());
            Failure::of_microphone(&name.unwrap_or_default())
        })?;
        let track = microphone.get_audio_tracks().get(0);
        // It is moved and never cloned: a stream has a `clone` of its own, which copies the tracks, and
        // stopping the copies leaves the microphone on.
        self.microphone.replace(Some(microphone));
        if self.is_over.get() {
            // Somebody allowed it after they had given up, and the light must not stay on.
            self.mute();
            return Ok(());
        }
        if track.is_undefined() {
            return Err(Failure::NoAudio);
        }
        self.call(service, &credential, &track.unchecked_into(), &signal)
            .await
            .map_err(|reason| self.not_reached(&reason))
    }

    /// Whoever has left has called it off themselves, and that is nothing to report.
    fn not_reached(&self, reason: &JsValue) -> Failure {
        if !self.is_over.get() {
            web_sys::console::error_1(reason);
        }
        Failure::Failed
    }

    async fn call(
        self: &Rc<Self>,
        service: &Service,
        credential: &str,
        track: &MediaStreamTrack,
        signal: &AbortSignal,
    ) -> Result<(), JsValue> {
        let peer = RtcPeerConnection::new()?;
        self.peer.replace(Some(peer.clone()));
        let one_way = RtcRtpTransceiverInit::new();
        one_way.set_direction(RtcRtpTransceiverDirection::Sendonly);
        peer.add_transceiver_with_media_stream_track_and_init(track, &one_way);
        let channel = peer.create_data_channel("events");
        self.channel.replace(Some(channel.clone()));
        let live = Rc::downgrade(self);
        let hear = Listener::new(move |event: Event| {
            if let Some(live) = live.upgrade() {
                live.hear(&event);
            }
        });
        let listener = Some(hear.as_ref().unchecked_ref());
        channel.set_onopen(listener);
        channel.set_onmessage(listener);
        channel.set_onclose(listener);
        peer.set_onconnectionstatechange(listener);
        self.hear.replace(Some(hear));

        let offer = JsFuture::from(peer.create_offer()).await?;
        let offer: RtcSessionDescriptionInit = offer.unchecked_into();
        JsFuture::from(peer.set_local_description(&offer)).await?;
        let headers = Headers::new()?;
        headers.set("Authorization", &format!("Bearer {credential}"))?;
        headers.set("Content-Type", "application/sdp")?;
        let request = RequestInit::new();
        request.set_method("POST");
        request.set_headers(&headers);
        request.set_body(&offer.get_sdp().unwrap_or_default().into());
        request.set_signal(Some(signal));
        // It goes to the address the practice has named, and nowhere that one points to.
        request.set_redirect(RequestRedirect::Error);
        let answer = text(&service.endpoint, &request).await?;
        if !self.is_over.get() {
            let description = RtcSessionDescriptionInit::new(RtcSdpType::Answer);
            description.set_sdp(&answer);
            JsFuture::from(peer.set_remote_description(&description)).await?;
        }
        Ok(())
    }

    fn hear(&self, event: &Event) {
        if self.is_over.get() {
            return;
        }
        match event.type_().as_str() {
            "open" => {
                let report = self.question.borrow_mut().listening();
                (self.tell)(report);
            }
            "message" => {
                let data = event.unchecked_ref::<MessageEvent>().data();
                let reports = self.question.borrow_mut().read(message(&data));
                for report in reports {
                    match report {
                        Report::Ended | Report::Failed(_) => self.finish(report),
                        report => (self.tell)(report),
                    }
                }
            }
            "close" => self.finish(Report::Ended),
            "connectionstatechange" => {
                let peer = self.peer.borrow().clone();
                let state = peer.map(|peer| peer.connection_state());
                if state == Some(RtcPeerConnectionState::Failed) {
                    self.finish(Report::Failed(Failure::Failed));
                }
            }
            _ => {}
        }
    }

    /// Somebody pressed stop. The microphone is off at once, and what they said before still
    /// counts, for as long as it takes the service to write it down. Whoever presses again does not
    /// wait any longer for that.
    fn stop(self: &Rc<Self>) {
        if self.is_over.get() || self.deadline.borrow().is_some() {
            return;
        }
        self.mute();
        let stop = self.question.borrow_mut().stop();
        let live = Rc::downgrade(self);
        self.deadline.replace(Timer::after(LAST_WORDS, move || {
            if let Some(live) = live.upgrade() {
                live.finish(Report::Ended);
            }
        }));
        let is_sent = !stop.commit || self.send(COMMIT);
        if stop.is_over || !is_sent {
            self.finish(Report::Ended);
        }
    }

    /// Says whether there was a connection to say it over.
    fn send(&self, message: &str) -> bool {
        let channel = self.channel.borrow().clone();
        let open = channel.filter(|channel| channel.ready_state() == RtcDataChannelState::Open);
        open.is_some_and(|channel| attempt(channel.send_with_str(message)).is_some())
    }

    fn mute(&self) {
        if let Some(microphone) = &*self.microphone.borrow() {
            for track in microphone.get_tracks().iter() {
                track.unchecked_into::<MediaStreamTrack>().stop();
            }
        }
    }

    /// The question is over. Whoever holds this has closed the microphone when they hear of it.
    fn finish(&self, report: Report) {
        if !self.is_over.get() {
            self.release();
            (self.tell)(report);
        }
    }

    /// Lets go of everything, on every way out.
    fn release(&self) {
        if self.is_over.replace(true) {
            return;
        }
        self.deadline.take();
        if let Some(stop) = &self.stop {
            stop.abort();
        }
        // Both go on saying things after they are closed, when nobody is there any more to hear them.
        if let Some(channel) = self.channel.take() {
            channel.set_onopen(None);
            channel.set_onmessage(None);
            channel.set_onclose(None);
            channel.close();
        }
        if let Some(peer) = self.peer.take() {
            peer.set_onconnectionstatechange(None);
            peer.close();
        }
        self.mute();
    }
}

async fn open_microphone() -> Result<MediaStream, JsValue> {
    let wanted = MediaStreamConstraints::new();
    wanted.set_audio(&true.into());
    let devices = window().navigator().media_devices()?;
    let asking = devices.get_user_media_with_constraints(&wanted)?;
    Ok(JsFuture::from(asking).await?.unchecked_into())
}

/// Asks our own server for a pass to the service. It has to be one for the service the page has
/// named to whoever speaks, because that is the one they agreed to.
async fn pass(speech: &Speech, service: &Service, signal: &AbortSignal) -> Result<String, JsValue> {
    let body = UrlSearchParams::new()?;
    body.append("language", &speech.language);
    let request = RequestInit::new();
    request.set_method("POST");
    request.set_mode(RequestMode::SameOrigin);
    request.set_body(&body);
    request.set_signal(Some(signal));
    let answer = JSON::parse(&text(&speech.mint, &request).await?)?;
    let word = |name: &str| part(&answer, name).and_then(|word| word.as_string());
    let credential = word("credential").filter(|word| !crate::text::trimmed(word).is_empty());
    let is_this_service = word("endpoint").as_ref() == Some(&service.endpoint);
    credential
        .filter(|_| is_this_service)
        .ok_or_else(|| "The pass is not one for the service of this page.".into())
}

async fn text(address: &str, request: &RequestInit) -> Result<String, JsValue> {
    let answer = JsFuture::from(window().fetch_with_str_and_init(address, request)).await?;
    let answer: Response = answer.unchecked_into();
    if !answer.ok() {
        return Err(format!("The answer was {}.", answer.status()).into());
    }
    let text = JsFuture::from(answer.text()?).await?;
    Ok(text.as_string().unwrap_or_default())
}

/// Reads what the service sends. Nothing in it is trusted: what is not a message is an empty one.
fn message(data: &JsValue) -> Message {
    let parsed = data.as_string().and_then(|text| JSON::parse(&text).ok());
    let word = |name: &str| part(parsed.as_ref()?, name)?.as_string();
    Message {
        kind: word("type").unwrap_or_default(),
        item: word("item_id"),
        text: word("delta").or_else(|| word("transcript")),
    }
}
