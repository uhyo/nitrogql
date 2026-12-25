// @ts-check

import path from "node:path";
import { convert } from "@nitrogql/loader-core";

/**
 * @type {import('webpack').LoaderDefinitionFunction}
 */
export default function graphQLLoader(source) {
  const callback = this.async();
  (async () => {
    const configFile = this.getOptions()?.configFile;
    return convert({
      fileName: this.resourcePath,
      source,
      configFile: configFile && path.resolve(this.rootContext, configFile),
      addDependency: (file) => this.addDependency(file),
    });
  })().then(
    (code) => callback(null, code),
    (error) => callback(error),
  );
}
