// Runs Jest in a child process twice with the same cache directory,
// and checks that changes to files that the transformed file depends on
// invalidate Jest's transform cache.
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const jestBin = require.resolve("jest/bin/jest");
const transformerPath = fileURLToPath(
  new URL("../dist/index.js", import.meta.url),
);

let dir;

function writeJestConfig(transformerConfig) {
  writeFileSync(
    path.join(dir, "jest.config.json"),
    JSON.stringify({
      rootDir: dir,
      cacheDirectory: path.join(dir, "cache"),
      watchman: false,
      transform: {
        "^.+\\.graphql$": [
          transformerPath,
          {
            configFile: path.join(dir, "nitrogql.config.yml"),
            ...transformerConfig,
          },
        ],
      },
      extensionsToTreatAsEsm: [".graphql"],
    }),
  );
}

beforeEach(() => {
  dir = mkdtempSync(path.join(tmpdir(), "nitrogql-jest-transform-"));
  writeJestConfig({});
  // Node.js 22 does not load dump.test.js as ESM without this
  writeFileSync(path.join(dir, "package.json"), `{ "type": "module" }`);
  writeFileSync(
    path.join(dir, "dump.test.js"),
    `
import { writeFileSync } from "node:fs";
import * as query from "./query.graphql";
it("dumps the module", () => {
  writeFileSync(${JSON.stringify(path.join(dir, "out.json"))}, JSON.stringify(query));
});
`,
  );
  writeFileSync(
    path.join(dir, "query.graphql"),
    `#import F1 from "./fragment.graphql"
query Foo {
  ...F1
}
`,
  );
  // indentation and spacing of #import should not matter
  writeFileSync(
    path.join(dir, "fragment.graphql"),
    `  #import   F2   from   "./fragment2.graphql"
fragment F1 on Query {
  ...F2
}
`,
  );
  writeFileSync(
    path.join(dir, "fragment2.graphql"),
    `fragment F2 on Query {
  field1
}
`,
  );
  writeFileSync(
    path.join(dir, "nitrogql.config.yml"),
    `extensions:
  nitrogql:
    generate:
      export:
        defaultExportForOperation: true
`,
  );
});
afterEach(() => {
  rmSync(dir, { recursive: true, force: true });
});

function runJest() {
  execFileSync(
    process.execPath,
    [jestBin, "--config", path.join(dir, "jest.config.json")],
    {
      cwd: dir,
      env: { ...process.env, NODE_OPTIONS: "--experimental-vm-modules" },
      stdio: "pipe",
    },
  );
  return JSON.parse(readFileSync(path.join(dir, "out.json"), "utf-8"));
}

function fieldNames(document) {
  const names = [];
  JSON.stringify(document, (key, value) => {
    if (value?.kind === "Field") {
      names.push(value.name.value);
    }
    return value;
  });
  return names;
}

it("re-transforms when an indirectly imported file changes", () => {
  expect(fieldNames(runJest().default)).toEqual(["field1"]);
  writeFileSync(
    path.join(dir, "fragment2.graphql"),
    `fragment F2 on Query {
  field2
}
`,
  );
  expect(fieldNames(runJest().default)).toEqual(["field2"]);
}, 30_000);

it("re-transforms when the config file changes", () => {
  expect(Object.keys(runJest())).toEqual(["default"]);
  writeFileSync(
    path.join(dir, "nitrogql.config.yml"),
    `extensions:
  nitrogql:
    generate:
      export:
        defaultExportForOperation: false
`,
  );
  expect(Object.keys(runJest())).toEqual(["FooQuery"]);
}, 30_000);

it("re-transforms when the JS config file changes", () => {
  const configFile = path.join(dir, "nitrogql.config.mjs");
  writeJestConfig({ configFile });
  const writeConfig = (defaultExportForOperation) =>
    writeFileSync(
      configFile,
      `export default {
  extensions: {
    nitrogql: {
      generate: { export: { defaultExportForOperation: ${defaultExportForOperation} } },
    },
  },
};
`,
    );
  writeConfig(true);
  expect(Object.keys(runJest())).toEqual(["default"]);
  writeConfig(false);
  expect(Object.keys(runJest())).toEqual(["FooQuery"]);
}, 30_000);

it("takes the cache key of the additional transformer into account", () => {
  // A transformer that appends the content of suffix.js to the code.
  writeFileSync(
    path.join(dir, "additional-transformer.cjs"),
    `const { readFileSync } = require("node:fs");
const path = require("node:path");
const suffix = (filename) =>
  readFileSync(path.join(path.dirname(filename), "suffix.js"), "utf-8");
module.exports = {
  process: (code, filename) => ({ code: code + suffix(filename) }),
  getCacheKey: (code, filename) => code + suffix(filename),
};
`,
  );
  writeJestConfig({
    additionalTransformer: path.join(dir, "additional-transformer.cjs"),
  });
  writeFileSync(path.join(dir, "suffix.js"), "export const suffix = 1;\n");
  expect(runJest().suffix).toBe(1);
  writeFileSync(path.join(dir, "suffix.js"), "export const suffix = 2;\n");
  expect(runJest().suffix).toBe(2);
}, 30_000);

it("reuses the cache when nothing changes", () => {
  // An additional transformer that records calls of `process`.
  writeFileSync(
    path.join(dir, "additional-transformer.cjs"),
    `const { appendFileSync } = require("node:fs");
const path = require("node:path");
module.exports = {
  process: (code, filename) => {
    appendFileSync(path.join(path.dirname(filename), "process.log"), "x\\n");
    return { code };
  },
  getCacheKey: (code) => code,
};
`,
  );
  writeJestConfig({
    additionalTransformer: path.join(dir, "additional-transformer.cjs"),
  });
  const processCalls = () =>
    readFileSync(path.join(dir, "process.log"), "utf-8").split("\n").length - 1;
  runJest();
  expect(processCalls()).toBe(1);
  runJest();
  expect(processCalls()).toBe(1);
}, 30_000);
