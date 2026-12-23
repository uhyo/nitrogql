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
  const packageNames = [`@nitrogql/cli-${platform}-${arch}`];
  if (platform === "linux") {
    // For systems that use musl instead of glibc, such as Alpine Linux.
    // Package managers install the right one, and the other fails to load.
    packageNames.push(`@nitrogql/cli-${platform}-${arch}-musl`);
  }
  for (const packageName of packageNames) {
    try {
      // If the right version failed to install, another version that belongs to
      // another copy of @nitrogql/cli may be found.
      const { version } = require(`${packageName}/package.json`);
      if (version === require("../package.json").version) {
        return require(`${packageName}/nitrogql.node`);
      }
    } catch {
      // Try the next one.
    }
  }
  return undefined;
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
