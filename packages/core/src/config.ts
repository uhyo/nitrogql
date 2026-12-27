import { pathToFileURL } from "node:url";
import { execFileSync } from "node:child_process";
import { typeScriptExecArgv } from "./typeStripping.js";

/**
 * Executes given code with Node.js.
 * Requires @nitrogql/esbuild-register to be installed
 * unless Node.js' type stripping is used.
 * @returns stdout
 */
export function executeNodeSync(code: string): string {
  return execFileSync(
    process.execPath,
    ["--no-warnings", ...typeScriptExecArgv(), "--input-type=module"],
    {
      encoding: "utf-8",
      input: code,
    },
  );
}

/**
 * Executes given config file.
 */
export function executeConfigFileSync(configFilePath: string): string {
  return executeNodeSync(`
import { stdout } from "process";
const config = (await import(${JSON.stringify(
    pathToFileURL(configFilePath).toString(),
  )})).default;
stdout.write(JSON.stringify(config.default ?? config));
`);
}
