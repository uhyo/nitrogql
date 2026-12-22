// Runs the native binary of nitrogql. Shared by the entry points in `bin`.

import { spawn } from "node:child_process";
import { once } from "node:events";
import { createRequire } from "node:module";
import process, { arch, env, execPath, platform } from "node:process";

const require = createRequire(import.meta.url);

/**
 * Returns the path to the native binary for the current platform.
 * It is in an optional dependency, so it may not be installed.
 */
function findBinary() {
  const packageName = `@nitrogql/cli-${platform}-${arch}`;
  const binaryName = platform === "win32" ? "nitrogql.exe" : "nitrogql";
  try {
    // If the right version failed to install, another version that belongs to
    // another copy of @nitrogql/cli may be found.
    const { version } = require(`${packageName}/package.json`);
    if (version !== require("../package.json").version) {
      return undefined;
    }
    return require.resolve(`${packageName}/${binaryName}`);
  } catch {
    return undefined;
  }
}

/** @type {NodeJS.Signals[]} */
const signals = ["SIGHUP", "SIGINT", "SIGTERM"];

/**
 * Runs the native binary with given arguments, and exits when it does.
 * Returns if it is not available. The caller should run the wasm module then.
 *
 * @param {readonly string[]} args Command-line arguments, without the program name.
 * @param {Record<string, string>} [extraEnv]
 */
export async function runNative(args, extraEnv) {
  if (env.NITROGQL_DISABLE_NATIVE) {
    return;
  }
  const binary = findBinary();
  if (binary === undefined) {
    return;
  }

  /** @type {import("node:child_process").ChildProcess | undefined} */
  let child;
  /** @param {NodeJS.Signals} signal */
  const forwardSignal = (signal) => child?.kill(signal);
  for (const signal of signals) {
    process.on(signal, forwardSignal);
  }
  /** @type {number | null} */
  let status;
  /** @type {NodeJS.Signals | null} */
  let signal;
  try {
    child = spawn(binary, args, {
      stdio: "inherit",
      env: {
        ...env,
        ...extraEnv,
        // The binary runs config files and schemas written in JavaScript with
        // these. It cannot find @nitrogql/core by itself, which may only be
        // reachable from this package.
        NITROGQL_NODE: execPath,
        NITROGQL_COMMAND_SERVER: import.meta
          .resolve("@nitrogql/core/commandStdioServer.js"),
      },
    });
    [status, signal] = await once(child, "exit");
  } catch {
    // The binary did not start, e.g. because it is for glibc but the system uses musl.
    return;
  } finally {
    for (const signal of signals) {
      process.off(signal, forwardSignal);
    }
  }
  if (status === 127) {
    // nitrogql does not use this status. NixOS has a stub in place of the
    // dynamic linker, which exits with this.
    return;
  }
  if (signal) {
    process.kill(process.pid, signal);
  }
  process.exit(status ?? 1);
}
