// @ts-check

import path from "node:path";
import { readFile, stat } from "node:fs/promises";
import { executeConfigFileSync } from "@nitrogql/core";
import { init } from "@nitrogql/loader-core";
import { createFilter } from "@rollup/pluginutils";

/**
 * @typedef {{
 *   loader: Awaited<ReturnType<typeof init>>;
 *   loadedConfigSource: string | undefined;
 * }} SharedLoader
 */

/**
 * The loader shared by all files in the process.
 * @type {Promise<SharedLoader> | undefined}
 */
let sharedLoader = undefined;

function getLoader() {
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
 * @type {import('rollup').PluginImpl<{
 *   configFile?: string;
 *   include?: string | readonly string[];
 *   exclude?: string | readonly string[];
 * }>}
 */
export default function NitrogqlRollupPlugin(options) {
  const { configFile, include, exclude } = options ?? {};
  const filter = createFilter(include, exclude);
  let root = process.cwd();

  return {
    name: "@nitrogql/rollup-plugin",
    // Vite-specific hook to resolve the root directory of the project.
    // @ts-expect-error
    configResolved(config) {
      root = config.root;
    },
    async transform(source, id) {
      if (!filter(id)) {
        return;
      }

      const configFilePath = configFile && path.resolve(root, configFile);
      if (configFilePath) {
        this.addWatchFile(configFilePath);
      }

      const configSource = configFilePath
        ? await readConfigSource(configFilePath)
        : undefined;

      const loaderPromise = getLoader();
      const shared = await loaderPromise;
      /** @type {ReturnType<SharedLoader["loader"]["initiateTask"]> | undefined} */
      let task;
      try {
        task = shared.loader.initiateTask(id, source);

        while (true) {
          const status = task.status();
          switch (status.status) {
            case "fileRequired": {
              const requiredFiles = status.files;
              await Promise.all(
                requiredFiles.map(async (requiredFile) => {
                  this.addWatchFile(requiredFile);
                  const requiredFileSource = await readFile(
                    requiredFile,
                    "utf-8",
                  );
                  task.supplyFile(requiredFile, requiredFileSource);
                }),
              );
              break;
            }
            case "ready": {
              // The config is shared by all tasks, and other tasks may have
              // loaded another config while this task was waiting for files.
              // Load the config right before emitting.
              if (configSource !== shared.loadedConfigSource) {
                task.loadConfig(configSource ?? "{}");
                shared.loadedConfigSource = configSource;
              }
              return task.emit();
            }
          }
        }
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
      }
    },
  };
}

function configFileIsJS(configFile) {
  return /\.[cm]?[jt]s$/.test(configFile);
}

/**
 * Returns whether given error, thrown by a call to the loader,
 * means that the loader can no longer be used.
 * @param {unknown} error
 */
function isBrokenLoaderError(error) {
  return (
    // a trap, e.g. a panic in the Rust code
    error instanceof WebAssembly.RuntimeError ||
    // a stack overflow (e.g. on deeply nested selections), which aborts
    // the Rust code halfway and makes later calls trap
    error instanceof RangeError
  );
}

/**
 * Sources of config files, keyed by path.
 * Files are transformed concurrently, so this keeps the config file from
 * being read (or executed) for every file. An entry is reused while
 * the modification time and the size of the config file are unchanged; for a JS config,
 * changes to files it imports are not detected until then.
 * @type {Map<string, { version: string; source: Promise<string> }>}
 */
const configSourceCache = new Map();

/**
 * Reads the config file and returns its content (as JSON for JS config files).
 * @param {string} configFilePath
 * @returns {Promise<string>}
 */
async function readConfigSource(configFilePath) {
  const { mtimeMs, size } = await stat(configFilePath);
  const version = `${mtimeMs}:${size}`;
  let cached = configSourceCache.get(configFilePath);
  if (cached === undefined || cached.version !== version) {
    const source = configFileIsJS(configFilePath)
      ? Promise.resolve().then(() => executeConfigFileSync(configFilePath))
      : readFile(configFilePath, "utf-8");
    const entry = { version, source };
    configSourceCache.set(configFilePath, entry);
    // Do not keep a failure, so that the next build retries.
    source.catch(() => {
      if (configSourceCache.get(configFilePath) === entry) {
        configSourceCache.delete(configFilePath);
      }
    });
    cached = entry;
  }
  return cached.source;
}
