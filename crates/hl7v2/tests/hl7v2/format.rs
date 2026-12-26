use std::time::{Duration, Instant};

use openrunic_hl7v2::{Delimiters, Error, Message};

use crate::support::{MSH, error_of, ids, message, segment};

const ADT: &str = "MSH|^~\\&|SENDER|SFAC|RECEIVER|RFAC|20260814093000||ADT^A01|C1|P|2.5.1";

/// The trap that defines this format. A reader that numbers MSH like every other segment takes the
/// sender for the receiver, and the message still looks plausible.
#[test]
fn numbers_msh_fields_the_way_the_standard_does() {
    let msh = segment(ADT, "MSH", 0);
    for (field, value) in [
        (0, ""),
        (1, "|"),
        (2, "^~\\&"),
        (3, "SENDER"),
        (4, "SFAC"),
        (10, "C1"),
        (12, "2.5.1"),
    ] {
        assert_eq!(msh.field(field), value, "MSH-{field}");
    }
}

#[test]
fn numbers_every_other_segment_from_one_after_the_identifier() {
    let pid = segment(&message(&[ADT, "PID|1||MRN123"]), "PID", 0);
    assert_eq!(pid.id(), "PID");
    assert_eq!(pid.field(0), "");
    assert_eq!(pid.field(1), "1");
    assert_eq!(pid.field(3), "MRN123");
}

/// Almost every message says `|^~\&`, and a reader that assumes so mangles the one that does not.
#[test]
fn reads_whatever_delimiters_the_message_declares() {
    let raw = "MSH#@$/*#SENDER#SFAC#R#F#20260814093000##ADT@A01#C1#P#2.5.1\rPID#1#B@x$C@y#a/T/b|c";
    let parsed = Message::parse(raw).unwrap();
    assert_eq!(
        parsed.delimiters(),
        Delimiters {
            field: '#',
            component: '@',
            repetition: '$',
            escape: '/',
            subcomponent: '*',
        }
    );
    let msh = parsed.first("MSH").unwrap();
    assert_eq!(msh.field(3), "SENDER");
    assert_eq!(msh.component(9, 2), "A01");
    let pid = parsed.first("PID").unwrap();
    assert_eq!(pid.component(2, 2), "x");
    assert_eq!(pid.field(3), "a*b|c");
    assert_eq!(parsed.encode(), raw);
}

#[test]
fn refuses_what_does_not_say_how_to_read_it() {
    for (raw, error) in [
        ("", Error::Empty),
        ("   \r\n ", Error::Empty),
        ("PID|1||MRN", Error::NotMsh),
        ("MSH", Error::ShortMsh),
        ("MSH|^~\\", Error::ShortMsh),
        ("MSH|^~|&|SENDER", Error::RepeatedDelimiter("|^~|&".into())),
        (&format!("{ADT}\rPI"), Error::NoIdentifier(2)),
        (&format!("{ADT}\r\rPID|1\rX"), Error::NoIdentifier(3)),
    ] {
        assert_eq!(Message::parse(raw), Err(error), "{raw}");
    }
}

/// Everything after the first patient of a file with several messages in it would be filed under them.
#[test]
fn refuses_a_second_message() {
    let joined = format!("{ADT}\rPID|1||MRN123\r\n{ADT}\rPID|1||MRN456");
    assert_eq!(Message::parse(&joined), Err(Error::SecondMessage(3)));
}

/// Somebody is looking at a wall of pipe characters, trying to find the fault.
#[test]
fn says_what_is_wrong_and_where() {
    for (raw, says) in [
        ("", "The message is empty."),
        ("PID|1||MRN", "A message must begin with MSH."),
        (
            "MSH|^",
            "The MSH segment is too short to declare its delimiters.",
        ),
        (
            "MSH|^~|&|SENDER",
            "This message declares a delimiter twice (|^~|&), so its fields cannot be told apart.",
        ),
        ("MSH|^~\\&|SENDER\rPI", "Segment 2 has no identifier."),
        (
            "MSH|^~\\&|SENDER\rMSH|^~\\&|SENDER",
            "Another message begins at segment 2.",
        ),
    ] {
        assert_eq!(error_of(Message::parse(raw)), says);
    }
}

