#!/usr/bin/env node

import { runNative } from "../lib/run-native.mjs";

if (!runNative(process.argv.slice(2))) {
  // Loaded only when needed, as it takes time.
  const { runCli } = await import("../lib/run-wasm.mjs");
  await runCli();
}
