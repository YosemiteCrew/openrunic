use openrunic_browser_tests::{Failure, Page, button, heading, link, selector, text};
use serde_json::json;

use crate::support::{Answer, Gate, Request, has_focus, holds, look_away, on_with, wait};

/// The speech recognition of a browser, which a test tells what to hear.
pub const DEVICE: &str = "
    window.opened = [];
    window.SpeechRecognition = class {
        static async available(query) { window.query = query; return window.canHear ?? 'available' }
        start() { opened.push(this); this.isOpen = true }
        stop() { this.isStopped = true }
        abort() { this.isOpen = false }
    };
    window.webkitSpeechRecognition = undefined;
    window.tell = (kind, more) => {
        const hear = opened.at(-1)['on' + kind];
        if (hear) hear(Object.assign(new Event(kind), more));
    };
    window.hear = (words, isFinal, before = 0) => tell('result', {
        resultIndex: before,
        results: [...Array(before).fill(0), Object.assign([{ transcript: words }], { isFinal })],
    });";

/// A question that can be spoken, about the record of `whom`, with `more` on the control.
fn page_for(whom: &str, more: &str) -> Answer {
    Answer::page(
        "Assistant",
        &format!(
            r##"<h1>{whom}</h1><a href="/1">One</a> <a href="/2">Two</a> <a href="/es">Three</a>
            <a href="/home">Home</a>
            <form method="post" action="/close" data-stream><button>Close</button></form>
            <label for="question">Question</label><textarea id="question" maxlength="30"></textarea>
            <div id="place"><div id="dictate" hidden data-dictate="#question" data-for="{whom}" {more}
                data-hint="Speech stays on this device."
                data-hint-service="Speech goes to Example Voice."
                data-starting="Allow the microphone."
                data-listening="Listening."
                data-denied="The microphone is not allowed."
                data-no-speech="Nothing was heard."
                data-no-audio="There is no microphone."
                data-off-device="Nothing was sent."
                data-failed="It did not work."
                data-no-language="Not in this language."
                data-no-language-service="Not agreed for this language."
                data-not-installed="Install the language first.">
            <button type="button" id="start" data-part="start">Speak</button>
            <button type="button" id="stop" data-part="stop" hidden>Stop</button>
            <output data-part="status"></output><p id="heard" data-part="heard" hidden></p>
            <p data-part="note"></p></div></div>"##
        ),
    )
}

