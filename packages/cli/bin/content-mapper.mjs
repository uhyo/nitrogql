#!/usr/bin/env node

// Content mapper for TypeScript 7.1+.
// TypeScript runs this script and communicates with it over stdio.

import { runNative } from "../lib/run-native.mjs";

runNative(["content-mapper"]);
