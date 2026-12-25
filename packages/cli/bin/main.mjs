#!/usr/bin/env node

import { runNative } from "../lib/run-native.mjs";

runNative(process.argv.slice(2));
