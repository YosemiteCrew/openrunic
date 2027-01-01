use openrunic_browser_tests::{Failure, Page, button, field, link, selector, text};

use crate::support::{Answer, Gate, Request, has_focus, holds, look_away, on_with, wait};

/// The voices of a device, and what they were asked to say.
pub const DEVICE: &str = "
    window.voices = [{ lang: 'de-DE', name: 'Anna' }, { lang: 'en-US', name: 'Sam' }];
    window.said = [];
    window.silenced = 0;
    window.SpeechSynthesisUtterance = class { constructor(text) { this.text = text } };
    const listeners = [];
    Object.defineProperty(window, 'speechSynthesis', { value: {
        getVoices: () => voices,
        speak: words => said.push(words),
        cancel: () => silenced++,
        addEventListener: (_, listener) => listeners.push(listener),
    } });
    window.changeVoices = now => { window.voices = now; listeners.forEach(listener => listener()) };
    window.ends = kind => {
        const words = said.at(-1), hear = words['on' + kind];
        if (hear) hear(new Event(kind));
    };";

/// A conversation about `whom` with so many answers, and the switch that has them read.
fn conversation(whom: &str, answers: usize, more: &str) -> Answer {
    let answers: String = (1..=answers)
        .map(|number| {
            // While an answer is being written, nothing says that it is one.
            let is_complete = whom != "/half" || number < answers;
            let mark = if is_complete { "data-answer" } else { "" };
            format!(
                r#"<article id="a{number}"><h2>Assistant</h2>
                   <p {mark}>Answer <b>{number}</b> of {whom}.</p></article>"#
            )
        })
        .collect();
    Answer::page(
        "Assistant",
        &format!(
            r##"<h1>{whom}</h1><a href="/half">Half</a> <a href="/two">Two</a>
            <a href="/three">Three</a> <a href="/other">Other</a> <a href="/home">Home</a>
            <form method="post" action="/close" data-stream><button>Close</button></form>
            <div id="messages">{answers}</div>
            <div id="place"><div id="read" hidden data-read-aloud="#messages" data-for="{}" {more}
                data-reading="Reading aloud."
                data-interrupted="Stopped before the end."
                data-failed="It could not be read."
                data-no-voice="No voice on this device."
                data-no-language="No voice for this language.">
            <label><input type="checkbox" id="switch" data-part="switch"> Read answers aloud</label>
            <p data-part="note" hidden></p><output data-part="status"></output>
            <button type="button" id="silence" data-part="stop" hidden>Stop reading</button></div></div>"##,
            if whom == "/other" { "other" } else { "this" }
        ),
    )
}

fn app(request: &Request) -> Answer {
    match request.path() {
        "/home" => Answer::page("Home", "<h1>Home</h1>"),
        "/close" => Answer::in_pieces(&[(
            0,
            r##"<template data-into="#place" data-how="replace"></template>"##,
        )]),
        _ => app_with(request, ""),
    }
}

fn app_with(request: &Request, more: &str) -> Answer {
    let answers = match request.path() {
        "/" => 1,
        "/half" | "/two" => 2,
        _ => 3,
    };
    conversation(request.path(), answers, more)
}

fn turn_on(page: &mut Page<'_>) -> Result<(), Failure> {
    page.press(&field("Read answers aloud"))?;
    holds(page, "document.getElementById('switch').checked")
}

const SAID: &str = "said.map(words => words.text).join('|')";

#[test]
fn the_next_answer_is_read_in_the_words_on_the_screen_and_not_the_ones_before() {
    on_with(DEVICE, app, |page, _| {
        turn_on(page)?;
        wait(100);
        holds(page, "said.length === 0")?;
        page.press(&link("Two"))?;
        holds(page, &format!("{SAID} === 'Answer 2 of /two.'"))?;
        holds(
            page,
            "said[0].voice.name === 'Sam' && said[0].lang === 'en'",
        )?;
        page.sees(&text("Reading aloud."))?;
        page.evaluate("ends('end')")?;
        page.does_not_see(&text("Reading aloud."))?;
        page.does_not_see(&button("Stop reading"))?;
        holds(page, "document.getElementById('switch').checked")
    });
}

#[test]
fn an_answer_is_read_when_it_is_complete_and_not_before() {
    on_with(DEVICE, app, |page, _| {
        turn_on(page)?;
        page.press(&link("Half"))?;
        page.sees(&text("Answer 2 of /half."))?;
        wait(100);
        holds(page, "said.length === 0")?;
        page.press(&link("Two"))?;
        holds(page, &format!("{SAID} === 'Answer 2 of /two.'"))
    });
}

