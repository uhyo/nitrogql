#!/bin/sh
set -eux

# Script to build the native addon of the CLI in a container of manylinux.
# Used by build-native.yaml.

curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain none
. "$HOME/.cargo/env"
cargo build --release -p nitrogql-napi
