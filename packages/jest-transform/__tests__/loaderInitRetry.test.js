// Each test file gets its own module registry in Jest,
// so the loader is not initialized when this file starts.
import { jest } from "@jest/globals";
import transformer from "../dist/index.js";

it("retries initializing the loader after a failure", async () => {
  jest
    .spyOn(WebAssembly, "compile")
    .mockRejectedValueOnce(new Error("compile failed"));
  await expect(transformer.createTransformer({})).rejects.toThrow(
    "compile failed",
  );
  await expect(transformer.createTransformer({})).resolves.toBeDefined();
});
