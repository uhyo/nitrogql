// Runs nitrogql, which is a Node.js addon. Shared by the entry points in `bin`.

import { createRequire } from "node:module";

// Do not import `node:process`, as it initializes `process.stdin` and others.
// They make pipes non-blocking, while the addon uses stdio by itself.
const { arch, platform } = process;

const require = createRequire(import.meta.url);

/**
 * Loads the addon for the current platform.
 * It is in an optional dependency of this package.
 */
function loadAddon() {
  const { version } = require("../package.json");
  const packageNames = [`@nitrogql/cli-${platform}-${arch}`];
  if (platform === "linux") {
    // For systems that use musl instead of glibc, such as Alpine Linux.
    // Package managers install the right one, and the other fails to load.
    packageNames.push(`@nitrogql/cli-${platform}-${arch}-musl`);
  }
  const errors = [];
  for (const packageName of packageNames) {
    try {
      // If the right version failed to install, another version that belongs to
      // another copy of @nitrogql/cli may be found.
      const installed = require(`${packageName}/package.json`).version;
      if (installed !== version) {
        throw new Error(
          `${packageName} is ${installed}, but ${version} is needed`,
        );
      }
      return require(`${packageName}/nitrogql.node`);
    } catch (error) {
      // The rest of the message is a list of files that required the package.
      errors.push(error.message.split("\n")[0]);
    }
  }
  console.error(`Failed to load the native addon of nitrogql:
${errors.map((message) => `- ${message}`).join("\n")}
Make sure that optional dependencies are installed, and that node_modules is not copied from another platform.
nitrogql supports macOS, Linux and Windows on arm64 and x64.`);
  process.exit(1);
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