fn app(request: &Request) -> Answer {
    match request.path() {
        "/" => page_for("/1", ""),
        "/es" => page_for("/1", r#"lang="es""#),
        "/home" => Answer::page("Home", "<h1>Home</h1>"),
        "/close" => Answer::in_pieces(&[(
            0,
            r##"<template data-into="#place" data-how="replace"></template>"##,
        )]),
        path => page_for(path, ""),
    }
}

const QUESTION: &str = "document.getElementById('question').value";

#[test]
fn what_somebody_says_is_written_where_they_would_have_typed_it() {
    on_with(DEVICE, app, |page, server| {
        page.sees(&text("Speech stays on this device."))?;
        holds(
            page,
            "query.processLocally === true && query.langs.join() === 'en' && opened.length === 0",
        )?;
        page.press(&button("Speak"))?;
        page.sees(&text("Allow the microphone."))?;
        page.does_not_see(&button("Speak"))?;
        has_focus(page, "stop")?;
        holds(
            page,
            "opened.length === 1 && opened[0].processLocally && opened[0].lang === 'en'
                && opened[0].interimResults && !opened[0].continuous",
        )?;
        page.evaluate("tell('audiostart')")?;
        page.sees(&text("Listening."))?;
        page.evaluate("hear('when was', false)")?;
        page.sees(&selector("#heard").saying("when was"))?;
        holds(page, &format!("{QUESTION} === ''"))?;
        // A browser may promise more results than it has.
        page.evaluate("tell('result', { resultIndex: 0, results: [null, [], [{}]] })")?;
        page.evaluate("hear('When was the last visit?', true)")?;
        holds(page, &format!("{QUESTION} === 'When was the last visit?'"))?;
        page.does_not_see(&selector("#heard"))?;
        page.press(&button("Stop"))?;
        holds(page, "opened[0].isStopped === true")?;
        // What was said before the press still counts.
        page.evaluate("hear('Please.', true, 1)")?;
        page.evaluate("tell('end')")?;
        holds(
            page,
            &format!("{QUESTION} === 'When was the last visit? Pleas'"),
        )?;
        page.sees(&button("Speak"))?;
        has_focus(page, "start")?;
        assert_eq!(server.asked("/").len(), 1, "nothing is sent by itself");
        Ok(())
    });
}

#[test]
fn every_way_it_can_fail_is_said() {
    on_with(DEVICE, app, |page, _| {
        for (name, words) in [
            ("not-allowed", "The microphone is not allowed."),
            ("no-speech", "Nothing was heard."),
            ("audio-capture", "There is no microphone."),
            ("network", "Nothing was sent."),
            ("bad-grammar", "It did not work."),
        ] {
            page.press(&button("Speak"))?;
            page.evaluate(&format!(
                "tell('error', {{ error: '{name}' }}); tell('end')"
            ))?;
            page.sees(&text(words))?;
            page.sees(&button("Speak"))?;
        }
        page.press(&button("Speak"))?;
        page.evaluate("tell('error', { error: 'aborted' }); tell('end')")?;
        page.sees(&button("Speak"))?;
        page.does_not_see(&text("It did not work."))?;
        page.tolerates("no microphone here")?;
        page.evaluate(
            "SpeechRecognition.prototype.start = () => { throw new Error('no microphone here') }",
        )?;
        page.press(&button("Speak"))?;
        page.sees(&text("It did not work."))
    });
}

/// Does something while the microphone is open, after which it is closed for good.
fn closes_the_microphone(act: impl FnOnce(&mut Page<'_>) -> Result<(), Failure>) {
    on_with(DEVICE, app, |page, _| {
        page.press(&button("Speak"))?;
        page.evaluate("tell('audiostart'); hear('Is it', false)")?;
        page.sees(&text("Listening."))?;
        act(page)?;
        holds(page, "opened.length === 1 && opened[0].isOpen === false")?;
        page.does_not_see(&text("Listening."))?;
        // A result that comes late belongs to nobody any more.
        page.evaluate("hear('Is it benign?', true); tell('end')")?;
        wait(100);
        page.does_not_see(&text("Is it benign?"))
    });
}

/// Whether the question is still empty, and can be asked again.
fn is_as_before(page: &mut Page<'_>) -> Result<(), Failure> {
    holds(page, &format!("{QUESTION} === ''"))?;
    page.sees(&button("Speak"))
}

#[test]
fn another_record_closes_the_microphone() {
    closes_the_microphone(|page| {
        page.press(&link("Two"))?;
        page.arrives_at("/2")?;
        is_as_before(page)
    });
}

#[test]
fn another_language_closes_the_microphone() {
    closes_the_microphone(|page| {
        page.press(&link("Three"))?;
        page.arrives_at("/es")?;
        holds(page, "query.langs.join() === 'es'")?;
        is_as_before(page)
    });
}

#[test]
fn a_page_without_the_control_closes_the_microphone() {
    closes_the_microphone(|page| {
        page.press(&link("Home"))?;
        page.sees(&heading("Home"))
    });
    // The same goes for a panel that is closed, which only takes a part of the page away.
    closes_the_microphone(|page| {
        page.press(&button("Close"))?;
        page.does_not_see(&button("Speak"))
    });
}

#[test]
fn a_page_nobody_looks_at_closes_the_microphone() {
    closes_the_microphone(|page| {
        look_away(page, true)?;
        is_as_before(page)
    });
}

#[test]
fn a_page_about_the_same_record_leaves_the_microphone_open() {
    on_with(DEVICE, app, |page, _| {
        page.press(&button("Speak"))?;
        page.evaluate("tell('audiostart')")?;
        page.press(&link("One"))?;
        page.arrives_at("/1")?;
        page.sees(&text("Listening."))?;
        holds(page, "opened[0].isOpen === true")
    });
}

#[test]
fn what_the_device_cannot_do_is_said_and_never_done_elsewhere() {
    on_with(DEVICE, app, |page, _| {
        for (answer, words, way) in [
            ("downloadable", "Install the language first.", "Three"),
            ("unavailable", "Not in this language.", "One"),
        ] {
            page.evaluate(&format!("window.canHear = '{answer}'"))?;
            page.press(&link(way))?;
            page.sees(&text(words))?;
            page.sees_disabled(&button("Speak"))?;
        }
        Ok(())
    });
}

#[test]
fn nothing_is_offered_before_the_browser_has_answered_for_the_language_of_the_page() {
    let waiting = "window.canHear = new Promise(answer => { window.answer = answer });";
    on_with(&format!("{DEVICE}{waiting}"), app, |page, _| {
        wait(200);
        page.does_not_see(&button("Speak"))?;
        page.evaluate("window.canHear = 'unavailable'")?;
        page.press(&link("Three"))?;
        page.sees(&text("Not in this language."))?;
        // This is about the language of the page before.
        page.evaluate("answer('available')")?;
        wait(100);
        page.sees(&text("Not in this language."))?;
        page.sees_disabled(&button("Speak"))
    });
}

#[test]
fn a_browser_that_does_not_say_where_it_listens_is_not_used() {
    for script in [
        "window.SpeechRecognition = window.webkitSpeechRecognition = class { start() {} };",
        "window.SpeechRecognition = window.webkitSpeechRecognition = undefined;",
        "window.SpeechRecognition = class { static available() { throw new Error('no') } };",
        "window.SpeechRecognition = class { static async available() { throw new Error('no') } };",
    ] {
        on_with(script, app, |page, _| {
            wait(200);
            page.does_not_see(&button("Speak"))?;
            page.does_not_see(&text("Speech stays on this device."))
        });
    }
}

#[test]
fn a_browser_with_a_name_of_its_own_for_it_can_be_used_as_well() {
    let renamed =
        "window.webkitSpeechRecognition = SpeechRecognition; SpeechRecognition = undefined;";
    on_with(&format!("{DEVICE}{renamed}"), app, |page, _| {
        page.press(&button("Speak"))?;
        holds(page, "opened.length === 1 && opened[0].processLocally")
    });
}

/// The service of a practice at the other end of a real connection. It keeps what it is asked and
/// told, and a test makes it speak. The microphone is silence that the browser has made itself, and
/// the time for the last words passes when a test says so.
const SERVICE: &str = "{
    const { fetch, setTimeout, clearTimeout, RTCPeerConnection: Connection } = window;
    window.told = [];
    window.deadlines = [];
    window.setTimeout = (then, after) =>
        after === 10000 ? -deadlines.push(then) : setTimeout.call(window, then, after);
    window.clearTimeout = number =>
        number < 0 ? deadlines[-number - 1] = null : clearTimeout.call(window, number);
    window.RTCPeerConnection = class extends Connection {
        constructor() { super(); window.connection = this }
    };
    window.connectionIs = state => {
        Object.defineProperty(connection, 'connectionState', { value: state, configurable: true });
        connection.dispatchEvent(new Event('connectionstatechange'));
    };
    window.fetch = async (address, options) => {
        if (address !== 'https://voice.example.org/hear') return fetch(address, options);
        window.asked = {
            pass: options.headers.get('Authorization'),
            kind: options.headers.get('Content-Type'),
            redirect: options.redirect,
        };
        if (window.takeTheCall) return takeTheCall();
        const service = window.service = new Connection();
        service.ontrack = event => { window.track = event.track };
        service.ondatachannel = event => {
            window.line = event.channel;
            line.onmessage = message => told.push(JSON.parse(message.data).type);
        };
        await service.setRemoteDescription({ type: 'offer', sdp: options.body });
        await service.setLocalDescription(await service.createAnswer());
        while (service.iceGatheringState !== 'complete')
            await new Promise(done =>
                service.addEventListener('icegatheringstatechange', done, { once: true }));
        return new Response(service.localDescription.sdp);
    };
    navigator.mediaDevices.getUserMedia = async wanted => {
        window.wanted = wanted;
        await window.permission;
        if (window.refuses) throw new DOMException('no', window.refuses);
        const microphone = new AudioContext().createMediaStreamDestination();
        return window.stream = window.isDeaf ? new MediaStream() : microphone.stream;
    };
    window.says = message => line.send(JSON.stringify(message));
    window.writes = (item, words) => says({
        type: 'conversation.item.input_audio_transcription.completed',
        item_id: item,
        transcript: words,
    });
    window.isOff = () => stream.getTracks().every(track => track.readyState === 'ended');
}";

const SERVICE_ADDRESS: &str = "https://voice.example.org/hear";

/// A page whose practice has a service at this address, from a server that gives out this pass.
fn practice(
    service: &str,
    turns: &str,
    pass: Answer,
) -> impl Fn(&Request) -> Answer + Send + Sync + 'static {
    let more = format!(
        r#"data-service="{service}" data-agreement="Agreement 7, Example Voice"
           data-languages="en-GB,es" data-turns="{turns}" data-mint="/pass""#
    );
    move |request| match request.path() {
        "/pass" => pass.clone(),
        _ => page_for("/1", &more),
    }
}

