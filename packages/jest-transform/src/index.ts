import { readFileSync } from "node:fs";
import type {
  SyncTransformer,
  TransformedSource,
  TransformerCreator,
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

/**
 * Whether the error means that the loader was interrupted in the middle of
 * its execution. Such a loader cannot be used anymore, because its internal
 * state is left inconsistent.
 */
function isFatalLoaderError(error: unknown): boolean {
  return (
    // a trap, including a panic in Rust code
    error instanceof WebAssembly.RuntimeError ||
    // a stack overflow, which V8 does not report as a trap
    error instanceof RangeError
  );
}

const createTransformer: TransformerCreator<
  SyncTransformer<TransformerConfig>,
  TransformerConfig
> = async (options) => {
  const shared = await getSharedLoader();

  /**
   * Config read by this transformer.
   * As before, the config file is read once per transformer.
   */
  let config: { path: string; source: string } | undefined = undefined;
  function readConfig(configFile: string): string {
    if (config?.path !== configFile) {
      config = {
        path: configFile,
        source: configFileIsJS(configFile)
          ? executeConfigFileSync(configFile)
          : readFileSync(configFile, "utf-8"),
      };
    }
    return config.source;
  }

  function convert(
    sourceText: string,
    sourcePath: string,
    configSource: string | undefined,
  ): string {
    const state = shared.get();
    const task = state.loader.initiateTask(sourcePath, sourceText);
    let broken = false;
    try {
      // The loader is shared, so the config may have been loaded
      // by a transformer with another config file.
      if (configSource !== state.loadedConfigSource) {
        task.loadConfig(configSource ?? "{}");
        state.loadedConfigSource = configSource;
      }
      while (true) {
        const status = task.status();
        if (status.status === "ready") {
          return task.emit();
        }
        for (const requiredFile of status.files) {
          const requiredFileSource = readFileSync(requiredFile, "utf-8");
          task.supplyFile(requiredFile, requiredFileSource);
        }
      }
    } catch (error) {
      broken = isFatalLoaderError(error);
      throw error;
    } finally {
      // The loader lives as long as the worker, so free the task on errors too
      // (unless the loader is broken, in which case freeing would fail too
      // and hide the original error).
      if (!broken) {
        task.free();
        // Discard the debug log (with NITROGQL_DEBUG), which would otherwise
        // accumulate in the shared loader.
        state.loader.getLog();
      }
    }
  }

  const additionalTransformer = options?.additionalTransformer
    ? await loadTransformer(options.additionalTransformer)
    : undefined;

  const transformer: SyncTransformer<TransformerConfig> = {
    process(sourceText, sourcePath, options): TransformedSource {
      const configFile = options.transformerConfig.configFile;
      const configSource = configFile ? readConfig(configFile) : undefined;
      let result: string;
      try {
        result = convert(sourceText, sourcePath, configSource);
      } catch (error) {
        if (isFatalLoaderError(error)) {
          // Let the next conversion, by any transformer, use a new loader,
          // so that the failure does not spread to other files.
          shared.discard();
        }
        throw error;
      }
      if (additionalTransformer === undefined) {
        return { code: result };
      }
      const transformed = additionalTransformer[0].process(
        result,
        sourcePath +
          (options.transformerConfig.additionalTransformerFilenameSuffix ??
            ".js"),
        {
          ...options,
          transformerConfig: additionalTransformer[1],
        },
      );
      return transformed;
    },
  };
  return transformer;
};

export default {
  createTransformer,
};

function configFileIsJS(configFile: string) {
  return /\.[cm]?[jt]s$/.test(configFile);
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
