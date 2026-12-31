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

A linter or a measurement of coverage that runs on the workspace has no meaning for the browser, so the build
for it starts without their settings.

## The tests

They open pages in an installed Chrome, each made up for one line of the contract, with the policy the servers send.
`crates/browser-tests` drives it, and `OPENRUNIC_E2E_BROWSER` names another browser. What such a page pretends to
have, a microphone for one, and what a test asks it are lines of JavaScript, because a browser takes nothing else.
