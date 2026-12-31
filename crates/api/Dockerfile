# The API of openrunic, in two images.
#
# The build context is the root of the repository, because Cargo.lock describes
# all of it:
#
#   docker build -f crates/api/Dockerfile -t openrunic-api .
#
# Two targets, and only the first one is published:
#   runtime  (default) serves the API.
#   migrate            gets the database ready: the tables, the rights of the
#                      API's role, and the demo practice. Runs once at boot,
#                      then exits.
#
# No BuildKit-only syntax anywhere in this file (no RUN --mount, no COPY --link,
# no heredocs). Self-hosters run whatever Docker their distribution shipped, and
# a build that needs buildx is a support ticket on day one.

# Pinned by digest, not by tag alone. A tag is moved with every patch, so two
# builds of the same commit could start from different images, and anyone who can
# push that tag chooses what runs in a clinic. The tag is kept beside the digest
# because it is the only part that somebody can read. A digest stops tracking
# security patches by design, so this is bumped deliberately, by resolving the tag
# again.
#
# The version follows rust-toolchain.toml: the same one, or the newest there is an
# image for until that one is published. The file itself is not copied, because
# with it the compiler would be fetched a second time.
ARG RUST_IMAGE=rust:1.101.0-alpine3.25@sha256:8d4d01b8a90fa378730b35ca7a07c6dae02c95a3b4ca5e4905807206f26ae997

# ---------------------------------------------------------------------------
# build - compile the programs of all images.
#
# All in one step, because they share most of what they are made of, and an
# installation needs every one of them. crates/web/Dockerfile begins with the same
# instructions, word for word, so Docker does this once, with BuildKit and without.
# Whichever image is built next has nothing left to compile. A test compares the
# two files.
# ---------------------------------------------------------------------------
FROM ${RUST_IMAGE} AS build

# What the program in the browser is compiled for, which the staff app brings
# along. The version of this belongs to the compiler, so there is nothing to pin.
RUN rustup target add wasm32-unknown-unknown

# Writes the list of packages into a program. Without it nobody who looks at an
# image can tell what the program in it was built from, and one with a package
# that has to be replaced looks as clean as any other.
RUN cargo install cargo-auditable --version 0.7.8 --locked

WORKDIR /repo

# All of crates/, because --locked refuses to build from a part of what the lock
# file describes. The migrations are compiled into the program that applies them.
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo auditable build --release --locked -p openrunic-api -p openrunic-database -p openrunic-web

# The licences of every package in those programs. Each asks that its text goes
# along with a copy, and nothing in a program says it. When one has no text there
# is no image. The last name is what the staff app sends to the browser.
RUN cargo run --locked -p openrunic-ci -- notices target/PACKAGE-LICENCES.txt \
    openrunic-api openrunic-database openrunic-web openrunic-client@wasm32-unknown-unknown

# ---------------------------------------------------------------------------
# migrate - gets the database ready, run once at boot and then gone.
#
# Kept as its own target rather than folded into the runtime image on purpose:
# it connects as the owner of the tables, and nothing that can change those
# belongs in a long-lived process that serves patient data.
#
# Both images start from nothing. The programs are linked statically and need no
# shell and no file of an operating system, so an image has no packages that could
# fall behind. The C library is in the programs. It comes with RUST_IMAGE, and a
# newer one comes with a newer image. Two things come with a program:
#
#   - The list of certificate authorities, for whoever has to prove who they are:
#     the database (`sslmode=verify-full`), the provider that signs people in, and
#     a model that is reached over the network.
#   - The licence, the notices of what is in it from others, and the licences of the
#     packages it is compiled from. An image is how most people get the program, and
#     all three have to reach whoever gets it.
# ---------------------------------------------------------------------------
FROM scratch AS migrate

COPY LICENSE THIRD-PARTY-NOTICES.md /usr/share/doc/openrunic/
COPY --from=build /repo/target/PACKAGE-LICENCES.txt /usr/share/doc/openrunic/
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/
COPY --from=build /repo/target/release/openrunic-database /usr/local/bin/

USER 10001:10001
ENTRYPOINT ["/usr/local/bin/openrunic-database"]
CMD ["migrate"]

# ---------------------------------------------------------------------------
# runtime - the program that serves the API, and nothing else.
# ---------------------------------------------------------------------------
FROM scratch AS runtime

COPY LICENSE THIRD-PARTY-NOTICES.md /usr/share/doc/openrunic/
COPY --from=build /repo/target/PACKAGE-LICENCES.txt /usr/share/doc/openrunic/
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/
COPY --from=build /repo/target/release/openrunic-api /usr/local/bin/

# A number and not a name, so that a cluster can see that this is not root
# without looking into the image.
USER 10001:10001
EXPOSE 4000

# /readyz and not /healthz. The second answers as soon as the process is up, also
# when it cannot reach the database, and an API without one is running perfectly
# well and answers nothing.
#
# The program asks itself, because there is no other one in here that could.
HEALTHCHECK --interval=15s --timeout=5s --start-period=20s --retries=3 \
    CMD ["/usr/local/bin/openrunic-api", "health"]

ENTRYPOINT ["/usr/local/bin/openrunic-api"]