fn pass_for(service: &str) -> Answer {
    Answer::json(&json!({ "endpoint": service, "credential": "for this test" }))
}

/// The same with a service that decides itself where a sentence ends, as most do.
fn with_a_service() -> impl Fn(&Request) -> Answer + Send + Sync + 'static {
    practice(SERVICE_ADDRESS, "server", pass_for(SERVICE_ADDRESS))
}

/// Speaks to the service. The page can be listening before the other end has heard of the line between them.
fn reaches_the_service(page: &mut Page<'_>) -> Result<(), Failure> {
    page.press(&button("Speak"))?;
    page.sees(&text("Listening."))?;
    holds(page, "window.line?.readyState === 'open'")
}

#[test]
fn a_service_of_the_practice_hears_over_a_live_connection() {
    on_with(SERVICE, with_a_service(), |page, server| {
        page.sees(&text("Speech goes to Example Voice."))?;
        holds(
            page,
            "window.wanted === undefined && window.asked === undefined",
        )?;
        reaches_the_service(page)?;
        holds(
            page,
            "asked.pass === 'Bearer for this test' && asked.kind === 'application/sdp'
                && asked.redirect === 'error'",
        )?;
        holds(page, "track.kind === 'audio' && !wanted.video")?;
        holds(
            page,
            "connection.getTransceivers()[0].direction === 'sendonly'",
        )?;
        let passes = server.asked("/pass");
        assert_eq!(passes.len(), 1);
        assert_eq!(
            (passes[0].method.as_str(), passes[0].body.as_str()),
            ("POST", "language=en")
        );
        // What makes no sense does no harm.
        page.evaluate("line.send('{'); line.send('null'); line.send(new Uint8Array(3))")?;
        page.evaluate("says({ type: 'input_audio_buffer.committed', item_id: 'a' })")?;
        page.evaluate(
            "says({ type: 'conversation.item.input_audio_transcription.delta', item_id: 'a',
                delta: 'When' })",
        )?;
        page.sees(&selector("#heard").saying("When"))?;
        page.evaluate("writes('a', 'When was it?')")?;
        holds(page, &format!("{QUESTION} === 'When was it?'"))?;
        // The service decides where a sentence ends, and the person when they have said everything.
        page.sees(&text("Listening."))?;
        page.press(&button("Stop"))?;
        page.sees(&button("Speak"))?;
        holds(page, "isOff() && told.length === 0")
    });
}

