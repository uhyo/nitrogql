// Requires the WebAssembly module to be built (see CONTRIBUTING.md).
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, test } from "node:test";
import { rollup } from "rollup";

/**
 * Instances of the loader's WebAssembly module, in order of creation.
 * @type {WebAssembly.Instance[]}
 */
const instances = [];
const originalInstantiate = WebAssembly.instantiate;
WebAssembly.instantiate = async (...args) => {
  const result = await originalInstantiate(...args);
  instances.push(
    result instanceof WebAssembly.Instance ? result : result.instance,
  );
  return result;
};
// imported after the above, which observes the creation of the loader
const { default: nitrogql } = await import("../lib/index.mjs");

/**
 * Returns the number of tasks left in given instance.
 * Task ids are assigned sequentially from 1.
 */
function remainingTasks(instance) {
  let count = 0;
  for (let taskId = 1; taskId <= 1000; taskId++) {
    if (instance.exports.get_required_files(taskId)) {
      count++;
    }
  }
  return count;
}

const valid = `#import F from "./fragment.graphql"
query Q {
  ...F
}
`;
// Selections nested deep enough to overflow the stack while parsing.
const deeplyNested = `query Deep ${"{ a ".repeat(100_000)}${"}".repeat(100_000)}`;

let dir;
beforeEach(() => {
  dir = mkdtempSync(path.join(tmpdir(), "nitrogql-rollup-plugin-"));
  write("fragment.graphql", "fragment F on Query { field }\n");
});
afterEach(() => {
  rmSync(dir, { recursive: true, force: true });
});

function write(name, content) {
  writeFileSync(path.join(dir, name), content);
}

/**
 * Builds an entry that imports given GraphQL files.
 * @param {string[]} names
 */
async function build(names) {
  write(
    "entry.js",
    names
      .map((name, i) => `export * as f${i} from "./${name}.graphql";\n`)
      .join(""),
  );
  const bundle = await rollup({
    input: path.join(dir, "entry.js"),
    plugins: [nitrogql({ include: ["**/*.graphql"] })],
    onwarn() {},
  });
  await bundle.close();
}

test("a broken loader is replaced for later files", async () => {
  write("valid.graphql", valid);
  write("deep.graphql", deeplyNested);
  await build(["valid"]);
  const instanceCount = instances.length;

  await assert.rejects(build(["deep"]), /Maximum call stack size exceeded/);

  // a later build in the same process is not affected
  await build(["valid"]);
  assert.equal(instances.length, instanceCount + 1);
});

test("a broken loader is replaced when files are converted concurrently", async () => {
  for (let i = 0; i < 5; i++) {
    write(`valid${i}.graphql`, valid);
  }
  write("deep.graphql", deeplyNested);
  await assert.rejects(build(["valid0", "valid1", "deep", "valid2", "valid3"]));
  await build(["valid0", "valid1", "valid2", "valid3", "valid4"]);
});

test("tasks are freed when the conversion fails", async () => {
  // the imported file does not exist
  write(
    "missing.graphql",
    `#import F from "./nowhere.graphql"\nquery Q { ...F }\n`,
  );
  // the imported file has a syntax error
  write("broken.graphql", "fragment F on Query {\n");
  write(
    "importsBroken.graphql",
    `#import F from "./broken.graphql"\nquery Q { ...F }\n`,
  );
  // the imported file does not define the imported fragment
  write(
    "wrongName.graphql",
    `#import G from "./fragment.graphql"\nquery Q { ...G }\n`,
  );
  for (const name of ["missing", "importsBroken", "wrongName"]) {
    await assert.rejects(build([name]));
  }
  write("valid.graphql", valid);
  await build(["valid"]);
  assert.equal(remainingTasks(instances.at(-1)), 0);
});
