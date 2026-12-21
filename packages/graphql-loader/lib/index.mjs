// @ts-check

import path from "node:path";
import { readFile } from "node:fs/promises";
import { executeConfigFileSync } from "@nitrogql/core";
import { init } from "@nitrogql/loader-core";

/**
 * @typedef {{
 *   loader: Awaited<ReturnType<typeof init>>;
 *   lastLoadedConfigPath: string | undefined;
 * }} SharedLoader
 */

/**
 * The loader shared by all files in the process.
 * @type {Promise<SharedLoader> | undefined}
 */
let sharedLoader = undefined;

function getLoader() {
  sharedLoader ??= init().then(
    (loader) => ({ loader, lastLoadedConfigPath: undefined }),
    (error) => {
      sharedLoader = undefined;
      throw error;
    },
  );
  return sharedLoader;
}

/**
 * @type {import('webpack').LoaderDefinitionFunction}
 */
export default function graphQLLoader(source) {
  const callback = this.async();
  /** @type {SharedLoader | undefined} */
  let shared;
  (async () => {
    const options = this.getOptions();
    const configFile = options?.configFile;
    const configFilePath =
      configFile && path.resolve(this.rootContext, configFile);
    if (configFilePath) {
      this.addDependency(configFilePath);
    }

    const loaderPromise = getLoader();
    shared = await loaderPromise;
    /** @type {ReturnType<SharedLoader["loader"]["initiateTask"]> | undefined} */
    let task;
    try {
      task = shared.loader.initiateTask(this.resourcePath, source);

      if (shared.lastLoadedConfigPath !== configFilePath && configFilePath) {
        const configFileSource = configFileIsJS(configFilePath)
          ? executeConfigFileSync(configFilePath)
          : await readFile(configFilePath, "utf-8");
        task.loadConfig(configFileSource);
      }
      shared.lastLoadedConfigPath = configFilePath;

      // Load all required files
      while (true) {
        const status = task.status();
        switch (status.status) {
          case "fileRequired": {
            const requiredFiles = status.files;
            await Promise.all(
              requiredFiles.map(async (requiredFile) => {
                this.addDependency(requiredFile);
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
  })()
    .then(
      (res) => callback(null, res),
      (err) => {
        callback(err);
      },
    )
    .finally(() => {
      let log;
      try {
        log = shared?.loader.getLog();
      } catch {
        // The loader is broken.
      }
      if (log !== undefined) {
        console.debug(log);
      }
    });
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
