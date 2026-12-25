// Runs nitrogql, which is a Node.js addon. Shared by the entry points in `bin`.

import { createRequire } from "node:module";

// Do not import `node:process`, as it initializes `process.stdin` and others.
// They make pipes non-blocking, while the addon uses stdio by itself.
const { arch, platform } = process;

const require = createRequire(import.meta.url);

const { version } = require("../package.json");

/**
 * Loads the addon for the current platform.
 * It is in an optional dependency of this package.
 */
function loadAddon() {
  let packageName = `@nitrogql/cli-${platform}-${arch}`;
  if (platform === "linux") {
    // Some package managers install both. Do not rely on the wrong one failing to
    // load, as the glibc addon loads on musl if a compatibility layer is installed.
    const muslPackage = `${packageName}-musl`;
    const onlyGlibc = isInstalled(packageName) && !isInstalled(muslPackage);
    if (!onlyGlibc && !usesGlibc()) {
      packageName = muslPackage;
    }
  }
  try {
    const installed = require(`${packageName}/package.json`).version;
    if (installed !== version) {
      throw new Error(
        `${packageName} is ${installed}, but ${version} is needed`,
      );
    }
    return require(`${packageName}/nitrogql.node`);
  } catch (error) {
    // The rest of the message is a list of files that required the package.
    const [message] = error.message.split("\n");
    console.error(`Failed to load the native addon of nitrogql: ${message}
Make sure that optional dependencies are installed, and that node_modules is not copied from another platform.
nitrogql supports macOS, Linux and Windows on arm64 and x64.`);
    process.exit(1);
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
    return require(`${packageName}/package.json`).version === version;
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
 *
 * @param {readonly string[]} args Command-line arguments, without the program name.
 */
export function runNative(args) {
  const addon = loadAddon();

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
}
