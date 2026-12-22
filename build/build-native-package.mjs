#!/usr/bin/env node

// Script to make the npm package that contains the native binary of the CLI
// for the current platform.
// Usage: build-native-package.mjs <binary> <directory to put the package in>

import { chmod, copyFile, mkdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { arch, argv, exit, platform } from "node:process";

const [binary, outDir] = argv.slice(2);
if (binary === undefined || outDir === undefined) {
  console.error("Usage: build-native-package.mjs <binary> <output directory>");
  exit(1);
}

const { version } = JSON.parse(
  await readFile(new URL("../package.json", import.meta.url), "utf8"),
);

// `packages/cli/lib/run-native.mjs` looks for the binary by these names.
const target = `${platform}-${arch}`;
const binaryName = platform === "win32" ? "nitrogql.exe" : "nitrogql";

const packageJson = {
  name: `@nitrogql/cli-${target}`,
  version,
  description: `The ${target} binary of nitrogql`,
  repository: {
    type: "git",
    url: "https://github.com/uhyo/nitrogql.git",
  },
  author: "uhyo <uhyo@uhy.ooo>",
  license: "MIT",
  engines: {
    node: ">=22",
  },
  // Binaries cannot run from inside the zip files of Yarn Plug'n'Play.
  preferUnplugged: true,
  files: [binaryName],
  os: [platform],
  cpu: [arch],
  ...(platform === "linux" && { libc: ["glibc"] }),
};

const packageDir = join(outDir, `cli-${target}`);
await mkdir(packageDir, { recursive: true });
await copyFile(binary, join(packageDir, binaryName));
await chmod(join(packageDir, binaryName), 0o755);
await writeFile(
  join(packageDir, "package.json"),
  JSON.stringify(packageJson, undefined, 2) + "\n",
);
await writeFile(
  join(packageDir, "README.md"),
  `# ${packageJson.name}\n\nThe ${target} binary of [nitrogql](https://nitrogql.vercel.app/). Install \`@nitrogql/cli\` instead of this package.\n`,
);
console.log(packageDir);