#[test]
fn stop_turns_the_microphone_off_at_once_and_waits_for_the_last_words() {
    let answer = practice(SERVICE_ADDRESS, "manual", pass_for(SERVICE_ADDRESS));
    on_with(SERVICE, answer, |page, _| {
        reaches_the_service(page)?;
        page.press(&button("Stop"))?;
        holds(page, "isOff()")?;
        holds(page, "told.join() === 'input_audio_buffer.commit'")?;
        page.evaluate("says({ type: 'input_audio_buffer.committed', item_id: 'a' })")?;
        page.evaluate("writes('a', 'Yes.')")?;
        holds(page, &format!("{QUESTION} === 'Yes.'"))?;
        page.sees(&button("Speak"))?;
        // Nothing is left that could end the next question.
        holds(page, "deadlines.length === 1 && deadlines[0] === null")
    });
}

#[test]
fn nobody_waits_for_ever_for_the_last_words() {
    on_with(SERVICE, with_a_service(), |page, _| {
        reaches_the_service(page)?;
        // The service has not said yet that it heard something, and may be about to.
        page.press(&button("Stop"))?;
        holds(page, "isOff() && deadlines.length === 1")?;
        page.evaluate("writes('a', 'Yes.')")?;
        holds(page, &format!("{QUESTION} === 'Yes.'"))?;
        page.does_not_see(&button("Speak"))?;
        page.evaluate("deadlines[0]()")?;
        page.sees(&button("Speak"))
    });
}

