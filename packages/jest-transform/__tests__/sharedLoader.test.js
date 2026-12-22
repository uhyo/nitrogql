import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import transformer from "../dist/index.js";

let dir;
beforeAll(() => {
  dir = mkdtempSync(path.join(tmpdir(), "nitrogql-jest-transform-"));
  writeFileSync(
    path.join(dir, "default-export.yml"),
    `extensions:
  nitrogql:
    generate:
      export:
        defaultExportForOperation: true
`,
  );
  writeFileSync(
    path.join(dir, "named-export.yml"),
    `extensions:
  nitrogql:
    generate:
      export:
        defaultExportForOperation: false
      name:
        queryVariableSuffix: Document
`,
  );
});
afterAll(() => {
  rmSync(dir, { recursive: true, force: true });
});

const source = `query Foo {
  something
}
`;

function transform(t, configFile) {
  return t.process(source, path.join(dir, "query.graphql"), {
    transformerConfig: { configFile },
  }).code;
}

it("uses the config of each transformer when the loader is shared", async () => {
  const configFiles = [
    path.join(dir, "default-export.yml"),
    path.join(dir, "named-export.yml"),
    undefined,
  ];
  const transformers = await Promise.all(
    configFiles.map((configFile) =>
      transformer.createTransformer({ configFile }),
    ),
  );
  for (let i = 0; i < 2; i++) {
    expect(transform(transformers[0], configFiles[0])).toMatch(
      /^export { FooQuery as default };$/m,
    );
    expect(transform(transformers[1], configFiles[1])).toMatch(
      /^export const FooDocument = /m,
    );
    // no config file: the default config (default export)
    expect(transform(transformers[2], configFiles[2])).toMatch(
      /^export { FooQuery as default };$/m,
    );
  }
});

describe("after the loader breaks", () => {
  const brokenSources = {
    // A reference to an undefined fragment makes the loader panic.
    trap: ["query A { ...Undefined }", WebAssembly.RuntimeError],
    // Deep nesting overflows the stack, which is not reported as a trap.
    "stack overflow": [
      `query A ${"{ a ".repeat(100000)}${"}".repeat(100000)}`,
      RangeError,
    ],
  };

  it.each(Object.entries(brokenSources))(
    "%s: other files can still be converted",
    async (_, [brokenSource, expectedError]) => {
      const namedExport = path.join(dir, "named-export.yml");
      const broken = await transformer.createTransformer({});
      const existing = await transformer.createTransformer({
        configFile: namedExport,
      });
      // Load the config before the loader breaks,
      // to see that it is loaded again into the new loader.
      transform(existing, namedExport);

      expect(() =>
        broken.process(brokenSource, path.join(dir, "a.graphql"), {
          transformerConfig: { configFile: namedExport },
        }),
      ).toThrow(expectedError);

      // a transformer that existed before
      expect(transform(existing, namedExport)).toMatch(
        /^export const FooDocument = /m,
      );
      // the transformer that broke the loader
      expect(transform(broken, undefined)).toMatch(
        /^export { FooQuery as default };$/m,
      );
      // a transformer created later
      const next = await transformer.createTransformer({});
      expect(transform(next, undefined)).toMatch(
        /^export { FooQuery as default };$/m,
      );
    },
  );
});
