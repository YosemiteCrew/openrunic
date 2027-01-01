//! `openrunic-gallery`: every component of the design system in every state, each on a page of its own.
//!
//! Without an argument it shows them at `http://127.0.0.1:6006/`, and with an address at that one.
//! `openrunic-gallery --write FOLDER` writes the same pages into a folder, for any web server.

mod pages;
mod server;
mod stories;

use pages::pages;
use std::path::Path;
use std::process::ExitCode;
use std::{env, fs, io};

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let done = match *arguments {
        [] => server::serve("127.0.0.1:6006", pages()),
        ["--write", folder] => write(Path::new(folder)),
        [address] if !address.starts_with('-') => server::serve(address, pages()),
        _ => {
            eprintln!("openrunic-gallery [ADDRESS | --write FOLDER]");
            return ExitCode::from(2);
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("The gallery cannot be shown: {why}");
            ExitCode::FAILURE
        }
    }
}

fn write(folder: &Path) -> io::Result<()> {
    for page in pages() {
        let path = folder.join(&page.address);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, &page.bytes)?;
    }
    println!("The gallery is in {}", folder.display());
    Ok(())
}