#[test]
fn whoever_presses_stop_again_does_not_wait_any_longer_for_the_last_words() {
    on_with(SERVICE, with_a_service(), |page, _| {
        reaches_the_service(page)?;
        // The service says nothing at all.
        page.press(&button("Stop"))?;
        holds(page, "deadlines.length === 1")?;
        page.press(&button("Stop"))?;
        wait(100);
        holds(page, "deadlines.length === 1 && deadlines[0] !== null")?;
        page.evaluate("deadlines[0]()")?;
        page.sees(&button("Speak"))
    });
}

#[test]
fn a_pass_that_is_not_for_this_service_opens_no_microphone() {
    for pass in [
        pass_for("https://elsewhere.example.com/hear"),
        Answer::json(&json!({ "endpoint": SERVICE_ADDRESS })),
        Answer::json(&json!({ "endpoint": SERVICE_ADDRESS, "credential": " " })),
        Answer::json(&json!(null)),
        Answer::text("no pass"),
        pass_for(SERVICE_ADDRESS).with_status(502),
    ] {
        let answer = practice(SERVICE_ADDRESS, "server", pass);
        on_with(SERVICE, answer, |page, _| {
            page.tolerates("pass")?;
            page.tolerates("502")?;
            page.press(&button("Speak"))?;
            page.sees(&text("It did not work."))?;
            holds(
                page,
                "window.wanted === undefined && window.asked === undefined",
            )
        });
    }
}

#[test]
fn a_microphone_that_is_refused_or_deaf_is_said_and_nothing_is_connected() {
    on_with(SERVICE, with_a_service(), |page, _| {
        for (script, words) in [
            (
                "window.refuses = 'NotAllowedError'",
                "The microphone is not allowed.",
            ),
            (
                "window.refuses = 'NotFoundError'",
                "There is no microphone.",
            ),
            ("window.refuses = 'AbortError'", "It did not work."),
            (
                "window.refuses = ''; window.isDeaf = true",
                "There is no microphone.",
            ),
        ] {
            page.evaluate(script)?;
            page.press(&button("Speak"))?;
            page.sees(&text(words))?;
        }
        holds(page, "window.asked === undefined")
    });
}

#[test]
fn whoever_leaves_before_the_pass_is_there_is_not_asked_for_the_microphone() {
    let gate = Gate::default();
    let pass = pass_for(SERVICE_ADDRESS).held_back(&gate);
    let answer = practice(SERVICE_ADDRESS, "server", pass);
    on_with(SERVICE, answer, |page, server| {
        page.press(&button("Speak"))?;
        page.wait_until("a pass is asked for", |_| {
            Ok(server.asked("/pass").len() == 1)
        })?;
        look_away(page, true)?;
        page.sees(&button("Speak"))?;
        gate.open();
        wait(300);
        holds(page, "window.wanted === undefined")
    });
}

