// Runs nitrogql as a Node.js addon. Shared by the entry points in `bin`.

import { createRequire } from "node:module";

// Do not import `node:process`, as it initializes `process.stdin` and others.
// They make pipes non-blocking, while the addon uses stdio by itself.
const { arch, env, platform } = process;

const require = createRequire(import.meta.url);

/**
 * Loads the addon for the current platform.
 * It is in an optional dependency of this package, so it may not be installed.
 */
function loadAddon() {
  const defaultPackage = `@nitrogql/cli-${platform}-${arch}`;
  const muslPackage = `${defaultPackage}-musl`;
  let packageName = defaultPackage;
  if (platform === "linux" && isInstalled(muslPackage)) {
    // Some package managers install both. Do not rely on the wrong one failing to
    // load, as the glibc addon loads on musl if a compatibility layer is installed.
    if (!isInstalled(defaultPackage) || !usesGlibc()) {
      packageName = muslPackage;
    }
  }
  if (!isInstalled(packageName)) {
    return undefined;
  }
  try {
    return require(`${packageName}/nitrogql.node`);
  } catch {
    // For example, the system has an older glibc than the addon needs.
    return undefined;
  }
}

/**
 * Returns whether the right version of given package is installed.
 * If it failed to install, another version that belongs to another copy of
 * @nitrogql/cli may be found.
 *
 * @param {string} packageName
 */
function isInstalled(packageName) {
  try {
    const { version } = require(`${packageName}/package.json`);
    return version === require("../package.json").version;
  } catch {
    return false;
  }
}

/**
 * Returns whether Node.js runs on glibc. This takes several milliseconds.
 */
function usesGlibc() {
  // Otherwise the report may look up host names of open connections.
  process.report.excludeNetwork = true;
  return process.report.getReport().header.glibcVersionRuntime !== undefined;
}

/**
 * Runs nitrogql with given arguments, and exits when it finishes.
 * Returns false if the addon is not available. The caller should run the wasm module then.
 *
 * @param {readonly string[]} args Command-line arguments, without the program name.
 */
export function runNative(args) {
  const addon = env.NITROGQL_DISABLE_NATIVE ? undefined : loadAddon();
  if (addon === undefined) {
    return false;
  }

  // Runs config files and schemas written in JavaScript.
  /** @type {import("@nitrogql/core/commandClient.js").CommandClient | undefined} */
  let client;
  let inSession = false;

  /** @param {{ kind: "beginSession" | "endSession" | "run", code?: string }} request */
  async function handleRequest({ kind, code }) {
    switch (kind) {
      case "beginSession":
        inSession = true;
        client?.beginSession();
        break;
      case "endSession":
        inSession = false;
        client?.endSession();
        break;
      case "run":
        // No other request comes until this one is replied to.
        try {
          if (client === undefined) {
            // Loaded only when needed, as it takes time.
            const { getCommandClient } =
              await import("@nitrogql/core/commandClient.js");
            client = getCommandClient();
            if (inSession) {
              client.beginSession();
            }
          }
          const result = await client.run(code);
          addon.reply(JSON.stringify(result ?? null));
        } catch (error) {
          addon.reply(undefined, String(error));
        }
        break;
    }
  }

  addon.start(["nitrogql", ...args], handleRequest, (code) =>
    process.exit(code),
  );
  return true;
}
