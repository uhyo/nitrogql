// @ts-check

import path from "node:path";
import { convert } from "@nitrogql/loader-core";
import { createFilter } from "@rollup/pluginutils";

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

      return convert({
        fileName: id,
        source,
        configFile: configFile && path.resolve(root, configFile),
        addDependency: (file) => this.addWatchFile(file),
      });
    },
  };
}
