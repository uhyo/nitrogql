// Runs nitrogql with stdio that is closed early, or shared with other processes.

import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { after, afterEach, beforeEach, describe, it } from "node:test";
import assert from "node:assert/strict";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";

import { startMapper, tsPath } from "./mapper.mjs";

const projectUrl = new URL(".tmp/stdio/", import.meta.url);
const projectDir = tsPath(projectUrl);
const tsconfig = tsPath(new URL("tsconfig.json", projectUrl));
const configFile = new URL("graphql.config.mjs", projectUrl);
// Written by the config file.
const readyFile = new URL("ready", projectUrl);

const cliScript = fileURLToPath(
  new URL("main.mjs", import.meta.resolve("@nitrogql/cli")),
);

const isNative = !process.env.NITROGQL_DISABLE_NATIVE && hasAddon();

function hasAddon() {
  try {
    import.meta.resolve(
      `@nitrogql/cli-${process.platform}-${process.arch}/package.json`,
    );
    return true;
  } catch {
    return false;
  }
}

const config = `export default {
  schema: "./schema.graphql",
  documents: "./*.query.graphql",
};
`;

/**
 * Waits until the ready file is written.
 *
 * @param {AbortSignal} signal Signal of the test, without which this would go on after a timeout.
 */
async function waitForReady(signal) {
  while ((await readFile(readyFile, "utf8").catch(() => "")) === "") {
    await delay(20, undefined, { signal });
  }
}

/**
 * Kills the process started by `configWithChild`, if any.
 */
async function killSharingProcess() {
  const pid = Number(await readFile(readyFile, "utf8").catch(() => ""));
  if (pid > 0) {
    process.kill(pid);
    await rm(readyFile);
  }
}

/**
 * Config file that starts a process that makes `streams` non-blocking.
 * The process shares stdio with nitrogql, and stays alive after nitrogql exits.
 */
function configWithChild(streams) {
  const child = `
    ${streams.map((stream) => `process.${stream};`).join("\n")}
    require("node:fs").writeFileSync(${JSON.stringify(fileURLToPath(readyFile))}, String(process.pid));
    setInterval(() => {}, 1000);
  `;
  return `import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { setTimeout as delay } from "node:timers/promises";

spawn(process.execPath, ["-e", ${JSON.stringify(child)}], { stdio: "inherit" }).unref();
while (!existsSync(new URL("ready", import.meta.url))) {
  await delay(20);
}
${config}`;
}

function startCheck(format) {
  return spawn(
    process.execPath,
    [cliScript, "check", "--output-format", format],
    {
      cwd: fileURLToPath(projectUrl),
      stdio: ["ignore", "pipe", "pipe"],
    },
  );
}

// A process that waits for stdio typically hangs instead of failing.
const timeout = 20_000;

