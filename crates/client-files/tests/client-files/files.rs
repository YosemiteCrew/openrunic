use openrunic_client_files::{PROGRAM, SCRIPT};

fn holds(whole: &[u8], part: &str) -> bool {
    whole
        .windows(part.len())
        .any(|bytes| bytes == part.as_bytes())
}

#[test]
fn both_files_say_what_they_are() {
    assert_eq!(SCRIPT.content_type, "text/javascript; charset=utf-8");
    assert_eq!(PROGRAM.content_type, "application/wasm");
    assert_eq!(PROGRAM.bytes.get(..4), Some(&b"\0asm"[..]));
}

#[test]
fn the_script_fetches_the_program_by_its_name() {
    assert!(holds(SCRIPT.bytes, PROGRAM.name));
}

#[test]
fn nothing_in_the_script_makes_code_out_of_text() {
    for way in ["eval(", "new Function", "innerHTML", "document.write"] {
        assert!(!holds(SCRIPT.bytes, way), "{way}");
    }
}

#[test]
fn nothing_says_who_has_built_it_and_where() {
    let folder = env!("CARGO_MANIFEST_DIR");
    let folder = folder
        .strip_suffix("/crates/client-files")
        .unwrap_or(folder);
    for file in [SCRIPT, PROGRAM] {
        assert!(!holds(file.bytes, folder), "{}", file.name);
        assert!(!holds(file.bytes, "/.cargo/"), "{}", file.name);
    }
}

/// A page waits for them on the slowest connection a practice has. Compressed they are less than half
/// of this.
#[test]
fn they_are_small() {
    let size = SCRIPT.bytes.len() + PROGRAM.bytes.len();
    assert!(size < 380_000, "they have {size} bytes");
}
