//! How much of the program the tests reach.
//!
//! `cargo xtask coverage` names a folder. `build.rs` has built a program then that counts how often each piece of it
//! runs, and the tests open their pages with that one. The counts are in the memory of a page and go when it goes. So a
//! page that is left puts them where the next one finds them, the last one of a test hands over all of them, and here
//! they become files that LLVM reads.

use openrunic_browser_tests::{Failure, Page};
use openrunic_client_files::{File, PROGRAM, SCRIPT};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, fs, process};

/// Where the counts go, if anything is measured.
static FOLDER: LazyLock<Option<PathBuf>> =
    LazyLock::new(|| env::var_os("OPENRUNIC_CLIENT_COUNTS").map(PathBuf::from));

/// The script and the program that every page gets.
pub static FILES: LazyLock<[File; 2]> = LazyLock::new(|| {
    let Some(folder) = &*FOLDER else {
        return [SCRIPT, PROGRAM];
    };
    let built = Path::new(env!("OUT_DIR"));
    // What each count is about, for whoever reads them.
    fs::copy(built.join("counted.wasm"), folder.with_extension("wasm")).unwrap();
    [("counting.js", SCRIPT), ("counting.wasm", PROGRAM)].map(|(name, file)| File {
        name,
        bytes: fs::read(built.join(name)).unwrap().leak(),
        ..file
    })
});

/// Gives what was counted in this tab: for each page the parts of the memory that a report is made of, each with where
/// it begins. A page listens for its own end only when the program has started, because the listeners of a window are
/// called in their order, and what the program does then counts as well.
const COUNTS: &str = "
    window.openrunicCounts = () => JSON.parse(sessionStorage.openrunicCounts ?? '[]');
    window.openrunicHasStarted = program => {
        const before = openrunicCounts;
        const part = name => {
            const [start, stop] = ['start', 'stop'].map(end => program[`__${end}___llvm_prf_${name}`].value);
            return [start, Array.from(new Uint8Array(program.memory.buffer, start, stop - start))];
        };
        window.openrunicCounts = () => [...before(), ['data', 'cnts', 'names'].map(part)];
        addEventListener('pagehide', () => {
            sessionStorage.openrunicCounts = JSON.stringify(openrunicCounts());
        });
    };";

/// A part of the memory, and where it begins.
type Part = (u32, Vec<u8>);

/// Has the pages of this test keep what they count.
pub fn begin(page: &mut Page<'_>) -> Result<(), Failure> {
    if FOLDER.is_some() {
        let source = json!({ "source": COUNTS });
        page.command("Page.addScriptToEvaluateOnNewDocument", source)?;
    }
    Ok(())
}

/// Writes down what the pages of this test have counted.
pub fn end(page: &mut Page<'_>) -> Result<(), Failure> {
    static WRITTEN: AtomicUsize = AtomicUsize::new(0);
    if let Some(folder) = &*FOLDER {
        let counts = page.evaluate("JSON.stringify(openrunicCounts())")?;
        let pages: Vec<[Part; 3]> = serde_json::from_str(counts.as_str().unwrap()).unwrap();
        for counts in pages {
            let number = WRITTEN.fetch_add(1, Ordering::Relaxed);
            let name = format!("{}-{number}.profraw", process::id());
            fs::write(folder.join(name), profile(counts)).unwrap();
        }
    }
    Ok(())
}

/// What a page has counted, as the library that writes such a file writes it for a program with pointers of 32 bits.
fn profile(counts: [Part; 3]) -> Vec<u8> {
    let [(data_at, data), (counters_at, counters), (names_at, names)] = counts;
    let length = |bytes: &[u8]| u64::try_from(bytes.len()).unwrap();
    let header = [
        u64::from_be_bytes(*b"\xfflprofR\x81"),
        // The form that the `llvm-profdata` of this toolchain reads. It refuses every other.
        11,
        0,
        // Each function has a record of 56 bytes.
        length(&data) / 56,
        0,
        length(&counters) / 8,
        0,
        0,
        0,
        0,
        0,
        0,
        length(&names),
        // A record says how far away its counters are.
        counters_at.wrapping_sub(data_at).into(),
        0,
        names_at.into(),
        0,
        0,
        2,
    ];
    let mut file: Vec<u8> = header.into_iter().flat_map(u64::to_le_bytes).collect();
    file.extend([data, counters, names].concat());
    file.resize(file.len().next_multiple_of(8), 0);
    file
}
