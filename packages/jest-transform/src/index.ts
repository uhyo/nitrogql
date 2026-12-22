import { createHash } from "node:crypto";
import { readFileSync, statSync } from "node:fs";
import type {
  SyncTransformer,
  TransformedSource,
  TransformerCreator,
  TransformOptions,
} from "@jest/transform";
import { executeConfigFileSync } from "@nitrogql/core";
import { compile, type Loader } from "@nitrogql/loader-core";

export type TransformerConfig = {
  /**
   * The path to the nitrogql config file.
   */
  configFile?: string;
  /**
   * Additional transformer to apply to the generated source code.
   */
  additionalTransformer?:
    | string
    | [transformer: string, transformerConfig: unknown];
  /**
   * Suffix to add to filename when passing code to the additional transformer.
   * @default ".js"
   */
  additionalTransformerFilenameSuffix?: string;
};

const packageVersion: string = JSON.parse(
  readFileSync(new URL("../package.json", import.meta.url), "utf-8"),
).version;

type LoaderState = {
  loader: Loader;
  /**
   * Source of the config currently loaded into the loader.
   * `undefined` means the default config.
   */
  loadedConfigSource: string | undefined;
};

type SharedLoader = {
  /**
   * Returns the current loader, creating one if there is none.
   */
  get(): LoaderState;
  /**
   * Drops the current loader, so that the next `get` creates a new one.
   */
  discard(): void;
};

/**
 * The loader shared by all transformers in the process.
 * Jest creates transformers for every test file, even for test files
 * that do not import GraphQL files, so initializing the loader
 * (reading and compiling the WebAssembly module) for each of them is costly.
 */
let sharedLoader: Promise<SharedLoader> | undefined;

function getSharedLoader(): Promise<SharedLoader> {
  sharedLoader ??= compile().then(
    (createLoader) => {
      let state: LoaderState | undefined;
      return {
        get: () =>
          (state ??= { loader: createLoader(), loadedConfigSource: undefined }),
        discard: () => {
          state = undefined;
        },
      };
    },
    (error) => {
      sharedLoader = undefined;
      throw error;
    },
  );
  return sharedLoader;
}

const createTransformer: TransformerCreator<
  SyncTransformer<TransformerConfig>,
  TransformerConfig
