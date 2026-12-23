// Runs nitrogql as a wasm module, where the native addon is not available.
// Shared by the entry points in `bin`.

import { readFile } from "node:fs/promises";
import { parse, resolve } from "node:path";
import { argv, cwd, env, exit, platform, stdin, stdout } from "node:process";
import * as core from "@nitrogql/core";
import { initWASI } from "@nitrogql/wasi-preview1";

const CWD = cwd();

/**
 * Runs the CLI with the command-line arguments of this process.
 */
export async function runCli() {
  const NITROGQL_FS_SCOPE = env.NITROGQL_FS_SCOPE
    ? resolve(CWD, env.NITROGQL_FS_SCOPE)
    : CWD;
  const isTTY = stdout.isTTY;

  await runWasm({
    args: argv.slice(1),
    env: {
      // env_logger
      RUST_LOG_STYLE: isTTY ? "always" : "auto",
      // colored
      CLICOLOR_FORCE: isTTY ? "1" : "0",
      ...env,
      CWD,
    },
    preopens: {
      [NITROGQL_FS_SCOPE]: NITROGQL_FS_SCOPE,
    },
  });
}

/**
 * Runs the content mapper, which communicates with TypeScript over stdio.
 */
export async function runContentMapper() {
  // Project files can be anywhere, so the whole file system is exposed by default.
  const NITROGQL_FS_SCOPE = env.NITROGQL_FS_SCOPE
    ? resolve(CWD, env.NITROGQL_FS_SCOPE)
    : parse(CWD).root;

  const preopens = { [NITROGQL_FS_SCOPE]: NITROGQL_FS_SCOPE };
  if (platform === "win32") {
    // Inside the wasm, a preopen only matches paths that start with its name
    // followed by `/`. TypeScript sends paths like `C:/foo/bar.graphql`, so
    // `C:\` must be exposed as `C:/`. Drive letters may come in either case
    // (VS Code uses lowercase).
    const name = NITROGQL_FS_SCOPE.replaceAll("\\", "/");
    for (const variant of [
      name,
      name.charAt(0).toUpperCase() + name.slice(1),
      name.charAt(0).toLowerCase() + name.slice(1),
    ]) {
      preopens[variant] = NITROGQL_FS_SCOPE;
    }
  }

  await runWasm({
    args: ["nitrogql", "content-mapper"],
    env: {
      ...env,
      CLICOLOR_FORCE: "0",
      NO_COLOR: "1",
      CWD,
    },
    preopens,
    contentMapper: {
      input: stdin,
      output: stdout,
      onClose: () => exit(0),
    },
  });
}

/**
 * Instantiates the CLI wasm module and runs it.
 *
 * @param {object} options
 * @param {readonly string[]} options.args Command-line arguments, including the program name.
 * @param {Record<string, string>} options.env
 * @param {Record<string, string>} options.preopens
 * @param {Parameters<typeof core.initContentMapperNamespace>[0]} [options.contentMapper]
 *   Stdio connection to TypeScript. Only given in content mapper mode.
 */
async function runWasm({ args, env, preopens, contentMapper }) {
  const wasi = initWASI({ args, env, preopens });
  const configHelper = core.initConfigNamespace();
  const contentMapperHelper =
    contentMapper && core.initContentMapperNamespace(contentMapper);

  const importObject = {
    wasi_snapshot_preview1: wasi,
    "nitrogql_helper/config": configHelper.namespace,
    // The same wasm module is used in every mode, so this namespace must
    // always be provided.
    "nitrogql_helper/content_mapper": contentMapperHelper?.namespace ?? {
      read_input() {
        throw new Error("Content mapper is not available in this mode");
      },
      write_output() {
        throw new Error("Content mapper is not available in this mode");
      },
    },
  };

  const wasm = await WebAssembly.compile(
    await readFile(new URL("../wasm/nitrogql-cli.wasm", import.meta.url)),
  );
  const instance = await WebAssembly.instantiate(wasm, importObject);
  wasi.setMemory(instance.exports.memory);
  core.setMemory(instance.exports.memory);
  configHelper.setWasmModule(instance.exports);
  contentMapperHelper?.setWasmModule(instance.exports);

  instance.exports._start();
}
