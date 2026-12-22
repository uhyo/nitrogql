// @ts-check

import path from "node:path";
import { readFile, stat } from "node:fs/promises";
import { executeConfigFileSync } from "@nitrogql/core";
import { init } from "@nitrogql/loader-core";

const { initiateTask, getLog } = await init();

/**
 * Source of the config currently loaded into the loader.
 * `undefined` means the default config.
 * @type {string | undefined}
 */
let loadedConfigSource = undefined;

/**
 * @type {import('webpack').LoaderDefinitionFunction}
 */
export default function graphQLLoader(source) {
  const callback = this.async();
  (async () => {
    const options = this.getOptions();
    const configFile = options?.configFile;
    const configFilePath =
      configFile && path.resolve(this.rootContext, configFile);
    if (configFilePath) {
      this.addDependency(configFilePath);
    }

    const configSource = configFilePath
      ? await readConfigSource(configFilePath)
      : undefined;

    const task = initiateTask(this.resourcePath, source);

    // Load all required files
    while (true) {
      const status = task.status();
      switch (status.status) {
        case "fileRequired": {
          const requiredFiles = status.files;
          await Promise.all(
            requiredFiles.map(async (requiredFile) => {
              this.addDependency(requiredFile);
              const requiredFileSource = await readFile(requiredFile, "utf-8");
              task.supplyFile(requiredFile, requiredFileSource);
            }),
          );
          break;
        }
        case "ready": {
          // The config is shared by all tasks, and other tasks may have
          // loaded another config while this task was waiting for files.
          // Load the config right before emitting.
          if (configSource !== loadedConfigSource) {
            task.loadConfig(configSource ?? "{}");
            loadedConfigSource = configSource;
          }
          const result = task.emit();
          task.free();
          return result;
        }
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
      const log = getLog();
      if (log !== undefined) {
        console.debug(log);
      }
    });
}

function configFileIsJS(configFile) {
  return /\.[cm]?[jt]s$/.test(configFile);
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
