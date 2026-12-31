# The staff app of openrunic.
#
# The build context is the root of the repository, because Cargo.lock describes
# all of it:
#
#   docker build -f crates/web/Dockerfile -t openrunic-web .
#
# No BuildKit-only syntax anywhere in this file (no RUN --mount, no COPY --link,
# no heredocs). Self-hosters run whatever Docker their distribution shipped, and
# a build that needs buildx is a support ticket on day one.

# Pinned by digest, not by tag alone. A tag is moved with every patch, so two
# builds of the same commit could start from different images, and anyone who can
# push that tag chooses what runs in a clinic. The tag is kept beside the digest
# because it is the only part that somebody can read. A digest stops tracking
# security patches by design, so this is bumped deliberately, by resolving the tag
# again. It has to be the one that crates/api/Dockerfile names, or everything is
# compiled twice.
#
# The version follows rust-toolchain.toml: the same one, or the newest there is an
# image for until that one is published. The file itself is not copied, because
# with it the compiler would be fetched a second time.
ARG RUST_IMAGE=rust:1.101.0-alpine3.25@sha256:8d4d01b8a90fa378730b35ca7a07c6dae02c95a3b4ca5e4905807206f26ae997

# ---------------------------------------------------------------------------
# build - compile the programs of all images, and into the one for this image the
# small one that runs in the browser.
#
# crates/api/Dockerfile begins with the same instructions, word for word, and says
# why. Docker does them once then. A test compares the two files.
# ---------------------------------------------------------------------------
FROM ${RUST_IMAGE} AS build

# What the program in the browser is compiled for. The version of this belongs to
# the compiler, so there is nothing to pin.
RUN rustup target add wasm32-unknown-unknown

# Writes the list of packages into a program. Without it nobody who looks at an
# image can tell what the program in it was built from, and one with a package
# that has to be replaced looks as clean as any other.
RUN cargo install cargo-auditable --version 0.7.8 --locked

WORKDIR /repo

# All of crates/, because --locked refuses to build from a part of what the lock
# file describes.
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo auditable build --release --locked -p openrunic-api -p openrunic-database -p openrunic-web

# The licences of every package in those programs, and in the one that runs in the
# browser.
RUN cargo run --locked -p openrunic-ci -- notices target/PACKAGE-LICENCES.txt \
    openrunic-api openrunic-database openrunic-web openrunic-client@wasm32-unknown-unknown

# ---------------------------------------------------------------------------
# runtime - the program that serves the app, and nothing else.
#
# It starts from nothing. The program is linked statically and carries its pages,
# styles, fonts and texts, so it needs no shell and no folder beside it, and the
# image has no packages that could fall behind. The C library is in the program. It
# comes with RUST_IMAGE, and a newer one comes with a newer image. Beside it are
# the licences, and the list of certificate authorities for a provider that signs
# people in and an API that are reached over https.
# ---------------------------------------------------------------------------
FROM scratch AS runtime

COPY LICENSE THIRD-PARTY-NOTICES.md /usr/share/doc/openrunic/
COPY --from=build /repo/target/PACKAGE-LICENCES.txt /usr/share/doc/openrunic/
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/
COPY --from=build /repo/target/release/openrunic-web /usr/local/bin/

# Where the app listens. Docker gives every container a HOSTNAME of its own, its
# number, and the app would then listen only there.
ENV HOSTNAME=0.0.0.0

# A number and not a name, so that a cluster can see that this is not root
# without looking into the image.
USER 10001:10001
EXPOSE 3000

# The program asks itself, because there is no other one in here that could. It
# answers without the API: an app that says that the API is away is running.
HEALTHCHECK --interval=15s --timeout=5s --start-period=20s --retries=3 \
    CMD ["/usr/local/bin/openrunic-web", "health"]

ENTRYPOINT ["/usr/local/bin/openrunic-web"]
