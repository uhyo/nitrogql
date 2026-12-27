import { executeConfigFileSync, executeNodeSync } from "./config.js";
import { NitrogqlConfig, NitrogqlExtension } from "./configFormat.js";
import { loadSchemaJs } from "./loader.js";

export { executeNodeSync, executeConfigFileSync, loadSchemaJs };

export type { NitrogqlConfig, NitrogqlExtension };
