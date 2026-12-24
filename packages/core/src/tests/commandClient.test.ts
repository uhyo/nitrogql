import { spawn } from "node:child_process";
import { text } from "node:stream/consumers";
import { setTimeout } from "node:timers/promises";
import { describe, expect, it } from "vitest";

// Workers run the built server, so the built code is tested.
const dist = new URL("../../dist/", import.meta.url);
const { getCommandClient }: typeof import("../command/commandClient.js") =
  await import(new URL("command/commandClient.js", dist).href);

let commands = 0;
/**
 * Returns a command that counts how many times it has run in its worker.
 * Each worker has its own global object, so the count tells whether commands
 * share a worker. Commands differ, as a worker imports the same command once.
 */
const count = () => `// ${commands++}
globalThis.count = (globalThis.count ?? 0) + 1;
export default globalThis.count;
`;

describe("command client", () => {
  it("runs each command in a new worker outside a session", async () => {
    const client = getCommandClient();
    try {
      expect(await client.run(count())).toBe(1);
      expect(await client.run(count())).toBe(1);
    } finally {
      client.close();
    }
  });

  it("shares a worker in a session", async () => {
    const client = getCommandClient();
    try {
      client.beginSession();
      expect(await client.run(count())).toBe(1);
      expect(await client.run(count())).toBe(2);
      client.endSession();
      // The next session starts a new worker.
      client.beginSession();
      expect(await client.run(count())).toBe(1);
      client.endSession();
      expect(await client.run(count())).toBe(1);
    } finally {
      client.close();
    }
  });

  it("keeps the worker until the outermost session ends", async () => {
    const client = getCommandClient();
    try {
      client.beginSession();
      client.beginSession();
      expect(await client.run(count())).toBe(1);
      client.endSession();
      expect(await client.run(count())).toBe(2);
      client.endSession();
      expect(await client.run(count())).toBe(1);
    } finally {
      client.close();
    }
  });

  it("starts a new worker when the worker of the session exits", async () => {
    const client = getCommandClient();
    try {
      client.beginSession();
      expect(await client.run(count())).toBe(1);
      await expect(client.run("process.exit(1);")).rejects.toThrow();
      expect(await client.run(count())).toBe(1);
      client.endSession();
    } finally {
      client.close();
    }
  });
});

describe("output of commands", () => {
  it("is written to stderr", async () => {
    // stdout is for output of nitrogql.
    const child = spawn(
      process.execPath,
      [
        "--input-type=module",
        "--eval",
        `
const { getCommandClient } = await import(${JSON.stringify(
          new URL("command/commandClient.js", dist).href,
        )});
const client = getCommandClient();
await client.run('for (let i = 0; i < 10000; i++) console.log("log"); console.error("error"); export default 1;');
client.close();
`,
      ],
      { stdio: ["ignore", "pipe", "pipe"] },
    );
    const [stdout, stderr] = [text(child.stdout), text(child.stderr)];
    expect(await stdout).toBe("");
    // Nothing is lost when the worker is terminated.
    expect(await stderr).toBe("log\n".repeat(10000) + "error\n");
  });

  it("waits for a slow reader if stderr is non-blocking", async () => {
    // The process has this pipe non-blocking when nitrogql runs as a wasm module.
    const child = spawn(
      process.execPath,
      [
        "--input-type=module",
        "--eval",
        `
import { stderr } from "node:process";
stderr;
const { getCommandClient } = await import(${JSON.stringify(
          new URL("command/commandClient.js", dist).href,
        )});
const client = getCommandClient();
await client.run('console.log("x".repeat(1024 * 1024)); export default 1;');
client.close();
`,
      ],
      { stdio: ["ignore", "ignore", "pipe"] },
    );
    await setTimeout(500);
    expect(await text(child.stderr)).toBe("x".repeat(1024 * 1024) + "\n");
  });

  it("does not fail if stderr is closed", async () => {
    const child = spawn(
      process.execPath,
      [
        "--input-type=module",
        "--eval",
        `
const { getCommandClient } = await import(${JSON.stringify(
          new URL("command/commandClient.js", dist).href,
        )});
const client = getCommandClient();
console.log(await client.run('process.stdout.write("log"); export default "done";'));
client.close();
`,
      ],
      { stdio: ["ignore", "pipe", "pipe"] },
    );
    child.stderr.destroy();
    expect(await text(child.stdout)).toBe("done\n");
  });
});
