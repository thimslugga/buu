# Container image for buu.
#
#   podman build -t buu .
#   podman run --rm -it --userns=keep-id:uid=1000,gid=1000 \
#     -v "$PWD:/work:Z" -e ANTHROPIC_API_KEY buu
#
# The image holds the buu binary, bash and git (the `shell` tool needs a shell), and
# the CA certificates that TLS needs. It runs as the unprivileged user `buu` in /work.
# Mount the project there. `--userns=keep-id:uid=1000,gid=1000` makes files you
# create in /work belong to you on the host. API keys come from the environment at
# run time and are never baked into the image. `buu --sandbox` needs bubblewrap and
# user namespaces, which a container usually lacks, so it is not set up here.
#
# Both base images are pinned by digest. Dependabot updates the tag and the digest
# together (see .github/dependabot.yml).

# Build stage: the Rust toolchain. Keep the version at or above `rust-version` in
# Cargo.toml.
FROM docker.io/library/rust:1.99.1-slim-trixie@sha256:f6c4a35d21dbb3c89d7a8d056c193e94fc09037f2b58dd858b09c39a47dd02d7 AS build
WORKDIR /src

# Compile the dependencies first, against an empty crate, so that a change to the
# source does not rebuild them.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src \
    && echo 'fn main() {}' > src/main.rs \
    && touch src/lib.rs \
    && cargo build --release --locked

# Compile buu. Touch the sources so cargo sees them as newer than the empty crate.
COPY src ./src
RUN touch src/main.rs src/lib.rs \
    && cargo build --release --locked

# Runtime stage: Debian, the same release as the build stage, so the glibc matches.
FROM docker.io/library/debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0

# hadolint ignore=DL3008
RUN apt-get update \
    && apt-get install --yes --no-install-recommends bash ca-certificates git \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --uid 1000 --shell /bin/bash buu

COPY --from=build /src/target/release/buu /usr/local/bin/buu

LABEL org.opencontainers.image.title="buu" \
      org.opencontainers.image.description="A small terminal coding agent on the Strands Rust harness" \
      org.opencontainers.image.licenses="Apache-2.0"

# Numeric, so that tools that check for a non-root user (Kubernetes, for one) can
# verify it. It is the `buu` user created above.
USER 1000:1000
WORKDIR /work
ENTRYPOINT ["buu"]
