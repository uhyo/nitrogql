import { writeSync } from "node:fs";

/**
 * Synchronously writes to stderr of the process.
 *
 * nitrogql writes to stdout and stderr by itself, which fails if they are pipes
 * that `process.stdout` and `process.stderr` made non-blocking.
 * So do not use these (or `console`) in the main thread. Importing `node:process`
 * or `node:util` also has this effect.
 */
export function writeToStderr(chunk: string | Uint8Array): void {
  let rest = typeof chunk === "string" ? Buffer.from(chunk) : chunk;
  while (rest.length > 0) {
    rest = rest.subarray(writeSync(2, rest));
  }
}
