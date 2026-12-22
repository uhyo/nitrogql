import { Worker } from "node:worker_threads";
import { once } from "node:events";
import { writeSync } from "node:fs";
import path from "node:path";
import { typeScriptExecArgv } from "../typeStripping.js";

export type CommandClient = {
  /**
   * Runs given command as an ES module.
   * Returns the value of default export (without serializing to JSON)
   */
  run: (command: string) => Promise<unknown>;
  /**
   * Starts a session. Commands in a session share one worker, so
   * that modules imported by one command are not loaded
   * again by the next.
   * Sessions can be nested; the session lasts until the outermost one ends.
   */
  beginSession: () => void;
  /**
   * Ends the session started by `beginSession`.
   */
  endSession: () => void;
  close: () => void;
};

/**
 * Creates a client that runs each command in a new worker, unless it is in a session.
 * A worker caches the modules it imports, so a shared worker returns stale
 * results after a config or schema file is changed.
 * The content mapper loads a project in a session, so that the files
 * of a project are loaded by one worker, and loaded again on reopen.
 */
export function getCommandClient(): CommandClient {
  const workers = new Set<Worker>();
  let sessionDepth = 0;
  /**
   * Worker of the current session, started by the first command in it.
   */
  let sessionWorker: Worker | undefined;
  const startNewWorker = () => {
    const w = startWorker();
    workers.add(w);
    w.on("error", (error) => {
      console.error(error);
    });
    w.once("exit", () => {
      workers.delete(w);
      // A later command in the session starts a new one.
      if (sessionWorker === w) {
        sessionWorker = undefined;
      }
    });
    return w;
  };
  return {
    run: async (command: string) => {
      if (sessionDepth > 0) {
        sessionWorker ??= startNewWorker();
        return runCommand(sessionWorker, command);
      }
      const w = startNewWorker();
      try {
        return await runCommand(w, command);
      } finally {
        w.terminate();
      }
    },
    beginSession: () => {
      sessionDepth++;
    },
    endSession: () => {
      if (sessionDepth === 0) {
        return;
      }
      sessionDepth--;
      if (sessionDepth === 0) {
        sessionWorker?.terminate();
        sessionWorker = undefined;
      }
    },
    close: () => {
      for (const w of workers) {
        w.terminate();
      }
    },
  };
}

function startWorker(): Worker {
  const w = new Worker(new URL("./server.js", import.meta.url), {
    env: {
      ...process.env,
      DATA_URL_RESOLUTION_BASE: path.join(process.cwd(), "__entrypoint__"),
    },
    execArgv: ["--no-warnings", ...typeScriptExecArgv()],
    stdout: true,
    stderr: true,
  });
  // stdout is for output of nitrogql, and is the connection to TypeScript in
  // the content mapper. Also, nitrogql writes to stdout and stderr by itself,
  // which fails if they are pipes that `process.stdout` and `process.stderr`
  // made non-blocking. So these are not used.
  const writeToStderr = (chunk: Uint8Array) => {
    writeSync(2, chunk);
  };
  w.stdout.on("data", writeToStderr);
  w.stderr.on("data", writeToStderr);
  return w;
}

async function runCommand(w: Worker, command: string): Promise<unknown> {
  // Without this, a command would wait forever for a worker that has exited.
  const exited = new AbortController();
  const onExit = (code: number) => {
    exited.abort(new Error(`Worker exited with code ${code}`));
  };
  w.once("exit", onExit);
  try {
    w.postMessage(command);
    const [result] = await once(w, "message", { signal: exited.signal });
    if (result.error) {
      throw result.error;
    }
    return result.result;
  } finally {
    w.off("exit", onExit);
  }
}
