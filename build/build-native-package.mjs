#!/usr/bin/env node

// Script to make the npm package that contains the native addon of the CLI
// for the current platform.
// Usage: build-native-package.mjs <directory of the built library> <directory to put the package in> [--musl]

import { copyFile, mkdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { arch, argv, exit, platform } from "node:process";

const [libraryDir, outDir, muslFlag] = argv.slice(2);
if (libraryDir === undefined || outDir === undefined) {
  console.error(
    "Usage: build-native-package.mjs <library directory> <output directory> [--musl]",
  );
  exit(1);
}
const isMusl = muslFlag === "--musl";

const libraryNames = {
  darwin: "libnitrogql_napi.dylib",
  linux: "libnitrogql_napi.so",
  win32: "nitrogql_napi.dll",
};

const { version } = JSON.parse(
  await readFile(new URL("../package.json", import.meta.url), "utf8"),
);

// `packages/cli/lib/run-native.mjs` looks for the addon by these names.
const target = `${platform}-${arch}${isMusl ? "-musl" : ""}`;
const addonName = "nitrogql.node";

const packageJson = {
  name: `@nitrogql/cli-${target}`,
  version,
  description: `The ${target} addon of nitrogql`,
  repository: {
    type: "git",
    url: "https://github.com/uhyo/nitrogql.git",
  },
  author: "uhyo <uhyo@uhy.ooo>",
  license: "MIT",
  engines: {
    node: ">=22",
  },
  // Addons cannot be loaded from inside the zip files of Yarn Plug'n'Play.
  preferUnplugged: true,
  files: [addonName],
  os: [platform],
  cpu: [arch],
  ...(platform === "linux" && { libc: [isMusl ? "musl" : "glibc"] }),
};

const packageDir = join(outDir, `cli-${target}`);
await mkdir(packageDir, { recursive: true });
await copyFile(
  join(libraryDir, libraryNames[platform]),
  join(packageDir, addonName),
);
await writeFile(
  join(packageDir, "package.json"),
  JSON.stringify(packageJson, undefined, 2) + "\n",
);
await writeFile(
  join(packageDir, "README.md"),
  `# ${packageJson.name}\n\nThe ${target} addon of [nitrogql](https://nitrogql.vercel.app/). Install \`@nitrogql/cli\` instead of this package.\n`,
);
console.log(packageDir);
