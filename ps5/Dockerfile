# PS5 payload toolchain: Rust (build-std) + ps5-payload-dev SDK. Built by ps5/build.sh.
# Runs on arm64 or x86-64 hosts: everything here cross-compiles, nothing is emulated.
# ponytail: the Rust base image is pinned by digest and the SDK by SHA-256; the 1.100.1 toolchain
# comes from rustup (the channel manifest's checksums), Docker Hub has no 1.100.1 image yet: switch
# to it when it exists. Debian's clang-19 packages float within trixie (point releases only). Pin a
# snapshot.debian.org date if that ever bites.
FROM rust:1.100.0-slim-trixie@sha256:24516ae4487ab804e3db145c93f7240e58e225587ab9b7c62ea31a218727bf67
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates clang-19 lld-19 llvm-19 make curl unzip python3 \
    && rm -rf /var/lib/apt/lists/*
ENV PS5_PAYLOAD_SDK=/opt/ps5-payload-sdk LLVM_CONFIG=/usr/bin/llvm-config-19
ENV PATH=/usr/lib/llvm-19/bin:$PATH
# Override the repo's rust-toolchain.toml (stable): build-std needs this toolchain's patched rust-src.
ENV RUSTUP_TOOLCHAIN=1.100.1 RUSTUP_AUTO_INSTALL=0
ARG SDK_URL=https://github.com/ps5-payload-dev/sdk/releases/download/v0.50/ps5-payload-sdk.zip
ARG SDK_SHA256=2993a69e52fea04a32bf1753318fc60b3f918ab635bdf946870e7d1849557bb2
RUN curl -fsSL --proto =https --retry 3 "$SDK_URL" -o /tmp/sdk.zip \
    && echo "$SDK_SHA256  /tmp/sdk.zip" | sha256sum -c - \
    && unzip -q /tmp/sdk.zip -d /opt && rm /tmp/sdk.zip \
    && test -x "$PS5_PAYLOAD_SDK/bin/prospero-clang"
# SQLite 3.46.1 for ps5/appdb.c: app.db's snd0info. Kept on purpose: with 3.54.1 the snd0info update
# at game launch failed with "database is locked (5)" (2026-11-29, The Quarry), where 3.46.1 sets it.
ARG SQLITE_URL=https://www.sqlite.org/2024/sqlite-amalgamation-3460100.zip
ARG SQLITE_SHA256=77823cb110929c2bcb0f5d48e4833b5c59a8a6e40cdea3936b99e199dbbe5784
RUN curl -fsSL --proto =https --retry 3 "$SQLITE_URL" -o /tmp/sqlite.zip \
    && echo "$SQLITE_SHA256  /tmp/sqlite.zip" | sha256sum -c - \
    && unzip -q /tmp/sqlite.zip -d /tmp && mv /tmp/sqlite-amalgamation-3460100 /opt/sqlite \
    && rm /tmp/sqlite.zip && test -f /opt/sqlite/sqlite3.c && test -f /opt/sqlite/sqlite3.h
# The image ships 1.100.0: rustup installs the patch release (build-std: no prebuilt std target needed).
RUN rustup toolchain install 1.100.1 --profile minimal --component rust-src
COPY prepare-rust-std.py /tmp/
RUN python3 /tmp/prepare-rust-std.py && rm /tmp/prepare-rust-std.py
WORKDIR /work
