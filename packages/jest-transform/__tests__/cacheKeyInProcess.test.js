// Calls the transformer directly in one process (as a Jest worker does when
// it transforms a file again, e.g. after the file itself is modified in watch
// mode), and checks that the cache key and the output follow changes to the
// inputs.
import {
  mkdtempSync,
  readFileSync,
  rmSync,
  unlinkSync,
  utimesSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import transformer from "../dist/index.js";

let dir;
let t;
beforeEach(async () => {
  dir = mkdtempSync(path.join(tmpdir(), "nitrogql-jest-transform-"));
  write(
    "query.graphql",
    `#import F from "./fragment.graphql"
query Foo {
  ...F
}
`,
  );
  write(
    "fragment.graphql",
    `fragment F on Query {
  field1
}
`,
  );
  write("default.yml", config(true));
  write("named.yml", config(false));
  t = await transformer.createTransformer({});
});
afterEach(() => {
  rmSync(dir, { recursive: true, force: true });
});

function write(name, content) {
  writeFileSync(path.join(dir, name), content);
}

function jsConfig(defaultExportForOperation) {
  return `import { appendFileSync } from "node:fs";
appendFileSync(new URL("./executions.log", import.meta.url), "x\\n");
export default {
  extensions: {
    nitrogql: {
      generate: { export: { defaultExportForOperation: ${defaultExportForOperation} } },
    },
  },
};
`;
}

function config(defaultExportForOperation) {
  return `extensions:
  nitrogql:
    generate:
      export:
        defaultExportForOperation: ${defaultExportForOperation}
`;
}

function options(configFile) {
  return {
    configString: "{}",
    instrument: false,
    transformerConfig: configFile
      ? { configFile: path.join(dir, configFile) }
      : {},
  };
}

const queryPath = () => path.join(dir, "query.graphql");
const querySource = `#import F from "./fragment.graphql"
query Foo {
  ...F
}
`;

function keyAndCode(configFile) {
  const o = options(configFile);
  return [
    t.getCacheKey(querySource, queryPath(), o),
    t.process(querySource, queryPath(), o).code,
  ];
}

it("gives the same key for the same inputs", () => {
  const [key1] = keyAndCode("default.yml");
  const [key2] = keyAndCode("default.yml");
  expect(key2).toBe(key1);
});

it("reflects a change to an imported file", () => {
  const [key1, code1] = keyAndCode("default.yml");
  expect(code1).toContain('"field1"');
  write(
    "fragment.graphql",
    `fragment F on Query {
  field2
}
`,
  );
  const [key2, code2] = keyAndCode("default.yml");
  expect(key2).not.toBe(key1);
  expect(code2).toContain('"field2"');
  expect(code2).not.toContain('"field1"');
});

it("fails when an imported file is removed", () => {
  keyAndCode("default.yml");
  unlinkSync(path.join(dir, "fragment.graphql"));
  expect(() => keyAndCode("default.yml")).toThrow();
});

it("still converts other files after a file with an undefined fragment", () => {
  const o = options("default.yml");
  const [key, code] = keyAndCode("default.yml");
  const badSource = "query Bad {\n  ...Missing\n}\n";
  const badPath = path.join(dir, "bad.graphql");
  const message = "Fragment 'Missing' is not defined";
  expect(() => t.getCacheKey(badSource, badPath, o)).toThrow(message);
  expect(() => t.process(badSource, badPath, o)).toThrow(message);
  expect(keyAndCode("default.yml")).toEqual([key, code]);
});

it("converts the same file with each config", () => {
  const [keyDefault, codeDefault] = keyAndCode("default.yml");
  const [keyNamed, codeNamed] = keyAndCode("named.yml");
  const [keyNoConfig, codeNoConfig] = keyAndCode(undefined);
  expect(codeDefault).toMatch(/^export \{ FooQuery as default \};$/m);
  expect(codeNamed).toMatch(/^export const FooQuery = /m);
  expect(keyNamed).not.toBe(keyDefault);
  // no config file: the default config (default export)
  expect(codeNoConfig).toBe(codeDefault);
  expect(keyAndCode("default.yml")).toEqual([keyDefault, codeDefault]);
});

it("reflects a change to the config file", () => {
  const [key1] = keyAndCode("default.yml");
  write("default.yml", config(false));
  const [key2, code2] = keyAndCode("default.yml");
  expect(key2).not.toBe(key1);
  expect(code2).toMatch(/^export const FooQuery = /m);
});

it("reflects a change to an imported file when process is called alone", () => {
  const o = options("default.yml");
  const code1 = t.process(querySource, queryPath(), o).code;
  expect(code1).toContain('"field1"');
  write(
    "fragment.graphql",
    `fragment F on Query {
  field2
}
`,
  );
  const code2 = t.process(querySource, queryPath(), o).code;
  expect(code2).toContain('"field2"');
});

it("reflects a change to a JS config file", async () => {
  write("config.mjs", jsConfig(true));
  const [key1, code1] = keyAndCode("config.mjs");
  expect(code1).toMatch(/^export \{ FooQuery as default \};$/m);
  expect(executions()).toBe(1);
  write("config.mjs", jsConfig(false));
  // make sure that the mtime changes
  const future = new Date(Date.now() + 10_000);
  utimesSync(path.join(dir, "config.mjs"), future, future);
  const [key2, code2] = keyAndCode("config.mjs");
  expect(key2).not.toBe(key1);
  expect(code2).toMatch(/^export const FooQuery = /m);
  expect(executions()).toBe(2);
  // the cache of JS config files is shared by transformers
  const t2 = await transformer.createTransformer({});
  expect(t2.process(querySource, queryPath(), options("config.mjs")).code).toBe(
    code2,
  );
  expect(executions()).toBe(2);
});

function executions() {
  return (
    readFileSync(path.join(dir, "executions.log"), "utf-8").split("\n").length -
    1
  );
}
