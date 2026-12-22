// Runs the native binary of nitrogql. Shared by the entry points in `bin`.

import { spawn } from "node:child_process";
import { once } from "node:events";
import { createRequire } from "node:module";
import process, { arch, env, execPath, platform } from "node:process";

const require = createRequire(import.meta.url);

/**
 * Returns the path to the native binary for the current platform.
 * It is in an optional dependency of this package.
 */
function findBinary() {
  const packageName = `@nitrogql/cli-${platform}-${arch}`;
  const binaryName = platform === "win32" ? "nitrogql.exe" : "nitrogql";
  const { version } = require("../package.json");
  /** @type {string | undefined} */
  let installedVersion;
  try {
    installedVersion = require(`${packageName}/package.json`).version;
  } catch {}
  // If the right version failed to install, another version that belongs to
  // another copy of @nitrogql/cli may be found.
  if (installedVersion !== version) {
    throw new Error(
      `${packageName}@${version}, which contains the binary of nitrogql, is not installed. ` +
        "Make sure that optional dependencies are installed, and that node_modules is not copied from another platform. " +
        "nitrogql supports macOS, Linux and Windows on arm64 and x64.",
    );
  }
  return require.resolve(`${packageName}/${binaryName}`);
}

/** @type {NodeJS.Signals[]} */
const signals = ["SIGHUP", "SIGINT", "SIGTERM"];

/**
 * Runs the native binary with given arguments, and exits when it does.
 *
 * @param {readonly string[]} args Command-line arguments, without the program name.
 * @param {Record<string, string>} [extraEnv]
 */
export async function runNative(args, extraEnv) {
  let binary;
  try {
    binary = findBinary();
  } catch (error) {
    console.error(error.message);
    process.exit(1);
  }

  const child = spawn(binary, args, {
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
  /** @param {NodeJS.Signals} signal */
  const forwardSignal = (signal) => child.kill(signal);
  for (const signal of signals) {
    process.on(signal, forwardSignal);
  }
  const [status, signal] = await once(child, "exit");
  if (signal) {
    for (const signal of signals) {
      process.off(signal, forwardSignal);
    }
    process.kill(process.pid, signal);
  }
  process.exit(status ?? 1);
}
