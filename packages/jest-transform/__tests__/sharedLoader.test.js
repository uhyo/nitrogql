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

it.each(["process", "getCacheKey"])(
  "does not affect later transformers after the loader breaks in %s",
  async (method) => {
    const broken = await transformer.createTransformer({});
    // Deeply nested selections overflow the stack, which breaks the loader.
    const depth = 100_000;
    expect(() =>
      broken[method](
        `query A ${"{ a ".repeat(depth)}${"}".repeat(depth)}`,
        path.join(dir, "a.graphql"),
        { transformerConfig: {}, configString: "" },
      ),
    ).toThrow();
    const next = await transformer.createTransformer({});
    expect(transform(next, undefined)).toMatch(
      /^export { FooQuery as default };$/m,
    );
  },
);