#[test]
fn an_answer_that_was_cut_off_is_not_said_to_have_been_read() {
    on_with(DEVICE, app, |page, _| {
        turn_on(page)?;
        page.press(&link("Two"))?;
        page.press(&button("Stop reading"))?;
        page.sees(&text("Stopped before the end."))?;
        has_focus(page, "switch")?;
        holds(
            page,
            "silenced > 0 && document.getElementById('switch').checked",
        )?;
        // The next one takes the place of it.
        page.press(&link("Three"))?;
        holds(
            page,
            &format!("{SAID} === 'Answer 2 of /two.|Answer 3 of /three.'"),
        )?;
        page.evaluate("ends('error')")?;
        page.sees(&text("It could not be read."))
    });
}

#[test]
fn a_voice_that_does_not_begin_is_said_to_have_failed() {
    on_with(DEVICE, app, |page, _| {
        page.tolerates("no voice today")?;
        turn_on(page)?;
        page.evaluate(
            "SpeechSynthesisUtterance = class { constructor() { throw new Error('no voice today') } }",
        )?;
        page.press(&link("Two"))?;
        page.sees(&text("It could not be read."))?;
        page.does_not_see(&button("Stop reading"))
    });
}

#[test]
fn turning_it_off_is_silence() {
    on_with(DEVICE, app, |page, _| {
        turn_on(page)?;
        page.press(&link("Two"))?;
        page.sees(&text("Reading aloud."))?;
        page.evaluate("void (window.before = silenced)")?;
        page.press(&field("Read answers aloud"))?;
        holds(page, "silenced > before")?;
        page.does_not_see(&text("Reading aloud."))?;
        page.press(&link("Three"))?;
        page.arrives_at("/three")?;
        wait(100);
        holds(page, "said.length === 1")
    });
}

#[test]
fn another_record_is_silence_and_the_wish_to_be_read_to_goes_with_it() {
    on_with(DEVICE, app, |page, _| {
        turn_on(page)?;
        page.press(&link("Two"))?;
        page.sees(&text("Reading aloud."))?;
        page.press(&link("Other"))?;
        page.arrives_at("/other")?;
        holds(
            page,
            "!document.getElementById('switch').checked && said.length === 1",
        )?;
        page.does_not_see(&text("Reading aloud."))
    });
}

#[test]
fn a_page_without_the_control_is_silent() {
    // The same goes for a panel that is closed, which only takes a part of the page away.
    for way in [link("Home"), button("Close")] {
        on_with(DEVICE, app, |page, _| {
            turn_on(page)?;
            page.press(&link("Two"))?;
            page.sees(&text("Reading aloud."))?;
            page.evaluate("void (window.before = silenced)")?;
            page.press(&way)?;
            page.does_not_see(&field("Read answers aloud"))?;
            holds(page, "silenced > before")
        });
    }
}

#[test]
fn a_page_nobody_looks_at_is_silent_and_stays_silent() {
    on_with(DEVICE, app, |page, _| {
        turn_on(page)?;
        page.press(&link("Two"))?;
        page.sees(&text("Reading aloud."))?;
        page.evaluate("void (window.before = silenced)")?;
        look_away(page, true)?;
        holds(page, "silenced > before")?;
        holds(page, "!document.getElementById('switch').checked")?;
        look_away(page, false)?;
        // What was missed is not caught up on.
        turn_on(page)?;
        wait(100);
        holds(page, "said.length === 1")
    });
}

#[test]
fn voices_that_come_and_go_are_noticed() {
    on_with(DEVICE, app, |page, _| {
        turn_on(page)?;
        page.evaluate("changeVoices([{ lang: 'de-DE' }])")?;
        page.sees(&text("No voice for this language."))?;
        page.sees_disabled(&field("Read answers aloud"))?;
        holds(page, "!document.getElementById('switch').checked")?;
        page.evaluate("changeVoices([])")?;
        page.sees(&text("No voice on this device."))?;
        page.evaluate("changeVoices([{ lang: 'en-GB' }])")?;
        page.sees_enabled(&field("Read answers aloud"))?;
        page.does_not_see(&text("No voice on this device."))
    });
}

/// So many seconds of silence, as a sound file.
fn sound(seconds: f64) -> Answer {
    let samples = (seconds * 8000.0) as u32;
    let mut file = Vec::new();
    for part in [
        &b"RIFF"[..],
        &(36 + samples).to_le_bytes(),
        b"WAVEfmt ",
        &16_u32.to_le_bytes(),
        &[1, 0, 1, 0],
        &8000_u32.to_le_bytes(),
        &8000_u32.to_le_bytes(),
        &[1, 0, 8, 0],
        b"data",
        &samples.to_le_bytes(),
        &vec![128; samples as usize],
    ] {
        file.extend_from_slice(part);
    }
    Answer::sound(file)
}