/// A sender that uses newlines is out of conformance and is also most senders at some point, usually
/// because a file went through a text editor.
#[test]
fn accepts_either_line_ending_or_both() {
    for ending in ["\r", "\n", "\r\n", "\r\r", "\n  \n", "\r\u{feff}\r"] {
        let raw = format!("{ADT}{ending}PID|1||MRN123{ending}PV1|1");
        assert_eq!(ids(&raw), ["MSH", "PID", "PV1"], "{ending:?}");
    }
}

#[test]
fn reads_past_the_padding_around_a_message() {
    for raw in [
        format!("\u{feff}{ADT}\r"),
        format!("\r\n  {ADT}  \r\n"),
        format!("\u{b}{ADT}"),
    ] {
        assert_eq!(segment(&raw, "MSH", 0).field(12), "2.5.1", "{raw:?}");
    }
}

#[test]
fn writes_carriage_returns_whatever_it_read() {
    let written = Message::parse(&format!("{ADT}\nPID|1||M"))
        .unwrap()
        .encode();
    assert_eq!(written, format!("{ADT}\rPID|1||M"));
}

/// A practice's interfaces carry more than four types of message, and somebody has to be able to look
/// at one of the others, to route it or to say what arrived.
#[test]
fn keeps_what_it_does_not_model() {
    let raw = message(&[
        "MSH|^~\\&|SCHED|F|R|F|20260814093000||SIU^S12^SIU_S12|S1|P|2.5.1",
        "SCH|APPT-1||||||ROUTINE",
        "ZPD|1|local \\Zxyz\\ extension",
        "Z\u{e9}\u{e9}|\u{e9}t\u{e9}",
    ]);
    let parsed = Message::parse(&raw).unwrap();
    assert_eq!(parsed.first("SCH").unwrap().field(1), "APPT-1");
    assert_eq!(
        parsed.first("Z\u{e9}\u{e9}").unwrap().field(1),
        "\u{e9}t\u{e9}"
    );
    assert!(parsed.first("ZZZ").is_none());
    assert_eq!(parsed.all("ZZZ").count(), 0);
    assert_eq!(parsed.encode(), raw);
}

#[test]
fn drops_the_empty_fields_at_the_end_of_a_segment() {
    let written = |line: &str| {
        let raw = message(&[ADT, line]);
        let encoded = Message::parse(&raw).unwrap().encode();
        encoded.split_once('\r').unwrap().1.to_owned()
    };
    assert_eq!(written("PID|1||M|||"), "PID|1||M");
    assert_eq!(written("ZZZ|||"), "ZZZ|");
    assert_eq!(written("ZZZ|"), "ZZZ|");
    assert_eq!(written("ZZZ"), "ZZZ|");
    // The identifier is whatever the first three characters were, separator or not.
    assert_eq!(written("AB||1|"), "AB||1");
    assert_eq!(written("AB|"), "AB||");
    // Those of MSH say which version the sender did not give.
    let raw = "MSH|^~\\&|S|||";
    assert_eq!(Message::parse(raw).unwrap().encode(), raw);
}

#[test]
fn answers_nothing_for_what_is_not_there() {
    let pid = segment(
        &message(&[ADT, "PID|1||MRN^^^^MR||Nullsson^Placeholder|"]),
        "PID",
        0,
    );
    assert_eq!(pid.field(99), "");
    assert_eq!(pid.component(99, 1), "");
    assert_eq!(pid.component(5, 9), "");
    // Components are counted from one, so there is no such thing.
    assert_eq!(pid.component(5, 0), "");
    assert_eq!(pid.repetitions(99).count(), 0);
    assert_eq!(pid.repetitions(6).count(), 0);
}

#[test]
fn a_field_without_components_is_its_own_first() {
    let pid = segment(&message(&[ADT, "PID|1||MRN"]), "PID", 0);
    assert_eq!(pid.component(3, 1), "MRN");
    assert_eq!(pid.component(3, 2), "");
}

