// Runs the native binary of nitrogql. Shared by the entry points in `bin`.

import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import { arch, env, execPath, exit, kill, pid, platform } from "node:process";

/**
 * Returns the path to the native binary for the current platform.
 * It is in an optional dependency, so it may not be installed.
 */
function findBinary() {
  const name = platform === "win32" ? "nitrogql.exe" : "nitrogql";
  try {
    return createRequire(import.meta.url).resolve(
      `@nitrogql/cli-${platform}-${arch}/${name}`,
    );
  } catch {
    return undefined;
  }
}

/**
 * Runs the native binary with given arguments, and exits when it does.
 * Returns if it is not available. The caller should run the wasm module then.
 *
 * @param {readonly string[]} args Command-line arguments, without the program name.
 * @param {Record<string, string>} [extraEnv]
 */
export function runNative(args, extraEnv) {
  if (env.NITROGQL_DISABLE_NATIVE) {
    return;
  }
  const binary = findBinary();
  if (binary === undefined) {
    return;
  }
  const { error, status, signal } = spawnSync(binary, args, {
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
  if (error) {
    // The binary did not start, e.g. because it is for glibc but the system uses musl.
    return;
  }
  if (signal) {
    kill(pid, signal);
  }
  exit(status ?? 1);
}
