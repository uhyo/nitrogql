import inspector from "node:inspector";
import { parentPort } from "node:worker_threads";
import { CommandRunner } from "./commandRunner.js";
import { registerDataUrlResolution } from "./dataUrlResolution.js";
import { writeToStderr } from "./stderr.js";
import { useNodeTypeStripping } from "../typeStripping.js";

// Write what commands print to stderr, as stdout is for output of nitrogql, and
// is the connection to TypeScript in the content mapper. Without this, it would
// go through the main thread, and be lost if this worker is terminated soon.
for (const stream of [process.stdout, process.stderr]) {
  stream._write = (chunk, _encoding, callback) => {
    writeToStderr(chunk);
    callback();
  };
  stream._writev = undefined;
}

if (useNodeTypeStripping()) {
  registerDataUrlResolution();
}

const commandRunner = new CommandRunner();
// console.error("CommandRunner started", process.version);

if (parentPort === null) {
  throw new Error("This module must be run as a worker thread");
}

// https://github.com/nodejs/node/issues/26609
if (process.execArgv.includes("--inspect-brk")) {
  inspector.open();
  inspector.waitForDebugger();
  debugger;
}

parentPort.on("message", (message) => {
  // console.error("Got message:", message);
  if (typeof message !== "string") {
    console.error("Input must be a string");
    return;
  }
  commandRunner.run(message);
});

for await (const result of commandRunner.output) {
  // console.error("Got result:", result);
  if (result.error) {
    console.error(result.error);
    parentPort.postMessage({
      error: result.error,
    });
  } else {
    parentPort.postMessage({
      result: result.result,
    });
  }
}
