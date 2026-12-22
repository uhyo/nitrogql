// Requires the WebAssembly module to be built (see CONTRIBUTING.md).
import assert from "node:assert/strict";
import {
  mkdtempSync,
  readFileSync,
  rmSync,
  utimesSync,
  writeFileSync,
} from "node:fs";
import fsPromises from "node:fs/promises";
import { syncBuiltinESMExports } from "node:module";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, test } from "node:test";
import { rollup } from "rollup";
import nitrogql from "../lib/index.mjs";

const yamlConfig = (defaultExportForOperation) => `extensions:
  nitrogql:
    generate:
      export:
        defaultExportForOperation: ${defaultExportForOperation}
`;

const defaultExport = /^export \{ \w+ as default \};$/m;
const namedExport = /^export const \w+ = /m;

let dir;
beforeEach(() => {
  dir = mkdtempSync(path.join(tmpdir(), "nitrogql-rollup-plugin-"));
  writeFileSync(
    path.join(dir, "fragment.graphql"),
    `fragment F on Query {
  field
}
`,
  );
});
afterEach(() => {
  rmSync(dir, { recursive: true, force: true });
});

function write(name, content) {
  writeFileSync(path.join(dir, name), content);
}

/**
 * Writes a config file with a new modification time.
 */
function rewrite(name, content) {
  write(name, content);
  const future = new Date(Date.now() + 10_000);
  utimesSync(path.join(dir, name), future, future);
}

/**
 * Builds `<name>.graphql` with given config file for each entry of `files`
 * (one plugin instance each) and returns the generated code of each file.
 * @param {Record<string, string | undefined>} files
 * @returns {Promise<Record<string, string>>}
 */
async function build(files) {
  const names = Object.keys(files);
  for (const name of names) {
    write(
      `${name}.graphql`,
      `#import F from "./fragment.graphql"
query ${name.toUpperCase()} {
  ...F
}
`,
    );
  }
  write(
    "entry.js",
    names
      .map((name) => `export * as ${name} from "./${name}.graphql";\n`)
      .join(""),
  );
  const generated = {};
  const bundle = await rollup({
    input: path.join(dir, "entry.js"),
    plugins: [
      ...names.map((name) =>
        nitrogql({
          configFile: files[name] && path.join(dir, files[name]),
          include: path.join(dir, `${name}.graphql`),
        }),
      ),
      {
        name: "capture",
        transform(code, id) {
          if (id.endsWith(".graphql")) {
            generated[path.basename(id, ".graphql")] = code;
          }
        },
      },
    ],
  });
  await bundle.close();
  return generated;
}

test("each file is converted with its own config file", async () => {
  write("a.yml", yamlConfig(true));
  write("b.yml", yamlConfig(false));
  // c has no config file, so the default config (default export) applies
  const { a, b, c } = await build({ a: "a.yml", b: "b.yml", c: undefined });
  assert.match(a, defaultExport);
  assert.match(b, namedExport);
  assert.match(c, defaultExport);
});

test("changes to the config file are reflected", async () => {
  write("a.yml", yamlConfig(true));
  assert.match((await build({ a: "a.yml" })).a, defaultExport);
  rewrite("a.yml", yamlConfig(false));
  assert.match((await build({ a: "a.yml" })).a, namedExport);
});

/**
 * Counts the calls of `readFile` of `node:fs/promises` for given file while running `fn`.
 */
async function countReads(file, fn) {
  const originalReadFile = fsPromises.readFile;
  let count = 0;
  fsPromises.readFile = (filePath, ...args) => {
    if (filePath === file) {
      count++;
    }
    return originalReadFile(filePath, ...args);
  };
  syncBuiltinESMExports();
  try {
    await fn();
  } finally {
    fsPromises.readFile = originalReadFile;
    syncBuiltinESMExports();
  }
  return count;
}

test("a YAML config file is read once for all files", async () => {
  write("a.yml", yamlConfig(false));
  const reads = await countReads(path.join(dir, "a.yml"), async () => {
    const result = await build({ a: "a.yml", b: "a.yml", c: "a.yml" });
    for (const code of Object.values(result)) {
      assert.match(code, namedExport);
    }
  });
  assert.equal(reads, 1);
});

const jsConfig = `import { appendFileSync, existsSync } from "node:fs";
appendFileSync(new URL("./executions.log", import.meta.url), "x\\n");
if (!existsSync(new URL("./ready", import.meta.url))) {
  throw new Error("not ready");
}
export default {
  extensions: {
    nitrogql: { generate: { export: { defaultExportForOperation: false } } },
  },
};
`;

function executions() {
  return (
    readFileSync(path.join(dir, "executions.log"), "utf-8").split("\n").length -
    1
  );
}

test("a JS config file is executed once for all files", async () => {
  write("config.mjs", jsConfig);
  write("ready", "");
  const result = await build({
    a: "config.mjs",
    b: "config.mjs",
    c: "config.mjs",
  });
  for (const code of Object.values(result)) {
    assert.match(code, namedExport);
  }
  assert.equal(executions(), 1);
});

test("a failure to load the config file is retried in the next build", async () => {
  write("config.mjs", jsConfig);
  await assert.rejects(build({ a: "config.mjs" }), /not ready/);
  // the config file itself is not modified
  write("ready", "");
  assert.match((await build({ a: "config.mjs" })).a, namedExport);
});

test("an invalid config file is reported and does not break later builds", async () => {
  write("a.yml", yamlConfig(false));
  assert.match((await build({ a: "a.yml" })).a, namedExport);
  // Repeat the failure, since a crash of the WebAssembly module on each failure
  // would only make it unusable after hundreds of them.
  rewrite("a.yml", "a: [");
  for (let i = 0; i < 1000; i++) {
    await assert.rejects(build({ a: "a.yml" }), /failed to load config/);
  }
  rewrite("a.yml", yamlConfig(true));
  assert.match((await build({ a: "a.yml" })).a, defaultExport);
});
