//! Makes the program that stands between a run and its browser: this one.
//!
//! It has to be a program of its own, because its work begins when the run is gone. Cargo builds the programs of a
//! package only for whoever works on that package, and other crates drive a browser with this library in their tests as
//! well. The build script is what it builds for all of them. So the build script says where it is itself, and when it is
//! started with something to keep, it keeps it.

use std::env;
use std::error::Error;
use std::ffi::OsString;
use std::io;

#[path = "src/keeper.rs"]
mod keeper;

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<OsString> = env::args_os().skip(1).collect();
    if let [folder, program, arguments @ ..] = arguments.as_slice() {
        if let Err(error) = keeper::keep(folder.as_ref(), program, arguments, io::stdin()) {
            eprintln!("{} did not start: {error}", program.display());
        }
    } else {
        println!("cargo::rerun-if-changed=build.rs");
        let keeper = env::current_exe()?;
        println!(
            "cargo::rustc-env=OPENRUNIC_BROWSER_KEEPER={}",
            keeper.display()
        );
    }
    Ok(())
}
