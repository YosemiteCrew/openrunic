# The API of openrunic, in two images.
#
# The build context is the root of the repository, because Cargo.lock describes
# all of it:
#
#   docker build -f crates/api/Dockerfile -t openrunic-api .
#
# Two published targets:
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
ARG RUST_IMAGE=rust:1.100.1-alpine3.25@sha256:1906bb6dd3d6de828a5b0707f06fb35c1f1de4e79c3bceb0193df54e7caa6d32

# ---------------------------------------------------------------------------
# build - compile both programs.
#
# Both in one step, because they share most of what they are made of, and an
# installation needs both. Whichever image is built second has nothing left to
# compile.
# ---------------------------------------------------------------------------
FROM ${RUST_IMAGE} AS build

# Writes the list of packages into a program. Without it nobody who looks at an
# image can tell what the program in it was built from, and one with a package
# that has to be replaced looks as clean as any other.
RUN cargo install cargo-auditable --version 0.7.8 --locked

WORKDIR /repo

# All of crates/, because --locked refuses to build from a part of what the lock
# file describes. The migrations are compiled into the program.
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY packages/database/prisma/migrations ./packages/database/prisma/migrations
RUN cargo auditable build --release --locked -p openrunic-api -p openrunic-database

# ---------------------------------------------------------------------------
# migrate - gets the database ready, run once at boot and then gone.
#
# Kept as its own target rather than folded into the runtime image on purpose:
# it connects as the owner of the tables, and nothing that can change those
# belongs in a long-lived process that serves patient data.
#
# Both images start from nothing. The programs are linked statically, so they need
# neither a C library nor a shell, and an image without packages has none that can
# fall behind. Two things come with a program:
#
#   - The list of certificate authorities, for whoever has to prove who they are:
#     the database (`sslmode=verify-full`), the provider that signs people in, and
#     a model that is reached over the network.
#   - The licence, and the notices of what is in it from others. An image is how
#     most people get the program, and both have to reach whoever gets it.
# ---------------------------------------------------------------------------
FROM scratch AS migrate

COPY LICENSE THIRD-PARTY-NOTICES.md /usr/share/doc/openrunic/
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
