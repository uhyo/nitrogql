//! Entry point of the wasm build.

use std::{env, process};

fn main() {
    let args = env::args().collect();
    nitrogql_async_runtime::spawn(async { process::exit(nitrogql_cli::run(args).await) });
    nitrogql_async_runtime::drive();
}
