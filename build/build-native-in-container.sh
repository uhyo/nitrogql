#!/bin/sh
set -eux

# Script to build the native addon of the CLI in a container of
# manylinux (glibc) or Alpine Linux (musl). Used by build-native.yaml.

if [ -f /etc/alpine-release ]; then
  apk add --no-cache curl gcc musl-dev
  # musl is linked statically by default, which is not possible for addons.
  export RUSTFLAGS="-C target-feature=-crt-static"
fi
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain none
. "$HOME/.cargo/env"
cargo build --release -p nitrogql-napi