/// A patient sent with a maiden name as well is not called by both.
#[test]
fn a_component_is_the_first_repetitions() {
    let raw = message(&[
        ADT,
        "PID|1||1^^^^MR~2^^^^SS||Nullsson^Ada~Testdottir^Adele^X",
    ]);
    let pid = segment(&raw, "PID", 0);
    assert_eq!(pid.component(3, 1), "1");
    assert_eq!(pid.component(3, 5), "MR");
    assert_eq!(pid.component(5, 2), "Ada");
    assert_eq!(pid.component(5, 3), "");
    let names: Vec<_> = pid.repetitions(5).collect();
    assert_eq!(names, ["Nullsson^Ada", "Testdottir^Adele^X"]);
    assert_eq!(pid.repetitions(1).collect::<Vec<_>>(), ["1"]);
}

/// Two quotation marks are how the format says that a value which was there is gone.
#[test]
fn reads_an_erased_value_as_nothing() {
    let pid = segment(
        &message(&[ADT, "PID|1||MRN||Nullsson^\"\"^\"Q\"|\"\""]),
        "PID",
        0,
    );
    assert_eq!(pid.component(5, 2), "");
    assert_eq!(pid.component(5, 3), "\"Q\"");
    assert_eq!(pid.field(6), "");
    // Whoever has to tell it from a value that was not sent finds it here.
    assert_eq!(pid.repetitions(6).collect::<Vec<_>>(), ["\"\""]);
}

#[test]
fn escapes_the_delimiters_so_a_value_can_carry_them() {
    let delimiters = Delimiters::default();
    for (value, escaped) in [
        (
            "O'Brien & Sons | Ltd ^ Co",
            "O'Brien \\T\\ Sons \\F\\ Ltd \\S\\ Co",
        ),
        ("a|b^c~d\\e&f", "a\\F\\b\\S\\c\\R\\d\\E\\e\\T\\f"),
        ("before\rafter\n", "before\\X0D\\after\\X0A\\"),
        ("plain \u{e9}", "plain \u{e9}"),
        ("", ""),
    ] {
        assert_eq!(delimiters.escape(value), escaped);
        assert_eq!(delimiters.unescape(escaped), value);
    }
}

#[test]
fn resolves_what_it_knows_and_leaves_the_rest_as_it_came() {
    let delimiters = Delimiters::default();
    for (sent, read) in [
        ("a\\X0D0A\\b", "a\r\nb"),
        ("caf\\Xe9\\", "caf\u{e9}"),
        ("caf\\XE9\\", "caf\u{e9}"),
        // The break in a formatted-text field, which is what makes a long result readable.
        ("line one\\.br\\line two", "line one\nline two"),
        ("a\\Zlocal\\b", "a\\Zlocal\\b"),
        ("a\\\\b", "a\\\\b"),
        ("\\X\\", "\\X\\"),
        ("\\X0\\", "\\X0\\"),
        ("\\X0G\\", "\\X0G\\"),
        // One that never ends is the sender's mistake, and losing the rest would be ours.
        ("important\\F", "important\\F"),
        ("a\\T\\b\\F", "a&b\\F"),
        ("\\", "\\"),
    ] {
        assert_eq!(delimiters.unescape(sent), read, "{sent}");
    }
}

/// What arrives is somebody else's choice, so the worst they can send has to stay cheap.
#[test]
fn takes_no_longer_than_a_message_is_long() {
    let spaces = " ".repeat(200_000);
    let segments = "\rOBX|1|NM|X||1".repeat(20_000);
    let escapes = "\\".repeat(200_001);
    let started = Instant::now();

    let padded = Message::parse(&format!("{spaces}{MSH}{spaces}\r{spaces}")).unwrap();
    assert_eq!(padded.segments().len(), 1);
    let long = Message::parse(&format!("{MSH}{segments}")).unwrap();
    assert_eq!(long.segments().len(), 20_001);
    assert_eq!(Delimiters::default().unescape(&escapes), escapes);

    assert!(started.elapsed() < Duration::from_secs(5));
}
