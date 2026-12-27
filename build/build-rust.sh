#! /bin/bash
set -eux

# Script to build rust code.
# Requirements: cargo.
# If OPTIMIZE is set, additionally wasm-opt (from binaryen), wasm-snip (from rustwasm)

RUSTC_FLAGS=""
TARGET_DIR=debug
if [ -n "${OPTIMIZE+x}" ]; then
  RUSTC_FLAGS="--release"
  TARGET_DIR=release
fi

(
  cd crates/napi
  cargo rustc $RUSTC_FLAGS
)

(
  cd crates/graphql-loader
  cargo rustc --target wasm32-unknown-unknown $RUSTC_FLAGS
)

if [ -n "${OPTIMIZE+x}" ]; then
  (
    cd target/wasm32-unknown-unknown/release
    wasm-opt graphql-loader.wasm -Oz -o graphql-loader.opt.wasm.tmp
    wasm-snip graphql-loader.opt.wasm.tmp > graphql-loader.opt.wasm
  )
else
  (
    cd target/wasm32-unknown-unknown/$TARGET_DIR
    cp graphql-loader.wasm graphql-loader.opt.wasm
  )
fi