> = async (options) => {
  const shared = await getSharedLoader();

  const additionalTransformer = options?.additionalTransformer
    ? await loadTransformer(options.additionalTransformer)
    : undefined;

  /**
   * Result of the conversion in the last `getCacheKey` call.
   * When the cache misses, Jest calls `process` after `getCacheKey`
   * for the same file, so `process` reuses the result (once).
   */
  let lastConversion:
    | {
        sourcePath: string;
        sourceText: string;
        configSource: string | undefined;
        code: string;
      }
    | undefined = undefined;

  /**
   * Converts given GraphQL file to JavaScript.
   */
  function convert(
    sourceText: string,
    sourcePath: string,
    configSource: string | undefined,
  ): string {
    const state = shared.get();
    let task: ReturnType<Loader["initiateTask"]> | undefined;
    let broken = false;
    try {
      task = state.loader.initiateTask(sourcePath, sourceText);
      // The loader is shared, so the config may have been loaded
      // by a transformer with another config file.
      if (configSource !== state.loadedConfigSource) {
        // `{}` is the default config.
        task.loadConfig(configSource ?? "{}");
        state.loadedConfigSource = configSource;
      }
      while (true) {
        const status = task.status();
        if (status.status === "ready") {
          break;
        }
        for (const requiredFile of status.files) {
          const requiredFileSource = readFileSync(requiredFile, "utf-8");
          task.supplyFile(requiredFile, requiredFileSource);
        }
      }
      return task.emit();
    } catch (error) {
      broken = isBrokenLoaderError(error);
      if (broken) {
        // Let the next conversion, by any transformer, use a new loader,
        // so that the failure does not spread to other files.
        shared.discard();
      }
      throw error;
    } finally {
      // The loader lives as long as the worker, so free the task on errors too
      // (unless the loader is broken, in which case freeing would trap again
      // and hide the original error).
      if (!broken) {
        task?.free();
        // Discard the debug log (with NITROGQL_DEBUG), which would otherwise
        // accumulate in the shared loader.
        state.loader.getLog();
      }
    }
  }

  function readConfig(options: TransformOptions<TransformerConfig>) {
    const { configFile } = options.transformerConfig;
    return configFile === undefined ? undefined : readConfigSource(configFile);
  }

  function additionalTransformerOptions(
    options: TransformOptions<TransformerConfig>,
  ): TransformOptions<unknown> {
    return {
      ...options,
      transformerConfig: additionalTransformer?.[1],
    };
  }

  function additionalTransformerFileName(
    sourcePath: string,
    options: TransformOptions<TransformerConfig>,
  ) {
    return (
      sourcePath +
      (options.transformerConfig.additionalTransformerFilenameSuffix ?? ".js")
    );
  }

  const transformer: SyncTransformer<TransformerConfig> = {
    process(sourceText, sourcePath, options): TransformedSource {
      const configSource = readConfig(options);
      const previous = lastConversion;
      lastConversion = undefined;
      const result =
        previous !== undefined &&
        previous.sourcePath === sourcePath &&
        previous.sourceText === sourceText &&
        previous.configSource === configSource
          ? previous.code
          : convert(sourceText, sourcePath, configSource);
      if (additionalTransformer === undefined) {
        return { code: result };
      }
      const transformed = additionalTransformer[0].process(
        result,
        additionalTransformerFileName(sourcePath, options),
        additionalTransformerOptions(options),
      );
      return transformed;
    },
    /**
     * Without this, Jest only looks at the content of the transformed file,
     * so changes to imported files (`#import`) and to the config file
     * are not reflected until the cache is cleared.
     * The cache key is computed from the generated code instead,
     * which reflects the inputs of the conversion.
     * Jest calls this once per file per worker (it keeps transformed files
     * in memory), so converting the file here is acceptable.
     */
    getCacheKey(sourceText, sourcePath, options) {
      const configSource = readConfig(options);
      const code = convert(sourceText, sourcePath, configSource);
      lastConversion = { sourcePath, sourceText, configSource, code };
      const hash = createHash("sha256")
        // The generated code covers changes to the loader; the version covers
        // changes to how this transformer processes the generated code.
        .update(packageVersion)
        .update("\0")
        .update(sourcePath)
        .update("\0")
        .update(options.configString)
        .update("\0")
        .update(options.instrument ? "instrument" : "")
        .update("\0")
        .update(code);
      if (additionalTransformer?.[0].getCacheKey !== undefined) {
        hash
          .update("\0")
          .update(
            additionalTransformer[0].getCacheKey(
              code,
              additionalTransformerFileName(sourcePath, options),
              additionalTransformerOptions(options),
            ),
          );
      }
      return hash.digest("hex");
    },
  };
  return transformer;
};

export default {
  createTransformer,
};

/**
 * Returns whether given error, thrown by a call to the loader,
 * means that the loader can no longer be used.
 */
function isBrokenLoaderError(error: unknown): boolean {
  return (
    // a trap, e.g. a panic in the Rust code
    error instanceof WebAssembly.RuntimeError ||
    // a stack overflow (e.g. on deeply nested selections), which aborts
    // the Rust code halfway and makes later calls trap
    error instanceof RangeError
  );
}

function configFileIsJS(configFile: string) {
  return /\.[cm]?[jt]s$/.test(configFile);
}

/**
 * Cache of executed JS config files, keyed by path.
 */
const jsConfigCache = new Map<string, { version: string; source: string }>();

/**
 * Reads the config file and returns its content (as JSON for JS config files).
 */
function readConfigSource(configFile: string): string {
  if (!configFileIsJS(configFile)) {
    return readFileSync(configFile, "utf-8");
  }
  // Executing a JS config file spawns Node.js, which is too slow
  // to do for every file. Re-execute only when the file is modified
  // (its mtime or size changes).
  // Changes to files that the config imports are not detected
  // until then (or until the next Jest run).
  const { mtimeMs, size } = statSync(configFile);
  const version = `${mtimeMs}:${size}`;
  const cached = jsConfigCache.get(configFile);
  if (cached?.version === version) {
    return cached.source;
  }
  const source = executeConfigFileSync(configFile);
  jsConfigCache.set(configFile, { version, source });
  return source;
}

async function loadTransformer(
  transformer: string | [transformer: string, transformerConfig: unknown],
): Promise<[transformer: SyncTransformer<unknown>, config: unknown]> {
  let transformerModule, transformerConfig: unknown;
  if (typeof transformer === "string") {
    transformerModule = await import(transformer);
  } else {
    transformerModule = await import(transformer[0]);
    transformerConfig = transformer[1];
  }
  while (transformerModule.default) {
    transformerModule = transformerModule.default;
  }
  if (transformerModule.createTransformer) {
    transformerModule =
      await transformerModule.createTransformer(transformerConfig);
  }
  return [transformerModule, transformerConfig];
}
