#!/usr/bin/env node

import { argv } from "node:process";
import { runNative } from "../lib/run-native.mjs";

await runNative(argv.slice(2));
