import { readFile, stat } from "node:fs/promises";
import { executeConfigFileSync } from "@nitrogql/core";
import { init, type Loader } from "./loader.js";
import type { Task } from "./task.js";

export type ConvertOptions = {
  /**
   * Absolute path to the GraphQL file.
   */
  fileName: string;
  /**
   * Content of the GraphQL file.
   */
  source: string;
  /**
   * Absolute path to the nitrogql config file.
   */
  configFile?: string | undefined;
  /**
   * Called with each file that affects the result, before it is read.
   */
  addDependency: (fileName: string) => void;
};

type SharedLoader = {
  loader: Loader;
  /**
   * Source of the config currently loaded into the loader.
   * `undefined` means the default config.
   */
  loadedConfigSource: string | undefined;
};

/**
 * The loader shared by all files in the process.
 */
let sharedLoader: Promise<SharedLoader> | undefined;

function getSharedLoader(): Promise<SharedLoader> {
  sharedLoader ??= init().then(
    (loader) => ({ loader, loadedConfigSource: undefined }),
    (error) => {
      sharedLoader = undefined;
      throw error;
    },
  );
  return sharedLoader;
}

/**
 * Converts given GraphQL file to JavaScript.
 */
export async function convert({
  fileName,
  source,
  configFile,
  addDependency,
}: ConvertOptions): Promise<string> {
  if (configFile) {
    addDependency(configFile);
  }
  const configSource = configFile
    ? await readConfigSource(configFile)
    : undefined;

  const loaderPromise = getSharedLoader();
  const shared = await loaderPromise;
  let task: Task | undefined;
  try {
    task = shared.loader.initiateTask(fileName, source);
    for (
      let status = task.status();
      status.status === "fileRequired";
      status = task.status()
    ) {
      await Promise.all(
        status.files.map(async (requiredFile) => {
          addDependency(requiredFile);
          const requiredFileSource = await readFile(requiredFile, "utf-8");
          task?.supplyFile(requiredFile, requiredFileSource);
        }),
      );
    }
    // The config is shared by all tasks, and other tasks may have
    // loaded another config while this task was waiting for files.
    // Load the config right before emitting.
    if (configSource !== shared.loadedConfigSource) {
      // `{}` is the default config.
      task.loadConfig(configSource ?? "{}");
      shared.loadedConfigSource = configSource;
    }
    return task.emit();
  } catch (error) {
    if (isBrokenLoaderError(error) && sharedLoader === loaderPromise) {
      // The loader cannot be used after it traps (every later conversion
      // traps too). Let the next file create a new one, so that the failure
      // does not last until the process restarts (e.g. in watch mode).
      sharedLoader = undefined;
    }
    throw error;
  } finally {
    // The loader lives as long as the process, so free the task on errors
    // too, unless the loader has been dropped as broken (by this file or by
    // another file converted at the same time), in which case freeing would
    // trap and hide the original error.
    if (sharedLoader === loaderPromise) {
      task?.free();
    }
    let log: string | undefined;
    try {
      log = shared.loader.getLog();
    } catch {
      // The loader is broken.
    }
    if (log !== undefined) {
      console.debug(log);
    }
  }
}

/**
 * Returns whether given error, thrown by a call to the loader,
 * means that the loader can no longer be used.
 */
export function isBrokenLoaderError(error: unknown): boolean {
  return (
    // a trap, e.g. a panic in the Rust code
    error instanceof WebAssembly.RuntimeError ||
    // a stack overflow (e.g. on deeply nested selections), which aborts
    // the Rust code halfway and makes later calls trap
    error instanceof RangeError
  );
}

/**
 * Returns whether given config file has to be executed to get the config.
 */
export function configFileIsJS(configFile: string): boolean {
  return /\.[cm]?[jt]s$/.test(configFile);
}

/**
 * Sources of config files, keyed by path.
 * Files are converted concurrently, so this keeps the config file from
 * being read (or executed) for every file. An entry is reused while
 * the modification time and the size of the config file are unchanged; for a JS config,
 * changes to files it imports are not detected until then.
 */
const configSourceCache = new Map<
  string,
  { version: string; source: Promise<string> }
>();

/**
 * Reads the config file and returns its content (as JSON for JS config files).
 */
async function readConfigSource(configFile: string): Promise<string> {
  const { mtimeMs, size } = await stat(configFile);
  const version = `${mtimeMs}:${size}`;
  let cached = configSourceCache.get(configFile);
  if (cached === undefined || cached.version !== version) {
    const source = configFileIsJS(configFile)
      ? Promise.resolve().then(() => executeConfigFileSync(configFile))
      : readFile(configFile, "utf-8");
    const entry = { version, source };
    configSourceCache.set(configFile, entry);
    // Do not keep a failure, so that the next build retries.
    source.catch(() => {
      if (configSourceCache.get(configFile) === entry) {
        configSourceCache.delete(configFile);
      }
    });
    cached = entry;
  }
  return cached.source;
}
