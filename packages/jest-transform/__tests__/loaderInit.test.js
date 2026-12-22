// Each test file gets its own module registry in Jest,
// so the loader is not initialized when this file starts.
import { jest } from "@jest/globals";
import transformer from "../dist/index.js";

afterEach(() => {
  jest.restoreAllMocks();
});

it("initializes the loader once for all transformers", async () => {
  const compile = jest.spyOn(WebAssembly, "compile");
  await Promise.all([
    transformer.createTransformer({}),
    transformer.createTransformer({}),
    transformer.createTransformer({}),
  ]);
  await transformer.createTransformer({});
  expect(compile).toHaveBeenCalledTimes(1);
});