/// Counts what a sound is made with and what is left of it.
const SOUND: &str = "{
    const { play, pause } = HTMLMediaElement.prototype, { createObjectURL, revokeObjectURL } = URL;
    window.played = window.paused = window.kept = 0;
    HTMLMediaElement.prototype.play = function () {
        played++;
        return window.refuses
            ? Promise.reject(new DOMException('not now', 'NotAllowedError'))
            : play.call(this);
    };
    HTMLMediaElement.prototype.pause = function () { paused++; pause.call(this) };
    URL.createObjectURL = sound => { kept++; return createObjectURL.call(URL, sound) };
    URL.revokeObjectURL = address => { kept--; revokeObjectURL.call(URL, address) };
}";

const WITH_A_SERVICE: &str =
    r#"data-service="/voice" data-agreement="Agreement 7, Example Voice" data-languages="en-GB""#;

/// A practice with a voice of its own, which says this.
fn with_a_service(voice: Answer) -> impl Fn(&Request) -> Answer + Send + Sync + 'static {
    move |request| match request.path() {
        "/voice" => voice.clone(),
        _ => app_with(request, WITH_A_SERVICE),
    }
}

#[test]
fn a_service_of_the_practice_gets_the_words_and_their_language_and_nothing_else() {
    // The device has a voice for that language too, and nobody asks it.
    let script = format!("{DEVICE}{SOUND}");
    on_with(&script, with_a_service(sound(0.3)), |page, server| {
        turn_on(page)?;
        page.press(&link("Two"))?;
        page.sees(&text("Reading aloud."))?;
        page.wait_until("it is asked", |_| Ok(!server.asked("/voice").is_empty()))?;
        let asked = &server.asked("/voice")[0];
        assert_eq!(asked.method, "POST");
        assert_eq!(
            asked.body,
            r#"{"text":"Answer 2 of /two.","language":"en"}"#
        );
        // It plays to its end, and nothing claims that it was cut off or failed.
        page.does_not_see(&text("Reading aloud."))?;
        page.does_not_see(&text("Stopped before the end."))?;
        page.does_not_see(&text("It could not be read."))?;
        holds(page, "played === 1 && kept === 0 && said.length === 0")
    });
}

#[test]
fn the_voice_of_a_service_stops_when_somebody_says_so() {
    on_with(SOUND, with_a_service(sound(30.0)), |page, _| {
        turn_on(page)?;
        page.press(&link("Two"))?;
        holds(page, "played === 1")?;
        page.press(&button("Stop reading"))?;
        page.sees(&text("Stopped before the end."))?;
        holds(page, "paused > 0 && kept === 0")
    });
}

#[test]
fn a_sound_that_comes_after_somebody_has_stopped_it_is_not_played() {
    let gate = Gate::default();
    let voice = sound(0.3).held_back(&gate);
    on_with(SOUND, with_a_service(voice), |page, server| {
        turn_on(page)?;
        page.press(&link("Two"))?;
        page.wait_until("it is asked", |_| Ok(!server.asked("/voice").is_empty()))?;
        page.press(&button("Stop reading"))?;
        page.sees(&text("Stopped before the end."))?;
        gate.open();
        wait(300);
        page.sees(&text("Stopped before the end."))?;
        holds(page, "played === 0 && kept === 0")
    });
}

#[test]
fn a_service_that_fails_is_said_to_have_failed() {
    for voice in [Answer::text("").with_status(502), Answer::text("no sound")] {
        on_with(SOUND, with_a_service(voice), |page, _| {
            page.tolerates("502")?;
            page.tolerates("supported source")?;
            turn_on(page)?;
            page.press(&link("Two"))?;
            page.sees(&text("It could not be read."))?;
            page.does_not_see(&button("Stop reading"))?;
            holds(page, "kept === 0")
        });
    }
}

#[test]
fn a_sound_the_browser_does_not_play_is_said_to_have_failed() {
    on_with(SOUND, with_a_service(sound(0.3)), |page, _| {
        page.tolerates("not now")?;
        page.evaluate("window.refuses = true")?;
        turn_on(page)?;
        page.press(&link("Two"))?;
        page.sees(&text("It could not be read."))?;
        holds(page, "kept === 0")
    });
}

#[test]
fn a_browser_without_a_voice_shows_nothing() {
    let script = "window.SpeechSynthesisUtterance = undefined;";
    on_with(script, app, |page, _| {
        wait(200);
        page.does_not_see(&selector("#read"))
    });
}
