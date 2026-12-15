# syntax=docker/dockerfile:1

# escape=\
# escape=`

# Container image for buu.
#
#   podman build -t buu .
#   podman run --rm -it \
#     -e ANTHROPIC_API_KEY="sk-ant-..." \
#     --userns=keep-id:uid=1000,gid=1000 \
#     -v "$(pwd):/workspace:Z" \
#     -v "$HOME/.config/buu:/home/buu/.config/buu:Z" \
#     buu
#
# The image holds the buu binary, bash and git (the `shell` tool needs a shell), and
# the CA certificates that TLS needs. It runs as the unprivileged user `buu` in /work.
# Mount the project there. `--userns=keep-id:uid=1000,gid=1000` makes files you
# create in /work belong to you on the host. API keys come from the environment at
# run time and are never baked into the image. `buu --sandbox` needs bubblewrap and
# user namespaces, which a container usually lacks, so it is not set up here.
#
# Both stages use Amazon Linux 2023, pinned by digest. Dependabot updates the tag and
# the digest together (see .github/dependabot.yml). The image has three RUN steps:
# the toolchain, the compile, and the runtime packages.

# FROM <image>[:<tag>|@<digest]
FROM public.ecr.aws/amazonlinux/amazonlinux:2023@sha256:3e7b0ffe7af430d7af252a12ecb419209afb008e3a3552fab7474ae3e513bbda AS build

# Build stage: the Rust toolchain from rustup. Keep RUST_VERSION at or above
# `rust-version` in Cargo.toml.
ARG RUST_VERSION=1.99.1
ENV RUSTUP_HOME=/opt/rustup \
    CARGO_HOME=/opt/cargo \
    PATH=/opt/cargo/bin:${PATH}

SHELL ["/bin/bash", "-o", "pipefail", "-c"]

RUN \
    dnf update --assumeyes && \
    dnf install --assumeyes --setopt=install_weak_deps=False \
        gcc \
        gcc-c++ \
        make \
        cmake \
    && dnf clean all \
    && curl --proto '=https' --tlsv1.2 --fail --silent --show-error --location https://sh.rustup.rs \
    | sh -s -- -y --profile minimal --default-toolchain "${RUST_VERSION}"

WORKDIR /src

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates

# Compile in one step. The cache mounts keep the downloaded crates and the build
# output between builds, so a source change recompiles only what it touches. The
# target directory is a cache, so the binary is copied out before the step ends.
RUN --mount=type=cache,target=/opt/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked \
    && install -D target/release/buu /out/buu

# Runtime stage: the same Amazon Linux release, so the glibc matches. bash and the CA
# certificates ship in the base image. git-core is enough for the `shell` tool.
FROM public.ecr.aws/amazonlinux/amazonlinux:2023@sha256:3e7b0ffe7af430d7af252a12ecb419209afb008e3a3552fab7474ae3e513bbda

RUN \
    dnf update --assumeyes && \
    dnf install --assumeyes --setopt=install_weak_deps=False \
        bash \
        ca-certificates \
        shadow-utils \
        git-core \
        python3 \
        jq \
    && dnf clean all \
    && useradd --create-home --uid 1000 --shell /bin/bash buu

COPY --from=build /out/buu /usr/local/bin/buu

LABEL org.opencontainers.image.title="buu" \
      org.opencontainers.image.description="A small terminal coding agent built on the rust-based Strands harness" \
      org.opencontainers.image.licenses="Apache-2.0"

# Numeric, so that tools that check for a non-root user (Kubernetes, for one) can
# verify it. It is the `buu` user created above.
USER 1000:1000

WORKDIR /workspace

ENTRYPOINT ["buu"]
