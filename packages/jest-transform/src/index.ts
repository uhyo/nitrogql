import { readFileSync } from "node:fs";
import type {
  SyncTransformer,
  TransformedSource,
  TransformerCreator,
} from "@jest/transform";
import { executeConfigFileSync } from "@nitrogql/core";
import { init } from "@nitrogql/loader-core";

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

type SharedLoader = {
  initiateTask: Awaited<ReturnType<typeof init>>["initiateTask"];
  getLog: Awaited<ReturnType<typeof init>>["getLog"];
  /**
   * Source of the config currently loaded into the loader.
   * `undefined` means the default config.
   */
  loadedConfigSource: string | undefined;
};

/**
 * The loader shared by all transformers in the process.
 * Jest creates transformers for every test file, even for test files
 * that do not import GraphQL files, so initializing the loader
 * (reading and compiling the WebAssembly module) for each of them is costly.
 */
let sharedLoader: Promise<SharedLoader> | undefined;

function getLoader(): Promise<SharedLoader> {
  sharedLoader ??= init().then(
    ({ initiateTask, getLog }) => ({
      initiateTask,
      getLog,
      loadedConfigSource: undefined,
    }),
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
  const loaderPromise = getLoader();
  const loader = await loaderPromise;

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
    const task = loader.initiateTask(sourcePath, sourceText);
    let trapped = false;
    try {
      // The loader is shared, so the config may have been loaded
      // by a transformer with another config file.
      if (configSource !== loader.loadedConfigSource) {
        task.loadConfig(configSource ?? "{}");
        loader.loadedConfigSource = configSource;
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
      trapped = error instanceof WebAssembly.RuntimeError;
      throw error;
    } finally {
      // The loader lives as long as the worker, so free the task on errors too
      // (unless the loader trapped, in which case freeing would trap again
      // and hide the original error).
      if (!trapped) {
        task.free();
        // Discard the debug log (with NITROGQL_DEBUG), which would otherwise
        // accumulate in the shared loader.
        loader.getLog();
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
        if (
          error instanceof WebAssembly.RuntimeError &&
          sharedLoader === loaderPromise
        ) {
          // The loader cannot be used after it traps (a panic in Rust code).
          // Let the transformers of the next test files create a new one,
          // so that the failure does not spread to them.
          sharedLoader = undefined;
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
