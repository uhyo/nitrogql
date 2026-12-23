#!/usr/bin/env node

// Content mapper for TypeScript 7.1+.
// TypeScript runs this script and communicates with it over stdio.

import { runNative } from "../lib/run-native.mjs";

if (!runNative(["content-mapper"])) {
  // Loaded only when needed, as it takes time.
  const { runContentMapper } = await import("../lib/run-wasm.mjs");
  await runContentMapper();
}
