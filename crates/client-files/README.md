# `openrunic-client-files`

The program of `crates/client`, built for a browser, as the two files a server embeds.

```rust
use openrunic_client_files::{PROGRAM, SCRIPT};

for file in [SCRIPT, PROGRAM] {
    routes.add(format!("/assets/{}", file.name), file.content_type, file.bytes);
}
```

Serve both in one folder under exactly these names: the script fetches the program from next to itself. The
names change with the content, so both can be cached for ever. `crates/client/README.md` says what a page needs
to use them.

## How they are built

`build.rs` compiles `crates/client` with the cargo that is running already, for `wasm32-unknown-unknown`, into a
folder of its own inside `OUT_DIR`, and lets `wasm-bindgen-cli-support` write the bindings. Nothing else has to
be installed but the target, with `rustup target add wasm32-unknown-unknown`, and `Cargo.lock` holds both halves of the bindings at one
version, because they depend on the same exact version of `wasm-bindgen-shared`.

The bindings are the first of the two files, and they are JavaScript: about 1,600 lines that every build writes anew,
and that nobody edits or keeps. No program in Rust can do without them, because a browser starts WebAssembly from
JavaScript and lets it reach the page only through that. Their last statement is ours and stands in `build.rs`. It
starts the program, and tells the console when that fails.

The program is optimised for size, whatever the build around it is optimised for. The same sources give the same
files wherever they lie, because the paths of whoever builds them are left out.

What a linter or a measurement of coverage sets for the programs of this computer has no meaning for the browser, so
the build for it starts without that.

## The tests

They open pages in an installed Chrome, each made up for one line of the contract, with the policy the servers send.
`crates/browser-tests` drives it, and `OPENRUNIC_E2E_BROWSER` names another browser. What such a page pretends to
have, a microphone for one, and what a test asks it are lines of JavaScript, because a browser takes nothing else.

## How much of the program they reach

`cargo xtask coverage` measures it together with every other crate. It names a folder in `OPENRUNIC_CLIENT_COUNTS`, and
then `build.rs` builds a second program that counts how often each piece of `crates/client` runs. The tests open their
pages with that one. The library embeds the first as always, so whatever is set where a server is built, none of them
ever sends the other.

The counts are in the memory of a page and go with it. So a page that somebody leaves puts them into the storage of its
tab, and the last page of a test gives all of them away. `tests/client-files/measured.rs` writes them down in the form
that LLVM reads. The compiler has no library for a page that would do that, and to build without one it wants a flag
that is not stable yet. `build.rs` allows it for this crate in this build, and for nothing else.

Afterwards this shows how often each line has run:

```sh
"$(rustc --print target-libdir)/../bin/llvm-cov" show target/coverage/client.wasm \
  -instr-profile target/coverage/client.profdata crates/client/src/browser/visit.rs
```

The compiler counts some of the pieces and works out the others from them. That does not add up on a page where a test
has the program break in the middle of a function, and then a line can say `18.4E`.

It works for these tests alone as well. Name an empty folder in the variable and run them. The program that has counted
is beside that folder then, with the same name, and `llvm-profdata merge -sparse -o <file> <folder>` puts together what
is in the folder. That tool is where `llvm-cov` is.