#[test]
fn a_microphone_that_is_allowed_too_late_is_turned_off() {
    on_with(SERVICE, with_a_service(), |page, _| {
        page.evaluate("void (window.permission = new Promise(allow => { window.allow = allow }))")?;
        page.press(&button("Speak"))?;
        holds(page, "window.wanted !== undefined")?;
        page.press(&button("Stop"))?;
        page.sees(&button("Speak"))?;
        page.evaluate("allow()")?;
        holds(page, "window.stream !== undefined && isOff()")?;
        holds(page, "window.asked === undefined")
    });
}

#[test]
fn a_service_that_does_not_take_the_call_is_said_and_the_microphone_goes_off() {
    on_with(SERVICE, with_a_service(), |page, _| {
        page.tolerates("403")?;
        page.tolerates("gone")?;
        for answer in [
            "new Response('', { status: 403 })",
            "Promise.reject(new TypeError('gone'))",
        ] {
            page.evaluate(&format!("void (window.takeTheCall = () => {answer})"))?;
            page.press(&button("Speak"))?;
            page.sees(&text("It did not work."))?;
            page.sees(&button("Speak"))?;
            holds(page, "isOff()")?;
        }
        Ok(())
    });
}

#[test]
fn an_answer_that_comes_after_somebody_has_left_is_not_used() {
    on_with(SERVICE, with_a_service(), |page, _| {
        page.evaluate(
            "void (window.takeTheCall = () => new Promise(take => {
                window.take = () => take(new Response('v=0'));
            }))",
        )?;
        page.press(&button("Speak"))?;
        holds(page, "window.take !== undefined")?;
        look_away(page, true)?;
        page.sees(&button("Speak"))?;
        holds(page, "isOff()")?;
        page.evaluate("take()")?;
        wait(100);
        holds(page, "connection.remoteDescription === null")
    });
}

#[test]
fn a_connection_that_ends_or_breaks_ends_the_question() {
    on_with(SERVICE, with_a_service(), |page, _| {
        reaches_the_service(page)?;
        page.evaluate("line.close()")?;
        page.sees(&button("Speak"))?;
        page.does_not_see(&text("It did not work."))?;
        holds(page, "isOff()")?;
        reaches_the_service(page)?;
        // It may still come back from this, and not from the other.
        page.evaluate("connectionIs('disconnected')")?;
        wait(100);
        page.sees(&text("Listening."))?;
        page.evaluate("connectionIs('failed')")?;
        page.sees(&text("It did not work."))?;
        holds(page, "isOff()")
    });
}

#[test]
fn a_service_that_was_not_agreed_on_for_a_language_is_not_used_for_it() {
    let answer = |_: &Request| {
        page_for(
            "/1",
            r#"lang="de" data-service="https://voice.example.org/hear" data-agreement="Agreement 7"
               data-languages="en-GB,es" data-mint="/pass""#,
        )
    };
    on_with(SERVICE, answer, |page, _| {
        page.sees(&text("Not agreed for this language."))?;
        page.sees_disabled(&button("Speak"))
    });
}

#[test]
fn the_way_to_a_service_is_safe_however_its_address_is_written() {
    for service in [
        "HTTPS://voice.example.org/hear",
        " https://voice.example.org/hear",
    ] {
        let answer = practice(service, "server", pass_for(service));
        on_with(SERVICE, answer, |page, _| {
            page.sees(&text("Speech goes to Example Voice."))
        });
    }
}

#[test]
fn without_a_safe_way_to_the_service_the_device_listens() {
    for (script, service) in [
        ("", "http://voice.example.org/hear"),
        ("", "wss://voice.example.org/hear"),
        ("", "voice"),
        ("window.RTCPeerConnection = undefined;", SERVICE_ADDRESS),
    ] {
        let answer = practice(service, "server", pass_for(service));
        on_with(&format!("{DEVICE}{script}"), answer, |page, server| {
            page.sees(&text("Speech stays on this device."))?;
            page.press(&button("Speak"))?;
            holds(page, "opened.length === 1")?;
            assert_eq!(server.asked("/pass").len(), 0);
            Ok(())
        });
    }
}
