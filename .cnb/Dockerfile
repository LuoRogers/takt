FROM rust:1.100-bookworm

ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update && apt-get install -y --no-install-recommends \
        pkg-config \
        cmake \
        clang \
        lld \
        llvm \
        libgtk-3-dev \
        libxkbcommon-dev \
        libxkbcommon-x11-dev \
        libx11-xcb-dev \
        libwayland-dev \
        libfontconfig1-dev \
        libssl-dev \
        libzstd-dev \
        libvulkan1 \
        zip \
    && rm -rf /var/lib/apt/lists/* \
    && rustup component add rustfmt clippy \
    && rustup target add x86_64-pc-windows-msvc \
    && cargo install --locked cargo-xwin