describe("stdio", () => {
  /** @type {import("node:child_process").ChildProcess | undefined} */
  let child;
  beforeEach(async () => {
    await rm(projectUrl, { recursive: true, force: true, maxRetries: 10 });
    await mkdir(projectUrl, { recursive: true });
    await writeFile(new URL("tsconfig.json", projectUrl), "{}\n");
    await writeFile(
      new URL("schema.graphql", projectUrl),
      "type Query {\n  now: Int!\n}\n",
    );
    await writeFile(configFile, config);
  });
  afterEach(async () => {
    // Windows does not let us remove the project directory until the process has exited.
    if (child && child.exitCode === null && child.signalCode === null) {
      const exit = once(child, "exit");
      child.kill();
      await exit;
    }
    child = undefined;
    await killSharingProcess();
  });
  after(async () => {
    await rm(projectUrl, { recursive: true, force: true, maxRetries: 10 });
  });

  /**
   * Adds an operation with so many errors that they do not fit in a pipe.
   */
  async function addErrors(count) {
    const fields = Array.from({ length: count }, (_, i) => `  unknown${i}\n`);
    await writeFile(
      new URL("errors.query.graphql", projectUrl),
      `query Errors {\n${fields.join("")}}\n`,
    );
  }

  it(
    "content mapper exits when stdin is closed while a config file is running",
    { timeout },
    async ({ signal }) => {
      await writeFile(
        configFile,
        `import { writeFileSync } from "node:fs";
writeFileSync(new URL("ready", import.meta.url), "running");
await new Promise(() => setInterval(() => {}, 1000));
`,
      );
      const mapper = startMapper(projectDir);
      child = mapper.child;
      await mapper.request("initialize", { positionEncodings: ["utf-16"] });
      void mapper.request("openProject", {
        configFileName: tsconfig,
        projectHandle: "project",
      });
      await waitForReady(signal);
      const exit = once(mapper.child, "exit");
      mapper.child.stdin.end();
      assert.deepEqual(await exit, [0, null]);
    },
  );

  for (const name of ["stdout", "stderr"]) {
    it(
      `content mapper exits when stdin is closed while ${name} is full`,
      // On Windows, the wasm module blocks Node.js when it writes to a full pipe.
      { skip: process.platform === "win32" && !isNative, timeout },
      async ({ signal }) => {
        await writeFile(
          configFile,
          `import { writeFileSync } from "node:fs";
writeFileSync(new URL("ready", import.meta.url), "running");
${name === "stderr" ? `console.error("x".repeat(3_000_000));` : ""}
${config}`,
        );
        const mapper = startMapper(projectDir, { stderr: "pipe" });
        child = mapper.child;
        await mapper.request("initialize", { positionEncodings: ["utf-16"] });
        // Nothing reads the output from now on.
        mapper.child.stdout.pause();
        void mapper.requestAll(
          [
            "openProject",
            { configFileName: tsconfig, projectHandle: "project" },
          ],
          ...Array.from({ length: 5000 }, () => ["x".repeat(500), {}]),
        );
        await waitForReady(signal);
        await delay(500, undefined, { signal });
        const exit = once(mapper.child, "exit");
        mapper.child.stdin.end();
        assert.deepEqual(await exit, [0, null]);
      },
    );
  }

  it(
    "content mapper loads a config file that runs a process with inherited stdio",
    { timeout },
    async () => {
      // On Windows, a pipe that is being read by a thread can block other uses of it.
      await writeFile(
        configFile,
        `import { spawnSync } from "node:child_process";
const { status } = spawnSync(process.execPath, ["-e", "process.exit(3)"], { stdio: "inherit" });
if (status !== 3) throw new Error(\`status: \${status}\`);
${config}`,
      );
      const mapper = startMapper(projectDir);
      child = mapper.child;
      await mapper.request("initialize", { positionEncodings: ["utf-16"] });
      const open = await mapper.request("openProject", {
        configFileName: tsconfig,
        projectHandle: "project",
      });
      assert.equal(open.error, undefined);
      const transform = await mapper.request("transform", {
        fileName: tsPath(new URL("now.query.graphql", projectUrl)),
        content: "query Now { now }",
        projectHandle: "project",
      });
      assert.equal(transform.result.diagnostics, undefined);
    },
  );

  // Windows has no such state of a pipe that is shared by processes.
  const skip = process.platform === "win32";

  it(
    "content mapper works after another process makes its stdio non-blocking",
    { skip, timeout },
    async ({ signal }) => {
      await writeFile(configFile, configWithChild(["stdin", "stdout"]));
      const mapper = startMapper(projectDir);
      child = mapper.child;
      await mapper.request("initialize", { positionEncodings: ["utf-16"] });
      const open = await mapper.request("openProject", {
        configFileName: tsconfig,
        projectHandle: "project",
      });
      assert.equal(open.error, undefined);
      await waitForReady(signal);
      // No input is available for a while.
      await delay(200);
      // Responses do not fit in the pipe.
      mapper.child.stdout.pause();
      const count = 3000;
      const responses = mapper.requestAll(
        ...Array.from({ length: count }, () => ["x".repeat(500), {}]),
      );
      await delay(500);
      mapper.child.stdout.resume();
      assert.equal((await responses).length, count);
    },
  );

  for (const format of ["json", "rdjson", "human"]) {
    it(
      `check prints all errors to a non-blocking pipe (${format})`,
      // The wasm module loses output that is not written yet when it exits.
      { skip: skip || !isNative, timeout },
      async ({ signal }) => {
        const count = 5000;
        await addErrors(count);
        await writeFile(configFile, configWithChild(["stdout", "stderr"]));
        child = startCheck(format);
        const exit = once(child, "exit");
        const close = once(child, "close");
        await waitForReady(signal);
        // Let the output fill the pipe.
        await delay(1000);
        const output = { stdout: "", stderr: "" };
        for (const name of ["stdout", "stderr"]) {
          child[name].setEncoding("utf8").on("data", (chunk) => {
            output[name] += chunk;
          });
        }
        assert.deepEqual(await exit, [1, null], output.stderr.slice(0, 1000));
        // It keeps the pipe open.
        await killSharingProcess();
        await close;
        if (format === "human") {
          assert.match(output.stderr, new RegExp(`unknown${count - 1}\\b`));
        } else {
          const result = JSON.parse(output.stdout);
          const errors =
            format === "json" ? result.check.errors : result.diagnostics;
          assert.equal(errors.length, count);
        }
      },
    );
  }

  for (const [name, format] of [
    ["stdout", "json"],
    ["stdout", "rdjson"],
    ["stderr", "human"],
  ]) {
    it(
      `check succeeds when ${name} is closed early (${format})`,
      { timeout },
      async () => {
        child = startCheck(format);
        child[name].destroy();
        const other = name === "stdout" ? child.stderr : child.stdout;
        let output = "";
        other.setEncoding("utf8").on("data", (chunk) => {
          output += chunk;
        });
        const [code] = await once(child, "close");
        assert.equal(code, 0, output);
      },
    );
  }
});
