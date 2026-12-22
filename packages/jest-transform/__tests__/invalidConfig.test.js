import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import transformer from "../dist/index.js";

let dir;
beforeAll(() => {
  dir = mkdtempSync(path.join(tmpdir(), "nitrogql-jest-transform-"));
  writeFileSync(
    path.join(dir, "named-export.yml"),
    `extensions:
  nitrogql:
    generate:
      export:
        defaultExportForOperation: false
`,
  );
  writeFileSync(path.join(dir, "invalid.yml"), "schema: [\n");
});
afterAll(() => {
  rmSync(dir, { recursive: true, force: true });
});

function transform(t, configFile) {
  return t.process("query Foo { something }", path.join(dir, "query.graphql"), {
    transformerConfig: { configFile },
  }).code;
}

it("reports an invalid config file and keeps the previous config", async () => {
  const t = await transformer.createTransformer({});
  const validConfig = path.join(dir, "named-export.yml");
  expect(transform(t, validConfig)).toMatch(/^export const FooQuery = /m);
  expect(() => transform(t, path.join(dir, "invalid.yml"))).toThrow(
    /Invalid config file/,
  );
  // the loader still works, with the previous config
  expect(transform(t, validConfig)).toMatch(/^export const FooQuery = /m);
});
