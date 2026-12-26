//! What the reader takes and what it does not.
//!
//! Half of these are about what it refuses, because the documents come from outside. The other half are
//! about what it must not refuse: "your file is invalid" is a sentence nobody at the other end can do
//! anything with, and a chart they cannot send.

use openrunic_ccda::{Document, MAX_LENGTH, read};

use crate::support::{look, one, some};

/// The title of a document that has this in it.
fn title(inside: &str) -> String {
    let xml = format!("<ClinicalDocument><title>{inside}</title></ClinicalDocument>");
    read(&xml).unwrap().document.title
}

fn refusal(source: &str) -> String {
    read(source).unwrap_err().to_string()
}

#[test]
fn refuses_what_is_not_whole() {
    for (source, message) in [
        ("", "Expected an element (at offset 0)"),
        ("chart", "Expected an element (at offset 0)"),
        ("< a/>", "Expected element name (at offset 1)"),
        ("<a><b></c></a>", "<b> is closed by </c> (at offset 6)"),
        ("<a><b></b>", "<a> is never closed (at offset 10)"),
        ("<a>text", "<a> is never closed (at offset 7)"),
        ("<a></a", "Malformed closing tag for <a> (at offset 6)"),
        ("<a></ a>", "Expected closing tag (at offset 5)"),
        ("<a/", "Malformed start tag for <a> (at offset 2)"),
        ("<a", "Malformed start tag for <a> (at offset 2)"),
        ("<a code=1/>", "Attribute code is not quoted (at offset 8)"),
        ("<a code/>", "Attribute code has no value (at offset 7)"),
        ("<a code=\"1/>", "Unterminated value for code (at offset 9)"),
        ("<a \"1\"/>", "Expected attribute name (at offset 3)"),
        ("<a/><b/>", "Content after the root element (at offset 4)"),
        ("<a/>text", "Content after the root element (at offset 4)"),
        ("<a><!-- forever</a>", "Unterminated comment (at offset 3)"),
        (
            "<?xml forever",
            "Unterminated processing instruction (at offset 0)",
        ),
        (
            "<a><![CDATA[forever</a>",
            "Unterminated CDATA section (at offset 3)",
        ),
    ] {
        assert_eq!(refusal(source), message, "{source}");
    }
}

/// A clinical document has no use for one, and nothing in one is looked at.
#[test]
fn refuses_a_document_type_declaration() {
    let refused = "This document carries a DOCTYPE. A clinical document has no use for one, and it is refused rather than ignored.";
    for (source, offset) in [
        ("<!DOCTYPE ClinicalDocument><ClinicalDocument/>", 0),
        (
            "<?xml version=\"1.0\"?>\n<!DOCTYPE a [<!ENTITY b \"c\">]>\n<ClinicalDocument><title>&b;</title></ClinicalDocument>",
            22,
        ),
    ] {
        assert_eq!(refusal(source), format!("{refused} (at offset {offset})"));
    }
    assert_eq!(
        refusal("<a><!ENTITY x \"y\"><b/></a>"),
        "A declaration does not belong inside an element, and none is read here. (at offset 3)"
    );
}

#[test]
fn knows_the_five_references_and_characters_by_number() {
    assert_eq!(title("&amp;&lt;&gt;&quot;&apos;"), "&<>\"'");
    assert_eq!(title("x&#9;&#10;&#13;&#x41;&#X42;&#67;y"), "x\t\n\rABCy");
    assert_eq!(title("&#x1FA7A;"), "🩺");
    assert_eq!(title("a &amp; b &amp; c"), "a & b & c");
    let xml =
        r#"<ClinicalDocument><id root="1.2" extension="Smith &amp; Sons"/></ClinicalDocument>"#;
    let id = read(xml).unwrap().document.id.unwrap();
    assert_eq!(id.extension, some("Smith & Sons"));
}

/// A reference that is let through as it stands is a value nobody looked at on somebody's chart, and one
/// that is read as far as it goes is a character nobody wrote.
#[test]
fn refuses_any_other_reference() {
    let refused = |reference: &str| {
        let message = refusal(&format!("<a>one {reference} two</a>"));
        message.strip_suffix(" (at offset 7)").unwrap().to_owned()
    };
    for name in ["lol", "nbsp", "constructor", "AMP", ""] {
        assert_eq!(
            refused(&format!("&{name};")),
            format!("Unknown entity &{name};. Only the five that XML defines are read.")
        );
    }
    for number in [
        "#12abc", "#x1fzz", "#", "#x", "#-1", "#+65", "#x+41", "#1.5", "# 65",
    ] {
        assert_eq!(
            refused(&format!("&{number};")),
            format!("Character reference &{number}; is not a number")
        );
    }
    for number in [
        "#0",
        "#8",
        "#x1F",
        "#xD800",
        "#xFFFE",
        "#xFFFF",
        "#1114112",
        "#9999999999",
    ] {
        assert_eq!(
            refused(&format!("&{number};")),
            format!("Character reference &{number}; names a code point XML does not permit")
        );
    }
    for stray in ["& Sons", "&amp", "&twelve chars;"] {
        assert_eq!(refused(stray), "Unterminated entity reference");
    }
}

/// Somebody has the document open in an editor and this message next to it.
#[test]
fn says_where_it_gave_up() {
    // In the second reference of a run, and past letters that take one, two and three bytes and a pair.
    assert_eq!(
        refusal("<a>é — 🩺 &amp; &lol;</a>"),
        "Unknown entity &lol;. Only the five that XML defines are read. (at offset 16)"
    );
    assert_eq!(
        refusal("<a b=\"1 &amp; 2 &lol;\"/>"),
        "Unknown entity &lol;. Only the five that XML defines are read. (at offset 16)"
    );
    let error = read("<a><b></c></a>").unwrap_err();
    assert_eq!(error.offset, 6);
}

#[test]
fn keeps_within_its_limits() {
    let message = refusal(&"é".repeat(MAX_LENGTH + 1));
    assert_eq!(
        message,
        "This document is 8000001 characters; this reader accepts 8000000. A clinical document larger than that is a transport or export defect rather than a chart. (at offset 0)"
    );
    let most = format!("<ClinicalDocument>{}", "é".repeat(MAX_LENGTH - 18));
    assert_eq!(
        refusal(&most),
        "<ClinicalDocument> is never closed (at offset 8000000)"
    );

    let nested = |depth: usize| {
        let inside = depth - 1;
        format!(
            "<ClinicalDocument>{}x{}</ClinicalDocument>",
            "<a>".repeat(inside),
            "</a>".repeat(inside)
        )
    };
    assert!(read(&nested(100)).is_ok());
    assert_eq!(
        refusal(&nested(101)),
        "This document nests more than 100 elements deep; C-CDA's own structure needs a fraction of that. (at offset 318)"
    );
    // How deep it goes, not how often.
    let wide = format!(
        "<ClinicalDocument>{}</ClinicalDocument>",
        "<a>x</a>".repeat(200)
    );
    assert!(read(&wide).is_ok());

    let with = |elements: usize| {
        let inside = "<a/>".repeat(elements - 1);
        read(&format!("<ClinicalDocument>{inside}</ClinicalDocument>"))
    };
    assert!(with(200_000).is_ok());
    assert_eq!(
        with(200_001).unwrap_err().to_string(),
        "This document has more than 200000 elements, which no chart does. (at offset 800015)"
    );
}

#[test]
fn reads_past_everything_around_the_root() {
    let xml = "\u{FEFF}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<!-- a note -->\t<?target data?>\n<ClinicalDocument/>\n<!-- the end -->\n";
    assert_eq!(read(xml).unwrap().document, Document::default());
    // The mark takes a place in the text as well.
    assert_eq!(
        refusal("\u{FEFF}<a/>x"),
        "Content after the root element (at offset 5)"
    );
}

#[test]
fn reads_text_as_it_was_written() {
    assert_eq!(title("  spaced  out  "), "spaced  out");
    assert_eq!(
        title("<![CDATA[1 < 2 && 3 > 2 &amp;]]>"),
        "1 < 2 && 3 > 2 &amp;"
    );
    assert_eq!(title("one<!-- two --><?three?> four"), "one four");
    assert_eq!(
        title("before <content>middle</content> after"),
        "before middle after"
    );
    assert_eq!(title(" "), "");
}

/// Some of this is not XML by the letter. It is somebody's chart all the same.
#[test]
fn takes_attributes_and_names_as_they_come() {
    let id = |id: &str| {
        let xml = format!("<ClinicalDocument>{id}</ClinicalDocument>");
        read(&xml).unwrap().document.id.unwrap().to_string()
    };
    assert_eq!(id(r#"<id root='1.2' extension="it's"/>"#), "1.2^it's");
    assert_eq!(id("<id\n\troot = \"1.2\"\r\n></id >"), "1.2");
    // Twice is once too often, and the last one is what most parsers go by.
    assert_eq!(id(r#"<id root="1.2" root="3.4"/>"#), "3.4");
    assert_eq!(
        id(r#"<ns:pruébame-1.x xsi:type="ñ" título="sí"/><id root="1.2"/>"#),
        "1.2"
    );
    // An extension has names of its own, and some of them end like one of the standard's.
    assert_eq!(
        id(r#"<sdtc:id root="3.4"/><id root="1.2" sdtc:root="5.6"/>"#),
        "1.2"
    );
}

/// The parser at the other end has to be able to open it whatever is on the chart.
#[test]
fn writes_any_text_so_that_it_can_be_read() {
    for text in [
        "Smith & Sons <ltd>",
        "say \"hello\" & 'go'",
        "one\ttwo\nthree",
        "emoji 🩺 and accents é",
        "]]> &amp; <!-- -->",
    ] {
        let mut document = Document {
            title: text.into(),
            ..Document::default()
        };
        document.patient.phone = some(text);
        let xml = document.write(&[]);
        look(&xml, |root| {
            assert_eq!(one(root, "title").text(), Some(text));
        });
        assert_eq!(read(&xml).unwrap().document, document);
    }
}

/// They come in with scanned forms, and XML has no way to write one. A name without a character nobody
/// can see is still a name.
#[test]
fn leaves_out_characters_xml_cannot_carry() {
    let mut document = Document::default();
    document.patient.given_name = "Test\u{0}\u{8}\u{1f}ina\u{fffe}".into();
    document.patient.phone = some("555\u{b}0100");
    // The space between words and lines is made of such characters too, and those it can carry.
    document.title = "one\ttwo\r\nthree".into();
    let read = read(&document.write(&[])).unwrap().document;
    assert_eq!(read.patient.given_name, "Testina");
    assert_eq!(read.patient.phone, some("5550100"));
    assert_eq!(read.title, "one\ttwo\r\nthree");
}

#[test]
fn is_laid_out_for_a_person_and_the_same_every_time() {
    let xml = crate::support::sample().write(&[]);
    assert_eq!(xml, crate::support::sample().write(&[]));
    assert!(xml.starts_with(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ClinicalDocument xmlns=\"urn:hl7-org:v3\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\n  <realmCode code=\"US\"/>\n"
    ));
    assert!(xml.contains("\n  <title>Continuity of Care Document</title>\n"));
    assert!(xml.ends_with("\n  </component>\n</ClinicalDocument>\n"));
}
